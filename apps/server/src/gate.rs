//! The way in to Kratos' public API (`/.ory/...`): only its sign-in endpoints pass, and
//! attempts are counted, since Kratos itself doesn't limit them. Counted per network address,
//! per email typed and per sign-in (so a 6-digit code can't be guessed by trying them all).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

const WINDOW: Duration = Duration::from_secs(15 * 60);
/// Attempts per window: from one network address, at one email, at one sign-in or recovery.
const PER_ADDRESS: u32 = 30;
const PER_EMAIL: u32 = 10;
const PER_FLOW: u32 = 5;
/// Counters kept at most; past it the oldest windows go first.
const KEYS_MAX: usize = 100_000;
const BODY_MAX: usize = 64 * 1024;

#[derive(Default)]
pub struct Limits(Mutex<HashMap<String, (Instant, u32)>>);

impl Limits {
    /// Counts one attempt at each key; false if any is over its limit.
    fn allow(&self, keys: &[(String, u32)]) -> bool {
        let Ok(mut counts) = self.0.lock() else {
            return false;
        };
        if counts.len() > KEYS_MAX {
            counts.retain(|_, (start, _)| start.elapsed() < WINDOW);
        }
        let mut ok = true;
        for (key, limit) in keys {
            let entry = counts.entry(key.clone()).or_insert((Instant::now(), 0));
            if entry.0.elapsed() >= WINDOW {
                *entry = (Instant::now(), 0);
            }
            entry.1 += 1;
            ok &= entry.1 <= *limit;
        }
        ok
    }

    pub fn sweep(&self) {
        if let Ok(mut counts) = self.0.lock() {
            counts.retain(|_, (start, _)| start.elapsed() < WINDOW);
        }
    }
}

/// The address the request came from: the one Caddy saw (it sets `X-Real-IP`; nothing else
/// reaches this server), else the connection's.
pub fn address(headers: &HeaderMap, peer: std::net::SocketAddr) -> String {
    headers
        .get("x-real-ip")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map_or_else(|| peer.ip().to_string(), str::to_owned)
}

/// What a browser may ask Kratos for: its sign-in, recovery and account screens' data, and
/// whose session this is. Registration is off in Kratos, and refused here too.
fn allowed(path: &str) -> bool {
    let flows = [
        "self-service/login",
        "self-service/recovery",
        "self-service/settings",
        "self-service/logout",
        "self-service/errors",
    ];
    path == "sessions/whoami"
        || flows
            .iter()
            .any(|f| path == *f || path.starts_with(&format!("{f}/")))
}

pub struct Request<'a> {
    pub method: Method,
    pub path: &'a str,
    pub query: Option<&'a str>,
    pub headers: &'a HeaderMap,
    pub address: String,
    pub body: Bytes,
}

pub async fn forward(limits: &Limits, http: &reqwest::Client, r: Request<'_>) -> Response {
    if !allowed(r.path) {
        return StatusCode::NOT_FOUND.into_response();
    }
    if r.body.len() > BODY_MAX {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    }
    // Guessing happens where there's no session yet: signing in, and codes from invitations
    // or emails. Settings need a session already, so a family behind one address setting up
    // their accounts together isn't held back.
    let guessable = ["self-service/login", "self-service/recovery"]
        .iter()
        .any(|f| r.path.starts_with(f));
    if r.method == Method::POST {
        // Only JSON (what Jabuti's screens send): a form would carry the email where the
        // count below doesn't look.
        let json_body = r
            .headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("application/json"));
        if !json_body {
            return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response();
        }
        let body: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
        let mut keys = vec![(format!("address {}", r.address), PER_ADDRESS)];
        if let Some(email) = body["identifier"].as_str().or(body["email"].as_str()) {
            keys.push((format!("email {}", email.trim().to_lowercase()), PER_EMAIL));
        }
        if let Some(flow) = r
            .query
            .and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("flow=")))
        {
            keys.push((format!("flow {flow}"), PER_FLOW));
        }
        if guessable && !limits.allow(&keys) {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                axum::Json(json!({ "error": { "id": "too_many_attempts" } })),
            )
                .into_response();
        }
    }

    let mut url = format!("{}/{}", crate::kratos::PUBLIC, r.path);
    if let Some(q) = r.query {
        url = format!("{url}?{q}");
    }
    let mut req = http
        .request(r.method, url)
        .header("x-forwarded-for", r.address)
        .header("x-forwarded-proto", "https");
    for name in [header::COOKIE, header::CONTENT_TYPE, header::ACCEPT] {
        for v in r.headers.get_all(&name) {
            req = req.header(&name, v);
        }
    }
    let Ok(res) = req.body(r.body).send().await else {
        return StatusCode::BAD_GATEWAY.into_response();
    };
    let status = StatusCode::from_u16(res.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let mut out = HeaderMap::new();
    for name in [header::CONTENT_TYPE, header::SET_COOKIE, header::LOCATION] {
        for v in res.headers().get_all(name.as_str()) {
            if let Ok(v) = HeaderValue::from_bytes(v.as_bytes()) {
                out.append(&name, v);
            }
        }
    }
    out.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    let body = res.bytes().await.unwrap_or_default();
    (status, out, body).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sign_in_endpoints_pass() {
        for ok in [
            "self-service/login/browser",
            "self-service/login",
            "self-service/recovery/flows",
            "self-service/settings/browser",
            "sessions/whoami",
        ] {
            assert!(allowed(ok), "{ok}");
        }
        for refused in [
            "self-service/registration/browser",
            "admin/identities",
            "identities",
            "self-service/login-evil",
            "sessions",
            "",
        ] {
            assert!(!allowed(refused), "{refused}");
        }
    }

    #[test]
    fn attempts_are_counted_per_key() {
        let limits = Limits::default();
        let email = |n: u32| vec![("email a".to_owned(), n)];
        for _ in 0..3 {
            assert!(limits.allow(&email(3)));
        }
        assert!(!limits.allow(&email(3)));
        // Another email isn't held back by the first.
        assert!(limits.allow(&[("email b".to_owned(), 3)]));
    }
}
