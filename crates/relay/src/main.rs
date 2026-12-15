//! `jabuti-relay [address]`: listens on `0.0.0.0:47376` unless told otherwise.

use std::net::TcpListener;

fn main() {
    let addr = std::env::args()
        .nth(1)
        .unwrap_or_else(|| format!("0.0.0.0:{}", jabuti_relay::DEFAULT_PORT));
    let listener = TcpListener::bind(&addr).unwrap_or_else(|e| {
        eprintln!("jabuti-relay: cannot listen on {addr}: {e}");
        std::process::exit(1)
    });
    eprintln!("jabuti-relay listening on {addr}");
    jabuti_relay::serve(listener);
}
