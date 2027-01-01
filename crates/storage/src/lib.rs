//! Local storage: one SQLite file per user, versioned migrations via `PRAGMA user_version`.
//!
//! Conventions every table follows (so device sync can be added without a rewrite):
//! - `id` is a UUID: v7 for local records, v5 (`jabuti_core::stable_id`) for synced ones;
//! - `updated_at` on every write;
//! - rows are never hard-deleted: `deleted_at` is a tombstone and reads filter it out;
//! - money is TEXT holding a `Decimal`, never REAL; dates are TEXT `YYYY-MM-DD`.

use std::path::Path;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use std::collections::{HashMap, HashSet};

use jabuti_core::b3::{BrokerNote, Quote, Trade, TradeKind};
use jabuti_core::categories::{RETIRED_RULES, categorize, defaults, from_pluggy};
use jabuti_core::goals::Goal;
use jabuti_core::loans::{Effect, Extra, Loan, System as LoanSystem};
use jabuti_core::{
    Account, AccountKind, AssetClass, BankConnection, Budget, CardBill, Category, CategoryKind,
    Holding, NaiveDate, Rule, Snapshot, TagBudget, Transaction, new_id,
};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};
use rust_decimal::Decimal;
use uuid::Uuid;

pub use rusqlite::{Error, Result};
pub use sync::{Batch, Change};

mod sync;

/// Append-only: never edit a released migration, add a new one.
const MIGRATIONS: &[&str] = &[
    r#"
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
"#,
    r#"
CREATE TABLE transactions (
    id          TEXT PRIMARY KEY,
    account_id  TEXT NOT NULL REFERENCES accounts(id),
    date        TEXT NOT NULL,
    description TEXT NOT NULL,
    amount      TEXT NOT NULL,
    currency    TEXT NOT NULL,
    pending     INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    deleted_at  INTEGER
) STRICT;
CREATE INDEX transactions_by_account_date ON transactions(account_id, date);

CREATE TABLE bank_connections (
    id                 TEXT PRIMARY KEY,
    owner              TEXT NOT NULL,
    provider           TEXT NOT NULL,
    item_id            TEXT NOT NULL,
    institution        TEXT,
    status             TEXT,
    consent_expires_at TEXT,
    last_synced_at     INTEGER,
    last_error         TEXT,
    updated_at         INTEGER NOT NULL,
    deleted_at         INTEGER,
    UNIQUE (provider, item_id)
) STRICT;
"#,
    r#"
CREATE TABLE categories (
    id         TEXT PRIMARY KEY,
    name       TEXT NOT NULL,
    kind       TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
) STRICT;

CREATE TABLE rules (
    id          TEXT PRIMARY KEY,
    pattern     TEXT NOT NULL,
    category_id TEXT NOT NULL REFERENCES categories(id),
    updated_at  INTEGER NOT NULL,
    deleted_at  INTEGER
) STRICT;

ALTER TABLE transactions ADD COLUMN category_id TEXT REFERENCES categories(id);
CREATE INDEX transactions_by_date ON transactions(date);
"#,
    r#"
CREATE TABLE budgets (
    id          TEXT PRIMARY KEY,
    category_id TEXT NOT NULL REFERENCES categories(id),
    currency    TEXT NOT NULL,
    amount      TEXT NOT NULL,
    updated_at  INTEGER NOT NULL,
    deleted_at  INTEGER
) STRICT;
"#,
    r#"
CREATE TABLE balance_snapshots (
    id         TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES accounts(id),
    date       TEXT NOT NULL,
    currency   TEXT NOT NULL,
    balance    TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER,
    UNIQUE (account_id, date)
) STRICT;
"#,
    r#"
CREATE TABLE card_bills (
    account_id TEXT PRIMARY KEY REFERENCES accounts(id),
    due_date   TEXT NOT NULL,
    total      TEXT NOT NULL,
    minimum    TEXT,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
) STRICT;
"#,
    r#"
CREATE TABLE holdings (
    id         TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES accounts(id),
    name       TEXT NOT NULL,
    code       TEXT,
    class      TEXT NOT NULL,
    quantity   TEXT,
    value      TEXT NOT NULL,
    cost       TEXT,
    currency   TEXT NOT NULL,
    due_date   TEXT,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
) STRICT;
"#,
    r#"
ALTER TABLE transactions ADD COLUMN provider_category TEXT;
ALTER TABLE transactions ADD COLUMN counterpart TEXT;
ALTER TABLE transactions ADD COLUMN installment TEXT;
-- The new fields only arrive on a full fetch: make the next sync of every connection one.
UPDATE bank_connections SET last_synced_at = NULL;
"#,
    r#"
CREATE TABLE account_prefs (
    account_id TEXT PRIMARY KEY REFERENCES accounts(id),
    name       TEXT,
    hidden     INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
) STRICT;
"#,
    r#"
ALTER TABLE transactions ADD COLUMN category_source TEXT;
"#,
    r#"
CREATE TABLE own_documents (
    document   TEXT PRIMARY KEY,
    owner      TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
) STRICT;
"#,
    r#"
ALTER TABLE transactions ADD COLUMN note TEXT;
"#,
    r#"
CREATE TABLE bill_history (
    account_id TEXT NOT NULL REFERENCES accounts(id),
    due_date   TEXT NOT NULL,
    total      TEXT NOT NULL,
    minimum    TEXT,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER,
    PRIMARY KEY (account_id, due_date)
) STRICT;
INSERT INTO bill_history (account_id, due_date, total, minimum, updated_at)
    SELECT account_id, due_date, total, minimum, updated_at FROM card_bills WHERE deleted_at IS NULL;
"#,
    r#"
ALTER TABLE account_prefs ADD COLUMN owner TEXT;
"#,
    r#"
CREATE TABLE settings (
    key        TEXT PRIMARY KEY,
    value      TEXT NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;
"#,
    r#"
CREATE TABLE trades (
    id         TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES accounts(id),
    date       TEXT NOT NULL,
    kind       TEXT NOT NULL,
    ticker     TEXT NOT NULL,
    broker     TEXT NOT NULL,
    quantity   TEXT NOT NULL,
    signed_qty TEXT NOT NULL,
    price      TEXT,
    value      TEXT,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
) STRICT;
CREATE INDEX trades_account ON trades(account_id);
CREATE TABLE quotes (
    code       TEXT PRIMARY KEY,
    date       TEXT NOT NULL,
    close      TEXT NOT NULL,
    class      TEXT NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;
"#,
    r#"
CREATE TABLE price_history (
    code  TEXT NOT NULL,
    date  TEXT NOT NULL,
    close TEXT NOT NULL,
    class TEXT NOT NULL,
    PRIMARY KEY (code, date)
) STRICT;
"#,
    r#"
CREATE TABLE rates (
    series TEXT NOT NULL,
    date   TEXT NOT NULL,
    value  TEXT NOT NULL,
    PRIMARY KEY (series, date)
) STRICT;
"#,
    r#"
CREATE TABLE sync_log (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    tbl TEXT NOT NULL,
    pk  TEXT NOT NULL,
    src TEXT
) STRICT;
CREATE INDEX sync_log_row ON sync_log(tbl, pk);
CREATE TABLE sync_peers (
    device_id TEXT PRIMARY KEY,
    name      TEXT NOT NULL,
    pulled    INTEGER NOT NULL DEFAULT 0,
    pushed    INTEGER NOT NULL DEFAULT 0,
    last_sync INTEGER
) STRICT;
ALTER TABLE price_history ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE rates ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
"#,
    r#"
CREATE TABLE targets (
    owner      TEXT NOT NULL,
    ticker     TEXT NOT NULL,
    weight     TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER,
    PRIMARY KEY (owner, ticker)
) STRICT;
"#,
    // What a bank connection brought in (JSON, written by the app): synced, so either device
    // can tell when the same bank was connected twice.
    "ALTER TABLE bank_connections ADD COLUMN link TEXT;",
    // Savings goals; `accounts` is a comma-separated list of account ids.
    r#"
CREATE TABLE goals (
    id         TEXT PRIMARY KEY,
    name       TEXT NOT NULL,
    currency   TEXT NOT NULL,
    target     TEXT,
    months     INTEGER,
    due        TEXT,
    accounts   TEXT NOT NULL,
    saved      TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
) STRICT;
"#,
    // Loans and financing, typed from the contract; the schedule is worked out from these.
    r#"
CREATE TABLE loans (
    id           TEXT PRIMARY KEY,
    name         TEXT NOT NULL,
    owner        TEXT,
    currency     TEXT NOT NULL,
    principal    TEXT NOT NULL,
    monthly_rate TEXT NOT NULL,
    months       INTEGER NOT NULL,
    first_due    TEXT NOT NULL,
    system       TEXT NOT NULL,
    updated_at   INTEGER NOT NULL,
    deleted_at   INTEGER
) STRICT;
"#,
    // DARFs the person marked as paid: the B3 account and the month ("2026-11") it is for.
    r#"
CREATE TABLE darf_payments (
    account_id TEXT NOT NULL,
    month      TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER,
    PRIMARY KEY (account_id, month)
) STRICT;
"#,
    // Brokerage notes: a trading day's fees and tax withheld, which B3's statements lack.
    r#"
CREATE TABLE broker_notes (
    id         TEXT PRIMARY KEY,
    account_id TEXT NOT NULL,
    date       TEXT NOT NULL,
    fees       TEXT NOT NULL,
    withheld   TEXT NOT NULL,
    net        TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
) STRICT;
"#,
    // Payments on top of a loan's installments, and what each shortens (term or installment).
    r#"
CREATE TABLE loan_extras (
    id         TEXT PRIMARY KEY,
    loan_id    TEXT NOT NULL,
    date       TEXT NOT NULL,
    amount     TEXT NOT NULL,
    effect     TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
) STRICT;
"#,
    // Monthly limits on what is spent under a #tag, whatever the category.
    r#"
CREATE TABLE tag_budgets (
    id         TEXT PRIMARY KEY,
    tag        TEXT NOT NULL,
    currency   TEXT NOT NULL,
    amount     TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
) STRICT;
"#,
    // A tag's limit can be for everything it ever adds up to (a trip), not per month.
    "ALTER TABLE tag_budgets ADD COLUMN whole INTEGER NOT NULL DEFAULT 0;",
    // Behind on a loan: the installments from this number on haven't been paid.
    "ALTER TABLE loans ADD COLUMN unpaid_from INTEGER;",
    // A credit card's total limit, as the bank reports it.
    "ALTER TABLE accounts ADD COLUMN credit_limit TEXT;",
    // The day of the month a card's bill closes on, as the user said it. It began as a setting
    // of one device (`closing_day:<account>`): moved here, it syncs with the account.
    r#"
ALTER TABLE account_prefs ADD COLUMN closing_day INTEGER;
INSERT INTO account_prefs (account_id, closing_day, updated_at)
    SELECT substr(key, 13), CAST(value AS INTEGER), CAST(strftime('%s', 'now') AS INTEGER) * 1000
    FROM settings
    WHERE key LIKE 'closing_day:%' AND CAST(value AS INTEGER) BETWEEN 1 AND 31
      AND substr(key, 13) IN (SELECT id FROM accounts)
    ON CONFLICT(account_id) DO UPDATE SET closing_day = excluded.closing_day,
        updated_at = excluded.updated_at, deleted_at = NULL;
DELETE FROM settings WHERE key LIKE 'closing_day:%';
"#,
];

/// Devices sync only when both run the same schema.
pub fn schema_version() -> usize {
    MIGRATIONS.len()
}

/// From this migration on, writes are logged for device sync.
const SYNC_MIGRATION: usize = 18;

/// A device this one syncs with, and how far each side has got.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SyncPeer {
    pub device_id: String,
    pub name: String,
    /// Last `seq` of the peer's log applied here.
    pub pulled: i64,
    /// Last `seq` of this log the peer has applied.
    pub pushed: i64,
    pub last_sync: Option<i64>,
}

/// A transaction with what only the person adds or the app infers about it.
#[derive(Debug, Clone, serde::Serialize)]
pub struct TransactionRow {
    #[serde(flatten)]
    pub transaction: Transaction,
    pub note: Option<String>,
    /// Spending nobody filed, or filed only by the bank's guess: worth a look.
    pub needs_review: bool,
}

/// Migration count once `category_source` exists (see `retire_generic_transfer_rules`).
const CATEGORY_SOURCE_MIGRATION: usize = 10;

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Self::init(conn)
    }

    /// A consistent copy of the whole database at `path` (which must not exist yet).
    pub fn backup_to(&self, path: &Path) -> Result<()> {
        self.conn
            .execute("VACUUM INTO ?1", [path.to_string_lossy()])?;
        Ok(())
    }

    /// Every live transaction with its note and review flag, newest first.
    pub fn transaction_rows(&self) -> Result<Vec<TransactionRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, account_id, date, description, amount, currency, pending, category_id,
                    provider_category, counterpart, installment, note, category_source
             FROM transactions WHERE deleted_at IS NULL AND date <= date('now', 'localtime')
               AND account_id NOT IN (SELECT account_id FROM account_prefs WHERE hidden = 1 AND deleted_at IS NULL)
             ORDER BY date DESC, description",
        )?;
        stmt.query_map([], |row| {
            let transaction = transaction_from_row(row)?;
            let source: Option<String> = row.get(12)?;
            let needs_review = match transaction.category_id {
                None => transaction.amount.is_sign_negative(),
                Some(_) => source.as_deref() == Some("provider"),
            };
            Ok(TransactionRow {
                transaction,
                note: row.get(11)?,
                needs_review,
            })
        })?
        .collect()
    }

    /// Transactions nobody filed, newest first: no category, and not left so by hand.
    pub fn unfiled_transactions(&self) -> Result<Vec<Transaction>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, account_id, date, description, amount, currency, pending, category_id,
                    provider_category, counterpart, installment
             FROM transactions WHERE deleted_at IS NULL AND date <= date('now', 'localtime')
               AND category_id IS NULL AND category_source IS NOT 'manual'
               AND account_id NOT IN (SELECT account_id FROM account_prefs WHERE hidden = 1 AND deleted_at IS NULL)
             ORDER BY date DESC, description",
        )?;
        stmt.query_map([], transaction_from_row)?.collect()
    }

    /// "Yes, this category is right": the choice becomes the person's own.
    pub fn confirm_category(&self, transaction_id: Uuid) -> Result<()> {
        self.conn.execute(
            "UPDATE transactions SET category_source = 'manual', updated_at = ?2 WHERE id = ?1",
            params![transaction_id.to_string(), now_ms()],
        )?;
        Ok(())
    }

    /// Empty or blank removes the note. Syncs never overwrite it.
    pub fn set_note(&self, transaction_id: Uuid, note: Option<&str>) -> Result<()> {
        let note = note.map(str::trim).filter(|n| !n.is_empty());
        self.conn.execute(
            "UPDATE transactions SET note = ?2, updated_at = ?3 WHERE id = ?1",
            params![transaction_id.to_string(), note, now_ms()],
        )?;
        Ok(())
    }

    /// Every live transaction, oldest first (for exports).
    pub fn all_transactions(&self) -> Result<Vec<Transaction>> {
        let mut out = self.transactions_between(
            NaiveDate::from_ymd_opt(1, 1, 1).unwrap_or_default(),
            NaiveDate::from_ymd_opt(9999, 12, 31).unwrap_or_default(),
        )?;
        out.sort_by_key(|t| t.date);
        Ok(out)
    }

    /// Reads only, never migrates: for other processes (the MCP server) next to the app.
    pub fn open_read_only(path: impl AsRef<Path>) -> Result<Self> {
        use rusqlite::OpenFlags;
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        let applied: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if applied as usize != MIGRATIONS.len() {
            return Err(Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CANTOPEN),
                Some("open the Jabuti app once so it can update its data".into()),
            ));
        }
        Ok(Self { conn })
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        self.conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .map(Some)
            .or_else(|e| match e {
                Error::QueryReturnedNoRows => Ok(None),
                e => Err(e),
            })
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![key, value, now_ms()],
        )?;
        Ok(())
    }

    /// This device's id for sync, made on first use (settings never sync).
    pub fn device_id(&self) -> Result<String> {
        if let Some(id) = self.setting("device_id")? {
            return Ok(id);
        }
        let id = new_id().to_string();
        self.set_setting("device_id", &id)?;
        Ok(id)
    }

    /// The next page of this device's changes for `peer`, after `after`.
    pub fn sync_changes(&self, after: i64, peer: &str, limit: usize) -> Result<Batch> {
        sync::changes(&self.conn, after, peer, limit)
    }

    /// Applies a page of `peer`'s changes; returns how many rows changed here.
    pub fn sync_apply(&mut self, batch: &Batch, peer: &str) -> Result<usize> {
        sync::apply(&mut self.conn, batch, peer)
    }

    pub fn sync_peers(&self) -> Result<Vec<SyncPeer>> {
        let mut stmt = self.conn.prepare(
            "SELECT device_id, name, pulled, pushed, last_sync FROM sync_peers ORDER BY name",
        )?;
        stmt.query_map([], |r| {
            Ok(SyncPeer {
                device_id: r.get(0)?,
                name: r.get(1)?,
                pulled: r.get(2)?,
                pushed: r.get(3)?,
                last_sync: r.get(4)?,
            })
        })?
        .collect()
    }

    pub fn save_sync_peer(&self, p: &SyncPeer) -> Result<()> {
        self.conn.execute(
            "INSERT INTO sync_peers (device_id, name, pulled, pushed, last_sync) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(device_id) DO UPDATE SET name = excluded.name, pulled = excluded.pulled,
                pushed = excluded.pushed, last_sync = excluded.last_sync",
            params![p.device_id, p.name, p.pulled, p.pushed, p.last_sync],
        )?;
        Ok(())
    }

    pub fn forget_sync_peer(&self, device_id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM sync_peers WHERE device_id = ?1", [device_id])?;
        Ok(())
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
        sync::install(&tx, (applied as usize) <= SYNC_MIGRATION)?;
        if (applied as usize) < CATEGORY_SOURCE_MIGRATION {
            retire_generic_transfer_rules(&tx)?;
        }
        // Defaults have stable ids and deletes are tombstones, so re-seeding on every open adds
        // new defaults from app updates without resurrecting ones the person removed.
        let (categories, rules) = defaults();
        for c in &categories {
            tx.execute(
                "INSERT OR IGNORE INTO categories (id, name, kind, updated_at) VALUES (?1, ?2, ?3, ?4)",
                params![c.id.to_string(), c.name, c.kind.as_str(), now_ms()],
            )?;
        }
        for r in &rules {
            let added = tx.execute(
                "INSERT OR IGNORE INTO rules (id, pattern, category_id, updated_at) VALUES (?1, ?2, ?3, ?4)",
                params![r.id.to_string(), r.pattern, r.category_id.to_string(), now_ms()],
            )?;
            // A default that arrives with an app update also fixes what older rules got wrong
            // ("juros s capital" is income, not the fee "juros" made of it).
            if added == 1 {
                refile_for(&tx, r, true)?;
            }
        }
        categorize_uncategorized(&tx)?;
        tx.pragma_update(None, "user_version", MIGRATIONS.len() as i64)?;
        tx.commit()
    }

    pub fn upsert_account(&self, a: &Account) -> Result<()> {
        upsert_account(&self.conn, a)
    }

    /// Visible accounts, under the name the person gave them (a sync never overwrites it).
    pub fn list_accounts(&self) -> Result<Vec<Account>> {
        self.accounts_where(false)
    }

    /// Accounts the person hid: out of lists, totals and history until shown again.
    pub fn list_hidden_accounts(&self) -> Result<Vec<Account>> {
        self.accounts_where(true)
    }

    fn accounts_where(&self, hidden: bool) -> Result<Vec<Account>> {
        let mut stmt = self.conn.prepare(
            "SELECT a.id, COALESCE(p.name, a.name), a.institution, a.kind, a.currency, a.balance,
                    a.credit_limit
             FROM accounts a LEFT JOIN account_prefs p ON p.account_id = a.id AND p.deleted_at IS NULL
             WHERE a.deleted_at IS NULL AND COALESCE(p.hidden, 0) = ?1
             ORDER BY a.institution, 2",
        )?;
        stmt.query_map([hidden], account_from_row)?.collect()
    }

    /// Remembers CPF/CNPJs that belong to the household (local only: never leaves the device),
    /// then re-links transfers, since a new person's documents explain older PIX.
    pub fn add_own_documents(&mut self, owner: &str, documents: &[String]) -> Result<()> {
        let tx = self.conn.transaction()?;
        for d in documents {
            tx.execute(
                "INSERT INTO own_documents (document, owner, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(document) DO UPDATE SET owner = excluded.owner,
                    updated_at = excluded.updated_at, deleted_at = NULL",
                params![d, owner, now_ms()],
            )?;
        }
        categorize_uncategorized(&tx)?;
        tx.commit()
    }

    /// Whose account it is (`None`: shared by the household). A person's choice: syncs keep it.
    pub fn set_account_owner(&self, id: Uuid, owner: Option<&str>) -> Result<()> {
        self.conn.execute(
            "INSERT INTO account_prefs (account_id, owner, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(account_id) DO UPDATE SET owner = excluded.owner,
                updated_at = excluded.updated_at, deleted_at = NULL",
            params![id.to_string(), owner.unwrap_or(SHARED), now_ms()],
        )?;
        Ok(())
    }

    /// Gives accounts nobody decided on to `owner` (the person who connected their bank).
    pub fn assign_owner(&self, ids: impl IntoIterator<Item = Uuid>, owner: &str) -> Result<()> {
        assign_owner(&self.conn, ids, owner)
    }

    /// Account id -> owner, for accounts that have one (shared accounts are left out).
    pub fn account_owners(&self) -> Result<std::collections::HashMap<Uuid, String>> {
        let mut stmt = self.conn.prepare(
            "SELECT account_id, owner FROM account_prefs
             WHERE deleted_at IS NULL AND owner IS NOT NULL AND owner <> ?1",
        )?;
        stmt.query_map([SHARED], |row| {
            Ok((parse(row, 0, Uuid::parse_str)?, row.get(1)?))
        })?
        .collect()
    }

    /// The day of the month the user said a card's bill closes on; `None` leaves it to be read
    /// from the card's purchases. A person's choice: it syncs.
    pub fn set_closing_day(&self, id: Uuid, day: Option<u32>) -> Result<()> {
        self.conn.execute(
            "INSERT INTO account_prefs (account_id, closing_day, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(account_id) DO UPDATE SET closing_day = excluded.closing_day,
                updated_at = excluded.updated_at, deleted_at = NULL",
            params![id.to_string(), day, now_ms()],
        )?;
        Ok(())
    }

    pub fn closing_day(&self, id: Uuid) -> Result<Option<u32>> {
        let day = self.conn.query_row(
            "SELECT closing_day FROM account_prefs WHERE account_id = ?1 AND deleted_at IS NULL",
            [id.to_string()],
            |r| r.get::<_, Option<u32>>(0),
        );
        Ok(day.optional()?.flatten())
    }

    /// `name: None` goes back to the bank's name.
    pub fn set_account_prefs(&self, id: Uuid, name: Option<&str>, hidden: bool) -> Result<()> {
        self.conn.execute(
            "INSERT INTO account_prefs (account_id, name, hidden, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(account_id) DO UPDATE SET name = excluded.name, hidden = excluded.hidden,
                updated_at = excluded.updated_at, deleted_at = NULL",
            params![id.to_string(), name, hidden, now_ms()],
        )?;
        Ok(())
    }

    pub fn recent_transactions(&self, limit: u32) -> Result<Vec<Transaction>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, account_id, date, description, amount, currency, pending, category_id,
                    provider_category, counterpart, installment
             FROM transactions WHERE deleted_at IS NULL AND date <= date('now', 'localtime')
             ORDER BY date DESC, id DESC LIMIT ?1",
        )?;
        stmt.query_map([limit], transaction_from_row)?.collect()
    }

    /// Transactions dated in `[from, to)`.
    pub fn transactions_between(&self, from: NaiveDate, to: NaiveDate) -> Result<Vec<Transaction>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, account_id, date, description, amount, currency, pending, category_id,
                    provider_category, counterpart, installment
             FROM transactions WHERE deleted_at IS NULL AND date >= ?1 AND date < ?2",
        )?;
        stmt.query_map(
            params![from.to_string(), to.to_string()],
            transaction_from_row,
        )?
        .collect()
    }

    /// Upserts transactions (e.g. imported or demo) and auto-categorizes the new ones.
    pub fn import_transactions(&mut self, transactions: &[Transaction]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        for t in transactions {
            upsert_transaction(&tx, t)?;
        }
        let n = categorize_uncategorized(&tx)?;
        tx.commit()?;
        Ok(n)
    }

    pub fn list_categories(&self) -> Result<Vec<Category>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, kind FROM categories WHERE deleted_at IS NULL ORDER BY kind, name",
        )?;
        stmt.query_map([], |row| {
            Ok(Category {
                id: parse(row, 0, Uuid::parse_str)?,
                name: row.get(1)?,
                kind: parse(row, 2, CategoryKind::from_str)?,
            })
        })?
        .collect()
    }

    pub fn list_rules(&self) -> Result<Vec<Rule>> {
        list_rules(&self.conn)
    }

    /// Saves a rule and applies it to every uncategorized transaction. Returns how many it
    /// categorized. Transactions already categorized (by hand or by another rule) are kept.
    /// Adds a rule and returns how many transactions it filed. `apply_to_past` also re-files
    /// earlier automatic choices the rule now wins; choices made by hand are never touched.
    pub fn add_rule(
        &mut self,
        pattern: &str,
        category_id: Uuid,
        apply_to_past: bool,
    ) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let rule = Rule {
            id: new_id(),
            pattern: pattern.trim().into(),
            category_id,
        };
        let refiled = if apply_to_past {
            refile_for(&tx, &rule, true)?
        } else {
            0
        };
        insert_rule(&tx, &rule)?;
        let n = categorize_uncategorized(&tx)?;
        tx.commit()?;
        Ok(n + refiled)
    }

    /// Takes back a rule just added (without applying it to the past): removes it and un-files
    /// what it filed, then lets the other rules have another go at those.
    pub fn undo_rule(&mut self, pattern: &str, category_id: Uuid) -> Result<()> {
        let tx = self.conn.transaction()?;
        let pattern = pattern.trim();
        let Some(rule) = list_rules(&tx)?
            .into_iter()
            .rfind(|r| r.pattern == pattern && r.category_id == category_id)
        else {
            return Ok(());
        };
        let now = now_ms();
        tx.execute(
            "UPDATE rules SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1",
            params![rule.id.to_string(), now],
        )?;
        let filed: Vec<(String, String)> = tx
            .prepare(
                "SELECT id, description FROM transactions
                 WHERE deleted_at IS NULL AND category_source = 'rule' AND category_id = ?1",
            )?
            .query_map([category_id.to_string()], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .collect::<Result<_>>()?;
        let only = std::slice::from_ref(&rule);
        for (id, description) in filed {
            if categorize(&description, only).is_some() {
                tx.execute(
                    "UPDATE transactions SET category_id = NULL, category_source = NULL, updated_at = ?2
                     WHERE id = ?1",
                    params![id, now],
                )?;
            }
        }
        categorize_uncategorized(&tx)?;
        tx.commit()?;
        Ok(())
    }

    /// How many already-categorized transactions a new rule would re-file if applied to the past
    /// (uncategorized ones are filed either way and counted too).
    pub fn preview_rule(&self, pattern: &str, category_id: Uuid) -> Result<usize> {
        let rule = Rule {
            id: new_id(),
            pattern: pattern.trim().into(),
            category_id,
        };
        refile_for(&self.conn, &rule, false)
    }

    /// Tombstones accounts with their transactions; their balance history drops out with them.
    pub fn delete_accounts(&mut self, ids: &[Uuid]) -> Result<()> {
        let tx = self.conn.transaction()?;
        for id in ids {
            let (id, now) = (id.to_string(), now_ms());
            tx.execute(
                "UPDATE transactions SET deleted_at = ?2, updated_at = ?2 WHERE account_id = ?1 AND deleted_at IS NULL",
                params![id, now],
            )?;
            tx.execute(
                "UPDATE accounts SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1 AND deleted_at IS NULL",
                params![id, now],
            )?;
        }
        tx.commit()
    }

    /// Forgets every downloaded price and rate (they can be fetched again).
    pub fn clear_market_data(&self) -> Result<()> {
        self.conn
            .execute_batch("DELETE FROM quotes; DELETE FROM price_history; DELETE FROM rates;")
    }

    pub fn delete_rule(&self, id: Uuid) -> Result<()> {
        self.conn.execute(
            "UPDATE rules SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1",
            params![id.to_string(), now_ms()],
        )?;
        Ok(())
    }

    /// Stores today's balance of every account (the day's last write wins).
    pub fn record_snapshots(&mut self, date: NaiveDate) -> Result<()> {
        let snapshots: Vec<Snapshot> = self
            .list_accounts()?
            .into_iter()
            .map(|a| Snapshot {
                account_id: a.id,
                date,
                currency: a.currency,
                balance: a.balance,
            })
            .collect();
        self.upsert_snapshots(&snapshots)
    }

    pub fn upsert_snapshots(&mut self, snapshots: &[Snapshot]) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO balance_snapshots
                    (id, account_id, date, currency, balance, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(account_id, date) DO UPDATE SET
                    currency = excluded.currency, balance = excluded.balance,
                    updated_at = excluded.updated_at, deleted_at = NULL",
            )?;
            let now = now_ms();
            for s in snapshots {
                let id = jabuti_core::stable_id(&format!("snapshot:{}:{}", s.account_id, s.date));
                stmt.execute(params![
                    id.to_string(),
                    s.account_id.to_string(),
                    s.date.to_string(),
                    s.currency,
                    s.balance.to_string(),
                    now
                ])?;
            }
        }
        tx.commit()
    }

    /// Snapshots of accounts that still exist, oldest first.
    // shortcut: a deleted account drops out of the whole history; keep its past instead
    // once accounts can be closed (balance goes to zero on the closing date).
    pub fn list_snapshots(&self) -> Result<Vec<Snapshot>> {
        let mut stmt = self.conn.prepare(
            "SELECT s.account_id, s.date, s.currency, s.balance
             FROM balance_snapshots s JOIN accounts a ON a.id = s.account_id
             LEFT JOIN account_prefs p ON p.account_id = a.id AND p.deleted_at IS NULL
             WHERE s.deleted_at IS NULL AND a.deleted_at IS NULL AND COALESCE(p.hidden, 0) = 0
             ORDER BY s.date",
        )?;
        stmt.query_map([], |row| {
            Ok(Snapshot {
                account_id: parse(row, 0, Uuid::parse_str)?,
                date: parse(row, 1, NaiveDate::from_str)?,
                currency: row.get(2)?,
                balance: parse(row, 3, Decimal::from_str)?,
            })
        })?
        .collect()
    }

    /// Makes `holdings` the full current position of `accounts`: anything else they held
    /// before (sold, matured) is tombstoned.
    pub fn replace_holdings(&mut self, accounts: &[Uuid], holdings: &[Holding]) -> Result<()> {
        let tx = self.conn.transaction()?;
        let now = now_ms();
        for a in accounts {
            tx.execute(
                "UPDATE holdings SET deleted_at = ?2, updated_at = ?2 WHERE account_id = ?1 AND deleted_at IS NULL",
                params![a.to_string(), now],
            )?;
        }
        let opt = |d: Option<Decimal>| d.map(|d| d.to_string());
        for h in holdings {
            tx.execute(
                "INSERT INTO holdings (id, account_id, name, code, class, quantity, value, cost, currency, due_date, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(id) DO UPDATE SET account_id = excluded.account_id, name = excluded.name,
                    code = excluded.code, class = excluded.class, quantity = excluded.quantity,
                    value = excluded.value, cost = excluded.cost, currency = excluded.currency,
                    due_date = excluded.due_date, updated_at = excluded.updated_at, deleted_at = NULL",
                params![
                    h.id.to_string(),
                    h.account_id.to_string(),
                    h.name,
                    h.code,
                    h.class.as_str(),
                    opt(h.quantity),
                    h.value.to_string(),
                    opt(h.cost),
                    h.currency,
                    h.due_date.map(|d| d.to_string()),
                    now
                ],
            )?;
        }
        tx.commit()
    }

    /// Adds trades from a B3 statement; ones already stored are left alone. Returns how
    /// many were new.
    pub fn import_trades(&mut self, trades: &[Trade]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let mut added = 0;
        {
            let mut stmt = tx.prepare(
                "INSERT OR IGNORE INTO trades
                    (id, account_id, date, kind, ticker, broker, quantity, signed_qty, price, value, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )?;
            let now = now_ms();
            for t in trades {
                added += stmt.execute(params![
                    t.id.to_string(),
                    t.account_id.to_string(),
                    t.date.to_string(),
                    t.kind.as_str(),
                    t.ticker,
                    t.broker,
                    t.quantity.to_string(),
                    t.signed_qty.to_string(),
                    t.price.map(|d| d.to_string()),
                    t.value.map(|d| d.to_string()),
                    now
                ])?;
            }
        }
        tx.commit()?;
        Ok(added)
    }

    /// Adds brokerage notes; ones already stored are left alone, and one that was removed
    /// comes back. Returns how many were new.
    pub fn import_notes(&mut self, notes: &[BrokerNote]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let mut added = 0;
        let now = now_ms();
        for n in notes {
            added += tx.execute(
                "INSERT INTO broker_notes
                    (id, account_id, date, fees, withheld, net, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(id) DO UPDATE SET
                    deleted_at = NULL, updated_at = excluded.updated_at
                 WHERE broker_notes.deleted_at IS NOT NULL",
                params![
                    n.id().to_string(),
                    n.account_id.to_string(),
                    n.date.to_string(),
                    n.fees.to_string(),
                    n.withheld.to_string(),
                    n.net.to_string(),
                    now
                ],
            )?;
        }
        tx.commit()?;
        Ok(added)
    }

    pub fn delete_note(&self, id: Uuid) -> Result<()> {
        self.conn.execute(
            "UPDATE broker_notes SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1",
            params![id.to_string(), now_ms()],
        )?;
        Ok(())
    }

    /// The brokerage notes of accounts that still exist, oldest first.
    pub fn list_notes(&self) -> Result<Vec<BrokerNote>> {
        let mut stmt = self.conn.prepare(
            "SELECT n.account_id, n.date, n.fees, n.withheld, n.net
             FROM broker_notes n JOIN accounts a ON a.id = n.account_id
             WHERE n.deleted_at IS NULL AND a.deleted_at IS NULL ORDER BY n.date",
        )?;
        stmt.query_map([], |row| {
            Ok(BrokerNote {
                account_id: parse(row, 0, Uuid::parse_str)?,
                date: parse(row, 1, NaiveDate::from_str)?,
                fees: parse(row, 2, Decimal::from_str)?,
                withheld: parse(row, 3, Decimal::from_str)?,
                net: parse(row, 4, Decimal::from_str)?,
            })
        })?
        .collect()
    }

    /// Every trade of accounts that still exist, oldest first, plus the worthless expiry of
    /// each option left open past its date (worked out, never stored: an older statement
    /// imported later may show it was closed).
    /// Days with a brokerage note have its fees in the trades' values and one `Withheld`
    /// entry with the tax it says was withheld.
    pub fn list_trades(&self) -> Result<Vec<Trade>> {
        // UTC is at most a few hours ahead of Brazil: an option expires here after its close.
        let today = NaiveDate::from_num_days_from_ce_opt(719_163 + (now_ms() / 86_400_000) as i32)
            .unwrap_or_default();
        let mut trades = self.stored_trades()?;
        trades.extend(jabuti_core::b3::option_expiries(&trades, today));
        jabuti_core::b3::apply_notes(&mut trades, &self.list_notes()?);
        trades.sort_by_key(|t| t.date);
        Ok(trades)
    }

    fn stored_trades(&self) -> Result<Vec<Trade>> {
        let mut stmt = self.conn.prepare(
            "SELECT t.id, t.account_id, t.date, t.kind, t.ticker, t.broker, t.quantity, t.signed_qty, t.price, t.value
             FROM trades t JOIN accounts a ON a.id = t.account_id
             WHERE t.deleted_at IS NULL AND a.deleted_at IS NULL
             ORDER BY t.date",
        )?;
        let opt_dec = |row: &Row, i| -> Result<Option<Decimal>> {
            match row.get::<_, Option<String>>(i)? {
                Some(_) => Ok(Some(parse(row, i, Decimal::from_str)?)),
                None => Ok(None),
            }
        };
        stmt.query_map([], |row| {
            Ok(Trade {
                id: parse(row, 0, Uuid::parse_str)?,
                account_id: parse(row, 1, Uuid::parse_str)?,
                date: parse(row, 2, NaiveDate::from_str)?,
                kind: parse(row, 3, TradeKind::from_str)?,
                ticker: row.get(4)?,
                broker: row.get(5)?,
                quantity: parse(row, 6, Decimal::from_str)?,
                signed_qty: parse(row, 7, Decimal::from_str)?,
                price: opt_dec(row, 8)?,
                value: opt_dec(row, 9)?,
            })
        })?
        .collect()
    }

    /// Keeps the latest close per code (an older file never overwrites a newer price).
    pub fn upsert_quotes(&mut self, quotes: &[Quote]) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO quotes (code, date, close, class, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(code) DO UPDATE SET date = excluded.date, close = excluded.close,
                    class = excluded.class, updated_at = excluded.updated_at
                 WHERE excluded.date >= quotes.date",
            )?;
            let now = now_ms();
            for q in quotes {
                stmt.execute(params![
                    q.code,
                    q.date.to_string(),
                    q.close.to_string(),
                    q.class.as_str(),
                    now
                ])?;
            }
        }
        tx.commit()
    }

    /// A whole day of closes (one exchange file), kept to value portfolios in the past.
    pub fn add_price_history(&mut self, quotes: &[Quote]) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT OR REPLACE INTO price_history (code, date, close, class, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for q in quotes {
                stmt.execute(params![
                    q.code,
                    q.date.to_string(),
                    q.close.to_string(),
                    q.class.as_str(),
                    now_ms()
                ])?;
            }
        }
        tx.commit()
    }

    /// Days that have a price file stored.
    pub fn price_history_days(&self) -> Result<Vec<NaiveDate>> {
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT date FROM price_history ORDER BY date")?;
        stmt.query_map([], |row| parse(row, 0, NaiveDate::from_str))?
            .collect()
    }

    /// Past closes of tickers that appear in some trade (plus `extra`, e.g. a
    /// benchmark), oldest first.
    pub fn traded_price_history(&self, extra: &str) -> Result<Vec<Quote>> {
        let mut stmt = self.conn.prepare(
            "SELECT code, date, close, class FROM price_history
             WHERE code IN (SELECT DISTINCT ticker FROM trades WHERE deleted_at IS NULL) OR code = ?1
             ORDER BY date",
        )?;
        stmt.query_map([extra], |row| {
            Ok(Quote {
                code: row.get(0)?,
                date: parse(row, 1, NaiveDate::from_str)?,
                close: parse(row, 2, Decimal::from_str)?,
                class: parse(row, 3, AssetClass::from_str)?,
            })
        })?
        .collect()
    }

    /// Daily rates of a series (e.g. "cdi", percent per day), stored as fetched.
    pub fn add_rates(&mut self, series: &str, rates: &[(NaiveDate, Decimal)]) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT OR REPLACE INTO rates (series, date, value, updated_at) VALUES (?1, ?2, ?3, ?4)",
            )?;
            for (d, v) in rates {
                stmt.execute(params![series, d.to_string(), v.to_string(), now_ms()])?;
            }
        }
        tx.commit()
    }

    /// Oldest first.
    pub fn rates(&self, series: &str) -> Result<Vec<(NaiveDate, Decimal)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT date, value FROM rates WHERE series = ?1 ORDER BY date")?;
        stmt.query_map([series], |row| {
            Ok((
                parse(row, 0, NaiveDate::from_str)?,
                parse(row, 1, Decimal::from_str)?,
            ))
        })?
        .collect()
    }

    /// Every close kept (month-ends and the latest file), plus the Ibovespa proxy's history.
    pub fn prices(&self) -> Result<jabuti_core::returns::Prices> {
        Ok(jabuti_core::returns::Prices::new(
            self.traded_price_history(jabuti_core::returns::IBOV_PROXY)?
                .into_iter()
                .chain(self.list_quotes()?),
        ))
    }

    pub fn list_quotes(&self) -> Result<Vec<Quote>> {
        let mut stmt = self
            .conn
            .prepare("SELECT code, date, close, class FROM quotes")?;
        stmt.query_map([], |row| {
            Ok(Quote {
                code: row.get(0)?,
                date: parse(row, 1, NaiveDate::from_str)?,
                close: parse(row, 2, Decimal::from_str)?,
                class: parse(row, 3, AssetClass::from_str)?,
            })
        })?
        .collect()
    }

    /// Current holdings, largest first.
    pub fn list_holdings(&self) -> Result<Vec<Holding>> {
        let mut stmt = self.conn.prepare(
            "SELECT h.id, h.account_id, h.name, h.code, h.class, h.quantity, h.value, h.cost, h.currency, h.due_date
             FROM holdings h JOIN accounts a ON a.id = h.account_id
             WHERE h.deleted_at IS NULL AND a.deleted_at IS NULL",
        )?;
        let opt_dec = |row: &Row, i| -> Result<Option<Decimal>> {
            match row.get::<_, Option<String>>(i)? {
                Some(_) => Ok(Some(parse(row, i, Decimal::from_str)?)),
                None => Ok(None),
            }
        };
        let mut out: Vec<Holding> = stmt
            .query_map([], |row| {
                Ok(Holding {
                    id: parse(row, 0, Uuid::parse_str)?,
                    account_id: parse(row, 1, Uuid::parse_str)?,
                    name: row.get(2)?,
                    code: row.get(3)?,
                    class: parse(row, 4, AssetClass::from_str)?,
                    quantity: opt_dec(row, 5)?,
                    value: parse(row, 6, Decimal::from_str)?,
                    cost: opt_dec(row, 7)?,
                    currency: row.get(8)?,
                    due_date: match row.get::<_, Option<String>>(9)? {
                        Some(_) => Some(parse(row, 9, NaiveDate::from_str)?),
                        None => None,
                    },
                })
            })?
            .collect::<Result<_>>()?;
        out.sort_by_key(|h| std::cmp::Reverse(h.value));
        Ok(out)
    }

    /// Keeps the latest bill per card.
    /// Stores every bill in the history and keeps the newest per card as the current one.
    pub fn upsert_bills(&self, bills: &[CardBill]) -> Result<()> {
        for b in bills {
            let row = params![
                b.account_id.to_string(),
                b.due_date.to_string(),
                b.total.to_string(),
                b.minimum.map(|m| m.to_string()),
                now_ms()
            ];
            self.conn.execute(
                "INSERT INTO card_bills (account_id, due_date, total, minimum, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(account_id) DO UPDATE SET due_date = excluded.due_date,
                    total = excluded.total, minimum = excluded.minimum,
                    updated_at = excluded.updated_at, deleted_at = NULL
                 WHERE excluded.due_date >= card_bills.due_date OR card_bills.deleted_at IS NOT NULL",
                row,
            )?;
            self.conn.execute(
                "INSERT INTO bill_history (account_id, due_date, total, minimum, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(account_id, due_date) DO UPDATE SET total = excluded.total,
                    minimum = excluded.minimum, updated_at = excluded.updated_at, deleted_at = NULL",
                row,
            )?;
        }
        Ok(())
    }

    /// Every stored bill of live cards, oldest first.
    pub fn bill_history(&self) -> Result<Vec<CardBill>> {
        let mut stmt = self.conn.prepare(
            "SELECT b.account_id, b.due_date, b.total, b.minimum
             FROM bill_history b JOIN accounts a ON a.id = b.account_id
             WHERE b.deleted_at IS NULL AND a.deleted_at IS NULL ORDER BY b.due_date",
        )?;
        stmt.query_map([], bill_from_row)?.collect()
    }

    pub fn list_bills(&self) -> Result<Vec<CardBill>> {
        let mut stmt = self.conn.prepare(
            "SELECT b.account_id, b.due_date, b.total, b.minimum
             FROM card_bills b JOIN accounts a ON a.id = b.account_id
             WHERE b.deleted_at IS NULL AND a.deleted_at IS NULL",
        )?;
        stmt.query_map([], bill_from_row)?.collect()
    }

    pub fn list_budgets(&self) -> Result<Vec<Budget>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, category_id, currency, amount FROM budgets WHERE deleted_at IS NULL",
        )?;
        stmt.query_map([], |row| {
            Ok(Budget {
                id: parse(row, 0, Uuid::parse_str)?,
                category_id: parse(row, 1, Uuid::parse_str)?,
                currency: row.get(2)?,
                amount: parse(row, 3, Decimal::from_str)?,
            })
        })?
        .collect()
    }

    /// Creates or replaces the monthly limit of a category (revives a deleted one).
    pub fn set_budget(&self, b: &Budget) -> Result<()> {
        self.conn.execute(
            "INSERT INTO budgets (id, category_id, currency, amount, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
                amount = excluded.amount, updated_at = excluded.updated_at, deleted_at = NULL",
            params![
                b.id.to_string(),
                b.category_id.to_string(),
                b.currency,
                b.amount.to_string(),
                now_ms()
            ],
        )?;
        Ok(())
    }

    /// The target mix for a view (`""` = everyone), in the order it was saved.
    pub fn targets(&self, owner: &str) -> Result<Vec<jabuti_core::plan::Target>> {
        let mut stmt = self.conn.prepare(
            "SELECT ticker, weight FROM targets WHERE owner = ?1 AND deleted_at IS NULL
             ORDER BY CAST(weight AS REAL) DESC, ticker",
        )?;
        stmt.query_map([owner], |r| {
            Ok(jabuti_core::plan::Target {
                ticker: r.get(0)?,
                weight: parse(r, 1, Decimal::from_str)?,
            })
        })?
        .collect()
    }

    /// Replaces a view's target mix; removed tickers become tombstones so the phone drops them.
    pub fn set_targets(
        &mut self,
        owner: &str,
        targets: &[jabuti_core::plan::Target],
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        let now = now_ms();
        tx.execute(
            "UPDATE targets SET deleted_at = ?2, updated_at = ?2 WHERE owner = ?1 AND deleted_at IS NULL",
            params![owner, now],
        )?;
        for t in targets {
            tx.execute(
                "INSERT INTO targets (owner, ticker, weight, updated_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(owner, ticker) DO UPDATE SET
                    weight = excluded.weight, updated_at = excluded.updated_at, deleted_at = NULL",
                params![owner, t.ticker, t.weight.to_string(), now],
            )?;
        }
        tx.commit()
    }

    pub fn list_goals(&self) -> Result<Vec<Goal>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, currency, target, months, due, accounts, saved FROM goals
             WHERE deleted_at IS NULL ORDER BY name",
        )?;
        stmt.query_map([], |row| {
            let opt = |idx: usize| -> Result<Option<String>> { row.get(idx) };
            Ok(Goal {
                id: parse(row, 0, Uuid::parse_str)?,
                name: row.get(1)?,
                currency: row.get(2)?,
                target: opt(3)?.and_then(|t| Decimal::from_str(&t).ok()),
                months: row.get(4)?,
                due: opt(5)?.and_then(|d| d.parse().ok()),
                accounts: parse(row, 6, |s: &str| {
                    s.split(',')
                        .filter(|id| !id.is_empty())
                        .map(Uuid::parse_str)
                        .collect::<std::result::Result<Vec<_>, _>>()
                })?,
                saved: parse(row, 7, Decimal::from_str)?,
            })
        })?
        .collect()
    }

    /// Creates or replaces a goal (revives a deleted one).
    pub fn set_goal(&self, g: &Goal) -> Result<()> {
        let accounts: Vec<String> = g.accounts.iter().map(Uuid::to_string).collect();
        self.conn.execute(
            "INSERT INTO goals (id, name, currency, target, months, due, accounts, saved, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name, currency = excluded.currency, target = excluded.target,
                months = excluded.months, due = excluded.due, accounts = excluded.accounts,
                saved = excluded.saved, updated_at = excluded.updated_at, deleted_at = NULL",
            params![
                g.id.to_string(),
                g.name,
                g.currency,
                g.target.map(|t| t.to_string()),
                g.months,
                g.due.map(|d| d.to_string()),
                accounts.join(","),
                g.saved.to_string(),
                now_ms()
            ],
        )?;
        Ok(())
    }

    /// Every loan with its extra payments.
    pub fn list_loans(&self) -> Result<Vec<Loan>> {
        let mut extras: HashMap<Uuid, Vec<Extra>> = HashMap::new();
        let mut stmt = self.conn.prepare(
            "SELECT loan_id, id, date, amount, effect FROM loan_extras
             WHERE deleted_at IS NULL ORDER BY date, id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                parse(row, 0, Uuid::parse_str)?,
                Extra {
                    id: parse(row, 1, Uuid::parse_str)?,
                    date: parse(row, 2, NaiveDate::from_str)?,
                    amount: parse(row, 3, Decimal::from_str)?,
                    effect: parse(row, 4, |s: &str| {
                        Effect::parse(s).ok_or_else(|| format!("unknown extra payment effect {s}"))
                    })?,
                },
            ))
        })?;
        for row in rows {
            let (loan, extra) = row?;
            extras.entry(loan).or_default().push(extra);
        }
        let mut stmt = self.conn.prepare(
            "SELECT id, name, owner, currency, principal, monthly_rate, months, first_due, system,
                    unpaid_from
             FROM loans WHERE deleted_at IS NULL ORDER BY first_due, name",
        )?;
        stmt.query_map([], |row| {
            let id = parse(row, 0, Uuid::parse_str)?;
            Ok(Loan {
                extras: extras.remove(&id).unwrap_or_default(),
                id,
                name: row.get(1)?,
                owner: row.get(2)?,
                currency: row.get(3)?,
                principal: parse(row, 4, Decimal::from_str)?,
                monthly_rate: parse(row, 5, Decimal::from_str)?,
                months: row.get(6)?,
                first_due: parse(row, 7, |s: &str| s.parse::<NaiveDate>())?,
                system: parse(row, 8, |s: &str| {
                    LoanSystem::parse(s).ok_or_else(|| format!("unknown loan system {s}"))
                })?,
                unpaid_from: row.get(9)?,
            })
        })?
        .collect()
    }

    /// Records an extra payment on a loan (or brings a removed one back).
    pub fn set_loan_extra(&self, loan: Uuid, e: &Extra) -> Result<()> {
        self.conn.execute(
            "INSERT INTO loan_extras (id, loan_id, date, amount, effect, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
                loan_id = excluded.loan_id, date = excluded.date, amount = excluded.amount,
                effect = excluded.effect, updated_at = excluded.updated_at, deleted_at = NULL",
            params![
                e.id.to_string(),
                loan.to_string(),
                e.date.to_string(),
                e.amount.to_string(),
                e.effect.as_str(),
                now_ms()
            ],
        )?;
        Ok(())
    }

    pub fn delete_loan_extra(&self, id: Uuid) -> Result<()> {
        self.conn.execute(
            "UPDATE loan_extras SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1",
            params![id.to_string(), now_ms()],
        )?;
        Ok(())
    }

    /// Marks a loan as behind from an installment on, or (`None`) up to date.
    pub fn set_loan_unpaid_from(&self, id: Uuid, number: Option<u32>) -> Result<()> {
        self.conn.execute(
            "UPDATE loans SET unpaid_from = ?2, updated_at = ?3 WHERE id = ?1",
            params![id.to_string(), number, now_ms()],
        )?;
        Ok(())
    }

    /// Creates or replaces a loan (revives a deleted one). Its extra payments and whether
    /// it's behind are kept apart: see `set_loan_extra` and `set_loan_unpaid_from`.
    pub fn set_loan(&self, l: &Loan) -> Result<()> {
        self.conn.execute(
            "INSERT INTO loans (id, name, owner, currency, principal, monthly_rate, months,
                                first_due, system, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name, owner = excluded.owner, currency = excluded.currency,
                principal = excluded.principal, monthly_rate = excluded.monthly_rate,
                months = excluded.months, first_due = excluded.first_due,
                system = excluded.system, updated_at = excluded.updated_at, deleted_at = NULL",
            params![
                l.id.to_string(),
                l.name,
                l.owner,
                l.currency,
                l.principal.to_string(),
                l.monthly_rate.to_string(),
                l.months,
                l.first_due.to_string(),
                l.system.as_str(),
                now_ms()
            ],
        )?;
        Ok(())
    }

    /// The (account, year, month) of every DARF marked as paid.
    pub fn paid_darfs(&self) -> Result<Vec<(Uuid, i32, u32)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT account_id, month FROM darf_payments WHERE deleted_at IS NULL")?;
        stmt.query_map([], |row| {
            let (year, month) = parse(row, 1, |s: &str| {
                let (y, m) = s.split_once('-').ok_or("not a month")?;
                Ok::<_, String>((
                    y.parse::<i32>().map_err(|e| e.to_string())?,
                    m.parse::<u32>().map_err(|e| e.to_string())?,
                ))
            })?;
            Ok((parse(row, 0, Uuid::parse_str)?, year, month))
        })?
        .collect()
    }

    pub fn set_darf_paid(&self, account_id: Uuid, year: i32, month: u32, paid: bool) -> Result<()> {
        let deleted = (!paid).then(now_ms);
        self.conn.execute(
            "INSERT INTO darf_payments (account_id, month, updated_at, deleted_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(account_id, month) DO UPDATE SET
                updated_at = excluded.updated_at, deleted_at = excluded.deleted_at",
            params![
                account_id.to_string(),
                format!("{year:04}-{month:02}"),
                now_ms(),
                deleted
            ],
        )?;
        Ok(())
    }

    pub fn delete_loan(&self, id: Uuid) -> Result<()> {
        self.conn.execute(
            "UPDATE loans SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1",
            params![id.to_string(), now_ms()],
        )?;
        Ok(())
    }

    pub fn delete_goal(&self, id: Uuid) -> Result<()> {
        self.conn.execute(
            "UPDATE goals SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1",
            params![id.to_string(), now_ms()],
        )?;
        Ok(())
    }

    pub fn delete_budget(&self, id: Uuid) -> Result<()> {
        self.conn.execute(
            "UPDATE budgets SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1",
            params![id.to_string(), now_ms()],
        )?;
        Ok(())
    }

    pub fn list_tag_budgets(&self) -> Result<Vec<TagBudget>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tag, currency, amount, whole FROM tag_budgets WHERE deleted_at IS NULL",
        )?;
        stmt.query_map([], |row| {
            Ok(TagBudget {
                id: parse(row, 0, Uuid::parse_str)?,
                tag: row.get(1)?,
                currency: row.get(2)?,
                amount: parse(row, 3, Decimal::from_str)?,
                whole: row.get(4)?,
            })
        })?
        .collect()
    }

    /// Creates or replaces the limit of a tag (revives a deleted one).
    pub fn set_tag_budget(&self, b: &TagBudget) -> Result<()> {
        self.conn.execute(
            "INSERT INTO tag_budgets (id, tag, currency, amount, whole, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
                amount = excluded.amount, whole = excluded.whole,
                updated_at = excluded.updated_at, deleted_at = NULL",
            params![
                b.id.to_string(),
                b.tag,
                b.currency,
                b.amount.to_string(),
                b.whole,
                now_ms()
            ],
        )?;
        Ok(())
    }

    pub fn delete_tag_budget(&self, id: Uuid) -> Result<()> {
        self.conn.execute(
            "UPDATE tag_budgets SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1",
            params![id.to_string(), now_ms()],
        )?;
        Ok(())
    }

    /// Manual categorization; `None` clears it.
    pub fn set_category(&self, transaction_id: Uuid, category_id: Option<Uuid>) -> Result<()> {
        self.conn.execute(
            "UPDATE transactions SET category_id = ?2, category_source = 'manual', updated_at = ?3
             WHERE id = ?1",
            params![
                transaction_id.to_string(),
                category_id.map(|c| c.to_string()),
                now_ms()
            ],
        )?;
        Ok(())
    }

    pub fn upsert_connection(&self, c: &BankConnection) -> Result<()> {
        upsert_connection(&self.conn, c)
    }

    /// The app's note on what a connection brought in (see the `link` column).
    pub fn connection_link(&self, id: Uuid) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT link FROM bank_connections WHERE id = ?1",
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()
            .map(Option::flatten)
    }

    /// Saves the link only when it changed, so an unchanged bank sends nothing to other devices.
    pub fn set_connection_link(&self, id: Uuid, link: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE bank_connections SET link = ?2, updated_at = ?3 WHERE id = ?1 AND link IS NOT ?2",
            params![id.to_string(), link, now_ms()],
        )?;
        Ok(())
    }

    /// Tombstones a bank connection (its accounts go with `delete_accounts`).
    pub fn delete_connection(&self, id: Uuid) -> Result<()> {
        self.conn.execute(
            "UPDATE bank_connections SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1 AND deleted_at IS NULL",
            params![id.to_string(), now_ms()],
        )?;
        Ok(())
    }

    pub fn list_connections(&self) -> Result<Vec<BankConnection>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, owner, provider, item_id, institution, status, consent_expires_at,
                    last_synced_at, last_error
             FROM bank_connections WHERE deleted_at IS NULL ORDER BY owner, institution",
        )?;
        stmt.query_map([], connection_from_row)?.collect()
    }

    pub fn record_sync_error(&self, connection_id: Uuid, error: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE bank_connections SET last_error = ?2, updated_at = ?3 WHERE id = ?1",
            params![connection_id.to_string(), error, now_ms()],
        )?;
        Ok(())
    }

    /// Writes one fetched sync atomically: the connection, its accounts and transactions.
    ///
    /// Pending transactions of these accounts dated on/after `since` are tombstoned first, then
    /// every fetched transaction is upserted (reviving the ones still returned). A pending
    /// purchase whose id changes when it settles therefore never shows up twice.
    pub fn apply_sync(
        &mut self,
        connection: &BankConnection,
        accounts: &[Account],
        transactions: &[Transaction],
        since: Option<NaiveDate>,
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        upsert_connection(&tx, connection)?;
        let now = now_ms();
        for a in accounts {
            upsert_account(&tx, a)?;
            assign_owner(&tx, [a.id], &connection.owner)?;
            let from = since.map_or_else(|| "0000-01-01".to_owned(), |d| d.to_string());
            tx.execute(
                "UPDATE transactions SET deleted_at = ?3, updated_at = ?3
                 WHERE account_id = ?1 AND pending = 1 AND date >= ?2 AND deleted_at IS NULL",
                params![a.id.to_string(), from, now],
            )?;
        }
        for t in transactions {
            upsert_transaction(&tx, t)?;
        }
        categorize_uncategorized(&tx)?;
        tx.commit()
    }
}

fn list_rules(c: &Connection) -> Result<Vec<Rule>> {
    let mut stmt = c.prepare(
        "SELECT id, pattern, category_id FROM rules WHERE deleted_at IS NULL ORDER BY pattern",
    )?;
    stmt.query_map([], |row| {
        Ok(Rule {
            id: parse(row, 0, Uuid::parse_str)?,
            pattern: row.get(1)?,
            category_id: parse(row, 2, Uuid::parse_str)?,
        })
    })?
    .collect()
}

fn insert_rule(c: &Connection, r: &Rule) -> Result<()> {
    c.execute(
        "INSERT INTO rules (id, pattern, category_id, updated_at) VALUES (?1, ?2, ?3, ?4)",
        params![
            r.id.to_string(),
            r.pattern,
            r.category_id.to_string(),
            now_ms()
        ],
    )?;
    Ok(())
}

/// Runs the rules over uncategorized transactions; returns how many got a category.
/// Marker for "shared" in account_prefs.owner (NULL means "not decided yet").
const SHARED: &str = "(shared)";

/// The person who connected the bank owns its accounts, unless someone already decided.
fn assign_owner(c: &Connection, ids: impl IntoIterator<Item = Uuid>, owner: &str) -> Result<()> {
    for id in ids {
        c.execute(
            "INSERT INTO account_prefs (account_id, owner, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(account_id) DO UPDATE SET owner = COALESCE(account_prefs.owner, excluded.owner)",
            params![id.to_string(), owner, now_ms()],
        )?;
    }
    Ok(())
}

/// Transactions whose category `rule` would decide once added (it is the longest matching rule)
/// and that would change; excludes manual choices and household transfers. Writes when `write`.
fn refile_for(c: &Connection, rule: &Rule, write: bool) -> Result<usize> {
    let mut rules = list_rules(c)?;
    rules.push(rule.clone());
    let rows: Vec<(String, String, Option<String>)> = c
        .prepare(
            "SELECT id, description, category_id FROM transactions
             WHERE deleted_at IS NULL AND category_source IS NOT 'manual'
               AND category_source IS NOT 'transfer'",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<Result<_>>()?;
    let target = rule.category_id.to_string();
    let only = std::slice::from_ref(rule);
    let mut n = 0;
    for (id, description, current) in rows {
        let wins = categorize(&description, only).is_some()
            && categorize(&description, &rules) == Some(rule.category_id);
        if wins && current.as_deref() != Some(target.as_str()) {
            n += 1;
            if write {
                c.execute(
                    "UPDATE transactions SET category_id = ?2, category_source = 'rule', updated_at = ?3
                     WHERE id = ?1",
                    params![id, target, now_ms()],
                )?;
            }
        }
    }
    Ok(n)
}

/// One-time cleanup: tombstones the retired PIX/TED rules and un-files the transfers they made,
/// so the next pass can use the bank's category. Rows set by hand never reach here (the
/// source column did not exist before, and the rules only ever filed into Transfers).
fn retire_generic_transfer_rules(c: &Connection) -> Result<()> {
    let now = now_ms();
    for p in RETIRED_RULES {
        c.execute(
            "UPDATE rules SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1 AND deleted_at IS NULL",
            params![jabuti_core::stable_id(&format!("default:rule:{p}")).to_string(), now],
        )?;
    }
    let transfers = jabuti_core::stable_id("default:category:transfers").to_string();
    let retired: Vec<Rule> = RETIRED_RULES
        .iter()
        .map(|p| Rule {
            id: Uuid::nil(),
            pattern: (*p).into(),
            category_id: Uuid::nil(),
        })
        .collect();
    let rows: Vec<(String, String)> = c
        .prepare("SELECT id, description FROM transactions WHERE category_id = ?1 AND deleted_at IS NULL")?
        .query_map([&transfers], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_>>()?;
    for (id, description) in rows {
        if categorize(&description, &retired).is_some() {
            c.execute(
                "UPDATE transactions SET category_id = NULL, updated_at = ?2 WHERE id = ?1",
                params![id, now],
            )?;
        }
    }
    Ok(())
}

/// Files money moving between the household's own accounts as a transfer, so it is neither
/// spending nor income: a PIX to a household document, or (for imports without documents) an
/// exact opposite amount on another account within 3 days with no other candidate.
fn link_transfers(c: &Connection) -> Result<()> {
    let transfers = jabuti_core::stable_id("default:category:transfers").to_string();
    let live: bool = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM categories WHERE id = ?1 AND deleted_at IS NULL)",
        [&transfers],
        |r| r.get(0),
    )?;
    if !live {
        return Ok(());
    }
    let now = now_ms();
    // Salary moved by portability arrives from the person's own document, but it is income:
    // the account it left is the employer's, not one of theirs.
    let salary = jabuti_core::stable_id("default:category:salary");
    let salary_rules: Vec<Rule> = list_rules(c)?
        .into_iter()
        .filter(|r| r.category_id == salary)
        .collect();
    let unfiled: Vec<(String, String)> = c
        .prepare(
            "SELECT id, description FROM transactions
             WHERE deleted_at IS NULL AND category_source IS NOT 'manual'
               AND (category_id IS NULL OR category_source = 'transfer')
               AND EXISTS(SELECT 1 FROM categories WHERE id = ?1 AND deleted_at IS NULL)",
        )?
        .query_map([salary.to_string()], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_>>()?;
    for (id, description) in unfiled {
        if categorize(&description, &salary_rules).is_some() {
            c.execute(
                "UPDATE transactions SET category_id = ?2, category_source = 'rule', updated_at = ?3
                 WHERE id = ?1",
                params![id, salary.to_string(), now],
            )?;
        }
    }
    c.execute(
        "UPDATE transactions SET category_id = ?1, category_source = 'transfer', updated_at = ?2
         WHERE deleted_at IS NULL AND category_source IS NOT 'manual' AND category_id IS NOT ?1
           AND category_id IS NOT ?3
           AND counterpart IN (SELECT document FROM own_documents WHERE deleted_at IS NULL)",
        params![transfers, now, salary.to_string()],
    )?;

    let rows: Vec<(String, String, NaiveDate, Decimal)> = c
        .prepare(
            "SELECT id, account_id, date, amount FROM transactions
             WHERE category_id IS NULL AND deleted_at IS NULL AND category_source IS NOT 'manual'",
        )?
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                parse(row, 2, NaiveDate::from_str)?,
                parse(row, 3, Decimal::from_str)?,
            ))
        })?
        .collect::<Result<_>>()?;
    let matches = |a: &(String, String, NaiveDate, Decimal),
                   b: &(String, String, NaiveDate, Decimal)| {
        a.1 != b.1 && a.3 == -b.3 && (a.2 - b.2).num_days().abs() <= 3
    };
    for out in rows.iter().filter(|r| r.3 < Decimal::ZERO) {
        let mut ins = rows.iter().filter(|r| matches(out, r));
        let (Some(inc), None) = (ins.next(), ins.next()) else {
            continue;
        };
        if rows.iter().filter(|r| matches(inc, r)).count() != 1 {
            continue; // two outflows could explain this inflow: leave it for a person
        }
        for id in [&out.0, &inc.0] {
            c.execute(
                "UPDATE transactions SET category_id = ?2, category_source = 'transfer', updated_at = ?3
                 WHERE id = ?1",
                params![id, transfers, now],
            )?;
        }
    }
    Ok(())
}

/// Fills uncategorized rows: household transfers first, then a keyword rule, else the source's
/// own category.
fn categorize_uncategorized(c: &Connection) -> Result<usize> {
    link_transfers(c)?;
    let rules = list_rules(c)?;
    let live: HashSet<String> = c
        .prepare("SELECT id FROM categories WHERE deleted_at IS NULL")?
        .query_map([], |row| row.get(0))?
        .collect::<Result<_>>()?;
    let mut stmt = c.prepare(
        "SELECT id, description, provider_category FROM transactions
         WHERE category_id IS NULL AND deleted_at IS NULL AND category_source IS NOT 'manual'",
    )?;
    let pending: Vec<(String, String, Option<String>)> = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<Result<_>>()?;
    let now = now_ms();
    let mut n = 0;
    for (id, description, provider) in pending {
        let from_provider = || {
            provider
                .as_deref()
                .and_then(from_pluggy)
                .map(|slug| jabuti_core::stable_id(&format!("default:category:{slug}")))
                .filter(|id| live.contains(&id.to_string()))
        };
        let found = categorize(&description, &rules)
            .map(|c| (c, "rule"))
            .or_else(|| from_provider().map(|c| (c, "provider")));
        if let Some((category, source)) = found {
            c.execute(
                "UPDATE transactions SET category_id = ?2, category_source = ?3, updated_at = ?4 WHERE id = ?1",
                params![id, category.to_string(), source, now],
            )?;
            n += 1;
        }
    }
    Ok(n)
}

fn upsert_account(c: &Connection, a: &Account) -> Result<()> {
    c.execute(
        // A write that doesn't know the limit (an import, an older bank answer) keeps it.
        "INSERT INTO accounts (id, name, institution, kind, currency, balance, updated_at, credit_limit)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(id) DO UPDATE SET
            name = excluded.name, institution = excluded.institution, kind = excluded.kind,
            currency = excluded.currency, balance = excluded.balance,
            updated_at = excluded.updated_at, deleted_at = NULL,
            credit_limit = COALESCE(excluded.credit_limit, credit_limit)",
        params![
            a.id.to_string(),
            a.name,
            a.institution,
            a.kind.as_str(),
            a.currency,
            a.balance.to_string(),
            now_ms(),
            a.credit_limit.map(|l| l.to_string()),
        ],
    )?;
    Ok(())
}

fn upsert_transaction(c: &Connection, t: &Transaction) -> Result<()> {
    c.execute(
        "INSERT INTO transactions
            (id, account_id, date, description, amount, currency, pending, category_id,
             provider_category, counterpart, installment, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
         ON CONFLICT(id) DO UPDATE SET
            account_id = excluded.account_id, date = excluded.date,
            description = excluded.description, amount = excluded.amount,
            currency = excluded.currency, pending = excluded.pending,
            category_id = COALESCE(transactions.category_id, excluded.category_id),
            provider_category = excluded.provider_category, counterpart = excluded.counterpart,
            installment = excluded.installment,
            updated_at = excluded.updated_at, deleted_at = NULL",
        params![
            t.id.to_string(),
            t.account_id.to_string(),
            t.date.to_string(),
            t.description,
            t.amount.to_string(),
            t.currency,
            t.pending,
            t.category_id.map(|c| c.to_string()),
            t.provider_category,
            t.counterpart,
            t.installment,
            now_ms(),
        ],
    )?;
    Ok(())
}

fn upsert_connection(c: &Connection, b: &BankConnection) -> Result<()> {
    c.execute(
        "INSERT INTO bank_connections
            (id, owner, provider, item_id, institution, status, consent_expires_at,
             last_synced_at, last_error, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(id) DO UPDATE SET
            owner = excluded.owner, provider = excluded.provider, item_id = excluded.item_id,
            institution = excluded.institution, status = excluded.status,
            consent_expires_at = excluded.consent_expires_at,
            last_synced_at = excluded.last_synced_at, last_error = excluded.last_error,
            updated_at = excluded.updated_at, deleted_at = NULL",
        params![
            b.id.to_string(),
            b.owner,
            b.provider,
            b.item_id,
            b.institution,
            b.status,
            b.consent_expires_at,
            b.last_synced_at,
            b.last_error,
            now_ms(),
        ],
    )?;
    Ok(())
}

fn bill_from_row(row: &Row) -> Result<CardBill> {
    Ok(CardBill {
        account_id: parse(row, 0, Uuid::parse_str)?,
        due_date: parse(row, 1, NaiveDate::from_str)?,
        total: parse(row, 2, Decimal::from_str)?,
        minimum: match row.get::<_, Option<String>>(3)? {
            Some(_) => Some(parse(row, 3, Decimal::from_str)?),
            None => None,
        },
    })
}

fn account_from_row(row: &Row) -> Result<Account> {
    Ok(Account {
        id: parse(row, 0, Uuid::parse_str)?,
        name: row.get(1)?,
        institution: row.get(2)?,
        kind: parse(row, 3, AccountKind::from_str)?,
        currency: row.get(4)?,
        balance: parse(row, 5, Decimal::from_str)?,
        credit_limit: row
            .get::<_, Option<String>>(6)?
            .map(|l| Decimal::from_str(&l))
            .transpose()
            .map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    6,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })?,
    })
}

fn transaction_from_row(row: &Row) -> Result<Transaction> {
    Ok(Transaction {
        id: parse(row, 0, Uuid::parse_str)?,
        account_id: parse(row, 1, Uuid::parse_str)?,
        date: parse(row, 2, NaiveDate::from_str)?,
        description: row.get(3)?,
        amount: parse(row, 4, Decimal::from_str)?,
        currency: row.get(5)?,
        pending: row.get(6)?,
        category_id: row
            .get::<_, Option<String>>(7)?
            .map(|s| Uuid::parse_str(&s))
            .transpose()
            .map_err(|e| Error::FromSqlConversionFailure(7, Type::Text, e.into()))?,
        provider_category: row.get(8)?,
        counterpart: row.get(9)?,
        installment: row.get(10)?,
    })
}

fn connection_from_row(row: &Row) -> Result<BankConnection> {
    Ok(BankConnection {
        id: parse(row, 0, Uuid::parse_str)?,
        owner: row.get(1)?,
        provider: row.get(2)?,
        item_id: row.get(3)?,
        institution: row.get(4)?,
        status: row.get(5)?,
        consent_expires_at: row.get(6)?,
        last_synced_at: row.get(7)?,
        last_error: row.get(8)?,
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

    /// Moves everything `from` has that `to` lacks, the way the network protocol does.
    fn sync_one_way(from: &Store, to: &mut Store) -> usize {
        let (from_id, to_id) = (from.device_id().unwrap(), to.device_id().unwrap());
        let key = format!("pulled:{from_id}");
        let mut after: i64 = to.setting(&key).unwrap().map_or(0, |v| v.parse().unwrap());
        let mut changed = 0;
        loop {
            let batch = from.sync_changes(after, &to_id, 50).unwrap();
            if batch.up_to == after {
                break;
            }
            changed += to.sync_apply(&batch, &from_id).unwrap();
            after = batch.up_to;
        }
        to.set_setting(&key, &after.to_string()).unwrap();
        changed
    }

    #[test]
    fn a_connection_link_reaches_the_other_device_and_survives_bank_syncs() {
        let (mut mac, mut phone) = (
            Store::open_in_memory().unwrap(),
            Store::open_in_memory().unwrap(),
        );
        let c = connection();
        mac.upsert_connection(&c).unwrap();
        mac.set_connection_link(c.id, r#"{"keys":["k"]}"#).unwrap();
        mac.upsert_connection(&c).unwrap(); // the next bank sync rewrites the row
        sync_one_way(&mac, &mut phone);
        assert_eq!(
            phone.connection_link(c.id).unwrap().as_deref(),
            Some(r#"{"keys":["k"]}"#)
        );
        mac.set_connection_link(c.id, r#"{"keys":["k"]}"#).unwrap();
        assert_eq!(
            sync_one_way(&mac, &mut phone),
            0,
            "an unchanged link sends nothing"
        );
        phone.delete_connection(c.id).unwrap();
        sync_one_way(&phone, &mut mac);
        assert!(mac.list_connections().unwrap().is_empty());
    }

    #[test]
    fn two_devices_converge_and_the_later_edit_wins() {
        let (mut mac, mut phone) = (
            Store::open_in_memory().unwrap(),
            Store::open_in_memory().unwrap(),
        );
        let account = jabuti_core::demo::accounts().remove(0);
        mac.upsert_account(&account).unwrap();
        let tx = Transaction {
            id: new_id(),
            account_id: account.id,
            date: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            description: "Padaria".into(),
            amount: "-12.50".parse().unwrap(),
            currency: "BRL".into(),
            pending: false,
            category_id: None,
            provider_category: None,
            counterpart: None,
            installment: None,
        };
        mac.import_transactions(std::slice::from_ref(&tx)).unwrap();
        mac.add_rates("cdi", &[(tx.date, "0.05".parse().unwrap())])
            .unwrap();

        assert!(sync_one_way(&mac, &mut phone) > 0);
        assert_eq!(phone.list_accounts().unwrap()[0].name, account.name);
        assert_eq!(
            phone.recent_transactions(5).unwrap()[0].description,
            "Padaria"
        );
        assert_eq!(phone.rates("cdi").unwrap().len(), 1);

        // Edited on the phone, it goes back; the rows the phone got from the Mac do not.
        std::thread::sleep(std::time::Duration::from_millis(2));
        phone.set_note(tx.id, Some("café da manhã")).unwrap();
        let back = phone
            .sync_changes(0, &mac.device_id().unwrap(), 1000)
            .unwrap();
        assert_eq!(back.changes.len(), 1, "only the edit, no echo");
        sync_one_way(&phone, &mut mac);
        let note = |s: &Store| s.transaction_rows().unwrap()[0].note.clone();
        assert_eq!(note(&mac).as_deref(), Some("café da manhã"));

        // Both edit the same row: the later one wins on both sides.
        phone.set_note(tx.id, Some("antiga")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
        mac.set_note(tx.id, Some("nova")).unwrap();
        sync_one_way(&mac, &mut phone);
        sync_one_way(&phone, &mut mac);
        assert_eq!(note(&mac).as_deref(), Some("nova"));
        assert_eq!(note(&phone).as_deref(), Some("nova"));

        // Hard deletes (downloaded prices) follow too, and a second sync moves nothing.
        mac.clear_market_data().unwrap();
        sync_one_way(&mac, &mut phone);
        assert!(phone.rates("cdi").unwrap().is_empty());
        assert_eq!(sync_one_way(&mac, &mut phone), 0);
    }

    #[test]
    fn sync_ignores_unknown_tables_and_columns() {
        let mut store = Store::open_in_memory().unwrap();
        let mut row = std::collections::BTreeMap::new();
        row.insert("key".to_string(), serde_json::Value::from("device_id"));
        row.insert("value".to_string(), serde_json::Value::from("hijacked"));
        let mut account = std::collections::BTreeMap::new();
        account.insert("id".to_string(), serde_json::Value::from("x"));
        account.insert(
            "name = 'pwned', id".to_string(),
            serde_json::Value::from("y"),
        );
        let batch = Batch {
            changes: vec![
                Change {
                    table: "settings".into(),
                    key: r#"["device_id"]"#.into(),
                    row: Some(row),
                },
                Change {
                    table: "accounts".into(),
                    key: r#"["x"]"#.into(),
                    row: Some(account),
                },
            ],
            up_to: 2,
        };
        let id = store.device_id().unwrap();
        // The account row lacks required columns, so it fails cleanly or is skipped.
        let _ = store.sync_apply(&batch, "evil");
        assert_eq!(store.device_id().unwrap(), id);
        assert!(store.list_accounts().unwrap().is_empty());
    }

    #[test]
    fn trades_import_once_and_quotes_never_go_back_in_time() {
        use jabuti_core::b3::Quote;
        let mut store = Store::open_in_memory().unwrap();
        let a = demo::accounts().remove(0);
        store.upsert_account(&a).unwrap();
        let trade = Trade {
            id: new_id(),
            account_id: a.id,
            date: NaiveDate::from_ymd_opt(2025, 3, 10).unwrap(),
            kind: TradeKind::Buy,
            ticker: "PETR4".into(),
            broker: "XP".into(),
            quantity: Decimal::from(100),
            signed_qty: Decimal::from(100),
            price: Some("35.5".parse().unwrap()),
            value: None,
        };
        assert_eq!(
            store.import_trades(std::slice::from_ref(&trade)).unwrap(),
            1
        );
        assert_eq!(
            store.import_trades(std::slice::from_ref(&trade)).unwrap(),
            0
        );
        assert_eq!(store.list_trades().unwrap(), [trade]);

        let q = |day, close: &str| Quote {
            code: "PETR4".into(),
            date: NaiveDate::from_ymd_opt(2026, 12, day).unwrap(),
            close: close.parse().unwrap(),
            class: AssetClass::Stock,
        };
        store.upsert_quotes(&[q(11, "39.79")]).unwrap();
        store.upsert_quotes(&[q(10, "38.00")]).unwrap();
        assert_eq!(store.list_quotes().unwrap(), [q(11, "39.79")]);
    }

    #[test]
    fn replacing_holdings_drops_what_was_sold() {
        let mut store = Store::open_in_memory().unwrap();
        let a = demo::accounts().remove(0);
        store.upsert_account(&a).unwrap();
        let holding = |code: &str, value: &str| Holding {
            id: jabuti_core::stable_id(code),
            account_id: a.id,
            name: code.into(),
            code: Some(code.into()),
            class: AssetClass::Stock,
            quantity: Some("3".parse().unwrap()),
            value: value.parse().unwrap(),
            cost: None,
            currency: "BRL".into(),
            due_date: None,
        };
        store
            .replace_holdings(
                &[a.id],
                &[holding("PETR4", "100.00"), holding("VALE3", "250.50")],
            )
            .unwrap();
        store
            .replace_holdings(&[a.id], &[holding("VALE3", "260.10")])
            .unwrap();
        assert_eq!(
            store.list_holdings().unwrap(),
            vec![holding("VALE3", "260.10")]
        );
    }

    #[test]
    fn renamed_and_hidden_accounts_survive_a_sync() {
        let store = Store::open_in_memory().unwrap();
        let mut a = demo::accounts().remove(0);
        store.upsert_account(&a).unwrap();
        store
            .set_account_prefs(a.id, Some("Our savings"), false)
            .unwrap();
        a.balance = "1.00".parse().unwrap();
        store.upsert_account(&a).unwrap(); // a sync with the bank's name
        assert_eq!(store.list_accounts().unwrap()[0].name, "Our savings");
        store
            .set_account_prefs(a.id, Some("Our savings"), true)
            .unwrap();
        assert!(store.list_accounts().unwrap().is_empty());
        assert_eq!(store.list_hidden_accounts().unwrap().len(), 1);
    }

    #[test]
    fn read_only_store_sees_settings_and_refuses_writes() {
        let dir = std::env::temp_dir().join(format!("jabuti-ro-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("j.db");
        let rw = Store::open(&path).unwrap();
        assert_eq!(rw.setting("ai_access").unwrap(), None);
        rw.set_setting("ai_access", "summaries").unwrap();
        rw.set_setting("ai_access", "details").unwrap();
        let ro = Store::open_read_only(&path).unwrap();
        assert_eq!(ro.setting("ai_access").unwrap().as_deref(), Some("details"));
        assert!(ro.set_setting("ai_access", "off").is_err());
        // Windows can't delete a file that is still open.
        drop((ro, rw));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn synced_accounts_belong_to_who_connected_unless_changed() {
        let mut store = Store::open_in_memory().unwrap();
        let (c, mut accts) = (connection(), demo::accounts());
        let (a, b) = (accts.remove(0), accts.remove(0));
        store
            .apply_sync(&c, &[a.clone(), b.clone()], &[], None)
            .unwrap();
        let owners = store.account_owners().unwrap();
        assert_eq!(owners.get(&a.id).map(String::as_str), Some("Ana"));
        store.set_account_owner(b.id, None).unwrap(); // shared
        store
            .set_account_prefs(a.id, Some("Conta da Ana"), false)
            .unwrap(); // rename keeps owner
        store
            .apply_sync(&c, &[a.clone(), b.clone()], &[], None)
            .unwrap();
        let owners = store.account_owners().unwrap();
        assert_eq!(owners.get(&a.id).map(String::as_str), Some("Ana"));
        assert!(!owners.contains_key(&b.id));
    }

    #[test]
    fn keeps_the_latest_bill_per_card() {
        let store = Store::open_in_memory().unwrap();
        let a = demo::accounts().remove(0);
        store.upsert_account(&a).unwrap();
        let bill = |due: &str, total: &str| CardBill {
            account_id: a.id,
            due_date: due.parse().unwrap(),
            total: total.parse().unwrap(),
            minimum: None,
        };
        store
            .upsert_bills(&[bill("2026-11-12", "11459.99")])
            .unwrap();
        store
            .upsert_bills(&[bill("2026-12-14", "10786.29")])
            .unwrap();
        // A later sync listing all bills, older first, must not roll the current one back.
        store
            .upsert_bills(&[
                bill("2026-10-13", "9100.00"),
                bill("2026-11-12", "11459.99"),
            ])
            .unwrap();
        assert_eq!(
            store.list_bills().unwrap(),
            vec![bill("2026-12-14", "10786.29")]
        );
        let history: Vec<String> = store
            .bill_history()
            .unwrap()
            .iter()
            .map(|b| b.due_date.to_string())
            .collect();
        assert_eq!(history, ["2026-10-13", "2026-11-12", "2026-12-14"]);
    }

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
    fn a_cards_closing_day_is_kept_with_the_account_and_comes_over_from_the_old_setting() {
        let store = Store::open_in_memory().unwrap();
        let a = demo::accounts().remove(0);
        store.upsert_account(&a).unwrap();
        assert_eq!(store.closing_day(a.id).unwrap(), None);
        store.set_closing_day(a.id, Some(5)).unwrap();
        store.set_account_prefs(a.id, Some("Mine"), false).unwrap(); // other choices leave it
        assert_eq!(store.closing_day(a.id).unwrap(), Some(5));
        store.set_closing_day(a.id, None).unwrap();
        assert_eq!(store.closing_day(a.id).unwrap(), None);

        // A database from before: the day was a setting of the device, under the account's id.
        let conn = Connection::open_in_memory().unwrap();
        let (before, last) = MIGRATIONS.split_at(MIGRATIONS.len() - 1);
        for sql in before {
            conn.execute_batch(sql).unwrap();
        }
        let other = new_id();
        conn.execute_batch(&format!(
            "INSERT INTO accounts (id, name, institution, kind, currency, balance, updated_at)
                 VALUES ('{0}', 'Card', 'Bank', 'credit_card', 'BRL', '0', 1);
             INSERT INTO settings (key, value, updated_at) VALUES
                 ('closing_day:{0}', '28', 1), ('closing_day:{other}', '7', 1), ('other', 'x', 1);",
            a.id
        ))
        .unwrap();
        conn.execute_batch(last[0]).unwrap();
        let moved: Vec<(String, u32)> = conn
            .prepare("SELECT account_id, closing_day FROM account_prefs")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(moved, vec![(a.id.to_string(), 28)]); // not the one of an account that is gone
        let left: i64 = conn
            .query_row("SELECT count(*) FROM settings", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 1);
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

        // A card's limit is stored, and a later write that doesn't know it keeps it.
        a.credit_limit = Some("8000.00".parse().unwrap());
        store.upsert_account(&a).unwrap();
        a.credit_limit = None;
        store.upsert_account(&a).unwrap();
        let limit = store.list_accounts().unwrap()[0].credit_limit;
        assert_eq!(limit, Some("8000.00".parse().unwrap()));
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
                "INSERT INTO accounts VALUES (?1, 'x', 'x', 'cash', 'BRL', 'not-a-number', 0, NULL, NULL)",
                [jabuti_core::new_id().to_string()],
            )
            .unwrap();
        assert!(store.list_accounts().is_err());
    }

    fn connection() -> BankConnection {
        BankConnection {
            id: jabuti_core::new_id(),
            owner: "Ana".into(),
            provider: "pluggy".into(),
            item_id: "item-1".into(),
            institution: Some("Nubank".into()),
            status: Some("UPDATED".into()),
            consent_expires_at: None,
            last_synced_at: Some(1),
            last_error: None,
        }
    }

    fn tx(account: &Account, key: &str, date: &str, amount: &str, pending: bool) -> Transaction {
        Transaction {
            id: jabuti_core::stable_id(key),
            account_id: account.id,
            date: date.parse().unwrap(),
            description: key.into(),
            amount: amount.parse().unwrap(),
            currency: "BRL".into(),
            pending,
            category_id: None,
            provider_category: None,
            counterpart: None,
            installment: None,
        }
    }

    #[test]
    fn resync_is_idempotent() {
        let mut store = Store::open_in_memory().unwrap();
        let (c, a) = (connection(), demo::accounts().remove(0));
        let txs = vec![tx(&a, "t1", "2026-12-01", "-42.50", false)];
        store
            .apply_sync(&c, std::slice::from_ref(&a), &txs, None)
            .unwrap();
        store
            .apply_sync(&c, std::slice::from_ref(&a), &txs, None)
            .unwrap();
        assert_eq!(store.recent_transactions(10).unwrap(), txs);
        assert_eq!(store.list_connections().unwrap(), vec![c]);
    }

    #[test]
    fn settled_pending_purchase_does_not_appear_twice() {
        let mut store = Store::open_in_memory().unwrap();
        let (c, a) = (connection(), demo::accounts().remove(0));
        let old = tx(&a, "old", "2026-11-01", "-10.00", false);
        let pending = tx(&a, "pending-id", "2026-12-05", "-99.90", true);
        store
            .apply_sync(&c, std::slice::from_ref(&a), &[old.clone(), pending], None)
            .unwrap();

        // Next sync: the bank settled it under a new id.
        let settled = tx(&a, "posted-id", "2026-12-05", "-99.90", false);
        let since = Some("2026-12-01".parse().unwrap());
        store
            .apply_sync(
                &c,
                std::slice::from_ref(&a),
                std::slice::from_ref(&settled),
                since,
            )
            .unwrap();

        // The old posted one (before the window) is untouched; the pending one is gone.
        assert_eq!(store.recent_transactions(10).unwrap(), vec![settled, old]);
    }

    #[test]
    fn sync_auto_categorizes_but_never_overrides_a_manual_choice() {
        let mut store = Store::open_in_memory().unwrap();
        let (c, a) = (connection(), demo::accounts().remove(0));
        let cats = store.list_categories().unwrap();
        let named = |n: &str| cats.iter().find(|c| c.name == n).unwrap().id;

        let ifood = tx(&a, "IFD*IFOOD CLUB", "2026-12-03", "-68.90", false);
        store
            .apply_sync(
                &c,
                std::slice::from_ref(&a),
                std::slice::from_ref(&ifood),
                None,
            )
            .unwrap();
        let got = store.recent_transactions(1).unwrap().remove(0);
        assert_eq!(got.category_id, Some(named("Restaurants & delivery")));

        store
            .set_category(ifood.id, Some(named("Leisure")))
            .unwrap();
        store
            .apply_sync(
                &c,
                std::slice::from_ref(&a),
                std::slice::from_ref(&ifood),
                None,
            )
            .unwrap();
        let got = store.recent_transactions(1).unwrap().remove(0);
        assert_eq!(got.category_id, Some(named("Leisure")));
    }

    #[test]
    fn links_household_transfers_by_document_or_unique_opposite_amount() {
        let mut store = Store::open_in_memory().unwrap();
        let c = connection();
        let mut accts = demo::accounts();
        let (a, b, d) = (accts.remove(0), accts.remove(0), accts.remove(0));
        let mut to_wife = tx(
            &a,
            "PIX ENVIADO · para Ana",
            "2026-12-06",
            "-2822.80",
            false,
        );
        to_wife.counterpart = Some("11122233344".into());
        let out = tx(&a, "TED enviada", "2026-12-01", "-500", false);
        let inc = tx(&b, "TED recebida", "2026-12-02", "500", false);
        let x1 = tx(&a, "saida 1", "2026-12-03", "-70", false); // two candidates: ambiguous
        let x2 = tx(&b, "entrada", "2026-12-03", "70", false);
        let x3 = tx(&d, "saida 2", "2026-12-04", "-70", false);
        let all = [
            to_wife.clone(),
            out.clone(),
            inc.clone(),
            x1.clone(),
            x2.clone(),
            x3.clone(),
        ];
        store
            .apply_sync(&c, &[a.clone(), b.clone(), d.clone()], &all, None)
            .unwrap();
        let transfers = Some(jabuti_core::stable_id("default:category:transfers"));
        let cat_of = |store: &Store, id| {
            store
                .transactions_between("2026-12-01".parse().unwrap(), "2027-01-01".parse().unwrap())
                .unwrap()
                .into_iter()
                .find(|t| t.id == id)
                .unwrap()
                .category_id
        };
        assert_eq!(cat_of(&store, out.id), transfers);
        assert_eq!(cat_of(&store, inc.id), transfers);
        assert_eq!(cat_of(&store, x2.id), None);
        assert_eq!(cat_of(&store, to_wife.id), None); // her CPF is not known yet
        store
            .add_own_documents("Ana", &["11122233344".into()])
            .unwrap();
        assert_eq!(cat_of(&store, to_wife.id), transfers);
    }

    #[test]
    fn salary_from_the_persons_own_document_is_income_not_a_transfer() {
        let mut store = Store::open_in_memory().unwrap();
        let (c, a) = (connection(), demo::accounts().remove(0));
        store
            .add_own_documents("Ana", &["11122233344".into()])
            .unwrap();
        let mut pay = tx(&a, "TedSalary", "2026-12-05", "5000", false);
        pay.counterpart = Some("11122233344".into());
        pay.provider_category = Some("04000000".into()); // the bank calls it a same-person transfer
        let mut own = tx(&a, "Tef", "2026-12-06", "-300", false);
        own.counterpart = Some("11122233344".into());
        let mut jcp = tx(
            &a,
            "JUROS S/ CAPITAL - À VISTA s/ ITAUUNIBANCO",
            "2026-12-07",
            "40",
            false,
        );
        jcp.provider_category = Some("02020000".into());
        let all = [pay.clone(), own.clone(), jcp.clone()];
        store
            .apply_sync(&c, std::slice::from_ref(&a), &all, None)
            .unwrap();
        let cats = store.list_categories().unwrap();
        let named = |n: &str| cats.iter().find(|c| c.name == n).map(|c| c.id);
        let cat_of = |store: &Store, id| {
            store
                .recent_transactions(10)
                .unwrap()
                .into_iter()
                .find(|t| t.id == id)
                .unwrap()
                .category_id
        };
        assert_eq!(cat_of(&store, pay.id), named("Salary"));
        assert_eq!(cat_of(&store, own.id), named("Transfers"));
        assert_eq!(cat_of(&store, jcp.id), named("Investment income")); // not the fee "juros"

        // What an older version filed wrong is put right by the next pass.
        let transfers = named("Transfers").unwrap().to_string();
        store
            .conn
            .execute(
                "UPDATE transactions SET category_id = ?1, category_source = 'transfer' WHERE id = ?2",
                params![transfers, pay.id.to_string()],
            )
            .unwrap();
        store
            .apply_sync(&c, std::slice::from_ref(&a), &[], None)
            .unwrap();
        assert_eq!(cat_of(&store, pay.id), named("Salary"));

        // A choice made by hand stays.
        store.set_category(pay.id, named("Other income")).unwrap();
        store
            .apply_sync(&c, std::slice::from_ref(&a), &[], None)
            .unwrap();
        assert_eq!(cat_of(&store, pay.id), named("Other income"));
    }

    #[test]
    fn rule_beats_bank_category_and_manual_none_stays_none() {
        let mut store = Store::open_in_memory().unwrap();
        let (c, a) = (connection(), demo::accounts().remove(0));
        let cats = store.list_categories().unwrap();
        let named = |n: &str| cats.iter().find(|c| c.name == n).map(|c| c.id);
        let mut mechanic = tx(
            &a,
            "Transferencia enviada pelo Pix OFICINA",
            "2026-12-03",
            "-900",
            false,
        );
        mechanic.provider_category = Some("19050005".into()); // Pluggy: vehicle maintenance
        let mut ifood = tx(&a, "IFD*IFOOD", "2026-12-04", "-50", false);
        ifood.provider_category = Some("08000000".into()); // Pluggy says shopping; the rule knows better
        store
            .apply_sync(
                &c,
                std::slice::from_ref(&a),
                &[mechanic.clone(), ifood.clone()],
                None,
            )
            .unwrap();
        let cat_of = |store: &Store, id| {
            store
                .recent_transactions(10)
                .unwrap()
                .into_iter()
                .find(|t| t.id == id)
                .unwrap()
                .category_id
        };
        assert_eq!(cat_of(&store, mechanic.id), named("Transport")); // not hidden as a transfer
        assert_eq!(cat_of(&store, ifood.id), named("Restaurants & delivery"));

        store.set_category(ifood.id, None).unwrap(); // "leave it uncategorized"
        store
            .apply_sync(&c, std::slice::from_ref(&a), &[ifood.clone()], None)
            .unwrap();
        assert_eq!(cat_of(&store, ifood.id), None);
    }

    #[test]
    fn new_rule_applies_to_uncategorized_only_and_can_be_deleted() {
        let mut store = Store::open_in_memory().unwrap();
        let a = demo::accounts().remove(0);
        store.upsert_account(&a).unwrap();
        let ze = tx(&a, "Loja do Zé", "2026-12-03", "-45.00", false);
        assert_eq!(
            store
                .import_transactions(std::slice::from_ref(&ze))
                .unwrap(),
            0
        );

        let shopping = store
            .list_categories()
            .unwrap()
            .into_iter()
            .find(|c| c.name == "Shopping")
            .unwrap()
            .id;
        assert_eq!(store.add_rule("  loja do ze ", shopping, false).unwrap(), 1);
        assert_eq!(
            store.recent_transactions(1).unwrap()[0].category_id,
            Some(shopping)
        );

        let rule = store
            .list_rules()
            .unwrap()
            .into_iter()
            .find(|r| r.pattern == "loja do ze")
            .unwrap();
        store.delete_rule(rule.id).unwrap();
        assert!(store.list_rules().unwrap().iter().all(|r| r.id != rule.id));
    }

    #[test]
    fn undoing_a_rule_unfiles_only_what_no_other_rule_covers() {
        let mut store = Store::open_in_memory().unwrap();
        let a = demo::accounts().remove(0);
        store.upsert_account(&a).unwrap();
        let ze = tx(&a, "Loja do Zé", "2026-12-03", "-45.00", false);
        let bakery = tx(&a, "Xyzzy Comercio", "2026-12-04", "-12.00", false);
        store
            .import_transactions(&[ze.clone(), bakery.clone()])
            .unwrap();
        let id = |name: &str| {
            store
                .list_categories()
                .unwrap()
                .into_iter()
                .find(|c| c.name == name)
                .unwrap()
                .id
        };
        let (shopping, food) = (id("Shopping"), id("Groceries"));
        let category = |store: &Store, t: &Transaction| {
            store
                .transaction_rows()
                .unwrap()
                .into_iter()
                .find(|r| r.transaction.id == t.id)
                .unwrap()
                .transaction
                .category_id
        };

        store.add_rule("loja", shopping, false).unwrap();
        store.add_rule("loja do ze", shopping, false).unwrap();
        assert_eq!(store.add_rule("xyzzy", food, false).unwrap(), 1);

        store.undo_rule("xyzzy", food).unwrap();
        assert_eq!(category(&store, &bakery), None, "back to uncategorized");
        assert!(
            store
                .list_rules()
                .unwrap()
                .iter()
                .all(|r| r.pattern != "xyzzy")
        );

        store.undo_rule("loja do ze", shopping).unwrap();
        assert_eq!(
            category(&store, &ze),
            Some(shopping),
            "the older rule still files it"
        );
    }

    #[test]
    fn learned_rule_refiles_the_past_it_wins_but_not_manual_choices() {
        let mut store = Store::open_in_memory().unwrap();
        let (c, a) = (connection(), demo::accounts().remove(0));
        let cats = store.list_categories().unwrap();
        let named = |n: &str| cats.iter().find(|c| c.name == n).unwrap().id;
        let mut by_bank = tx(&a, "Recanto Olaria", "2026-11-01", "-25", false);
        by_bank.provider_category = Some("08000000".into()); // filed as Shopping by the bank
        let mut mine = tx(&a, "mine", "2026-11-02", "-30", false);
        mine.description = "Recanto Olaria".into();
        let other = tx(&a, "Padaria Sol", "2026-11-03", "-9", false);
        store
            .apply_sync(
                &c,
                std::slice::from_ref(&a),
                &[by_bank.clone(), mine.clone(), other.clone()],
                None,
            )
            .unwrap();
        store.set_category(mine.id, Some(named("Leisure"))).unwrap();
        let food = named("Restaurants & delivery");

        assert_eq!(store.preview_rule("recanto olaria", food).unwrap(), 1);
        assert_eq!(store.add_rule("recanto olaria", food, true).unwrap(), 1);
        let cat = |id| {
            store
                .recent_transactions(10)
                .unwrap()
                .into_iter()
                .find(|t| t.id == id)
                .unwrap()
                .category_id
        };
        assert_eq!(cat(by_bank.id), Some(food));
        assert_eq!(cat(mine.id), Some(named("Leisure")));
        // A shorter rule loses to the longer one already there: nothing to re-file.
        assert_eq!(store.preview_rule("recanto", named("Shopping")).unwrap(), 0);
    }

    #[test]
    fn review_flags_guesses_and_notes_survive_a_sync() {
        let mut store = Store::open_in_memory().unwrap();
        let (c, a) = (connection(), demo::accounts().remove(0));
        let mut guessed = tx(&a, "Loja X", "2026-11-01", "-25", false);
        guessed.provider_category = Some("08000000".into());
        let unknown = tx(&a, "Fulano", "2026-11-02", "-30", false);
        let salary = tx(&a, "Entrada", "2026-11-03", "900", false);
        let all = [guessed.clone(), unknown.clone(), salary.clone()];
        store
            .apply_sync(&c, std::slice::from_ref(&a), &all, None)
            .unwrap();
        let review = |s: &Store| -> Vec<Uuid> {
            s.transaction_rows()
                .unwrap()
                .into_iter()
                .filter(|r| r.needs_review)
                .map(|r| r.transaction.id)
                .collect()
        };
        assert_eq!(review(&store), vec![unknown.id, guessed.id]); // newest first; income is not spending
        store.confirm_category(guessed.id).unwrap();
        store
            .set_note(unknown.id, Some(" presente da Ana #familia "))
            .unwrap();
        store
            .apply_sync(&c, std::slice::from_ref(&a), &all, None)
            .unwrap();
        assert_eq!(review(&store), vec![unknown.id]);
        let row = store
            .transaction_rows()
            .unwrap()
            .into_iter()
            .find(|r| r.transaction.id == unknown.id)
            .unwrap();
        assert_eq!(row.note.as_deref(), Some("presente da Ana #familia"));
    }

    #[test]
    fn defaults_are_seeded_once() {
        let path = std::env::temp_dir().join(format!("jabuti-test-{}.db", jabuti_core::new_id()));
        let n = Store::open(&path).unwrap().list_categories().unwrap().len();
        assert!(n > 10);
        assert_eq!(
            Store::open(&path).unwrap().list_categories().unwrap().len(),
            n
        );
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    #[test]
    fn a_brokerage_note_is_kept_once_and_shows_in_the_trades_of_its_day() {
        use jabuti_core::b3::TradeKind;
        let mut store = Store::open_in_memory().unwrap();
        let account = jabuti_core::demo::accounts().remove(0);
        store.upsert_account(&account).unwrap();
        let date: NaiveDate = "2025-03-10".parse().unwrap();
        store
            .import_trades(&[Trade {
                id: new_id(),
                account_id: account.id,
                date,
                kind: TradeKind::Buy,
                ticker: "BOVA11".into(),
                broker: "XP".into(),
                quantity: Decimal::from(100),
                signed_qty: Decimal::from(100),
                price: None,
                value: Some(Decimal::from(10_000)),
            }])
            .unwrap();
        let note = BrokerNote {
            account_id: account.id,
            date,
            fees: "3.50".parse().unwrap(),
            withheld: Decimal::ZERO,
            net: "-10003.50".parse().unwrap(),
        };
        assert_eq!(store.import_notes(std::slice::from_ref(&note)).unwrap(), 1);
        assert_eq!(store.import_notes(std::slice::from_ref(&note)).unwrap(), 0);
        assert_eq!(store.list_notes().unwrap(), std::slice::from_ref(&note));
        let trades = store.list_trades().unwrap();
        assert_eq!(trades[0].value, Some("10003.50".parse().unwrap()));
        assert_eq!(trades[1].kind, TradeKind::Withheld);
        // Removed, the day goes back to what the statement says; importing it again restores it.
        store.delete_note(note.id()).unwrap();
        assert!(store.list_notes().unwrap().is_empty());
        let trades = store.list_trades().unwrap();
        assert_eq!(trades.len(), 1);
        assert_eq!(trades[0].value, Some(Decimal::from(10_000)));
        assert_eq!(store.import_notes(std::slice::from_ref(&note)).unwrap(), 1);
        assert_eq!(store.list_notes().unwrap(), [note]);
    }

    #[test]
    fn a_darf_is_marked_paid_and_unmarked() {
        let store = Store::open_in_memory().unwrap();
        let account = new_id();
        store.set_darf_paid(account, 2026, 11, true).unwrap();
        store.set_darf_paid(account, 2026, 9, true).unwrap();
        store.set_darf_paid(account, 2026, 9, false).unwrap();
        assert_eq!(store.paid_darfs().unwrap(), vec![(account, 2026, 11)]);
        store.set_darf_paid(account, 2026, 9, true).unwrap(); // and back
        assert_eq!(store.paid_darfs().unwrap().len(), 2);
    }

    #[test]
    fn listing_trades_adds_the_expiry_of_an_option_left_open() {
        let mut store = Store::open_in_memory().unwrap();
        let account = demo::accounts().remove(0);
        store.upsert_account(&account).unwrap();
        let written = Trade {
            id: new_id(),
            account_id: account.id,
            date: "2025-02-10".parse().unwrap(),
            kind: TradeKind::Sell,
            ticker: "PETRC330".into(),
            broker: "XP".into(),
            quantity: 100.into(),
            signed_qty: (-100).into(),
            price: None,
            value: Some(200.into()),
        };
        store.import_trades(std::slice::from_ref(&written)).unwrap();
        let trades = store.list_trades().unwrap();
        assert_eq!(trades.len(), 2);
        assert_eq!(trades[0], written);
        let expiry = &trades[1];
        assert_eq!(
            (expiry.kind, expiry.signed_qty),
            (TradeKind::Buy, 100.into())
        );
        assert_eq!(expiry.date, "2025-03-21".parse::<NaiveDate>().unwrap());
    }

    #[test]
    fn a_loan_round_trips_and_is_deleted() {
        let store = Store::open_in_memory().unwrap();
        let mut l = Loan {
            id: Uuid::now_v7(),
            name: "Carro".into(),
            owner: Some("Ana".into()),
            currency: "BRL".into(),
            principal: "45000.00".parse().unwrap(),
            monthly_rate: "0.0149".parse().unwrap(),
            months: 48,
            first_due: "2026-02-10".parse().unwrap(),
            system: LoanSystem::Price,
            extras: Vec::new(),
            unpaid_from: None,
        };
        store.set_loan(&l).unwrap();
        assert_eq!(store.list_loans().unwrap(), vec![l.clone()]);
        l.system = LoanSystem::Sac;
        store.set_loan(&l).unwrap();
        assert_eq!(store.list_loans().unwrap(), vec![l.clone()]);
        // Being behind on it survives editing the loan, until it's caught up with.
        store.set_loan_unpaid_from(l.id, Some(3)).unwrap();
        store.set_loan(&l).unwrap();
        assert_eq!(store.list_loans().unwrap()[0].unpaid_from, Some(3));
        store.set_loan_unpaid_from(l.id, None).unwrap();
        assert_eq!(store.list_loans().unwrap(), vec![l.clone()]);
        // An extra payment is kept with its loan, survives editing the loan, and is removed.
        let extra = Extra {
            id: Uuid::now_v7(),
            date: "2026-06-15".parse().unwrap(),
            amount: "5000.00".parse().unwrap(),
            effect: Effect::Term,
        };
        store.set_loan_extra(l.id, &extra).unwrap();
        store.set_loan(&l).unwrap();
        assert_eq!(
            store.list_loans().unwrap()[0].extras,
            std::slice::from_ref(&extra)
        );
        store.delete_loan_extra(extra.id).unwrap();
        assert!(store.list_loans().unwrap()[0].extras.is_empty());
        store.delete_loan(l.id).unwrap();
        assert!(store.list_loans().unwrap().is_empty());
    }

    #[test]
    fn a_goal_round_trips_is_replaced_and_deleted() {
        let store = Store::open_in_memory().unwrap();
        let mut g = Goal {
            id: Uuid::from_u128(7),
            name: "Reserva".into(),
            currency: "BRL".into(),
            target: None,
            months: Some(6),
            due: Some("2027-06-01".parse().unwrap()),
            accounts: vec![Uuid::from_u128(1), Uuid::from_u128(2)],
            saved: Decimal::ZERO,
        };
        store.set_goal(&g).unwrap();
        assert_eq!(store.list_goals().unwrap(), vec![g.clone()]);
        g.target = Some("15000.50".parse().unwrap());
        g.months = None;
        g.due = None;
        g.accounts.clear();
        g.saved = "300".parse().unwrap();
        store.set_goal(&g).unwrap();
        assert_eq!(store.list_goals().unwrap(), vec![g.clone()]); // replaced, not duplicated
        store.delete_goal(g.id).unwrap();
        assert!(store.list_goals().unwrap().is_empty());
    }

    #[test]
    fn budget_set_replace_delete_and_revive() {
        let store = Store::open_in_memory().unwrap();
        let cat = store.list_categories().unwrap()[0].id;
        store
            .set_budget(&Budget::new(cat, "BRL", "800".parse().unwrap()))
            .unwrap();
        let b = Budget::new(cat, "BRL", "950.50".parse().unwrap());
        store.set_budget(&b).unwrap();
        assert_eq!(store.list_budgets().unwrap(), vec![b.clone()]); // replaced, not duplicated
        store.delete_budget(b.id).unwrap();
        assert!(store.list_budgets().unwrap().is_empty());
        store.set_budget(&b).unwrap();
        assert_eq!(store.list_budgets().unwrap(), vec![b]);

        // A tag's limit lives the same way.
        let amount = |s: &str| s.parse().unwrap();
        store
            .set_tag_budget(&TagBudget::new("viagem", "BRL", amount("600")).unwrap())
            .unwrap();
        // The same tag again replaces it, this time as a limit for the whole trip.
        let t = TagBudget {
            whole: true,
            ..TagBudget::new("#Viagem", "BRL", amount("750")).unwrap()
        };
        store.set_tag_budget(&t).unwrap();
        assert_eq!(store.list_tag_budgets().unwrap(), vec![t.clone()]);
        store.delete_tag_budget(t.id).unwrap();
        assert!(store.list_tag_budgets().unwrap().is_empty());
        store.set_tag_budget(&t).unwrap();
        assert_eq!(store.list_tag_budgets().unwrap(), vec![t]);
    }

    #[test]
    fn targets_replace_per_view_and_come_back_after_removal() {
        use jabuti_core::plan::Target;
        let mut store = Store::open_in_memory().unwrap();
        let t = |ticker: &str, w: &str| Target {
            ticker: ticker.into(),
            weight: w.parse().unwrap(),
        };
        store
            .set_targets("Ana", &[t("BOVA11", "60"), t("HGLG11", "40")])
            .unwrap();
        store.set_targets("", &[t("IVVB11", "100")]).unwrap();
        store
            .set_targets("Ana", &[t("HGLG11", "30"), t("TAEE11", "70")])
            .unwrap();
        assert_eq!(
            store.targets("Ana").unwrap(),
            [t("TAEE11", "70"), t("HGLG11", "30")]
        );
        assert_eq!(store.targets("").unwrap(), [t("IVVB11", "100")]);
        store.set_targets("Ana", &[t("BOVA11", "100")]).unwrap();
        assert_eq!(store.targets("Ana").unwrap(), [t("BOVA11", "100")]);
    }

    #[test]
    fn daily_snapshot_keeps_the_last_balance_of_the_day() {
        let mut store = Store::open_in_memory().unwrap();
        let mut a = demo::accounts().remove(0);
        store.upsert_account(&a).unwrap();
        let day: NaiveDate = "2026-12-12".parse().unwrap();
        store.record_snapshots(day).unwrap();
        a.balance = "10.01".parse().unwrap();
        store.upsert_account(&a).unwrap();
        store.record_snapshots(day).unwrap();
        let got = store.list_snapshots().unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].date, got[0].balance), (day, a.balance));
    }
}
