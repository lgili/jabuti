//! Accounts, each one the desktop app's commands over its own folder: loaded on its first
//! request, dropped when idle. Nothing here takes an account from the request; callers pass
//! the id the session holds (see `auth`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::utils::config::AppDirectoriesOverride;
use tauri::{App, Manager, WebviewWindow};
use uuid::Uuid;

use crate::vault;

/// Commands that act on the computer the app runs on (files in Downloads, Claude Desktop's
/// settings, a listener for the phone): on a server that's someone else's computer.
const DESKTOP_ONLY: &[&str] = &[
    "add_to_claude_desktop",
    "export_data",
    "export_tax_sheet",
    "open_backups",
    "pair_with_mac",
    "set_sync_relay",
    "sync_invite",
    "sync_with_mac",
    "unpair_device",
];

struct Loaded {
    webview: WebviewWindow<MockRuntime>,
    /// Kept alive while loaded; the webview needs it. Never used across threads, but `App`
    /// isn't `Sync`: the mutex makes holding it in shared state sound.
    _app: Mutex<App<MockRuntime>>,
    last_used: Mutex<Instant>,
}

pub struct Accounts {
    /// `<data>/accounts`: one folder per account id.
    root: PathBuf,
    /// The server's master key: what the accounts' keys derive from.
    master: [u8; 32],
    /// The Ollama servers accounts may use (`JABUTI_OLLAMA_URLS`); none by default.
    ollama: Vec<String>,
    loaded: Mutex<HashMap<Uuid, Arc<Loaded>>>,
}

pub enum Failure {
    /// The command said no (bad input, not found...): its message, for the person.
    Command(serde_json::Value),
    /// Not a command the server runs.
    Unknown,
    /// Ours: logged, not shown.
    Internal(String),
}

impl Accounts {
    pub fn new(root: PathBuf, master: [u8; 32], ollama: Vec<String>) -> Self {
        Self {
            root,
            master,
            ollama,
            loaded: Mutex::default(),
        }
    }

    fn load(&self, id: Uuid) -> Result<Arc<Loaded>, String> {
        let mut loaded = self.loaded.lock().map_err(|e| e.to_string())?;
        if let Some(a) = loaded.get(&id) {
            return Ok(a.clone());
        }
        let dir = self.root.join(id.to_string());
        vault::encrypt_plain_databases(&dir, &vault::database_key(&self.master, id))?;
        let mut context = mock_context(noop_assets());
        context.config_mut().identifier = vault::service(id);
        context.config_mut().app.app_directories_override =
            Some(AppDirectoriesOverride::Root(dir.clone()));
        let app = jabuti_desktop_lib::commands(mock_builder())
            .build(context)
            .map_err(|e| e.to_string())?;
        app.manage(jabuti_desktop_lib::OllamaAllowed(self.ollama.clone()));
        jabuti_desktop_lib::open(app.handle(), &vault::service(id)).map_err(|e| e.to_string())?;
        // The folder holds bank data: the server's user only.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))
                .map_err(|e| e.to_string())?;
        }
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .map_err(|e| e.to_string())?;
        let account = Arc::new(Loaded {
            webview,
            _app: Mutex::new(app),
            last_used: Mutex::new(Instant::now()),
        });
        loaded.insert(id, account.clone());
        Ok(account)
    }

    /// Runs `cmd` for account `id`, as the desktop app's UI would; returns the JSON answer.
    /// Blocking: call it off the async runtime.
    pub fn invoke(&self, id: Uuid, cmd: &str, args: serde_json::Value) -> Result<String, Failure> {
        // Plugin commands (`plugin:...|...`) and anything odd never reach Tauri.
        if cmd.is_empty()
            || !cmd
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_' || b.is_ascii_digit())
            || DESKTOP_ONLY.contains(&cmd)
        {
            return Err(Failure::Unknown);
        }
        let account = self.load(id).map_err(Failure::Internal)?;
        if let Ok(mut t) = account.last_used.lock() {
            *t = Instant::now();
        }
        let request = tauri::webview::InvokeRequest {
            cmd: cmd.into(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: "tauri://localhost".parse().expect("a valid URL"),
            body: tauri::ipc::InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.into(),
        };
        match get_ipc_response(&account.webview, request) {
            Ok(tauri::ipc::InvokeResponseBody::Json(json)) => Ok(json),
            Ok(tauri::ipc::InvokeResponseBody::Raw(bytes)) => {
                serde_json::to_string(&bytes).map_err(|e| Failure::Internal(e.to_string()))
            }
            // Tauri's own refusal, not the command's (either way, nothing ran).
            Err(e) if e.as_str() == Some(&format!("Command {cmd} not found")) => {
                Err(Failure::Unknown)
            }
            Err(e) => Err(Failure::Command(e)),
        }
    }

    /// Drops accounts nobody used for `idle`; their data stays on disk.
    pub fn evict_idle(&self, idle: Duration) {
        let Ok(mut loaded) = self.loaded.lock() else {
            return;
        };
        loaded.retain(|_, a| {
            // A request still running holds another reference.
            Arc::strong_count(a) > 1
                || a.last_used
                    .lock()
                    .map(|t| t.elapsed() < idle)
                    .unwrap_or(true)
        });
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn ok(accounts: &Accounts, id: Uuid, cmd: &str, args: Value) -> Value {
        match accounts.invoke(id, cmd, args) {
            Ok(json) => serde_json::from_str(&json).unwrap(),
            Err(Failure::Command(e)) => panic!("{cmd}: {e}"),
            Err(Failure::Unknown) => panic!("{cmd}: unknown"),
            Err(Failure::Internal(e)) => panic!("{cmd}: {e}"),
        }
    }

    /// Two people on one server: one's data, bank keys and files never reach the other.
    #[test]
    fn accounts_never_see_each_other() {
        let root = std::env::temp_dir().join(format!("jabuti-accounts-{}", Uuid::now_v7()));
        keyring::set_default_credential_builder(Box::new(vault::Vault {
            accounts: root.clone(),
            master: [9; 32],
        }));
        jabuti_storage::set_key_source(vault::database_keys(root.clone(), [9; 32]));
        let ollama = "http://ollama.internal:11434".to_owned();
        let accounts = Accounts::new(root.clone(), [9; 32], vec![ollama.clone()]);
        let (ana, bia) = (Uuid::now_v7(), Uuid::now_v7());
        // An account from before encryption: its plain database (and backup) get sealed.
        let old = Uuid::now_v7();
        let old_dir = root.join(old.to_string());
        std::fs::create_dir_all(old_dir.join("backups")).unwrap();
        for f in [
            old_dir.join("jabuti.db"),
            old_dir.join("backups/jabuti-2026-01-01.db"),
        ] {
            jabuti_storage::Store::open_in_memory()
                .unwrap()
                .backup_to(&f)
                .unwrap();
        }

        ok(&accounts, ana, "load_demo_data", json!({}));
        let theirs = ok(&accounts, ana, "dashboard", json!({ "owner": null }));
        assert!(!theirs["accounts"].as_array().unwrap().is_empty());
        let mine = ok(&accounts, bia, "dashboard", json!({ "owner": null }));
        assert!(mine["accounts"].as_array().unwrap().is_empty());
        let page = ok(
            &accounts,
            bia,
            "search_transactions",
            json!({ "filter": {} }),
        );
        assert_eq!(page["total"], 0);

        // Same person's name in both accounts: Ana's Pluggy keys are Ana's account's only.
        keyring::Entry::new(&vault::service(ana), "pluggy:Ana")
            .unwrap()
            .set_password(r#"{"client_id":"id","client_secret":"secret"}"#)
            .unwrap();
        assert_eq!(
            ok(
                &accounts,
                ana,
                "has_pluggy_credentials",
                json!({ "owner": "Ana" })
            ),
            true
        );
        assert_eq!(
            ok(
                &accounts,
                bia,
                "has_pluggy_credentials",
                json!({ "owner": "Ana" })
            ),
            false
        );

        // Each account's database is in its own folder, encrypted with the account's key,
        // and so are its daily backups.
        let sealed = |file: &std::path::Path| {
            let head = std::fs::read(file).unwrap();
            assert!(!head.starts_with(b"SQLite format 3"), "{}", file.display());
        };
        for id in [ana, bia] {
            let dir = root.join(id.to_string());
            sealed(&dir.join("jabuti.db"));
            for backup in std::fs::read_dir(dir.join("backups")).unwrap() {
                sealed(&backup.unwrap().path());
            }
        }
        // Without the key, or with another account's, the file doesn't open.
        let ana_db = root.join(ana.to_string()).join("jabuti.db");
        let plain = rusqlite::Connection::open(&ana_db).unwrap();
        assert!(
            plain
                .query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))
                .is_err()
        );
        let wrong = rusqlite::Connection::open(&ana_db).unwrap();
        wrong
            .pragma_update(
                None,
                "key",
                format!("x'{}'", vault::database_key(&[9; 32], bia)),
            )
            .unwrap();
        assert!(
            wrong
                .query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))
                .is_err()
        );
        // The account from before opens, now sealed.
        ok(&accounts, old, "dashboard", json!({ "owner": null }));
        sealed(&old_dir.join("jabuti.db"));
        sealed(&old_dir.join("backups/jabuti-2026-01-01.db"));

        // Commands that run with an AppHandle (async, generic over the runtime) work too.
        ok(&accounts, ana, "screener_alerts", json!({}));
        ok(
            &accounts,
            ana,
            "tax_sheet",
            json!({ "owner": null, "year": 2026 }),
        );

        // What acts on the server's own computer, and Tauri's plugins, aren't reachable.
        for cmd in [
            "export_data",
            "sync_invite",
            "add_to_claude_desktop",
            "plugin:opener|open_url",
            "no_such_command",
            "",
        ] {
            assert!(
                matches!(accounts.invoke(ana, cmd, json!({})), Err(Failure::Unknown)),
                "{cmd}"
            );
        }
        // Ollama: only the addresses the server allows, never one a person types.
        let set = |url: &str| {
            accounts.invoke(
                ana,
                "set_ai_chat",
                json!({ "provider": "ollama", "model": "", "key": null, "ollamaUrl": url }),
            )
        };
        for url in [
            "http://169.254.169.254",
            "http://localhost:1411",
            "file:///etc/passwd",
        ] {
            assert!(matches!(set(url), Err(Failure::Command(_))), "{url}");
        }
        assert!(set(&ollama).is_ok());
        assert_eq!(
            ok(&accounts, ana, "ai_chat", json!({}))["ollama_url"],
            ollama
        );

        // A command's own refusal comes back as its message.
        assert!(matches!(
            accounts.invoke(
                ana,
                "add_connection",
                json!({ "owner": "Ana", "itemId": "x" })
            ),
            Err(Failure::Command(_))
        ));

        // Idle accounts leave memory and come back with their data.
        accounts.evict_idle(Duration::ZERO);
        assert!(accounts.loaded.lock().unwrap().is_empty());
        let again = ok(&accounts, ana, "dashboard", json!({ "owner": null }));
        assert_eq!(again["accounts"], theirs["accounts"]);
        std::fs::remove_dir_all(root).unwrap();
    }
}
