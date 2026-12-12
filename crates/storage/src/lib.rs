//! Local storage: one SQLite file per user, versioned migrations via `PRAGMA user_version`.
//!
//! Conventions every table follows (so device sync can be added without a rewrite):
//! - `id` is a UUIDv7 created on the device;
//! - `updated_at` on every write;
//! - rows are never hard-deleted: `deleted_at` is a tombstone and reads filter it out;
//! - money is TEXT holding a `Decimal`, never REAL.

use std::path::Path;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use jabuti_core::{Account, AccountKind};
use rusqlite::types::Type;
use rusqlite::{Connection, Row, params};
use rust_decimal::Decimal;
use uuid::Uuid;

pub use rusqlite::{Error, Result};

/// Append-only: never edit a released migration, add a new one.
const MIGRATIONS: &[&str] = &[r#"
CREATE TABLE accounts (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    institution TEXT NOT NULL,
    kind        TEXT NOT NULL,
    currency    TEXT NOT NULL,
    balance     TEXT NOT NULL,
    updated_at  INTEGER NOT NULL,
    deleted_at  INTEGER
) STRICT;
"#];

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let mut store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&mut self) -> Result<()> {
        let applied: i64 = self
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))?;
        let tx = self.conn.transaction()?;
        for sql in MIGRATIONS.iter().skip(applied as usize) {
            tx.execute_batch(sql)?;
        }
        tx.pragma_update(None, "user_version", MIGRATIONS.len() as i64)?;
        tx.commit()
    }

    pub fn upsert_account(&self, a: &Account) -> Result<()> {
        self.conn.execute(
            "INSERT INTO accounts (id, name, institution, kind, currency, balance, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name, institution = excluded.institution, kind = excluded.kind,
                currency = excluded.currency, balance = excluded.balance,
                updated_at = excluded.updated_at",
            params![
                a.id.to_string(),
                a.name,
                a.institution,
                a.kind.as_str(),
                a.currency,
                a.balance.to_string(),
                now_ms(),
            ],
        )?;
        Ok(())
    }

    pub fn list_accounts(&self) -> Result<Vec<Account>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, institution, kind, currency, balance FROM accounts
             WHERE deleted_at IS NULL ORDER BY institution, name",
        )?;
        stmt.query_map([], account_from_row)?.collect()
    }
}

fn account_from_row(row: &Row) -> Result<Account> {
    Ok(Account {
        id: parse(row, 0, Uuid::parse_str)?,
        name: row.get(1)?,
        institution: row.get(2)?,
        kind: parse(row, 3, AccountKind::from_str)?,
        currency: row.get(4)?,
        balance: parse(row, 5, Decimal::from_str)?,
    })
}

/// Reads a TEXT column and parses it; a bad value becomes a typed conversion error.
fn parse<T, E: std::fmt::Display>(
    row: &Row,
    idx: usize,
    f: impl FnOnce(&str) -> std::result::Result<T, E>,
) -> Result<T> {
    let text: String = row.get(idx)?;
    f(&text).map_err(|e| {
        Error::FromSqlConversionFailure(idx, Type::Text, format!("{e}: {text:?}").into())
    })
}

fn now_ms() -> i64 {
    // shortcut: wall-clock ms; replace with a hybrid logical clock when device sync lands.
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jabuti_core::demo;

    #[test]
    fn accounts_roundtrip_with_exact_decimals() {
        let store = Store::open_in_memory().unwrap();
        let accounts = demo::accounts();
        for a in &accounts {
            store.upsert_account(a).unwrap();
        }
        let mut got = store.list_accounts().unwrap();
        let mut want = accounts;
        got.sort_by_key(|a| a.id);
        want.sort_by_key(|a| a.id);
        assert_eq!(got, want); // "12500.00" stays "12500.00", not 12500 or 12499.999…
    }

    #[test]
    fn upsert_updates_instead_of_duplicating() {
        let store = Store::open_in_memory().unwrap();
        let mut a = demo::accounts().remove(0);
        store.upsert_account(&a).unwrap();
        a.balance = "99.99".parse().unwrap();
        store.upsert_account(&a).unwrap();
        let got = store.list_accounts().unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].balance, a.balance);
    }

    #[test]
    fn reopening_a_file_does_not_rerun_migrations() {
        let path = std::env::temp_dir().join(format!("jabuti-test-{}.db", jabuti_core::new_id()));
        let a = demo::accounts().remove(0);
        Store::open(&path).unwrap().upsert_account(&a).unwrap();
        let got = Store::open(&path).unwrap().list_accounts().unwrap(); // would fail on CREATE TABLE
        assert_eq!(got, vec![a]);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    #[test]
    fn corrupt_decimal_is_an_error_not_a_zero() {
        let store = Store::open_in_memory().unwrap();
        store
            .conn
            .execute(
                "INSERT INTO accounts VALUES (?1, 'x', 'x', 'cash', 'BRL', 'not-a-number', 0, NULL)",
                [jabuti_core::new_id().to_string()],
            )
            .unwrap();
        assert!(store.list_accounts().is_err());
    }
}
