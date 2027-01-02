//! A read-only MCP server (JSON-RPC 2.0 over stdio) so an AI assistant can answer questions
//! about your money. It never writes, and it only answers what the privacy gate allows:
//!
//! - `off` (the default): nothing;
//! - `summaries`: balances, totals per category, money flow, investments, returns and
//!   tax on sales; no transaction text;
//! - `details`: also transactions and subscriptions, with document numbers (CPF/CNPJ) masked.
//!
//! The gate is read from the database on every call, so turning it off in the app takes
//! effect at once. Counterpart document numbers are never sent at any level.

use std::collections::{BTreeMap, HashMap};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use chrono::{Datelike, Local, Months, NaiveDate};
use jabuti_core::b3::{ledger, monthly_income};
use jabuti_core::categories::{normalize, spending_by_category};
use jabuti_core::flows::month_flows;
use jabuti_core::investments::allocation;
use jabuti_core::net_worth;
use jabuti_core::returns::{CDI, performance};
use jabuti_core::tax::{TaxMonth, monthly_tax, tax_group};
use jabuti_storage::Store;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use uuid::Uuid;

/// Settings key the app writes the gate to.
pub const ACCESS_KEY: &str = "ai_access";
/// Most transactions one call returns.
const MAX_ROWS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Access {
    Off,
    Summaries,
    Details,
}

impl Access {
    pub fn parse(s: Option<&str>) -> Self {
        match s {
            Some("summaries") => Self::Summaries,
            Some("details") => Self::Details,
            _ => Self::Off,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Summaries => "summaries",
            Self::Details => "details",
        }
    }
}

/// Where the app keeps its database (Tauri's app data dir for `com.lgili.jabuti`).
pub fn default_db_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let base = if cfg!(target_os = "macos") {
        home?.join("Library/Application Support")
    } else if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA")?)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| home.map(|h| h.join(".local/share")))?
    };
    Some(base.join("com.lgili.jabuti").join("jabuti.db"))
}

/// Claude Desktop's settings file, where it lists the MCP servers it starts.
pub fn claude_desktop_config() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let dir = if cfg!(target_os = "macos") {
        home?.join("Library/Application Support/Claude")
    } else if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA")?).join("Claude")
    } else {
        home?.join(".config/Claude")
    };
    Some(dir.join("claude_desktop_config.json"))
}

/// Whether Claude Desktop's settings already start Jabuti with `command`.
pub fn in_claude_config(text: &str, command: &str) -> bool {
    serde_json::from_str::<Value>(text).is_ok_and(|v| {
        v["mcpServers"]["jabuti"]["command"] == command
            && v["mcpServers"]["jabuti"]["args"] == json!(["--mcp"])
    })
}

/// Claude Desktop's settings (`text`, empty when there's no file yet) with Jabuti's server added
/// or pointed at `command`, everything else kept. Refuses a file that isn't a JSON object, so a
/// file the person broke by hand is never overwritten.
pub fn add_to_claude_config(text: &str, command: &str) -> Result<String, String> {
    let mut config: Value = if text.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(text)
            .map_err(|e| format!("Claude Desktop's settings file isn't valid JSON ({e})"))?
    };
    let Some(root) = config.as_object_mut() else {
        return Err("Claude Desktop's settings file isn't a JSON object".into());
    };
    let servers = root.entry("mcpServers").or_insert_with(|| json!({}));
    let Some(servers) = servers.as_object_mut() else {
        return Err("\"mcpServers\" in Claude Desktop's settings isn't a JSON object".into());
    };
    servers.insert(
        "jabuti".into(),
        json!({ "command": command, "args": ["--mcp"] }),
    );
    serde_json::to_string_pretty(&config).map_err(|e| e.to_string())
}

/// Answers requests from `input`, one JSON message per line, until it closes.
pub fn serve(db: &Path, input: impl BufRead, mut output: impl Write) -> io::Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(req) => handle(db, &req),
            Err(_) => Some(error(Value::Null, -32700, "parse error")),
        };
        if let Some(reply) = reply {
            writeln!(output, "{reply}")?;
            output.flush()?;
        }
    }
    Ok(())
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// `None` for notifications (no id), which get no reply.
fn handle(db: &Path, req: &Value) -> Option<Value> {
    let id = req.get("id")?.clone();
    let params = req.get("params").cloned().unwrap_or(Value::Null);
    let result = match req["method"].as_str().unwrap_or("") {
        "initialize" => json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "jabuti", "version": env!("CARGO_PKG_VERSION")},
            "instructions": "Read-only access to the user's personal finances in Jabuti. Amounts are exact decimal strings. What is available depends on the privacy level the user chose in the app.",
        }),
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools()}),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match call(db, name, &args) {
                Ok(v) => json!({"content": [{"type": "text", "text": v.to_string()}]}),
                Err(msg) => json!({"content": [{"type": "text", "text": msg}], "isError": true}),
            }
        }
        _ => return Some(error(id, -32601, "method not found")),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// The tools, in MCP's shape (`inputSchema`). The app's own assistant uses them too.
pub fn tools() -> Value {
    let month = json!({"type": "string", "description": "YYYY-MM; defaults to the current month"});
    let tool = |name: &str, description: &str, properties: Value| {
        json!({
            "name": name,
            "description": description,
            "inputSchema": {"type": "object", "properties": properties},
            "annotations": {"readOnlyHint": true, "openWorldHint": false},
        })
    };
    json!([
        tool(
            "overview",
            "Net worth, every account's balance and investments, and this month's spending so far.",
            json!({})
        ),
        tool(
            "spending_by_category",
            "What was spent in each category in a month, with the budget when one is set.",
            json!({"month": month})
        ),
        tool(
            "money_flow",
            "A month's income by category, spending by category, and what was saved or drawn from savings. Transfers between own accounts are left out.",
            json!({"month": month})
        ),
        tool(
            "transactions",
            "Transactions, newest first (needs the 'details' privacy level).",
            json!({
                "query": {"type": "string", "description": "words to find in the description or note, in any order"},
                "from": {"type": "string", "description": "YYYY-MM-DD, inclusive"},
                "to": {"type": "string", "description": "YYYY-MM-DD, inclusive"},
                "category": {"type": "string", "description": "category name, or 'uncategorized'"},
                "limit": {"type": "integer", "description": "at most 200; default 50"},
            })
        ),
        tool(
            "investments",
            "Every investment held (ticker, quantity, value, cost, gain), totals per asset class, and dividends and other income received per month over the last 12 months.",
            json!({})
        ),
        tool(
            "investment_returns",
            "The stock-exchange portfolio's time-weighted return this year, over 12 months and since the first purchase, next to the CDI and the Ibovespa, plus the return at each month-end. Returns are fractions (0.12 = 12%).",
            json!({})
        ),
        tool(
            "investment_tax",
            "Brazilian income tax on stock-exchange sales, month by month for one year, per person: sales, gains, the R$ 20k stock exemption, losses carried forward, the tax due, the tax brokers withheld (an estimate from the sales, already taken off) and its DARF, and the next DARF still to pay.",
            json!({"year": {"type": "integer", "description": "defaults to the current year"}})
        ),
        tool(
            "subscriptions",
            "Charges that repeat monthly or yearly, with price rises (needs the 'details' privacy level).",
            json!({})
        ),
    ])
}

/// Runs one tool against the database at `db`, behind the privacy gate.
pub fn call(db: &Path, name: &str, args: &Value) -> Result<Value, String> {
    let store = Store::open_read_only(db).map_err(|e| format!("Can't read Jabuti's data: {e}"))?;
    let access = Access::parse(store.setting(ACCESS_KEY).map_err(err)?.as_deref());
    let needs = match name {
        "transactions" | "subscriptions" => Access::Details,
        _ => Access::Summaries,
    };
    if access < needs {
        return Err(match access {
            Access::Off => "The user has not allowed AI assistants to read Jabuti. They can turn it on in the app, under Your data.".into(),
            _ => format!("This needs the 'details' privacy level; the user allowed only '{}'.", access.as_str()),
        });
    }
    let today = Local::now().date_naive();
    let categories = store.list_categories().map_err(err)?;
    let names: HashMap<Uuid, &str> = categories.iter().map(|c| (c.id, c.name.as_str())).collect();
    let category = |id: Option<Uuid>| match id {
        Some(id) => names.get(&id).copied().unwrap_or("(deleted category)"),
        None => "uncategorized",
    };
    let accounts = store.list_accounts().map_err(err)?;
    let account_name: HashMap<Uuid, String> = accounts
        .iter()
        .map(|a| (a.id, format!("{} · {}", a.institution, a.name)))
        .collect();
    let visible = |txs: Vec<jabuti_core::Transaction>| -> Vec<jabuti_core::Transaction> {
        txs.into_iter()
            .filter(|t| account_name.contains_key(&t.account_id) && t.date <= today)
            .collect()
    };
    let month_txs = |args: &Value| -> Result<(NaiveDate, Vec<jabuti_core::Transaction>), String> {
        let start = month_arg(args, today)?;
        let end = start + Months::new(1);
        Ok((
            start,
            visible(store.transactions_between(start, end).map_err(err)?),
        ))
    };

    let trades = || -> Result<Vec<jabuti_core::b3::Trade>, String> {
        Ok(store
            .list_trades()
            .map_err(err)?
            .into_iter()
            .filter(|t| account_name.contains_key(&t.account_id))
            // Income and tax are Brazil's: trades of a portfolio abroad are left out.
            .filter(|t| {
                accounts
                    .iter()
                    .any(|a| a.id == t.account_id && a.currency == "BRL")
            })
            .collect())
    };

    match name {
        "overview" => {
            let start = today.with_day(1).unwrap_or(today);
            let this_month = visible(
                store
                    .transactions_between(start, today + chrono::Days::new(1))
                    .map_err(err)?,
            );
            let mut investments: BTreeMap<String, Decimal> = BTreeMap::new();
            for h in store.list_holdings().map_err(err)? {
                if account_name.contains_key(&h.account_id) {
                    *investments.entry(h.currency.clone()).or_default() += h.value;
                }
            }
            Ok(json!({
                "today": today,
                "net_worth": net_worth(&accounts),
                "accounts": accounts.iter().map(|a| json!({
                    "name": account_name[&a.id], "kind": a.kind, "currency": a.currency, "balance": a.balance,
                })).collect::<Vec<_>>(),
                "investments": investments,
                "spent_this_month": totals(&spending_by_category(&this_month, &categories)),
            }))
        }
        "spending_by_category" => {
            let (start, txs) = month_txs(args)?;
            let budgets = store.list_budgets().map_err(err)?;
            let rows: Vec<Value> = spending_by_category(&txs, &categories)
                .into_iter()
                .map(|c| {
                    let budget = budgets
                        .iter()
                        .find(|b| Some(b.category_id) == c.category_id && b.currency == c.currency)
                        .map(|b| b.amount);
                    json!({"category": category(c.category_id), "currency": c.currency, "spent": c.spent, "budget": budget})
                })
                .collect();
            Ok(json!({"month": start.format("%Y-%m").to_string(), "categories": rows}))
        }
        "money_flow" => {
            let (start, txs) = month_txs(args)?;
            let currencies: std::collections::BTreeSet<&str> =
                txs.iter().map(|t| t.currency.as_str()).collect();
            let flows: Vec<Value> = currencies
                .into_iter()
                .map(|cur| {
                    let f = month_flows(&txs, &categories, cur);
                    let named = |v: &[jabuti_core::Flow]| {
                        v.iter().map(|x| json!({"category": category(x.category_id), "amount": x.amount})).collect::<Vec<_>>()
                    };
                    json!({"currency": cur, "income": named(&f.income), "spending": named(&f.spending), "saved": f.saved, "from_savings_or_credit": f.from_savings})
                })
                .collect();
            Ok(json!({"month": start.format("%Y-%m").to_string(), "flows": flows}))
        }
        "transactions" => {
            let date = |key: &str| -> Result<Option<NaiveDate>, String> {
                args[key]
                    .as_str()
                    .map(|s| s.parse().map_err(|_| format!("'{key}' must be YYYY-MM-DD")))
                    .transpose()
            };
            let (from, to) = (date("from")?, date("to")?);
            let words: Vec<String> = normalize(args["query"].as_str().unwrap_or(""))
                .split_whitespace()
                .map(str::to_owned)
                .collect();
            let wanted = args["category"].as_str().map(normalize);
            let limit = args["limit"]
                .as_u64()
                .map_or(50, |n| n as usize)
                .min(MAX_ROWS);
            let rows: Vec<Value> = store
                .transaction_rows()
                .map_err(err)?
                .into_iter()
                .filter(|r| account_name.contains_key(&r.transaction.account_id))
                .filter(|r| {
                    from.is_none_or(|d| r.transaction.date >= d)
                        && to.is_none_or(|d| r.transaction.date <= d)
                })
                .filter(|r| {
                    wanted
                        .as_ref()
                        .is_none_or(|w| normalize(category(r.transaction.category_id)) == *w)
                })
                .filter(|r| {
                    let text = normalize(&format!(
                        "{} {}",
                        r.transaction.description,
                        r.note.as_deref().unwrap_or("")
                    ));
                    let have: Vec<&str> = text.split_whitespace().collect();
                    words.iter().all(|w| have.contains(&w.as_str()))
                })
                .take(limit)
                .map(|r| {
                    let t = &r.transaction;
                    // Never `t.counterpart` (a CPF/CNPJ).
                    json!({
                        "date": t.date,
                        "description": mask_documents(&t.description),
                        "amount": t.amount,
                        "currency": t.currency,
                        "category": category(t.category_id),
                        "account": account_name[&t.account_id],
                        "installment": t.installment,
                        "note": r.note.as_deref().map(mask_documents),
                        "pending": t.pending,
                    })
                })
                .collect();
            Ok(json!({"transactions": rows, "limit": limit}))
        }
        "investments" => {
            let held: Vec<jabuti_core::Holding> = store
                .list_holdings()
                .map_err(err)?
                .into_iter()
                .filter(|h| account_name.contains_key(&h.account_id))
                .collect();
            let holdings: Vec<Value> = held
                .iter()
                .map(|h| {
                    json!({
                        "account": account_name[&h.account_id], "name": h.name, "code": h.code,
                        "class": h.class.as_str(), "quantity": h.quantity, "value": h.value,
                        "cost": h.cost, "gain": h.gain(), "currency": h.currency, "due_date": h.due_date,
                    })
                })
                .collect();
            let by_class: Vec<Value> = allocation(&held)
                .into_iter()
                .map(|c| json!({"class": c.class.as_str(), "currency": c.currency, "value": c.value}))
                .collect();
            let first = today.with_day(1).unwrap_or(today) - Months::new(11);
            let income: Vec<Value> = monthly_income(&trades()?)
                .into_iter()
                .filter(|((y, m), _)| {
                    NaiveDate::from_ymd_opt(*y, *m, 1).is_some_and(|d| d >= first)
                })
                .map(|((y, m), total)| json!({"month": format!("{y:04}-{m:02}"), "total": total}))
                .collect();
            let quotes_date = store
                .list_quotes()
                .map_err(err)?
                .iter()
                .map(|q| q.date)
                .max();
            Ok(
                json!({"holdings": holdings, "by_class": by_class, "income_by_month": income, "prices_from": quotes_date}),
            )
        }
        "investment_returns" => {
            let perf = performance(
                &trades()?,
                &store.prices().map_err(err)?,
                &store.rates(CDI).map_err(err)?,
                &store.price_history_days().map_err(err)?,
                today,
            );
            Ok(match perf {
                Some(p) => {
                    let mut v = serde_json::to_value(p).map_err(err)?;
                    // Daily points are too much text for a model: keep each month's last one.
                    if let Some(points) = v["points"].as_array_mut() {
                        let month = |p: &Value| p["date"].as_str().map(|d| d[..7].to_owned());
                        let ends: Vec<Value> = points
                            .iter()
                            .enumerate()
                            .filter(|(i, p)| points.get(i + 1).is_none_or(|n| month(n) != month(p)))
                            .map(|(_, p)| p.clone())
                            .collect();
                        *points = ends;
                    }
                    v
                }
                None => {
                    json!({"note": "Not enough history: import a B3 statement covering at least two month-ends."})
                }
            })
        }
        "investment_tax" => {
            let year = match args["year"].as_i64() {
                None => today.year(),
                Some(y) if (2000..=2100).contains(&y) => y as i32,
                Some(_) => return Err("'year' must be like 2026".into()),
            };
            let prices = store.prices().map_err(err)?;
            let owners = store.account_owners().map_err(err)?;
            let mut per_person: BTreeMap<String, Vec<jabuti_core::b3::Trade>> = BTreeMap::new();
            for t in trades()? {
                let who = owners
                    .get(&t.account_id)
                    .cloned()
                    .unwrap_or_else(|| "household".into());
                per_person.entry(who).or_default().push(t);
            }
            let people: Vec<Value> = per_person
                .into_iter()
                .map(|(person, trades)| {
                    let months = monthly_tax(&ledger(&trades).1, |t| tax_group(t, prices.class(t)));
                    let next_darf = months
                        .iter()
                        .filter_map(|m| m.darf.as_ref().map(|d| (m.year, m.month, d)))
                        .find(|(.., d)| d.due >= today)
                        .map(|(y, m, d)| json!({"month": format!("{y:04}-{m:02}"), "amount": d.amount, "due": d.due}));
                    let in_year: Vec<&TaxMonth> = months.iter().filter(|m| m.year == year).collect();
                    json!({"person": person, "months": in_year, "next_darf": next_darf})
                })
                .collect();
            Ok(json!({"year": year, "people": people}))
        }
        "subscriptions" => {
            let from = today - chrono::Days::new(400);
            let spending: Vec<_> = visible(
                store
                    .transactions_between(from, today + chrono::Days::new(1))
                    .map_err(err)?,
            );
            let rows: Vec<Value> = jabuti_core::recurring::detect(&spending, today)
                .into_iter()
                .map(|r| {
                    json!({
                        "name": mask_documents(&r.name),
                        "account": account_name.get(&r.account_id),
                        "period": r.period,
                        "amount": r.amount,
                        "previous_amount": r.previous_amount,
                        "currency": r.currency,
                        "last_charge": r.last_date,
                        "next_charge": r.next_date,
                        "per_month": r.monthly,
                    })
                })
                .collect();
            Ok(json!({"subscriptions": rows}))
        }
        _ => Err(format!("Unknown tool '{name}'.")),
    }
}

fn err(e: impl std::fmt::Display) -> String {
    format!("Jabuti data error: {e}")
}

fn month_arg(args: &Value, today: NaiveDate) -> Result<NaiveDate, String> {
    match args["month"].as_str() {
        None => Ok(today.with_day(1).unwrap_or(today)),
        Some(m) => NaiveDate::parse_from_str(&format!("{m}-01"), "%Y-%m-%d")
            .map_err(|_| "'month' must be YYYY-MM".to_owned()),
    }
}

fn totals(by_category: &[jabuti_core::categories::CategoryTotal]) -> BTreeMap<String, Decimal> {
    let mut out = BTreeMap::new();
    for c in by_category {
        *out.entry(c.currency.clone()).or_default() += c.spent;
    }
    out
}

/// Hides runs of 11+ digits (CPF, CNPJ, account numbers), even with . - / separators.
fn mask_documents(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let mut j = i;
            let mut digits = 0;
            while j < chars.len()
                && (chars[j].is_ascii_digit()
                    || (".-/".contains(chars[j])
                        && j + 1 < chars.len()
                        && chars[j + 1].is_ascii_digit()))
            {
                digits += chars[j].is_ascii_digit() as usize;
                j += 1;
            }
            if digits >= 11 {
                out.push_str("•••");
            } else {
                out.extend(&chars[i..j]);
            }
            i = j;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod claude_config_tests {
    use super::*;

    #[test]
    fn jabuti_joins_claude_settings_without_touching_the_rest() {
        let cmd = "/Applications/Jabuti.app/Contents/MacOS/jabuti-desktop";
        let fresh = add_to_claude_config("", cmd).unwrap();
        assert!(in_claude_config(&fresh, cmd));
        let before = r#"{"preferences":{"a":1},"mcpServers":{"other":{"command":"node"},"jabuti":{"command":"/old"}}}"#;
        assert!(
            !in_claude_config(before, cmd),
            "an old path counts as missing"
        );
        let after: Value =
            serde_json::from_str(&add_to_claude_config(before, cmd).unwrap()).unwrap();
        assert_eq!(after["preferences"]["a"], 1);
        assert_eq!(after["mcpServers"]["other"]["command"], "node");
        assert_eq!(after["mcpServers"]["jabuti"]["command"], cmd);
        assert!(
            add_to_claude_config("{\"a\": 1,}", cmd).is_err(),
            "a broken file is left alone"
        );
        assert!(add_to_claude_config("[]", cmd).is_err());
        assert!(add_to_claude_config(r#"{"mcpServers": 3}"#, cmd).is_err());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> (PathBuf, Store) {
        let dir = std::env::temp_dir().join(format!("jabuti-mcp-{}", jabuti_core::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("j.db");
        let store = Store::open(&path).unwrap();
        (path, store)
    }

    fn ask(db: &Path, lines: &[Value]) -> Vec<Value> {
        let input: String = lines.iter().map(|l| format!("{l}\n")).collect();
        let mut out = Vec::new();
        serve(db, input.as_bytes(), &mut out).unwrap();
        String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    fn call_tool(name: &str) -> Value {
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": name, "arguments": {}}})
    }

    #[test]
    fn answers_only_what_the_gate_allows() {
        let (db, store) = temp_db();
        let replies = ask(
            &db,
            &[
                json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}),
                json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
                call_tool("overview"),
            ],
        );
        assert_eq!(replies.len(), 2, "notifications get no reply");
        assert_eq!(replies[0]["result"]["serverInfo"]["name"], "jabuti");
        assert_eq!(replies[1]["result"]["isError"], true, "off by default");

        store.set_setting(ACCESS_KEY, "summaries").unwrap();
        let r = ask(&db, &[call_tool("overview"), call_tool("transactions")]);
        assert!(r[0]["result"].get("isError").is_none());
        let text = r[0]["result"]["content"][0]["text"].as_str().unwrap();
        assert!(serde_json::from_str::<Value>(text).unwrap()["net_worth"].is_object());
        assert_eq!(r[1]["result"]["isError"], true, "transactions need details");

        store.set_setting(ACCESS_KEY, "details").unwrap();
        let r = ask(
            &db,
            &[
                call_tool("transactions"),
                json!({"jsonrpc": "2.0", "id": 3, "method": "nope"}),
            ],
        );
        assert!(r[0]["result"].get("isError").is_none());
        assert_eq!(r[1]["error"]["code"], -32601);
    }

    #[test]
    fn masks_document_numbers_but_not_short_numbers() {
        assert_eq!(
            mask_documents("Pix para 123.456.789-09 ok"),
            "Pix para ••• ok"
        );
        assert_eq!(mask_documents("CNPJ 12.345.678/0001-95"), "CNPJ •••");
        assert_eq!(
            mask_documents("Parcela 3/10 em 2026-12-01"),
            "Parcela 3/10 em 2026-12-01"
        );
    }
}
