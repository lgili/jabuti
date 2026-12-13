//! B3 statements and the exchange's daily prices, kept as one "B3 portfolio" investment
//! account per person: its holdings and balance are recomputed from the trades whenever
//! trades or prices change.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use chrono::{Datelike, Days, Local, NaiveDate, Weekday};
use jabuti_core::b3::{Quote, TaxYear, Trade, ledger, monthly_income, tax_year};
use jabuti_core::{Account, AccountKind, AssetClass, Holding, Snapshot, stable_id};
use jabuti_storage::Store;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

use crate::{Db, MonthTotal, belongs, clear_demo, err, now_ms};

const QUOTES_CHECKED: &str = "quotes_checked_at";

fn account_for(owner: Option<&str>) -> Account {
    Account {
        id: stable_id(&format!("b3:account:{}", owner.unwrap_or(""))),
        name: "B3 portfolio".into(),
        institution: "B3".into(),
        kind: AccountKind::Investment,
        currency: "BRL".into(),
        balance: Decimal::ZERO,
    }
}

#[derive(Deserialize)]
pub struct B3File {
    name: String,
    bytes: Vec<u8>,
}

#[derive(Serialize)]
pub struct B3Outcome {
    /// Trades not seen before.
    added: usize,
    /// Rows already imported (from this or an overlapping file).
    known: usize,
    skipped: usize,
    /// Files that are not B3 statements, with why.
    rejected: Vec<String>,
}

/// Imports B3 "Negociação"/"Movimentação" spreadsheets into `owner`'s B3 portfolio.
#[tauri::command]
pub fn import_b3(
    db: State<'_, Db>,
    owner: Option<String>,
    files: Vec<B3File>,
) -> Result<B3Outcome, String> {
    let owner = owner.as_deref().map(str::trim).filter(|o| !o.is_empty());
    let mut store = db.0.lock().map_err(err)?;
    clear_demo(&mut store)?;
    let account = account_for(owner);
    let mut out = B3Outcome {
        added: 0,
        known: 0,
        skipped: 0,
        rejected: Vec::new(),
    };
    let mut parsed = Vec::new();
    for f in &files {
        match jabuti_import::b3::parse(&f.bytes, account.id) {
            Ok(p) => parsed.push(p),
            Err(e) => out.rejected.push(format!("{}: {e}", f.name)),
        }
    }
    if parsed.is_empty() {
        return Ok(out);
    }
    if !store
        .list_accounts()
        .map_err(err)?
        .iter()
        .any(|a| a.id == account.id)
    {
        store.upsert_account(&account).map_err(err)?;
        store.set_account_owner(account.id, owner).map_err(err)?;
    }
    for p in parsed {
        let added = store.import_trades(&p.trades).map_err(err)?;
        out.added += added;
        out.known += p.trades.len() - added;
        out.skipped += p.skipped;
    }
    revalue(&mut store, Local::now().date_naive()).map_err(err)?;
    Ok(out)
}

/// Recomputes every B3 portfolio from its trades at the latest prices (cost when the
/// exchange has no price, e.g. Treasury bonds bought through a broker).
// shortcut: history starts on the day of the first import (no backfill from old prices);
// rebuild past balances from trades x historical closes if people ask for it.
pub fn revalue(store: &mut Store, today: NaiveDate) -> jabuti_storage::Result<()> {
    let trades = store.list_trades()?;
    let quotes: HashMap<String, Quote> = store
        .list_quotes()?
        .into_iter()
        .map(|q| (q.code.clone(), q))
        .collect();
    let mut by_account: BTreeMap<Uuid, Vec<Trade>> = BTreeMap::new();
    for t in trades {
        by_account.entry(t.account_id).or_default().push(t);
    }
    let mut known = store.list_accounts()?;
    known.extend(store.list_hidden_accounts()?);
    for (account_id, trades) in by_account {
        let Some(mut account) = known.iter().find(|a| a.id == account_id).cloned() else {
            continue;
        };
        let (positions, _) = ledger(&trades);
        let holdings: Vec<Holding> = positions
            .into_iter()
            .filter(|p| p.quantity > Decimal::ZERO)
            .map(|p| {
                let quote = quotes.get(&p.ticker);
                Holding {
                    id: stable_id(&format!("b3:holding:{account_id}:{}", p.ticker)),
                    account_id,
                    name: p.ticker.clone(),
                    class: class_of(&quotes, &p.ticker),
                    quantity: Some(p.quantity),
                    value: quote.map_or(p.cost, |q| (q.close * p.quantity).round_dp(2)),
                    cost: Some(p.cost),
                    currency: "BRL".into(),
                    due_date: None,
                    code: Some(p.ticker),
                }
            })
            .collect();
        store.replace_holdings(&[account_id], &holdings)?;
        account.balance = holdings.iter().map(|h| h.value).sum();
        store.upsert_account(&account)?;
        store.upsert_snapshots(&[Snapshot {
            account_id,
            date: today,
            currency: account.currency.clone(),
            balance: account.balance,
        }])?;
    }
    Ok(())
}

/// The exchange's own classification; tickers it never listed (bonds, delisted) are other.
fn class_of(quotes: &HashMap<String, Quote>, ticker: &str) -> AssetClass {
    quotes.get(ticker).map_or(AssetClass::Other, |q| q.class)
}

/// Downloads the latest daily price file B3 has published (it appears in the evening, so
/// before that the previous trading day's is used).
fn fetch_quotes(today: NaiveDate) -> Result<Vec<Quote>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .http_status_as_error(false)
        .build()
        .into();
    for back in 0..8 {
        let day = today - Days::new(back);
        if matches!(day.weekday(), Weekday::Sat | Weekday::Sun) {
            continue;
        }
        let url = format!(
            "https://bvmf.bmfbovespa.com.br/InstDados/SerHist/COTAHIST_D{}.ZIP",
            day.format("%d%m%Y")
        );
        let mut res = agent.get(&url).call().map_err(err)?;
        if res.status() == 404 {
            continue; // holiday, or today's file is not out yet
        }
        if !res.status().is_success() {
            return Err(format!("B3 price file: HTTP {}", res.status()));
        }
        let bytes = res
            .body_mut()
            .with_config()
            .limit(50 * 1024 * 1024)
            .read_to_vec()
            .map_err(err)?;
        return jabuti_import::cotahist::parse_zip(&bytes).map_err(err);
    }
    Err("B3 has no price file for the last week".into())
}

/// Fetches prices if there are B3 trades and the last check is older than 6 hours (or
/// `force`), then revalues. Returns the date of the prices in use.
#[tauri::command]
pub async fn refresh_quotes(app: AppHandle, force: bool) -> Result<Option<NaiveDate>, String> {
    tauri::async_runtime::spawn_blocking(move || refresh(&app.state::<Db>(), force))
        .await
        .map_err(err)?
}

pub fn refresh(db: &Db, force: bool) -> Result<Option<NaiveDate>, String> {
    {
        let store = db.0.lock().map_err(err)?;
        if store.list_trades().map_err(err)?.is_empty() {
            return Ok(None);
        }
        let checked: i64 = store
            .setting(QUOTES_CHECKED)
            .map_err(err)?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if !force && now_ms() - checked < 6 * 3600 * 1000 {
            return latest_quote(&store);
        }
    }
    let today = Local::now().date_naive();
    let quotes = fetch_quotes(today)?; // network, without holding the lock
    let mut store = db.0.lock().map_err(err)?;
    store.upsert_quotes(&quotes).map_err(err)?;
    store
        .set_setting(QUOTES_CHECKED, &now_ms().to_string())
        .map_err(err)?;
    revalue(&mut store, today).map_err(err)?;
    latest_quote(&store)
}

fn latest_quote(store: &Store) -> Result<Option<NaiveDate>, String> {
    Ok(store
        .list_quotes()
        .map_err(err)?
        .iter()
        .map(|q| q.date)
        .max())
}

#[derive(Serialize)]
pub struct InvestmentReport {
    /// Years with trades, newest first.
    years: Vec<i32>,
    /// People with a B3 portfolio: a tax return is per person.
    owners: Vec<String>,
    /// `None` when no B3 statement was imported for this view.
    tax: Option<TaxYear>,
    /// Income received per month, last 12 months, oldest first.
    income: Vec<MonthTotal>,
    income_total: Decimal,
    /// Date of the prices holdings are valued at.
    quotes_date: Option<NaiveDate>,
    /// Tickers sold beyond what the statements show bought: a statement is missing.
    oversold: Vec<String>,
}

#[tauri::command]
pub fn investment_report(
    db: State<'_, Db>,
    owner: Option<String>,
    year: Option<i32>,
) -> Result<InvestmentReport, String> {
    let store = db.0.lock().map_err(err)?;
    let owners = store.account_owners().map_err(err)?;
    let all = store.list_trades().map_err(err)?;
    let b3_owners: BTreeSet<String> = all
        .iter()
        .filter_map(|t| owners.get(&t.account_id).cloned())
        .collect();
    let trades: Vec<Trade> = all
        .into_iter()
        .filter(|t| belongs(&owners, t.account_id, owner.as_deref()))
        .collect();
    let quotes: HashMap<String, Quote> = store
        .list_quotes()
        .map_err(err)?
        .into_iter()
        .map(|q| (q.code.clone(), q))
        .collect();
    let mut years: Vec<i32> = trades
        .iter()
        .map(|t| t.date.year())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .rev()
        .collect();
    let today = Local::now().date_naive();
    // The return filed this year is about last year.
    let default_year = today.year() - 1;
    if !years.is_empty() && !years.contains(&default_year) && years[0] > default_year {
        years.push(default_year);
        years.sort_unstable_by(|a, b| b.cmp(a));
    }
    let year = year
        .or_else(|| years.iter().copied().find(|&y| y <= default_year))
        .or(years.first().copied());
    let tax = year
        .filter(|_| !trades.is_empty())
        .map(|y| tax_year(&trades, y, |t| class_of(&quotes, t)));

    let first = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today)
        - chrono::Months::new(11);
    let income: Vec<MonthTotal> = monthly_income(&trades)
        .into_iter()
        .filter(|((y, m), _)| NaiveDate::from_ymd_opt(*y, *m, 1).is_some_and(|d| d >= first))
        .map(|((y, m), total)| MonthTotal {
            month: format!("{y:04}-{m:02}"),
            total,
        })
        .collect();
    let income_total = income.iter().map(|m| m.total).sum();
    let oversold = ledger(&trades)
        .0
        .into_iter()
        .filter(|p| p.oversold > Decimal::ZERO)
        .map(|p| p.ticker)
        .collect();
    Ok(InvestmentReport {
        years,
        owners: b3_owners.into_iter().collect(),
        tax,
        income,
        income_total,
        quotes_date: quotes.values().map(|q| q.date).max(),
        oversold,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statement_plus_prices_becomes_a_valued_portfolio() {
        let mut store = Store::open_in_memory().unwrap();
        let account = account_for(Some("Ana"));
        store.upsert_account(&account).unwrap();
        let bytes = include_bytes!("../../../../crates/import/tests/fixtures/b3-movimentacao.xlsx");
        let parsed = jabuti_import::b3::parse(bytes, account.id).unwrap();
        store.import_trades(&parsed.trades).unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        store
            .upsert_quotes(&[Quote {
                code: "BOVA11".into(),
                date: day,
                close: "162.67".parse().unwrap(),
                class: AssetClass::Etf,
            }])
            .unwrap();
        revalue(&mut store, day).unwrap();

        let holdings = store.list_holdings().unwrap();
        assert_eq!(holdings.len(), 1); // HGLG11 only paid income, never bought here
        let h = &holdings[0];
        assert_eq!(h.quantity, Some(Decimal::from(6)));
        assert_eq!(h.value.to_string(), "976.02");
        assert_eq!(h.cost.map(|c| c.to_string()), Some("723".into()));
        assert_eq!(h.class, AssetClass::Etf);
        let balance = store.list_accounts().unwrap()[0].balance;
        assert_eq!(balance.to_string(), "976.02");
    }
}
