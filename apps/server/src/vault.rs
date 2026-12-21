//! Accounts' keys, all derived from the server's master key, one set per account:
//! - secrets (Pluggy keys, the Claude API key) go to the shell's `secrets::FileStore`, one
//!   folder per account, each secret sealed. A service that isn't an account's is refused,
//!   so a secret can't land outside an account by mistake;
//! - databases (the account's own and its backups) are SQLCipher files, through
//!   `jabuti_storage::set_key_source`.

use std::any::Any;
use std::path::{Path, PathBuf};

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use jabuti_desktop_lib::secrets::FileStore;
use keyring::credential::{Credential, CredentialApi, CredentialBuilderApi, CredentialPersistence};
use keyring::{Error, Result};
use sha2::Sha256;
use uuid::Uuid;

/// Keychain service of an account: this prefix and its id.
pub const SERVICE_PREFIX: &str = "jabuti.account.";

pub fn service(account: Uuid) -> String {
    format!("{SERVICE_PREFIX}{account}")
}

pub struct Vault {
    /// `<data>/accounts`.
    pub accounts: PathBuf,
    /// The server's master key (a Docker secret); never stored next to the data.
    pub master: [u8; 32],
}

/// A key for one purpose of one account: knowing one says nothing about the others, or
/// about the master key.
fn derive(master: &[u8; 32], account: Uuid, purpose: &[u8]) -> [u8; 32] {
    let mut key = [0u8; 32];
    Hkdf::<Sha256>::new(Some(account.as_bytes()), master)
        .expand(purpose, &mut key)
        .expect("32 bytes is a valid HKDF length");
    key
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The key of every database file in `accounts/<id>/` (the account's, its backups); none
/// for anything else.
pub fn database_keys(
    accounts: PathBuf,
    master: [u8; 32],
) -> impl Fn(&Path) -> Option<String> + Send + Sync + 'static {
    move |file| {
        let account = file.strip_prefix(&accounts).ok()?.components().next()?;
        let account = Uuid::parse_str(account.as_os_str().to_str()?).ok()?;
        Some(database_key(&master, account))
    }
}

pub fn database_key(master: &[u8; 32], account: Uuid) -> String {
    hex(&derive(master, account, b"jabuti account database"))
}

/// The server's own database (who signs in to which account, the sign-in log).
pub fn directory_key(master: &[u8; 32]) -> String {
    hex(&derive(master, Uuid::nil(), b"jabuti server directory"))
}

/// A secret of the server's own (not an account's), in hex: `bytes` of the derived key.
pub fn server_secret(master: &[u8; 32], purpose: &[u8], bytes: usize) -> String {
    hex(&derive(master, Uuid::nil(), purpose)[..bytes])
}

/// Encrypts, in place, database files of `dir` (and `dir/backups`) still in plain SQLite:
/// those written before the server encrypted them.
pub fn encrypt_plain_databases(dir: &Path, key: &str) -> std::result::Result<(), String> {
    let files = [dir.to_path_buf(), dir.join("backups")]
        .into_iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "db"));
    for file in files {
        let mut header = [0u8; 16];
        let plain = std::fs::File::open(&file)
            .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut header))
            .is_ok()
            && &header == b"SQLite format 3\0";
        if !plain {
            continue;
        }
        let sealed = file.with_extension("db.encrypting");
        let _ = std::fs::remove_file(&sealed);
        let e = |e: rusqlite::Error| format!("{}: {e}", file.display());
        let conn = rusqlite::Connection::open(&file).map_err(e)?;
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .map_err(e)?;
        conn.execute(
            &format!("ATTACH DATABASE ?1 AS sealed KEY \"x'{key}'\""),
            [sealed.to_string_lossy()],
        )
        .map_err(e)?;
        conn.query_row("SELECT sqlcipher_export('sealed')", [], |_| Ok(()))
            .map_err(e)?;
        // The export leaves out the schema version, which says which migrations ran.
        let version: i64 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .map_err(e)?;
        conn.execute_batch(&format!("PRAGMA sealed.user_version = {version};"))
            .map_err(e)?;
        conn.execute_batch("DETACH DATABASE sealed;").map_err(e)?;
        drop(conn);
        for leftover in ["db-wal", "db-shm"] {
            let _ = std::fs::remove_file(file.with_extension(leftover));
        }
        std::fs::rename(&sealed, &file).map_err(|e| e.to_string())?;
    }
    Ok(())
}

impl Vault {
    fn key(&self, account: Uuid) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new(&derive(&self.master, account, b"jabuti account secrets").into())
    }
}

impl CredentialBuilderApi for Vault {
    fn build(&self, target: Option<&str>, service: &str, user: &str) -> Result<Box<Credential>> {
        let account = service
            .strip_prefix(SERVICE_PREFIX)
            .and_then(|id| Uuid::parse_str(id).ok())
            .ok_or_else(|| Error::Invalid("service".into(), "not an account's".into()))?;
        let file = FileStore(self.accounts.join(account.to_string()).join("secrets"))
            .build(target, service, user)?;
        Ok(Box::new(Sealed {
            file,
            cipher: self.key(account),
            // Binds each sealed secret to its name: one can't be swapped for another.
            name: format!("{service}\n{user}").into_bytes(),
        }))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn persistence(&self) -> CredentialPersistence {
        CredentialPersistence::UntilDelete
    }
}

struct Sealed {
    file: Box<Credential>,
    cipher: XChaCha20Poly1305,
    name: Vec<u8>,
}

impl std::fmt::Debug for Sealed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the key or the secret.
        f.write_str("Sealed")
    }
}

fn failure(what: &str) -> Error {
    Error::PlatformFailure(what.to_owned().into())
}

impl CredentialApi for Sealed {
    fn set_secret(&self, secret: &[u8]) -> Result<()> {
        let mut nonce = [0u8; 24];
        getrandom::fill(&mut nonce).map_err(|_| failure("no randomness"))?;
        let sealed = self
            .cipher
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: secret,
                    aad: &self.name,
                },
            )
            .map_err(|_| failure("cannot seal the secret"))?;
        self.file.set_secret(&[&nonce[..], &sealed].concat())
    }

    fn get_secret(&self) -> Result<Vec<u8>> {
        let stored = self.file.get_secret()?;
        if stored.len() < 24 {
            return Err(failure("damaged secret"));
        }
        let (nonce, sealed) = stored.split_at(24);
        self.cipher
            .decrypt(
                XNonce::from_slice(nonce),
                Payload {
                    msg: sealed,
                    aad: &self.name,
                },
            )
            .map_err(|_| failure("secret doesn't open with this account's key"))
    }

    fn delete_credential(&self) -> Result<()> {
        self.file.delete_credential()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault(dir: &std::path::Path) -> Vault {
        Vault {
            accounts: dir.to_path_buf(),
            master: [7; 32],
        }
    }

    #[test]
    fn secrets_are_sealed_per_account() {
        let dir = std::env::temp_dir().join(format!("jabuti-vault-{}", Uuid::now_v7()));
        let v = vault(&dir);
        let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
        let entry = |id| v.build(None, &service(id), "pluggy:Ana").unwrap();
        entry(a).set_password("a's key").unwrap();
        assert_eq!(entry(a).get_password().unwrap(), "a's key");
        // The same person's name in another account is another secret.
        assert!(matches!(entry(b).get_password(), Err(Error::NoEntry)));
        // On disk it's sealed, and moving a's file into b's folder doesn't open it.
        let a_dir = dir.join(a.to_string()).join("secrets");
        let file = std::fs::read_dir(&a_dir).unwrap().next().unwrap().unwrap();
        let bytes = std::fs::read(file.path()).unwrap();
        assert!(!bytes.windows(7).any(|w| w == b"a's key"));
        let b_dir = dir.join(b.to_string()).join("secrets");
        std::fs::create_dir_all(&b_dir).unwrap();
        let hex: String = format!("{}\npluggy:Ana", service(b))
            .bytes()
            .map(|x| format!("{x:02x}"))
            .collect();
        std::fs::write(b_dir.join(hex), bytes).unwrap();
        assert!(entry(b).get_password().is_err());
        // Anything that isn't an account is refused, the desktop's service included.
        assert!(v.build(None, "com.lgili.jabuti", "pluggy:Ana").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
