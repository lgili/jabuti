//! Device sync, row by row, with no server in between.
//!
//! Triggers write every insert, update and delete of a synced table to `sync_log` under
//! a growing `seq`. A peer asks for what changed after the last `seq` it saw and gets the
//! rows as they are now. When both sides have a row, the later `updated_at` wins (ties go
//! to the larger row, so both devices settle on the same one). Rows are applied with the
//! sender's id in `src`, so they are not sent straight back to it, yet still relayed to
//! other devices.

use std::collections::BTreeMap;

use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension, Transaction, params, params_from_iter};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Result;

/// Synced tables and their key columns, parents before children. Device-only state
/// (settings, sync peers) never syncs.
pub const TABLES: &[(&str, &[&str])] = &[
    ("accounts", &["id"]),
    ("categories", &["id"]),
    ("account_prefs", &["account_id"]),
    ("bank_connections", &["id"]),
    ("own_documents", &["document"]),
    ("rules", &["id"]),
    ("budgets", &["id"]),
    ("transactions", &["id"]),
    ("balance_snapshots", &["id"]),
    ("card_bills", &["account_id"]),
    ("bill_history", &["account_id", "due_date"]),
    ("holdings", &["id"]),
    ("trades", &["id"]),
    ("quotes", &["code"]),
    ("price_history", &["code", "date"]),
    ("rates", &["series", "date"]),
    ("targets", &["owner", "ticker"]),
    ("goals", &["id"]),
    ("loans", &["id"]),
    ("darf_payments", &["account_id", "month"]),
    ("broker_notes", &["id"]),
    ("loan_extras", &["id"]),
    ("tag_budgets", &["id"]),
];

/// One row as it is now on the sender; `row: None` means it was deleted there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub table: String,
    /// JSON array of the key columns' values.
    pub key: String,
    pub row: Option<BTreeMap<String, Value>>,
}

/// A page of the sender's log: `up_to` is the last `seq` it covers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Batch {
    pub changes: Vec<Change>,
    pub up_to: i64,
}

fn key_sql(cols: &[&str], row: &str) -> String {
    let parts: Vec<String> = cols.iter().map(|c| format!("{row}.{c}")).collect();
    format!("json_array({})", parts.join(", "))
}

/// Triggers that log every write; `IF NOT EXISTS` makes it safe on every open.
pub(crate) fn install(tx: &Transaction, seed: bool) -> Result<()> {
    for (table, cols) in TABLES {
        let (new, old) = (key_sql(cols, "NEW"), key_sql(cols, "OLD"));
        // Plain DELETE + INSERT: an `OR IGNORE` on the statement that fired the trigger
        // would otherwise override a conflict clause here.
        let log = |key: &str| {
            format!(
                "DELETE FROM sync_log WHERE tbl = '{table}' AND pk = {key};
                 INSERT INTO sync_log (tbl, pk) VALUES ('{table}', {key});"
            )
        };
        tx.execute_batch(&format!(
            "CREATE TRIGGER IF NOT EXISTS {table}_sync_insert AFTER INSERT ON {table} BEGIN {} END;
             CREATE TRIGGER IF NOT EXISTS {table}_sync_update AFTER UPDATE ON {table} BEGIN {} END;
             CREATE TRIGGER IF NOT EXISTS {table}_sync_delete AFTER DELETE ON {table} BEGIN {} END;",
            log(&new),
            log(&new),
            log(&old),
        ))?;
        if seed {
            tx.execute_batch(&format!(
                "INSERT INTO sync_log (tbl, pk) SELECT '{table}', {} FROM {table} AS r;",
                key_sql(cols, "r")
            ))?;
        }
    }
    Ok(())
}

fn table_cols(conn: &Connection, table: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    stmt.query_map([], |r| r.get::<_, String>(1))?.collect()
}

fn to_json(v: Sql) -> Value {
    match v {
        Sql::Null => Value::Null,
        Sql::Integer(i) => Value::from(i),
        Sql::Real(f) => Value::from(f),
        Sql::Text(s) => Value::from(s),
        Sql::Blob(_) => Value::Null, // no table stores blobs
    }
}

fn to_sql(v: &Value) -> Sql {
    match v {
        Value::Null => Sql::Null,
        Value::Bool(b) => Sql::Integer(i64::from(*b)),
        Value::Number(n) => n
            .as_i64()
            .map_or_else(|| Sql::Real(n.as_f64().unwrap_or(0.0)), Sql::Integer),
        Value::String(s) => Sql::Text(s.clone()),
        other => Sql::Text(other.to_string()),
    }
}

fn key_values(key: &str, cols: &[&str]) -> Option<Vec<Sql>> {
    let values: Vec<Value> = serde_json::from_str(key).ok()?;
    (values.len() == cols.len()).then(|| values.iter().map(to_sql).collect())
}

fn read_row(
    conn: &Connection,
    table: &str,
    cols: &[&str],
    key: &[Sql],
) -> Result<Option<BTreeMap<String, Value>>> {
    let filter: Vec<String> = cols
        .iter()
        .enumerate()
        .map(|(i, c)| format!("{c} = ?{}", i + 1))
        .collect();
    let mut stmt = conn.prepare(&format!(
        "SELECT * FROM {table} WHERE {}",
        filter.join(" AND ")
    ))?;
    let names: Vec<String> = stmt.column_names().map(str::to_string).collect();
    stmt.query_row(params_from_iter(key), |r| {
        names
            .iter()
            .enumerate()
            .map(|(i, n)| Ok((n.clone(), to_json(r.get::<_, Sql>(i)?))))
            .collect()
    })
    .optional()
}

/// The next `limit` entries of the log after `after`, leaving out rows that came from
/// `skip_src` (the device asking).
pub(crate) fn changes(
    conn: &Connection,
    after: i64,
    skip_src: &str,
    limit: usize,
) -> Result<Batch> {
    let mut stmt = conn
        .prepare("SELECT seq, tbl, pk, src FROM sync_log WHERE seq > ?1 ORDER BY seq LIMIT ?2")?;
    let entries: Vec<(i64, String, String, Option<String>)> = stmt
        .query_map(params![after, limit as i64], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<Result<_>>()?;
    let up_to = entries.last().map_or(after, |e| e.0);
    let mut out = Vec::new();
    for (_, table, key, src) in entries {
        if src.as_deref() == Some(skip_src) {
            continue;
        }
        let Some((_, cols)) = TABLES.iter().find(|(t, _)| *t == table) else {
            continue;
        };
        let Some(values) = key_values(&key, cols) else {
            continue;
        };
        let row = read_row(conn, &table, cols, &values)?;
        out.push(Change { table, key, row });
    }
    Ok(Batch {
        changes: out,
        up_to,
    })
}

fn updated(row: &BTreeMap<String, Value>) -> i64 {
    row.get("updated_at").and_then(Value::as_i64).unwrap_or(0)
}

/// Equal apart from when it was written (defaults both devices created on their own).
fn same_content(a: &BTreeMap<String, Value>, b: &BTreeMap<String, Value>) -> bool {
    let strip = |r: &BTreeMap<String, Value>| {
        r.iter()
            .filter(|(k, _)| k.as_str() != "updated_at")
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<BTreeMap<_, _>>()
    };
    strip(a) == strip(b)
}

/// Later write wins; on a tie the larger row, so every device picks the same one.
fn wins(theirs: &BTreeMap<String, Value>, ours: &BTreeMap<String, Value>) -> bool {
    match updated(theirs).cmp(&updated(ours)) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => {
            serde_json::to_string(theirs).unwrap_or_default()
                > serde_json::to_string(ours).unwrap_or_default()
        }
    }
}

/// Applies a peer's batch; returns how many rows changed here. Input from the network:
/// only known tables and columns are touched, everything else is skipped.
pub(crate) fn apply(conn: &mut Connection, batch: &Batch, src: &str) -> Result<usize> {
    // A child row can arrive in an earlier page than its parent (the parent changed
    // later); reads join on live parents, so checking keys here would only block sync.
    conn.pragma_update(None, "foreign_keys", "OFF")?;
    let result = apply_in(conn, batch, src);
    conn.pragma_update(None, "foreign_keys", "ON")?;
    result
}

fn apply_in(conn: &mut Connection, batch: &Batch, src: &str) -> Result<usize> {
    let tx = conn.transaction()?;
    let mut known: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut changed = 0;
    let order = |c: &Change| TABLES.iter().position(|(t, _)| *t == c.table);
    let mut changes: Vec<&Change> = batch
        .changes
        .iter()
        .filter(|c| order(c).is_some())
        .collect();
    changes.sort_by_key(|c| order(c));
    for change in changes {
        let Some(&(table, cols)) = TABLES.iter().find(|(t, _)| *t == change.table) else {
            continue;
        };
        let Some(key) = key_values(&change.key, cols) else {
            continue;
        };
        if !known.contains_key(table) {
            known.insert(table, table_cols(&tx, table)?);
        }
        let columns = &known[table];
        let ours = read_row(&tx, table, cols, &key)?;
        let filter: Vec<String> = cols
            .iter()
            .enumerate()
            .map(|(i, c)| format!("{c} = ?{}", i + 1))
            .collect();
        match (&change.row, ours) {
            (None, None) => continue,
            (None, Some(_)) => {
                tx.execute(
                    &format!("DELETE FROM {table} WHERE {}", filter.join(" AND ")),
                    params_from_iter(&key),
                )?;
            }
            (Some(theirs), Some(o)) if same_content(theirs, &o) => {
                // Nothing to write, and nothing to send back either.
                tx.execute(
                    "UPDATE sync_log SET src = ?1 WHERE tbl = ?2 AND pk = ?3",
                    params![src, table, change.key],
                )?;
                continue;
            }
            (Some(theirs), ours) => {
                if ours.as_ref().is_some_and(|o| !wins(theirs, o)) {
                    continue;
                }
                let row: Vec<(&String, &Value)> =
                    theirs.iter().filter(|(c, _)| columns.contains(c)).collect();
                if !cols.iter().all(|k| row.iter().any(|(c, _)| c == k)) {
                    continue;
                }
                let names: Vec<&str> = row.iter().map(|(c, _)| c.as_str()).collect();
                let marks: Vec<String> = (1..=row.len()).map(|i| format!("?{i}")).collect();
                let set: Vec<String> = names
                    .iter()
                    .filter(|n| !cols.contains(n))
                    .map(|n| format!("{n} = excluded.{n}"))
                    .collect();
                let upsert = if set.is_empty() {
                    "NOTHING".to_string()
                } else {
                    format!("UPDATE SET {}", set.join(", "))
                };
                tx.execute(
                    &format!(
                        // OR IGNORE: a row clashing on another unique column (one per
                        // account and day...) is skipped instead of failing the whole page.
                        "INSERT OR IGNORE INTO {table} ({}) VALUES ({}) ON CONFLICT({}) DO {upsert}",
                        names.join(", "),
                        marks.join(", "),
                        cols.join(", ")
                    ),
                    params_from_iter(row.iter().map(|(_, v)| to_sql(v))),
                )?;
            }
        }
        tx.execute(
            "UPDATE sync_log SET src = ?1 WHERE tbl = ?2 AND pk = ?3",
            params![src, table, change.key],
        )?;
        changed += 1;
    }
    tx.commit()?;
    Ok(changed)
}
