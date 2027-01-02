//! Jabuti on your own server: the UI in the browser, the same commands as the desktop app,
//! one password for the household. One server is one home; TLS is the reverse proxy's job.
// shortcut: the commands run in a Tauri app with no window (`tauri::test`), so the server
// needs the desktop's system libraries; split the commands from Tauri if the image must shrink.

#[cfg(unix)]
mod web;

#[cfg(unix)]
fn main() {
    if let Err(e) = web::run() {
        eprintln!("jabuti-server: {e}");
        std::process::exit(1);
    }
}

#[cfg(not(unix))]
fn main() {
    eprintln!("jabuti-server runs on Linux and macOS");
    std::process::exit(1);
}
