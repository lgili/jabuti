//! The few pages the server shows itself (around sign-in), in the app's look: its colors,
//! card and turtle mark, light or dark like the system. Portuguese for browsers that ask
//! for it, English otherwise, as the app does.

use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

pub enum Page {
    /// Sign-in (Kratos) can't be reached.
    Unavailable,
    SignedOut,
}

impl Page {
    /// (title, text, button label, button target), Portuguese then English.
    fn text(&self, pt: bool) -> (&'static str, &'static str, &'static str, &'static str) {
        let (pt_text, en_text) = match self {
            Self::Unavailable => (
                (
                    "O login está fora do ar",
                    "Seus dados estão seguros. Tente de novo em um minuto.",
                    "Tentar de novo",
                ),
                (
                    "Sign-in is down",
                    "Your data is safe. Try again in a minute.",
                    "Try again",
                ),
            ),
            Self::SignedOut => (
                (
                    "Você saiu",
                    "Sua sessão terminou neste navegador.",
                    "Entrar de novo",
                ),
                (
                    "You're signed out",
                    "Your session ended in this browser.",
                    "Sign in again",
                ),
            ),
        };
        let (title, text, action) = if pt { pt_text } else { en_text };
        (title, text, action, "/auth/login")
    }

    pub fn render(&self, status: StatusCode, headers: &HeaderMap, cookies: &[String]) -> Response {
        let pt = portuguese(headers);
        let (title, text, action, to) = self.text(pt);
        let html = format!(
            "<!doctype html><html lang={lang}><meta charset=utf-8>\
             <meta name=viewport content=\"width=device-width,initial-scale=1\">\
             <meta name=color-scheme content=\"light dark\">\
             <title>{title} · Jabuti</title><style>{STYLE}</style>\
             <main><section><div class=brand><span class=mark>{MARK}</span><span class=name>Jabuti</span></div>\
             <h1>{title}</h1><p>{text}</p><a class=button href={to}>{action}</a></section></main>",
            lang = if pt { "pt-BR" } else { "en" },
        );
        let mut response = (
            status,
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            html,
        )
            .into_response();
        for c in cookies {
            if let Ok(v) = HeaderValue::from_str(c) {
                response.headers_mut().append(header::SET_COOKIE, v);
            }
        }
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        response
    }
}

/// The browser's first language is Portuguese.
fn portuguese(headers: &HeaderMap) -> bool {
    headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .is_some_and(|first| first.trim().to_ascii_lowercase().starts_with("pt"))
}

/// The app's tokens (`apps/desktop/src/index.css`): page, card, border, primary, muted.
const STYLE: &str = "\
:root{--bg:oklch(.982 .003 165);--fg:oklch(.2 .01 165);--card:oklch(1 0 0);\
--border:oklch(.915 .006 165);--primary:oklch(.52 .12 163);--on-primary:oklch(.99 0 0);\
--muted:oklch(.5 .012 165)}\
@media (prefers-color-scheme:dark){:root{--bg:oklch(.165 .006 165);--fg:oklch(.96 .004 165);\
--card:oklch(.205 .007 165);--border:oklch(1 0 0/9%);--primary:oklch(.74 .14 163);\
--on-primary:oklch(.17 .02 163);--muted:oklch(.7 .01 165)}}\
*{box-sizing:border-box}\
body{margin:0;min-height:100vh;display:grid;place-items:center;padding:1.5rem;\
background:var(--bg);color:var(--fg);-webkit-font-smoothing:antialiased;\
font:400 .875rem/1.5 ui-sans-serif,system-ui,sans-serif,\"Apple Color Emoji\",\"Segoe UI Emoji\"}\
::selection{background:color-mix(in oklch,var(--primary) 25%,transparent)}\
section{width:100%;max-width:24rem;background:var(--card);border:1px solid var(--border);\
border-radius:1.05rem;padding:2rem;box-shadow:0 1px 2px oklch(0 0 0/5%)}\
.brand{display:flex;align-items:center;gap:.625rem;margin-bottom:2rem}\
.mark{display:flex;width:2rem;height:2rem;align-items:center;justify-content:center;\
border-radius:.75rem;background:var(--primary);color:var(--on-primary)}\
.mark svg{width:1.5rem;height:1.5rem}\
.name{font-size:1.125rem;font-weight:600;letter-spacing:-.025em}\
h1{margin:0 0 .5rem;font-size:1.25rem;line-height:1.3;font-weight:600;letter-spacing:-.015em;\
text-wrap:balance}\
p{margin:0;color:var(--muted);text-wrap:pretty}\
.button{display:inline-flex;align-items:center;height:2.25rem;margin-top:1.5rem;padding:0 1rem;\
border-radius:.6rem;background:var(--primary);color:var(--on-primary);font-weight:500;\
text-decoration:none;transition:opacity .15s ease-out}\
.button:hover{opacity:.9}\
.button:focus-visible{outline:3px solid color-mix(in oklch,var(--primary) 50%,transparent);\
outline-offset:2px}";

/// The app's turtle (`JabutiMark` in `apps/desktop/src/components/shell.tsx`).
const MARK: &str = r##"<svg viewBox="212 206 600 600" aria-hidden="true"><mask id="jml" maskUnits="userSpaceOnUse" x="0" y="0" width="1024" height="1024"><rect width="1024" height="1024" fill="#fff"/><polygon points="735,522 624,716 400,716 289,522 400,328 624,328" stroke="#000" stroke-width="40" stroke-linejoin="round"/></mask><mask id="jms" maskUnits="userSpaceOnUse" x="0" y="0" width="1024" height="1024"><rect width="1024" height="1024" fill="#fff"/><g stroke="#000" stroke-width="20" stroke-linecap="round"><line x1="590" y1="522" x2="701" y2="522"/><line x1="551" y1="590" x2="606" y2="686"/><line x1="473" y1="590" x2="418" y2="686"/><line x1="434" y1="522" x2="323" y2="522"/><line x1="473" y1="454" x2="417" y2="358"/><line x1="551" y1="454" x2="606" y2="358"/></g><polygon points="590,522 551,590 473,590 434,522 473,454 551,454" stroke="#000" stroke-width="20" stroke-linejoin="round"/></mask><g fill="currentColor" stroke="currentColor"><g mask="url(#jml)" stroke="none"><ellipse cx="719" cy="642" rx="50" ry="38" transform="rotate(30 719 642)"/><ellipse cx="305" cy="642" rx="50" ry="38" transform="rotate(150 305 642)"/><ellipse cx="305" cy="402" rx="50" ry="38" transform="rotate(210 305 402)"/><ellipse cx="719" cy="402" rx="50" ry="38" transform="rotate(330 719 402)"/><circle cx="512" cy="274" r="56"/></g><g mask="url(#jml)"><path d="M482 720 L512 786 L542 720 Z" stroke-width="16" stroke-linejoin="round"/></g><polygon points="717,522 614,700 410,700 307,522 409,344 614,344" stroke-width="40" stroke-linejoin="round" mask="url(#jms)"/></g></svg>"##;

#[cfg(test)]
mod tests {
    use super::*;

    async fn html(page: Page, language: &str) -> String {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::ACCEPT_LANGUAGE,
            HeaderValue::from_str(language).unwrap(),
        );
        let r = page.render(StatusCode::OK, &headers, &[]);
        let body = axum::body::to_bytes(r.into_body(), usize::MAX)
            .await
            .unwrap();
        String::from_utf8(body.to_vec()).unwrap()
    }

    #[tokio::test]
    async fn pages_speak_the_browsers_language() {
        assert!(
            html(Page::SignedOut, "pt-BR,pt;q=0.9,en;q=0.8")
                .await
                .contains("Você saiu")
        );
        assert!(
            html(Page::Unavailable, "en-US,en;q=0.9,pt;q=0.8")
                .await
                .contains("Sign-in is down")
        );
        assert!(html(Page::SignedOut, "de").await.contains("signed out"));
        // To look at them: JABUTI_DUMP_PAGES=<dir> cargo test -p jabuti-server pages
        if let Ok(dir) = std::env::var("JABUTI_DUMP_PAGES") {
            let pages = [
                ("unavailable", Page::Unavailable),
                ("signed-out", Page::SignedOut),
            ];
            for (name, page) in pages {
                std::fs::write(format!("{dir}/{name}.html"), html(page, "pt-BR").await).unwrap();
            }
        }
    }
}
