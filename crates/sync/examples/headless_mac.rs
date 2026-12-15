//! A Mac without the app, for development: serves a database file to phones and writes
//! the pairing code to a file (it is a key: use a test database).
//!
//!     cargo run -p jabuti-sync --example headless_mac -- /tmp/mac.db /tmp/invite.json

use std::net::TcpListener;
use std::sync::Mutex;

use jabuti_sync::{Hello, Invite, Keys};

struct One(Invite);

impl Keys for One {
    fn key(&self, pair: &str) -> Option<[u8; 32]> {
        (pair == self.0.pair)
            .then(|| self.0.key_bytes().ok())
            .flatten()
    }
    fn paired(&self, _: &str, peer: &Hello) {
        println!("paired with {}", peer.name);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (db, out) = (args.next(), args.next());
    let (Some(db), Some(out)) = (db, out) else {
        return Err("usage: headless_mac <database file> <invite file>".into());
    };
    let store = Mutex::new(jabuti_storage::Store::open(db)?);
    let listener = TcpListener::bind("0.0.0.0:0")?;
    let port = listener.local_addr()?.port();
    let invite = Invite::new("Headless Mac", None, vec!["127.0.0.1".into()], port)?;
    std::fs::write(out, serde_json::to_string(&invite)?)?;
    println!("listening on {port}");
    let keys = One(invite);
    for stream in listener.incoming().flatten() {
        match jabuti_sync::serve(stream, &store, "Headless Mac", None, &keys, &()) {
            Ok(peer) => println!("synced with {}", peer.name),
            Err(e) => println!("connection: {e}"),
        }
    }
    Ok(())
}
