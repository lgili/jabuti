//! `jabuti-server`: the desktop app's UI and commands over HTTP, one account per person.
//! Design and threat model: docs/adr/0002-server-mode.md. Setup: docs/server.md.

mod accounts;
mod auth;
mod gate;
mod kratos;
mod pages;
mod vault;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path, RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{any, get, post};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;

use accounts::{Accounts, Failure};
use auth::{Auth, SignIn};
use pages::Page;

/// Accounts unused this long leave memory (their data stays on disk).
const IDLE: Duration = Duration::from_secs(15 * 60);
/// Statements and B3 spreadsheets arrive as JSON byte arrays: allow a few big files.
const BODY_LIMIT: usize = 64 * 1024 * 1024;

struct Server {
    accounts: Accounts,
    auth: Auth,
    /// Attempts at Kratos' sign-in, recovery and settings.
    limits: gate::Limits,
    http: reqwest::Client,
    /// Recovery codes can go by email (SMTP is set up).
    email: bool,
    /// The newest released version, as last read from GitHub (`JABUTI_UPDATE_CHECK`).
    latest: std::sync::RwLock<Option<String>>,
    /// `scheme://host[:port]` the browser must be on: anything else is refused.
    origin: String,
}

fn env(name: &str) -> Result<String, String> {
    std::env::var(name).map_err(|_| format!("{name} is not set"))
}

/// Secrets come from files (Docker secrets), never from the environment, which leaks
/// into `docker inspect` and crash reports.
fn secret_file(name: &str) -> Result<String, String> {
    let path = env(name)?;
    std::fs::read_to_string(&path)
        .map(|s| s.trim().to_owned())
        .map_err(|e| format!("{name}: cannot read {path}: {e}"))
}

/// `JABUTI_SMTP_URL_FILE` (`smtps://user:password@host:465/`, a secret) and
/// `JABUTI_SMTP_FROM`: optional; with them people can reset a forgotten password by email.
fn smtp() -> Result<Option<(String, String)>, String> {
    if std::env::var("JABUTI_SMTP_URL_FILE").is_err() {
        return Ok(None);
    }
    Ok(Some((
        secret_file("JABUTI_SMTP_URL_FILE")?,
        env("JABUTI_SMTP_FROM")?,
    )))
}

fn master_key() -> Result<[u8; 32], String> {
    let hex = secret_file("JABUTI_MASTER_KEY_FILE")?;
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .filter_map(|i| {
            hex.get(i..i + 2)
                .and_then(|b| u8::from_str_radix(b, 16).ok())
        })
        .collect();
    bytes
        .try_into()
        .map_err(|_| "the master key must be 64 hex characters (openssl rand -hex 32)".into())
}

/// `JABUTI_OLLAMA_URLS`: the Ollama servers people may pick, comma-separated (e.g. one you
/// run next to Jabuti). People can't type another: it would make this server call any
/// address on its network.
fn ollama_urls() -> Vec<String> {
    std::env::var("JABUTI_OLLAMA_URLS")
        .unwrap_or_default()
        .split(',')
        .map(|u| u.trim().trim_end_matches('/').to_owned())
        .filter(|u| !u.is_empty())
        .collect()
}

/// The desktop app's Content Security Policy, plus what a web page needs on top.
fn csp() -> String {
    let conf: serde_json::Value =
        serde_json::from_str(include_str!("../../desktop/src-tauri/tauri.conf.json"))
            .expect("tauri.conf.json is valid JSON");
    let base = conf["app"]["security"]["csp"]
        .as_str()
        .expect("tauri.conf.json sets a CSP");
    format!(
        "{base}; frame-ancestors 'none'; base-uri 'none'; form-action 'self'; object-src 'none'"
    )
}

async fn run() -> Result<(), String> {
    let data = PathBuf::from(std::env::var("JABUTI_DATA").unwrap_or_else(|_| "/data".into()));
    let ui = PathBuf::from(std::env::var("JABUTI_UI").unwrap_or_else(|_| "/app/ui".into()));
    let listen = std::env::var("JABUTI_LISTEN").unwrap_or_else(|_| "0.0.0.0:8080".into());
    let public_url = env("JABUTI_PUBLIC_URL")?;
    let origin = public_url.trim_end_matches('/').to_owned();
    if !origin.starts_with("https://") && !origin.starts_with("http://localhost") {
        return Err(
            "JABUTI_PUBLIC_URL must be https:// (or http://localhost to try it out)".into(),
        );
    }
    let accounts_dir = data.join("accounts");
    std::fs::create_dir_all(&accounts_dir).map_err(|e| e.to_string())?;

    let master = master_key()?;
    keyring::set_default_credential_builder(Box::new(vault::Vault {
        accounts: accounts_dir.clone(),
        master,
    }));
    jabuti_storage::set_key_source(vault::database_keys(accounts_dir.clone(), master));
    // A build without SQLCipher would ignore the keys and write plain files: refuse.
    rusqlite::Connection::open_in_memory()
        .and_then(|c| c.query_row("PRAGMA cipher_version", [], |r| r.get::<_, String>(0)))
        .map_err(|_| "this build can't encrypt databases (needs SQLCipher)")?;
    let smtp = smtp()?;
    let email = smtp.is_some();
    let mut kratos = kratos::start(&kratos::Setup {
        public_url: &public_url,
        data: &data,
        cookie_secret: vault::server_secret(&master, b"kratos cookies", 32),
        cipher_secret: vault::server_secret(&master, b"kratos cipher", 16),
        smtp,
    })
    .await?;
    // Without Kratos nobody can sign in: stop, and let Docker start both again.
    tokio::spawn(async move {
        let status = kratos.wait().await;
        eprintln!("jabuti-server: Kratos stopped ({status:?})");
        std::process::exit(1);
    });
    let auth = Auth::new(auth::Config {
        data: &data,
        directory_key: vault::directory_key(&master),
    })?;
    let server = Arc::new(Server {
        accounts: Accounts::new(accounts_dir, master, ollama_urls()),
        auth,
        limits: gate::Limits::default(),
        http: kratos::client()?,
        email,
        latest: std::sync::RwLock::default(),
        origin,
    });

    // The newest version, for Settings → About (the desktop app's own feed). Read by the
    // server every 6 hours, never because of a request; `JABUTI_UPDATE_CHECK=off` skips it.
    if std::env::var("JABUTI_UPDATE_CHECK").as_deref() != Ok("off") {
        let releases = server.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(6 * 3600));
            loop {
                tick.tick().await;
                if let (Some(v), Ok(mut latest)) = (latest_release().await, releases.latest.write())
                {
                    *latest = Some(v);
                }
            }
        });
    }

    let housekeeping = server.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(60));
        loop {
            tick.tick().await;
            housekeeping.auth.sweep().await;
            housekeeping.limits.sweep();
            housekeeping.accounts.evict_idle(IDLE);
        }
    });

    let index = ui.join("index.html");
    let login_page = ServeFile::new(ui.join("login.html"));
    let app = Router::new()
        .route("/auth/login", get(login))
        .route("/auth/logout", get(logout))
        .route("/auth/options", get(options))
        .route("/version", get(version))
        .route("/.ory/{*path}", any(ory))
        .route_service("/login/", login_page.clone())
        .route_service("/login/{*page}", login_page)
        .route("/healthz", get(|| async { "ok" }))
        .route(
            "/api/{cmd}",
            post(api).layer(DefaultBodyLimit::max(BODY_LIMIT)),
        )
        .fallback_service(ServeDir::new(&ui).not_found_service(ServeFile::new(index)))
        .with_state(server.clone())
        .layer(header_layer(header::CONTENT_SECURITY_POLICY, &csp()))
        .layer(header_layer(
            header::STRICT_TRANSPORT_SECURITY,
            "max-age=31536000; includeSubDomains",
        ))
        .layer(header_layer(header::X_CONTENT_TYPE_OPTIONS, "nosniff"))
        .layer(header_layer(header::X_FRAME_OPTIONS, "DENY"))
        .layer(header_layer(header::REFERRER_POLICY, "no-referrer"))
        .layer(header_layer(
            header::HeaderName::from_static("permissions-policy"),
            "camera=(), microphone=(), geolocation=()",
        ))
        .layer(header_layer(
            header::HeaderName::from_static("cross-origin-opener-policy"),
            "same-origin",
        ));

    let listener = tokio::net::TcpListener::bind(&listen)
        .await
        .map_err(|e| format!("cannot listen on {listen}: {e}"))?;
    eprintln!("jabuti-server listening on {listen}");
    if !server.auth.anyone_signed_in() {
        eprintln!(
            "First run? Invite yourself: docker compose exec jabuti jabuti-server invite \
             you@example.com  (then open the link it prints). Step by step: docs/server.md"
        );
    }
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await
    .map_err(|e| e.to_string())
}

fn header_layer(name: header::HeaderName, value: &str) -> SetResponseHeaderLayer<HeaderValue> {
    SetResponseHeaderLayer::overriding(name, HeaderValue::from_str(value).expect("a valid header"))
}

/// Where a browser goes to get in: into the app if its Kratos sign-in passed the second
/// factor, else to the screen for the step it's missing.
async fn login(State(s): State<Arc<Server>>, headers: HeaderMap) -> Response {
    match s.auth.sign_in(&headers).await {
        Ok(SignIn::Done(session)) => {
            let mut r = Redirect::to("/").into_response();
            if let Ok(v) = HeaderValue::from_str(&session) {
                r.headers_mut().insert(header::SET_COOKIE, v);
            }
            r
        }
        Ok(SignIn::Login) => Redirect::to("/login/").into_response(),
        Ok(SignIn::SecondFactor) => Redirect::to("/login/?step=code").into_response(),
        Ok(SignIn::SetUpSecondFactor) => Redirect::to("/login/settings").into_response(),
        Err(e) => {
            eprintln!("login: {e}");
            Page::Unavailable.render(StatusCode::SERVICE_UNAVAILABLE, &headers, &[])
        }
    }
}

async fn logout(State(s): State<Arc<Server>>, headers: HeaderMap) -> Response {
    s.auth.end(&headers).await;
    Page::SignedOut.render(
        StatusCode::OK,
        &headers,
        &[
            auth::clear(auth::SESSION_COOKIE),
            auth::clear(kratos::SESSION_COOKIE),
        ],
    )
}

/// What the sign-in screens may offer.
async fn options(State(s): State<Arc<Server>>) -> Response {
    axum::Json(serde_json::json!({ "email": s.email })).into_response()
}

/// The newest released version's number, from the feed the desktop app updates from.
async fn latest_release() -> Option<String> {
    const FEED: &str = "https://github.com/lgili/jabuti/releases/latest/download/latest.json";
    let http = reqwest::Client::builder()
        // GitHub sends release files from its download servers.
        .redirect(reqwest::redirect::Policy::limited(3))
        .timeout(Duration::from_secs(20))
        .build()
        .ok()?;
    let feed: serde_json::Value = http.get(FEED).send().await.ok()?.json().await.ok()?;
    let v = feed["version"].as_str()?.trim_start_matches('v');
    // Only a version number goes further, whatever the feed holds.
    (v.len() <= 32
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-'))
    .then(|| v.to_owned())
}

/// This server's version and the newest one released (if known).
async fn version(State(s): State<Arc<Server>>) -> Response {
    let latest = s.latest.read().ok().and_then(|l| l.clone());
    axum::Json(serde_json::json!({ "running": env!("CARGO_PKG_VERSION"), "latest": latest }))
        .into_response()
}

/// `/.ory/...`: Kratos' public API, through the attempt limits (`gate.rs`).
async fn ory(
    State(s): State<Arc<Server>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(path): Path<String>,
    RawQuery(query): RawQuery,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    // Same rule as /api: the browser must be on this site.
    if method != Method::GET {
        let origin = headers.get(header::ORIGIN).and_then(|o| o.to_str().ok());
        if origin != Some(s.origin.as_str()) {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    gate::forward(
        &s.limits,
        &s.http,
        gate::Request {
            method,
            path: &path,
            query: query.as_deref(),
            headers: &headers,
            address: gate::address(&headers, peer),
            body,
        },
    )
    .await
}

/// `POST /api/<command>` with the command's arguments as JSON, for the signed-in account.
async fn api(
    State(s): State<Arc<Server>>,
    Path(cmd): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(account) = s.auth.account(&headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    // Cross-site requests: the cookie is SameSite=Strict already; this refuses the rest.
    let origin = headers.get(header::ORIGIN).and_then(|o| o.to_str().ok());
    if origin != Some(s.origin.as_str()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let json = headers
        .get(header::CONTENT_TYPE)
        .and_then(|c| c.to_str().ok())
        .is_some_and(|c| c.starts_with("application/json"));
    if !json {
        return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response();
    }
    let args: serde_json::Value = match serde_json::from_slice(&body) {
        Ok(v @ (serde_json::Value::Object(_) | serde_json::Value::Null)) => v,
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let server = s.clone();
    let name = cmd.clone();
    let answer =
        tokio::task::spawn_blocking(move || server.accounts.invoke(account, &name, args)).await;
    match answer {
        Ok(Ok(json)) => ([(header::CONTENT_TYPE, "application/json")], json).into_response(),
        Ok(Err(Failure::Command(e))) => {
            (StatusCode::UNPROCESSABLE_ENTITY, axum::Json(e)).into_response()
        }
        Ok(Err(Failure::Unknown)) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(Failure::Internal(e))) => {
            eprintln!("account {account}: {cmd}: {e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
        // A command panicked; the account stays loaded for the next request.
        Err(e) => {
            eprintln!("account {account}: {cmd} panicked: {e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// `jabuti-server --healthcheck`: the image has no curl; asks this server's /healthz.
fn healthcheck() -> bool {
    use std::io::{Read, Write};
    let listen = std::env::var("JABUTI_LISTEN").unwrap_or_else(|_| "0.0.0.0:8080".into());
    let port = listen.rsplit(':').next().unwrap_or("8080");
    let Ok(mut s) = std::net::TcpStream::connect(format!("127.0.0.1:{port}")) else {
        return false;
    };
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let mut answer = String::new();
    s.write_all(b"GET /healthz HTTP/1.0\r\nHost: localhost\r\n\r\n")
        .is_ok()
        && s.read_to_string(&mut answer).is_ok()
        && answer.starts_with("HTTP/1.0 200")
}

/// `jabuti-server invite <email> [hours]`: prints a link that lets this person in to set
/// their password and authenticator app (or set new ones). Run inside the container.
async fn invite(email: Option<String>, hours: Option<String>) -> Result<(), String> {
    let email = email
        .filter(|e| e.contains('@'))
        .ok_or("usage: jabuti-server invite <email> [hours, default 48]")?;
    let hours = hours
        .map_or(Ok(48), |h| h.parse::<u32>())
        .map_err(|e| e.to_string())?;
    let link = kratos::invite(&email, hours.clamp(1, 24 * 7)).await?;
    println!("{link}");
    Ok(())
}

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("--healthcheck") => std::process::exit(if healthcheck() { 0 } else { 1 }),
        Some("invite") => {
            if let Err(e) = invite(args.next(), args.next()).await {
                eprintln!("jabuti-server: {e}");
                std::process::exit(1);
            }
            return;
        }
        _ => {}
    }
    if let Err(e) = run().await {
        eprintln!("jabuti-server: {e}");
        std::process::exit(1);
    }
}
