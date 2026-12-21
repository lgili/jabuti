//! Who's signed in. Passwords and second factors are Kratos' (`kratos.rs`); here: turning a
//! Kratos sign-in that passed the second factor into a Jabuti session, server-side
//! sessions, and which account a person opens.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::http::{HeaderMap, header};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

/// A session ends after this long unused...
const IDLE: Duration = Duration::from_secs(30 * 60);
/// ...and this long after sign-in, whatever happens.
const ABSOLUTE: Duration = Duration::from_secs(8 * 3600);
/// Where accounts' people come from, in `server.db`.
const ISSUER: &str = "kratos";

pub const SESSION_COOKIE: &str = "__Host-jabuti";

struct Session {
    account: Uuid,
    /// The Kratos sign-in behind it, ended with it.
    kratos: String,
    started: Instant,
    last_seen: Instant,
}

/// What a browser still has to do before it gets in.
pub enum SignIn {
    /// In: the Jabuti session cookie.
    Done(String),
    /// Sign in (email and password).
    Login,
    /// Type the code from the authenticator app (or a recovery code).
    SecondFactor,
    /// Set up the authenticator app first: nobody gets in without one.
    SetUpSecondFactor,
}

pub struct Auth {
    http: reqwest::Client,
    sessions: Mutex<HashMap<String, Session>>,
    /// `server.db`: identity -> account, and the sign-in log.
    directory: Mutex<Connection>,
}

pub struct Config<'a> {
    pub data: &'a Path,
    /// SQLCipher key of `server.db`.
    pub directory_key: String,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn random_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|pair| {
            let (k, v) = pair.trim().split_once('=')?;
            (k == name).then_some(v)
        })
}

impl Auth {
    pub fn new(config: Config<'_>) -> Result<Self, String> {
        let http = crate::kratos::client()?;
        let directory =
            Connection::open(config.data.join("server.db")).map_err(|e| e.to_string())?;
        directory
            .pragma_update(None, "key", format!("x'{}'", config.directory_key))
            .map_err(|e| e.to_string())?;
        directory
            .execute_batch(
                "PRAGMA journal_mode = WAL;
                 CREATE TABLE IF NOT EXISTS accounts (
                     id TEXT PRIMARY KEY,
                     issuer TEXT NOT NULL,
                     subject TEXT NOT NULL,
                     created_at INTEGER NOT NULL,
                     UNIQUE (issuer, subject)
                 );
                 CREATE TABLE IF NOT EXISTS audit (
                     at INTEGER NOT NULL,
                     account TEXT,
                     event TEXT NOT NULL,
                     detail TEXT
                 );",
            )
            .map_err(|e| e.to_string())?;
        Ok(Self {
            http,
            sessions: Mutex::default(),
            directory: Mutex::new(directory),
        })
    }

    /// Whether any account exists yet (a fresh install has none).
    pub fn anyone_signed_in(&self) -> bool {
        self.directory
            .lock()
            .ok()
            .and_then(|db| {
                db.query_row("SELECT EXISTS(SELECT 1 FROM accounts)", [], |r| r.get(0))
                    .ok()
            })
            .unwrap_or(true)
    }

    /// Records who did what; never secrets.
    pub fn audit(&self, account: Option<Uuid>, event: &str, detail: &str) {
        if let Ok(db) = self.directory.lock() {
            let _ = db.execute(
                "INSERT INTO audit (at, account, event, detail) VALUES (?1, ?2, ?3, ?4)",
                params![now(), account.map(|a| a.to_string()), event, detail],
            );
        }
    }

    /// Turns this browser's Kratos sign-in into a Jabuti session, if it passed the second
    /// factor; otherwise says what's missing.
    pub async fn sign_in(&self, headers: &HeaderMap) -> Result<SignIn, String> {
        let Some(kratos) = cookie(headers, crate::kratos::SESSION_COOKIE) else {
            return Ok(SignIn::Login);
        };
        let Some(who) = crate::kratos::whoami(&self.http, kratos).await? else {
            return Ok(SignIn::Login);
        };
        // A Kratos sign-in whose Jabuti session ran out (unused, or too long) is over too:
        // otherwise it would hand out a new session without anyone typing anything.
        let lapsed = self
            .sessions
            .lock()
            .map_err(|e| e.to_string())?
            .iter()
            .any(|(_, s)| {
                s.kratos == who.session
                    && (s.started.elapsed() > ABSOLUTE || s.last_seen.elapsed() > IDLE)
            });
        if lapsed {
            self.sessions
                .lock()
                .map_err(|e| e.to_string())?
                .retain(|_, s| s.kratos != who.session);
            crate::kratos::revoke(&self.http, &who.session).await;
            return Ok(SignIn::Login);
        }
        if !who.aal2 {
            let has = crate::kratos::has_second_factor(&self.http, &who.identity).await?;
            return Ok(if has {
                SignIn::SecondFactor
            } else {
                SignIn::SetUpSecondFactor
            });
        }
        let account = self.account_for(ISSUER, &who.identity)?;
        let session = random_token()?;
        let now = Instant::now();
        self.sessions.lock().map_err(|e| e.to_string())?.insert(
            session.clone(),
            Session {
                account,
                kratos: who.session,
                started: now,
                last_seen: now,
            },
        );
        self.audit(Some(account), "login", "");
        Ok(SignIn::Done(format!(
            "{SESSION_COOKIE}={session}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age={}",
            ABSOLUTE.as_secs()
        )))
    }

    /// The account an identity opens, created on its first sign-in. Ids are random, never
    /// derived from names, and only ever come from here.
    fn account_for(&self, issuer: &str, subject: &str) -> Result<Uuid, String> {
        let db = self.directory.lock().map_err(|e| e.to_string())?;
        let found: Option<String> = db
            .query_row(
                "SELECT id FROM accounts WHERE issuer = ?1 AND subject = ?2",
                params![issuer, subject],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some(id) = found {
            return Uuid::parse_str(&id).map_err(|e| e.to_string());
        }
        let id = Uuid::now_v7();
        db.execute(
            "INSERT INTO accounts (id, issuer, subject, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![id.to_string(), issuer, subject, now()],
        )
        .map_err(|e| e.to_string())?;
        drop(db);
        self.audit(Some(id), "account created", "");
        Ok(id)
    }

    /// The signed-in account of this request, if its session is still good.
    pub fn account(&self, headers: &HeaderMap) -> Option<Uuid> {
        let id = cookie(headers, SESSION_COOKIE)?;
        let mut sessions = self.sessions.lock().ok()?;
        let s = sessions.get_mut(id)?;
        if s.started.elapsed() > ABSOLUTE || s.last_seen.elapsed() > IDLE {
            // Left for `sweep`/`sign_in`, which also end its Kratos sign-in.
            return None;
        }
        s.last_seen = Instant::now();
        Some(s.account)
    }

    /// Ends this browser's session, and the Kratos sign-in behind it.
    pub async fn end(&self, headers: &HeaderMap) {
        let Some(id) = cookie(headers, SESSION_COOKIE) else {
            return;
        };
        let ended = self.sessions.lock().ok().and_then(|mut s| s.remove(id));
        if let Some(ended) = ended {
            crate::kratos::revoke(&self.http, &ended.kratos).await;
            self.audit(Some(ended.account), "logout", "");
        }
    }

    /// Forgets expired sessions, and ends their Kratos sign-ins: otherwise an idle browser
    /// would just get a new session from the Kratos one still open.
    pub async fn sweep(&self) {
        let expired: Vec<String> = match self.sessions.lock() {
            Ok(mut s) => {
                let gone: Vec<String> = s
                    .iter()
                    .filter(|(_, s)| s.started.elapsed() > ABSOLUTE || s.last_seen.elapsed() > IDLE)
                    .map(|(k, _)| k.clone())
                    .collect();
                gone.iter()
                    .filter_map(|k| s.remove(k))
                    .map(|s| s.kratos)
                    .collect()
            }
            Err(_) => Vec::new(),
        };
        for kratos in expired {
            crate::kratos::revoke(&self.http, &kratos).await;
        }
    }
}

pub fn clear(name: &str) -> String {
    format!("{name}=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0")
}
