//! Ory Kratos, run by this server inside its own container: passwords, second factors,
//! invitations and account recovery are its job (hashing, codes, its sessions); the screens
//! are Jabuti's (`apps/desktop/src/server/login`). Both of its APIs listen on 127.0.0.1
//! only: the public one is reached through `/.ory/` here, behind the attempt limits Kratos
//! leaves to whoever runs it; the admin one never leaves the container.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

pub const PUBLIC: &str = "http://127.0.0.1:4433";
const ADMIN: &str = "http://127.0.0.1:4434";
pub const SESSION_COOKIE: &str = "ory_kratos_session";

pub struct Setup<'a> {
    pub public_url: &'a str,
    /// The data volume: Kratos keeps `kratos/kratos.db` there.
    pub data: &'a Path,
    pub cookie_secret: String,
    /// Exactly 32 characters (Kratos' requirement).
    pub cipher_secret: String,
    /// `smtps://user:password@host:465/` and the sender, to email recovery codes.
    pub smtp: Option<(String, String)>,
}

const SCHEMA: &str = r#"{
  "$id": "https://jabuti.app/person.schema.json",
  "$schema": "http://json-schema.org/draft-07/schema#",
  "title": "Person",
  "type": "object",
  "properties": {
    "traits": {
      "type": "object",
      "properties": {
        "email": {
          "type": "string",
          "format": "email",
          "maxLength": 320,
          "ory.sh/kratos": {
            "credentials": { "password": { "identifier": true }, "totp": { "account_name": true } },
            "recovery": { "via": "email" }
          }
        }
      },
      "required": ["email"],
      "additionalProperties": false
    }
  }
}"#;

/// Kratos' configuration. JSON is valid YAML, so it's built as JSON: no hand-written
/// quoting of the values.
fn config(s: &Setup, schema: &Path) -> Value {
    let url = s.public_url.trim_end_matches('/');
    let ui = |page: &str| format!("{url}/login/{page}");
    let (smtp, from) = s.smtp.clone().unwrap_or_else(|| {
        // Never used: without email, recovery codes only come from `jabuti-server invite`.
        (
            "smtp://127.0.0.1:1/?disable_starttls=true".into(),
            "jabuti@localhost".into(),
        )
    });
    json!({
        "version": "v26.2.0",
        "dsn": format!("sqlite://{}?_fk=true&mode=rwc", s.data.join("kratos/kratos.db").display()),
        "serve": {
            "public": { "base_url": format!("{url}/.ory/"), "host": "127.0.0.1", "port": 4433 },
            "admin": { "host": "127.0.0.1", "port": 4434 }
        },
        "identity": {
            "default_schema_id": "person",
            "schemas": [{ "id": "person", "url": format!("file://{}", schema.display()) }]
        },
        "selfservice": {
            "default_browser_return_url": format!("{url}/"),
            "allowed_return_urls": [format!("{url}/")],
            "methods": {
                "password": { "enabled": true, "config": {
                    "min_password_length": 12,
                    // Would send a hash prefix of every password to a third party.
                    "haveibeenpwned_enabled": false
                }},
                "totp": { "enabled": true, "config": { "issuer": "Jabuti" } },
                "lookup_secret": { "enabled": true },
                "code": { "enabled": true },
                "link": { "enabled": false },
                "profile": { "enabled": false }
            },
            "flows": {
                // Invitations only: accounts are made by `jabuti-server invite`.
                "registration": { "enabled": false, "ui_url": ui("") },
                "login": { "ui_url": ui(""), "lifespan": "10m" },
                "settings": {
                    "ui_url": ui("settings"),
                    "privileged_session_max_age": "15m",
                    "required_aal": "highest_available"
                },
                "recovery": { "enabled": true, "use": "code", "ui_url": ui("recovery"), "lifespan": "1h" },
                "verification": { "enabled": false },
                "error": { "ui_url": ui("error") },
                "logout": { "after": { "default_browser_return_url": ui("") } }
            }
        },
        "session": {
            "lifespan": "8h",
            // Jabuti itself requires the second factor (`Who::aal2`); Kratos only has to say.
            "whoami": { "required_aal": "aal1" },
            "cookie": { "same_site": "Lax", "path": "/" }
        },
        "cookies": { "same_site": "Lax", "path": "/" },
        "secrets": { "cookie": [s.cookie_secret], "cipher": [s.cipher_secret] },
        "hashers": { "algorithm": "argon2" },
        "courier": { "smtp": { "connection_uri": smtp, "from_address": from, "from_name": "Jabuti" } },
        "log": { "level": "warning", "leak_sensitive_values": false }
    })
}

/// Writes the configuration (readable by this user only), migrates the database and
/// starts Kratos; returns once it answers. Kratos ends with this process.
pub async fn start(s: &Setup<'_>) -> Result<tokio::process::Child, String> {
    let dir = std::env::var_os("JABUTI_KRATOS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("jabuti-kratos"));
    private_dir(&dir)?;
    private_dir(&s.data.join("kratos"))?;
    let schema = dir.join("person.schema.json");
    let config_file = dir.join("kratos.yml");
    private_file(&schema, SCHEMA)?;
    private_file(&config_file, &config(s, &schema).to_string())?;
    let bin = std::env::var("JABUTI_KRATOS_BIN").unwrap_or_else(|_| "kratos".into());

    let migrate = tokio::process::Command::new(&bin)
        .args(["migrate", "sql", "-e", "--yes", "-c"])
        .arg(&config_file)
        .output()
        .await
        .map_err(|e| format!("can't run Kratos ({bin}): {e}"))?;
    if !migrate.status.success() {
        return Err(format!(
            "Kratos migration failed: {}",
            String::from_utf8_lossy(&migrate.stderr)
        ));
    }
    let child = tokio::process::Command::new(&bin)
        .args(["serve", "--watch-courier", "-c"])
        .arg(&config_file)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("can't start Kratos: {e}"))?;
    let http = client()?;
    for _ in 0..100 {
        let ready = http.get(format!("{ADMIN}/admin/health/ready")).send().await;
        if ready.is_ok_and(|r| r.status().is_success()) {
            return Ok(child);
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    Err("Kratos didn't start".into())
}

fn private_dir(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    Ok(())
}

fn private_file(file: &Path, content: &str) -> Result<(), String> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    std::io::Write::write_all(
        &mut options
            .open(file)
            .map_err(|e| format!("{}: {e}", file.display()))?,
        content.as_bytes(),
    )
    .map_err(|e| e.to_string())
}

/// For Kratos on 127.0.0.1: no redirects, short timeouts.
pub fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())
}

/// A Kratos session, as Kratos says.
pub struct Who {
    pub session: String,
    pub identity: String,
    /// Signed in with a second factor (code from an authenticator app, or a recovery code).
    pub aal2: bool,
}

/// Whose Kratos session this cookie is; `None` when there's none (or it ended).
pub async fn whoami(http: &reqwest::Client, session_cookie: &str) -> Result<Option<Who>, String> {
    let r = http
        .get(format!("{PUBLIC}/sessions/whoami"))
        .header(
            reqwest::header::COOKIE,
            format!("{SESSION_COOKIE}={session_cookie}"),
        )
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if r.status() == reqwest::StatusCode::UNAUTHORIZED
        || r.status() == reqwest::StatusCode::FORBIDDEN
    {
        return Ok(None);
    }
    let v: Value = r
        .error_for_status()
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    if v["active"] != true {
        return Ok(None);
    }
    let text = |p: &str| v.pointer(p).and_then(Value::as_str).map(str::to_owned);
    Ok(Some(Who {
        session: text("/id").ok_or("whoami: no session id")?,
        identity: text("/identity/id").ok_or("whoami: no identity")?,
        aal2: v["authenticator_assurance_level"] == "aal2",
    }))
}

/// Whether this person has set up a second factor yet.
pub async fn has_second_factor(http: &reqwest::Client, identity: &str) -> Result<bool, String> {
    let v: Value = http
        .get(format!("{ADMIN}/admin/identities/{identity}"))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    Ok(v["credentials"].get("totp").is_some())
}

/// Ends a Kratos session (its sign-in in every tab).
pub async fn revoke(http: &reqwest::Client, session: &str) {
    let _ = http
        .delete(format!("{ADMIN}/admin/sessions/{session}"))
        .send()
        .await;
}

/// A sign-in link for this email, valid for `hours`: for a new person it creates the account
/// (who then sets their password and second factor), for someone who exists it lets them
/// set a new password (a lost password without email, a lost phone).
pub async fn invite(email: &str, hours: u32) -> Result<String, String> {
    let http = client()?;
    let email = email.trim().to_lowercase();
    let found: Value = http
        .get(format!("{ADMIN}/admin/identities"))
        .query(&[("credentials_identifier", email.as_str())])
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| format!("is jabuti-server running here? {e}"))?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let id = match found[0]["id"].as_str() {
        Some(id) => id.to_owned(),
        None => {
            let made: Value = http
                .post(format!("{ADMIN}/admin/identities"))
                .json(&json!({ "schema_id": "person", "traits": { "email": email } }))
                .send()
                .await
                .and_then(reqwest::Response::error_for_status)
                .map_err(|e| format!("can't create the account: {e}"))?
                .json()
                .await
                .map_err(|e| e.to_string())?;
            made["id"]
                .as_str()
                .ok_or("no id for the new account")?
                .to_owned()
        }
    };
    let code: Value = http
        .post(format!("{ADMIN}/admin/recovery/code"))
        .json(&json!({ "identity_id": id, "expires_in": format!("{hours}h") }))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| format!("can't make the link: {e}"))?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let link = code["recovery_link"].as_str().ok_or("no link")?;
    let code = code["recovery_code"].as_str().ok_or("no code")?;
    Ok(format!("{link}&code={code}"))
}
