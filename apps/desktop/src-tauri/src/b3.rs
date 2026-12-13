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

/// Closes per ticker over time: today's file plus the month-ends kept in history.
struct Prices(HashMap<String, Vec<Quote>>);

impl Prices {
    fn load(store: &Store) -> jabuti_storage::Result<Self> {
        let mut map: HashMap<String, Vec<Quote>> = HashMap::new();
        for q in store
            .traded_price_history()?
            .into_iter()
            .chain(store.list_quotes()?)
        {
            map.entry(q.code.clone()).or_default().push(q);
        }
        for v in map.values_mut() {
            v.sort_by_key(|q| q.date);
        }
        Ok(Self(map))
    }

    /// The latest close on or before `day`. A ticker that left the exchange (renamed,
    /// merged) keeps its last close.
    fn at(&self, code: &str, day: NaiveDate) -> Option<&Quote> {
        let v = self.0.get(code)?;
        v[..v.partition_point(|q| q.date <= day)].last()
    }

    /// The exchange's own classification; tickers it never listed (bonds) are other.
    fn class(&self, code: &str) -> AssetClass {
        self.0
            .get(code)
            .and_then(|v| v.last())
            .map_or(AssetClass::Other, |q| q.class)
    }
}

/// Recomputes every B3 portfolio from its trades: today's holdings and balance at the
/// latest close, plus one balance per stored month-end so the net worth chart has the
/// real past (cost when the exchange has no price, e.g. Treasury bonds via a broker).
pub fn revalue(store: &mut Store, today: NaiveDate) -> jabuti_storage::Result<()> {
    let trades = store.list_trades()?;
    let prices = Prices::load(store)?;
    let days = store.price_history_days()?;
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
        let value_on = |day: NaiveDate, qty: Decimal, cost: Decimal, code: &str| {
            prices
                .at(code, day)
                .map_or(cost, |q| (q.close * qty).round_dp(2))
        };
        let (positions, _) = ledger(&trades);
        let holdings: Vec<Holding> = positions
            .into_iter()
            .filter(|p| p.quantity > Decimal::ZERO)
            .map(|p| Holding {
                id: stable_id(&format!("b3:holding:{account_id}:{}", p.ticker)),
                account_id,
                name: p.ticker.clone(),
                class: prices.class(&p.ticker),
                quantity: Some(p.quantity),
                value: value_on(today, p.quantity, p.cost, &p.ticker),
                cost: Some(p.cost),
                currency: "BRL".into(),
                due_date: None,
                code: Some(p.ticker),
            })
            .collect();
        store.replace_holdings(&[account_id], &holdings)?;
        account.balance = holdings.iter().map(|h| h.value).sum();
        store.upsert_account(&account)?;

        let first = first_position(&trades).unwrap_or(today);
        let mut snapshots: Vec<Snapshot> = days
            .iter()
            .filter(|d| **d >= first && **d < today)
            .map(|&day| {
                let until: Vec<Trade> = trades.iter().filter(|t| t.date <= day).cloned().collect();
                let balance = ledger(&until)
                    .0
                    .iter()
                    .filter(|p| p.quantity > Decimal::ZERO)
                    .map(|p| value_on(day, p.quantity, p.cost, &p.ticker))
                    .sum();
                Snapshot {
                    account_id,
                    date: day,
                    currency: account.currency.clone(),
                    balance,
                }
            })
            .collect();
        if let Some(before) = first.pred_opt().filter(|_| first < today) {
            // Nothing was held before the first purchase (see `net_worth_history`).
            snapshots.insert(
                0,
                Snapshot {
                    account_id,
                    date: before,
                    currency: account.currency.clone(),
                    balance: Decimal::ZERO,
                },
            );
        }
        snapshots.push(Snapshot {
            account_id,
            date: today,
            currency: account.currency.clone(),
            balance: account.balance,
        });
        store.upsert_snapshots(&snapshots)?;
    }
    Ok(())
}

/// The first day shares were held: statements often list income from before the first
/// purchase they show, and a portfolio worth zero is not history.
fn first_position(trades: &[Trade]) -> Option<NaiveDate> {
    trades
        .iter()
        .filter(|t| t.signed_qty > Decimal::ZERO && t.kind.changes_quantity())
        .map(|t| t.date)
        .min()
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .http_status_as_error(false)
        .build()
        .into()
}

/// The newest daily price file B3 published on or before `day` (holidays and weekends
/// have none; today's appears in the evening).
fn fetch_file(agent: &ureq::Agent, day: NaiveDate) -> Result<Vec<Quote>, String> {
    for back in 0..8 {
        let day = day - Days::new(back);
        if matches!(day.weekday(), Weekday::Sat | Weekday::Sun) {
            continue;
        }
        let url = format!(
            "https://bvmf.bmfbovespa.com.br/InstDados/SerHist/COTAHIST_D{}.ZIP",
            day.format("%d%m%Y")
        );
        let mut res = agent.get(&url).call().map_err(err)?;
        if res.status() == 404 {
            continue;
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
    Err(format!("B3 has no price file for the week before {day}"))
}

/// Month-ends from the first trade until last month that have no price file stored yet.
fn missing_month_ends(store: &Store, today: NaiveDate) -> Result<Vec<NaiveDate>, String> {
    let Some(first) = first_position(&store.list_trades().map_err(err)?) else {
        return Ok(Vec::new());
    };
    let have: BTreeSet<(i32, u32)> = store
        .price_history_days()
        .map_err(err)?
        .iter()
        .map(|d| (d.year(), d.month()))
        .collect();
    let this_month = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
    let mut month = NaiveDate::from_ymd_opt(first.year(), first.month(), 1).unwrap_or(first);
    let mut out = Vec::new();
    while month < this_month {
        let next = month + chrono::Months::new(1);
        if !have.contains(&(month.year(), month.month())) {
            out.push(next - Days::new(1));
        }
        month = next;
    }
    Ok(out)
}

/// Fetches today's prices (at most every 6 hours unless `force`) and, once, the
/// month-end prices the history still lacks; then revalues. Returns the date of the
/// prices in use.
#[tauri::command]
pub async fn refresh_quotes(app: AppHandle, force: bool) -> Result<Option<NaiveDate>, String> {
    tauri::async_runtime::spawn_blocking(move || refresh(&app.state::<Db>(), force))
        .await
        .map_err(err)?
}

pub fn refresh(db: &Db, force: bool) -> Result<Option<NaiveDate>, String> {
    let today = Local::now().date_naive();
    let (stale, months) = {
        let store = db.0.lock().map_err(err)?;
        if store.list_trades().map_err(err)?.is_empty() {
            return Ok(None);
        }
        let checked: i64 = store
            .setting(QUOTES_CHECKED)
            .map_err(err)?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let stale = force || now_ms() - checked >= 6 * 3600 * 1000;
        (stale, missing_month_ends(&store, today)?)
    };
    if !stale && months.is_empty() {
        return latest_quote(&*db.0.lock().map_err(err)?);
    }
    // Network without holding the lock; each file is stored as soon as it arrives, so an
    // interrupted backfill resumes where it stopped.
    let agent = agent();
    if stale {
        let quotes = fetch_file(&agent, today)?;
        let mut store = db.0.lock().map_err(err)?;
        store.upsert_quotes(&quotes).map_err(err)?;
        store
            .set_setting(QUOTES_CHECKED, &now_ms().to_string())
            .map_err(err)?;
    }
    for month_end in months {
        let quotes = fetch_file(&agent, month_end)?;
        db.0.lock()
            .map_err(err)?
            .add_price_history(&quotes)
            .map_err(err)?;
    }
    let mut store = db.0.lock().map_err(err)?;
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
    let prices = Prices::load(&store).map_err(err)?;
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
        .map(|y| tax_year(&trades, y, |t| prices.class(t)));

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
        quotes_date: latest_quote(&store)?,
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

    #[test]
    fn month_end_prices_give_the_portfolio_a_past() {
        use jabuti_core::b3::TradeKind;
        let mut store = Store::open_in_memory().unwrap();
        let account = account_for(None);
        store.upsert_account(&account).unwrap();
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        let buy = |date, code: &str, qty: i64, value: i64| Trade {
            id: jabuti_core::new_id(),
            account_id: account.id,
            date,
            kind: TradeKind::Buy,
            ticker: code.into(),
            broker: "XP".into(),
            quantity: Decimal::from(qty),
            signed_qty: Decimal::from(qty),
            price: None,
            value: Some(Decimal::from(value)),
        };
        store
            .import_trades(&[
                buy(d(2025, 1, 10), "ITSA4", 100, 1000),
                buy(d(2025, 2, 20), "RBRR11", 10, 900),
            ])
            .unwrap();
        let q = |code: &str, date, close: &str, class| Quote {
            code: code.into(),
            date,
            close: close.parse().unwrap(),
            class,
        };
        let today = d(2025, 4, 15);
        assert_eq!(
            missing_month_ends(&store, today).unwrap(),
            [d(2025, 1, 31), d(2025, 2, 28), d(2025, 3, 31)]
        );
        store
            .add_price_history(&[q("ITSA4", d(2025, 1, 31), "11", AssetClass::Stock)])
            .unwrap();
        store
            .add_price_history(&[
                q("ITSA4", d(2025, 2, 28), "12", AssetClass::Stock),
                q("RBRR11", d(2025, 2, 28), "95", AssetClass::Reit),
            ])
            .unwrap();
        // RBRR11 left the exchange: today's file no longer lists it.
        store
            .upsert_quotes(&[q("ITSA4", d(2025, 4, 14), "13", AssetClass::Stock)])
            .unwrap();
        assert_eq!(missing_month_ends(&store, today).unwrap(), [d(2025, 3, 31)]);
        revalue(&mut store, today).unwrap();

        let balances: Vec<(NaiveDate, String)> = store
            .list_snapshots()
            .unwrap()
            .into_iter()
            .map(|s| (s.date, s.balance.to_string()))
            .collect();
        assert_eq!(
            balances,
            [
                (d(2025, 1, 9), "0".into()),     // the day before the first purchase
                (d(2025, 1, 31), "1100".into()), // 100 x 11, before RBRR11 was bought
                (d(2025, 2, 28), "2150".into()), // 100 x 12 + 10 x 95
                (today, "2250".into()),          // ITSA4 at 13, RBRR11 at its last close
            ]
        );
        let rbrr = store
            .list_holdings()
            .unwrap()
            .into_iter()
            .find(|h| h.name == "RBRR11")
            .unwrap();
        assert_eq!(rbrr.class, AssetClass::Reit);
    }
}
