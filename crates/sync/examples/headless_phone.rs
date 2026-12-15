//! A phone without the phone, for development: syncs a database file with a Mac running
//! Jabuti. The pairing code is read from stdin (it is a key: keep it out of shell history).
//!
//!     pbpaste | cargo run -p jabuti-sync --example headless_phone -- /tmp/phone.db

use std::io::Read;
use std::sync::Mutex;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .ok_or("usage: headless_phone <database file>")?;
    let mut code = String::new();
    std::io::stdin().read_to_string(&mut code)?;
    let invite: jabuti_sync::Invite = serde_json::from_str(code.trim())?;
    let store = Mutex::new(jabuti_storage::Store::open(path)?);
    let report = jabuti_sync::sync_with(&invite, &store, "Headless phone", &())?;
    let store = store.lock().map_err(|_| "lock")?;
    println!(
        "{}: received {}, sent {}; accounts here: {}, transactions: {}",
        report.peer,
        report.received,
        report.sent,
        store.list_accounts()?.len(),
        store.all_transactions()?.len()
    );
    Ok(())
}
