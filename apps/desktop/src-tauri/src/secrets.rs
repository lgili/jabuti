//! Android has no keychain the `keyring` crate can reach, and its fallback keeps secrets in
//! memory only (a pairing would be gone on the next lookup). There they go to files in the
//! app's private folder, which other apps can't read and the system encrypts at rest.
// shortcut: no Android Keystore (needs JNI); move to it if a rooted-phone threat matters.

use std::any::Any;
use std::io::ErrorKind;
use std::path::PathBuf;

use keyring::credential::{Credential, CredentialApi, CredentialBuilderApi, CredentialPersistence};
use keyring::{Error, Result};

pub struct FileStore(pub PathBuf);

#[derive(Debug)]
struct FileSecret(PathBuf);

impl CredentialBuilderApi for FileStore {
    fn build(&self, _target: Option<&str>, service: &str, user: &str) -> Result<Box<Credential>> {
        // Hex keeps any name a valid, collision-free file name.
        let hex: String = format!("{service}\n{user}")
            .bytes()
            .map(|b| format!("{b:02x}"))
            .collect();
        Ok(Box::new(FileSecret(self.0.join(hex))))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn persistence(&self) -> CredentialPersistence {
        CredentialPersistence::UntilDelete
    }
}

fn platform(e: std::io::Error) -> Error {
    match e.kind() {
        ErrorKind::NotFound => Error::NoEntry,
        _ => Error::PlatformFailure(Box::new(e)),
    }
}

impl CredentialApi for FileSecret {
    fn set_secret(&self, secret: &[u8]) -> Result<()> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        if let Some(dir) = self.0.parent() {
            std::fs::create_dir_all(dir).map_err(platform)?;
        }
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&self.0)
            .and_then(|mut f| f.write_all(secret))
            .map_err(platform)
    }

    fn get_secret(&self) -> Result<Vec<u8>> {
        std::fs::read(&self.0).map_err(platform)
    }

    fn delete_credential(&self) -> Result<()> {
        std::fs::remove_file(&self.0).map_err(platform)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_survive_a_new_lookup_and_can_be_deleted() {
        let dir = std::env::temp_dir().join(format!("jabuti-secrets-{}", std::process::id()));
        let store = FileStore(dir.clone());
        let entry = || store.build(None, "com.lgili.jabuti", "sync:a/b").unwrap();
        assert!(matches!(entry().get_password(), Err(Error::NoEntry)));
        entry().set_password("s3cret").unwrap();
        assert_eq!(entry().get_password().unwrap(), "s3cret");
        let other = store.build(None, "com.lgili.jabuti", "sync:a_b").unwrap();
        assert!(matches!(other.get_password(), Err(Error::NoEntry)));
        entry().delete_credential().unwrap();
        assert!(matches!(entry().get_password(), Err(Error::NoEntry)));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
