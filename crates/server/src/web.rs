use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jabuti_desktop_lib::{
    ExportDir, SYNC_PORT, SyncAddr, commands, open_data, secrets::FileStore, start_sync,
};
use serde_json::Value;
use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponseBody};
use tauri::test::{INVOKE_KEY, MockRuntime, mock_builder, mock_context, noop_assets};
use tauri::webview::InvokeRequest;
use tauri::{Manager, WebviewWindow, WebviewWindowBuilder};
use tiny_http::{Header, Method, Request, Response, Server};

const COOKIE: &str = "jabuti_session";
/// A statement or a brokerage note arrives as a JSON list of bytes, about four times its size.
const BODY_LIMIT: u64 = 64 * 1024 * 1024;
const WORKERS: usize = 16;
const MIN_PASSWORD: usize = 8;

const LOGIN_PAGE: &str = include_str!("login.html");

struct Site {
    window: WebviewWindow<MockRuntime>,
    password: String,
    sessions: Mutex<HashSet<String>>,
    /// One password attempt at a time, and a wrong one costs a second.
    login: Mutex<()>,
    web: PathBuf,
    exports: PathBuf,
}

type Reply = Response<std::io::Cursor<Vec<u8>>>;

fn env_or(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_owned())
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let password = std::env::var("JABUTI_PASSWORD").unwrap_or_default();
    if password.chars().count() < MIN_PASSWORD {
        return Err(format!("set JABUTI_PASSWORD (at least {MIN_PASSWORD} characters)").into());
    }
    let data = PathBuf::from(env_or("JABUTI_DATA", "/data"));
    let web = PathBuf::from(env_or("JABUTI_WEB", "/app/web"));
    let addr = env_or("JABUTI_ADDR", "0.0.0.0:8080");
    if !web.join("index.html").is_file() {
        return Err(format!("no index.html in {} (JABUTI_WEB)", web.display()).into());
    }

    // A container has no keychain: bank and AI keys go to files only this user can read.
    std::fs::create_dir_all(&data)?;
    keyring::set_default_credential_builder(Box::new(FileStore(data.join("secrets"))));

    let app = mock_builder()
        .invoke_handler(commands())
        .build(mock_context(noop_assets()))?;
    open_data(&app, data.clone())?;
    let exports = data.join("exports");
    app.manage(ExportDir(exports.clone()));
    // The phone app pairs with this server as it does with a computer, at the address
    // the person says phones can reach.
    let phones = match std::env::var("JABUTI_SYNC_HOST") {
        Ok(host) if !host.trim().is_empty() => {
            let port = match std::env::var("JABUTI_SYNC_PORT") {
                Ok(p) => p.parse().map_err(|_| "JABUTI_SYNC_PORT is not a port")?,
                Err(_) => SYNC_PORT,
            };
            Some((host.trim().to_owned(), port))
        }
        _ => None,
    };
    let syncs = phones.is_some();
    app.manage(SyncAddr(phones));
    if syncs {
        start_sync(app.handle());
    }
    let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build()?;

    let server = Arc::new(Server::http(&addr).map_err(|e| format!("{addr}: {e}"))?);
    let site = Arc::new(Site {
        window,
        password,
        sessions: Mutex::default(),
        login: Mutex::default(),
        web,
        exports,
    });
    eprintln!(
        "jabuti-server {} on http://{addr}",
        env!("CARGO_PKG_VERSION")
    );
    let workers: Vec<_> = (0..WORKERS)
        .map(|_| {
            let (server, site) = (server.clone(), site.clone());
            std::thread::spawn(move || {
                while let Ok(request) = server.recv() {
                    // A command that panics must not take its worker with it.
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        serve(&site, request)
                    }));
                }
            })
        })
        .collect();
    for w in workers {
        let _ = w.join();
    }
    Ok(())
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name, value).expect("a valid header")
}

fn reply(status: u16, kind: &str, body: impl Into<Vec<u8>>) -> Reply {
    Response::from_data(body)
        .with_status_code(status)
        .with_header(header("Content-Type", kind))
        .with_header(header("X-Content-Type-Options", "nosniff"))
        .with_header(header("X-Frame-Options", "DENY"))
        .with_header(header("Referrer-Policy", "no-referrer"))
        .with_header(header("Cache-Control", "no-store"))
}

fn json(status: u16, value: &Value) -> Reply {
    reply(status, "application/json", value.to_string())
}

fn value_of<'a>(request: &'a Request, name: &str) -> Option<&'a str> {
    request
        .headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str())
}

fn session_of(request: &Request) -> Option<&str> {
    value_of(request, "Cookie")?
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == COOKIE)
        .map(|(_, token)| token)
}

/// A browser says where a request comes from; one from another site is refused.
fn same_origin(request: &Request) -> bool {
    match (value_of(request, "Origin"), value_of(request, "Host")) {
        (Some(origin), Some(host)) => origin.split_once("://").is_some_and(|(_, o)| o == host),
        _ => true,
    }
}

fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |diff, (x, y)| diff | (x ^ y)) == 0
}

fn token() -> std::io::Result<String> {
    let mut bytes = [0u8; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn body_of(request: &mut Request) -> Result<Vec<u8>, Reply> {
    let mut body = Vec::new();
    let read = request
        .as_reader()
        .take(BODY_LIMIT + 1)
        .read_to_end(&mut body);
    match read {
        Ok(n) if n as u64 <= BODY_LIMIT => Ok(body),
        Ok(_) => Err(json(413, &Value::from("the file is too large"))),
        Err(_) => Err(json(400, &Value::from("the request was cut short"))),
    }
}

fn cookie(request: &Request, token: &str, seconds: u32) -> Header {
    // Behind a proxy that speaks HTTPS the cookie never travels in the clear.
    let secure = match value_of(request, "X-Forwarded-Proto") {
        Some("https") => "; Secure",
        _ => "",
    };
    header(
        "Set-Cookie",
        &format!("{COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={seconds}{secure}"),
    )
}

fn login(site: &Site, request: &mut Request) -> Reply {
    let body = match body_of(request) {
        Ok(body) => body,
        Err(reply) => return reply,
    };
    let given = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|v| v["password"].as_str().map(str::to_owned))
        .unwrap_or_default();
    let _turn = site.login.lock();
    if !same(given.as_bytes(), site.password.as_bytes()) {
        std::thread::sleep(Duration::from_secs(1));
        return json(401, &Value::from("wrong password"));
    }
    let Ok(token) = token() else {
        return json(500, &Value::from("no random source"));
    };
    if let Ok(mut sessions) = site.sessions.lock() {
        sessions.insert(token.clone());
    }
    json(200, &Value::Null).with_header(cookie(request, &token, 30 * 24 * 3600))
}

fn invoke(site: &Site, cmd: &str, request: &mut Request) -> Reply {
    let body = match body_of(request) {
        Ok(body) => body,
        Err(reply) => return reply,
    };
    let args = if body.is_empty() {
        Ok(Value::Object(Default::default()))
    } else {
        serde_json::from_slice::<Value>(&body)
    };
    let Ok(args) = args else {
        return json(400, &Value::from("the request is not JSON"));
    };
    let answer = tauri::test::get_ipc_response(
        &site.window,
        InvokeRequest {
            cmd: cmd.to_owned(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("a valid address"),
            body: InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_owned(),
        },
    );
    match answer {
        Ok(InvokeResponseBody::Json(text)) => reply(200, "application/json", text),
        Ok(InvokeResponseBody::Raw(bytes)) => reply(200, "application/octet-stream", bytes),
        Err(error) => json(400, &error),
    }
}

/// `name` as a file right inside `dir`, or nothing: no folders, no way up.
fn inside(dir: &Path, name: &str) -> Option<PathBuf> {
    let plain = !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', '\0']);
    plain.then(|| dir.join(name)).filter(|p| p.is_file())
}

fn kind_of(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
    {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "webmanifest" => "application/json",
        "csv" => "text/csv; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

/// A file of the built UI; any other address is the app itself, which routes on its own.
fn page(site: &Site, path: &str) -> Reply {
    let wanted = path.trim_start_matches('/');
    let safe = wanted
        .split('/')
        .all(|part| !part.is_empty() && !part.starts_with('.'));
    let file = Some(site.web.join(wanted))
        .filter(|p| safe && p.is_file())
        .unwrap_or_else(|| site.web.join("index.html"));
    match std::fs::read(&file) {
        // Vite names the files under assets/ after their content: they never change.
        Ok(bytes) if wanted.starts_with("assets/") => reply(200, kind_of(&file), bytes)
            .with_header(header(
                "Cache-Control",
                "public, max-age=31536000, immutable",
            )),
        Ok(bytes) => reply(200, kind_of(&file), bytes),
        Err(_) => reply(404, "text/plain", "not found"),
    }
}

fn route(site: &Site, request: &mut Request) -> Reply {
    let url = request.url().to_owned();
    let path = url.split(['?', '#']).next().unwrap_or_default();
    let post = *request.method() == Method::Post;
    let get = *request.method() == Method::Get;
    if post && !same_origin(request) {
        return json(403, &Value::from("the request came from another site"));
    }
    match (post, path) {
        (false, "/login") if get => return reply(200, "text/html; charset=utf-8", LOGIN_PAGE),
        (true, "/login") => return login(site, request),
        _ => {}
    }
    let known =
        session_of(request).is_some_and(|t| site.sessions.lock().is_ok_and(|s| s.contains(t)));
    if !known {
        return if path.starts_with("/api/") || !get {
            json(401, &Value::from("sign in first"))
        } else {
            reply(302, "text/plain", "").with_header(header("Location", "/login"))
        };
    }
    if post && path == "/logout" {
        if let (Some(t), Ok(mut sessions)) = (session_of(request), site.sessions.lock()) {
            sessions.remove(t);
        }
        return json(200, &Value::Null).with_header(cookie(request, "", 0));
    }
    if let (true, Some(cmd)) = (post, path.strip_prefix("/api/invoke/")) {
        return invoke(site, cmd, request);
    }
    if !get {
        return json(405, &Value::from("not allowed"));
    }
    if let Some(name) = path.strip_prefix("/api/file/") {
        return match inside(&site.exports, name).and_then(|p| Some((std::fs::read(&p).ok()?, p))) {
            Some((bytes, p)) => reply(200, kind_of(&p), bytes).with_header(header(
                "Content-Disposition",
                &format!("attachment; filename=\"{name}\""),
            )),
            None => json(404, &Value::from("no such file")),
        };
    }
    page(site, path)
}

fn serve(site: &Site, mut request: Request) {
    let reply = route(site, &mut request);
    let _ = request.respond(reply);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_file_name_reaches_the_exports() {
        let dir = std::env::temp_dir().join(format!("jabuti-server-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("jabuti-2027-01-02.csv"), "a").unwrap();
        std::fs::write(dir.join("sub/inner.csv"), "a").unwrap();
        assert!(inside(&dir, "jabuti-2027-01-02.csv").is_some());
        for bad in [
            "",
            "..",
            "../x",
            "sub/inner.csv",
            "sub",
            ".hidden",
            "a\\b",
            "missing.csv",
        ] {
            assert!(inside(&dir, bad).is_none(), "{bad}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_password_must_match_whole() {
        assert!(same(b"correct horse", b"correct horse"));
        assert!(!same(b"correct horse", b"correct hors"));
        assert!(!same(b"correct horse", b"correct horsE"));
        assert!(!same(b"", b"x"));
    }
}
