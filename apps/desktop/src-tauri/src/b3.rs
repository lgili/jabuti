//! B3 statements and the exchange's daily prices, kept as one "B3 portfolio" investment
//! account per person: its holdings and balance are recomputed from the trades whenever
//! trades or prices change.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use chrono::{Datelike, Days, Local, NaiveDate, Weekday};
use jabuti_core::b3::{
    Quote, TaxYear, Trade, cash_flow, ledger, monthly_income, period_return, tax_year,
};
use jabuti_core::budgets::parse_amount;
use jabuti_core::plan::{Plan, Target, plan};
use jabuti_core::tax::{monthly_tax, tax_group};
use jabuti_core::{Account, AccountKind, AssetClass, Holding, Snapshot, stable_id};
use jabuti_storage::Store;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

use crate::{Db, MonthTotal, belongs, clear_demo, err, now_ms};

pub const QUOTES_CHECKED: &str = "quotes_checked_at";
/// The Ibovespa, as the ETF that tracks it (it is in the exchange's price file).
const IBOV_PROXY: &str = "BOVA11";
const CDI: &str = "cdi";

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
            .traded_price_history(IBOV_PROXY)?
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

    /// Market value, or cost when the exchange never priced it.
    fn value(&self, code: &str, day: NaiveDate, qty: Decimal, cost: Decimal) -> Decimal {
        self.at(code, day)
            .map_or(cost, |q| (q.close * qty).round_dp(2))
    }

    /// What `trades` held at the end of `day`, at that day's prices.
    fn portfolio(&self, trades: &[Trade], day: NaiveDate) -> Decimal {
        let until: Vec<Trade> = trades.iter().filter(|t| t.date <= day).cloned().collect();
        ledger(&until)
            .0
            .iter()
            .filter(|p| p.quantity > Decimal::ZERO)
            .map(|p| self.value(&p.ticker, day, p.quantity, p.cost))
            .sum()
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
                value: prices.value(&p.ticker, today, p.quantity, p.cost),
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
                let balance = prices.portfolio(&trades, day);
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
/// Also the first purchase day itself: the base the benchmarks are compared from.
fn missing_month_ends(store: &Store, today: NaiveDate) -> Result<Vec<NaiveDate>, String> {
    let Some(first) = first_position(&store.list_trades().map_err(err)?) else {
        return Ok(Vec::new());
    };
    let days = store.price_history_days().map_err(err)?;
    // A month counts as done when it has a file from its last week.
    let have: BTreeSet<(i32, u32)> = days
        .iter()
        .filter(|d| (**d + Days::new(8)).month() != d.month())
        .map(|d| (d.year(), d.month()))
        .collect();
    let mut out = Vec::new();
    if !days
        .iter()
        .any(|d| *d <= first && *d + Days::new(7) >= first)
    {
        out.push(first);
    }
    let this_month = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
    let mut month = NaiveDate::from_ymd_opt(first.year(), first.month(), 1).unwrap_or(first);
    while month < this_month {
        let next = month + chrono::Months::new(1);
        if !have.contains(&(month.year(), month.month())) {
            out.push(next - Days::new(1));
        }
        month = next;
    }
    Ok(out)
}

/// The demo B3 portfolio with its made-up prices and CDI, valued like a real one.
pub fn load_demo(store: &mut Store, today: NaiveDate) -> jabuti_storage::Result<()> {
    use jabuti_core::demo;
    store.upsert_account(&demo::b3_account())?;
    store.import_trades(&demo::b3_trades(today))?;
    let prices = demo::b3_prices(today);
    let last = prices.iter().map(|q| q.date).max();
    let (latest, history): (Vec<Quote>, Vec<Quote>) =
        prices.into_iter().partition(|q| Some(q.date) == last);
    store.add_price_history(&history)?;
    store.upsert_quotes(&latest)?;
    store.add_rates(CDI, &demo::cdi(today))?;
    revalue(store, today)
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
        let trades = store.list_trades().map_err(err)?;
        if trades.is_empty() {
            return Ok(None);
        }
        // Demo prices are made up; real ones would mix with them.
        let demo = jabuti_core::demo::b3_account().id;
        if trades.iter().all(|t| t.account_id == demo) {
            return latest_quote(&store);
        }
        let checked: i64 = store
            .setting(QUOTES_CHECKED)
            .map_err(err)?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let stale = force || now_ms() - checked >= 6 * 3600 * 1000;
        (stale, missing_month_ends(&store, today)?)
    };
    let no_cdi =
        db.0.lock()
            .map_err(err)?
            .rates(CDI)
            .map_err(err)?
            .is_empty();
    if !stale && months.is_empty() && !no_cdi {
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
    let (cdi_from, no_cdi) = {
        let store = db.0.lock().map_err(err)?;
        match store.rates(CDI).map_err(err)?.last() {
            Some((d, _)) => (d.succ_opt(), false),
            None => (first_position(&store.list_trades().map_err(err)?), true),
        }
    };
    // The central bank's API is often down: the benchmark then waits for the next refresh.
    if (stale || no_cdi)
        && let Some(from) = cdi_from.filter(|f| *f < today)
        && let Ok(rates) = fetch_cdi(&agent, from, today)
    {
        db.0.lock()
            .map_err(err)?
            .add_rates(CDI, &rates)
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

/// Daily CDI (percent per day) from the central bank's public series 12.
fn fetch_cdi(
    agent: &ureq::Agent,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<(NaiveDate, Decimal)>, String> {
    #[derive(Deserialize)]
    struct Row {
        data: String,
        valor: String,
    }
    let url = format!(
        "https://api.bcb.gov.br/dados/serie/bcdata.sgs.12/dados?formato=json&dataInicial={}&dataFinal={}",
        from.format("%d/%m/%Y"),
        to.format("%d/%m/%Y")
    );
    let mut res = agent.get(&url).call().map_err(err)?;
    if res.status() == 404 {
        return Ok(Vec::new()); // no business day in the range yet
    }
    if !res.status().is_success() {
        return Err(format!("central bank: HTTP {}", res.status()));
    }
    let rows: Vec<Row> = res.body_mut().read_json().map_err(err)?;
    Ok(rows
        .into_iter()
        .filter_map(|r| {
            Some((
                NaiveDate::parse_from_str(&r.data, "%d/%m/%Y").ok()?,
                r.valor.parse().ok()?,
            ))
        })
        .collect())
}

/// Returns since the first purchase, as fractions (0.12 = 12%).
#[derive(Serialize, Debug, PartialEq)]
pub struct ReturnPoint {
    date: NaiveDate,
    portfolio: Decimal,
    cdi: Option<Decimal>,
    ibov: Option<Decimal>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct ReturnWindow {
    /// "ytd", "12m" or "all".
    key: &'static str,
    /// Where the window really starts (later than asked when history is shorter).
    from: NaiveDate,
    portfolio: Decimal,
    cdi: Option<Decimal>,
    ibov: Option<Decimal>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Performance {
    points: Vec<ReturnPoint>,
    windows: Vec<ReturnWindow>,
}

/// Time-weighted return of `trades` between valuation days (the month-ends with prices,
/// and today), chained, next to the CDI and the Ibovespa over the same days.
fn performance(
    trades: &[Trade],
    prices: &Prices,
    cdi: &[(NaiveDate, Decimal)],
    days: &[NaiveDate],
    today: NaiveDate,
) -> Option<Performance> {
    // From the end of the first purchase day: the first contribution is the base, not a flow.
    let start = first_position(trades)?;
    let mut dates: Vec<NaiveDate> = std::iter::once(start)
        .chain(days.iter().copied().filter(|d| *d > start && *d < today))
        .collect();
    dates.push(today);
    if dates.len() < 3 {
        return None;
    }
    // CDI index level on each day: the product of daily factors up to it.
    let mut level = Decimal::ONE;
    let cdi_level: Vec<(NaiveDate, Decimal)> = cdi
        .iter()
        .map(|(d, r)| {
            level *= Decimal::ONE + r / Decimal::ONE_HUNDRED;
            (*d, level)
        })
        .collect();
    let cdi_at = |d: NaiveDate| -> Option<Decimal> {
        let i = cdi_level.partition_point(|(day, _)| *day <= d);
        match i {
            0 if cdi.first().is_some_and(|(f, _)| *f > d + Days::new(5)) => None,
            0 => Some(Decimal::ONE),
            _ => Some(cdi_level[i - 1].1),
        }
    };
    let ibov_at = |d: NaiveDate| prices.at(IBOV_PROXY, d).map(|q| q.close);
    let (cdi0, ibov0) = (cdi_at(start), ibov_at(start));
    let covered = |d: NaiveDate| cdi.last().is_some_and(|(l, _)| *l + Days::new(7) >= d);

    let mut growth = Decimal::ONE;
    let mut prev = (start, prices.portfolio(trades, start));
    let mut points = vec![ReturnPoint {
        date: start,
        portfolio: Decimal::ZERO,
        cdi: cdi0.map(|_| Decimal::ZERO),
        ibov: ibov0.map(|_| Decimal::ZERO),
    }];
    for &d in &dates[1..] {
        let value = prices.portfolio(trades, d);
        let flows: Vec<(NaiveDate, Decimal)> = trades
            .iter()
            .filter(|t| t.date > prev.0 && t.date <= d)
            .filter_map(|t| cash_flow(t).map(|f| (t.date, f)))
            .collect();
        if let Some(r) = period_return(prev, (d, value), &flows) {
            growth *= Decimal::ONE + r;
        }
        prev = (d, value);
        let rel = |a: Option<Decimal>, b: Option<Decimal>| match (a, b) {
            (Some(a), Some(b)) if !b.is_zero() => Some((a / b - Decimal::ONE).round_dp(6)),
            _ => None,
        };
        points.push(ReturnPoint {
            date: d,
            portfolio: (growth - Decimal::ONE).round_dp(6),
            cdi: rel(cdi_at(d).filter(|_| covered(d)), cdi0),
            ibov: rel(ibov_at(d), ibov0),
        });
    }

    let window = |key: &'static str, target: NaiveDate| {
        let first = points
            .iter()
            .rev()
            .find(|p| p.date <= target)
            .unwrap_or(&points[0]);
        let last = points.last()?;
        let over = |a: Option<Decimal>, b: Option<Decimal>| match (a, b) {
            (Some(a), Some(b)) => {
                Some(((Decimal::ONE + a) / (Decimal::ONE + b) - Decimal::ONE).round_dp(6))
            }
            _ => None,
        };
        Some(ReturnWindow {
            key,
            from: first.date,
            portfolio: over(Some(last.portfolio), Some(first.portfolio))?,
            cdi: over(last.cdi, first.cdi),
            ibov: over(last.ibov, first.ibov),
        })
    };
    let new_year = NaiveDate::from_ymd_opt(today.year() - 1, 12, 31)?;
    let windows = [
        window("ytd", new_year),
        window("12m", today - chrono::Months::new(12)),
        window("all", start),
    ]
    .into_iter()
    .flatten()
    .collect();
    Some(Performance { points, windows })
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
    performance: Option<Performance>,
    /// The next DARF still to pay, for one person's view.
    next_darf: Option<NextDarf>,
}

#[derive(Serialize)]
pub struct NextDarf {
    year: i32,
    month: u32,
    amount: Decimal,
    due: NaiveDate,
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
    let (positions, sales) = ledger(&trades);
    let oversold = positions
        .into_iter()
        .filter(|p| p.oversold > Decimal::ZERO)
        .map(|p| p.ticker)
        .collect();
    // A DARF is per person: none for a view mixing several people's portfolios.
    let one_person = owner.is_some() || b3_owners.len() <= 1;
    let next_darf = one_person
        .then(|| monthly_tax(&sales, |t| tax_group(t, prices.class(t))))
        .into_iter()
        .flatten()
        .filter_map(|m| m.darf.map(|d| (m.year, m.month, d)))
        .find(|(.., d)| d.due >= today)
        .map(|(year, month, d)| NextDarf {
            year,
            month,
            amount: d.amount,
            due: d.due,
        });
    Ok(InvestmentReport {
        years,
        owners: b3_owners.into_iter().collect(),
        tax,
        income,
        income_total,
        quotes_date: latest_quote(&store)?,
        oversold,
        performance: performance(
            &trades,
            &prices,
            &store.rates(CDI).map_err(err)?,
            &store.price_history_days().map_err(err)?,
            today,
        ),
        next_darf,
    })
}

/// What to buy with `amount` (as typed; empty = just show the mix) to move this view
/// towards its target mix. Only what the exchange prices takes part.
#[tauri::command]
pub fn contribution_plan(
    db: State<'_, Db>,
    owner: Option<String>,
    amount: String,
) -> Result<Plan, String> {
    let amount = if amount.trim().is_empty() {
        Decimal::ZERO
    } else {
        parse_amount(&amount)
            .filter(|a| *a >= Decimal::ZERO)
            .ok_or("type an amount, e.g. 1000 or 1.500,00")?
    };
    let store = db.0.lock().map_err(err)?;
    let owners = store.account_owners().map_err(err)?;
    let prices = Prices::load(&store).map_err(err)?;
    let targets = store.targets(owner.as_deref().unwrap_or("")).map_err(err)?;
    Ok(contribution(
        &store.list_holdings().map_err(err)?,
        &owners,
        owner.as_deref(),
        &prices,
        &targets,
        amount,
        Local::now().date_naive(),
    ))
}

fn contribution(
    holdings: &[Holding],
    owners: &HashMap<Uuid, String>,
    owner: Option<&str>,
    prices: &Prices,
    targets: &[Target],
    amount: Decimal,
    today: NaiveDate,
) -> Plan {
    let price = |t: &str| prices.at(t, today).map(|q| q.close);
    let held: Vec<(String, Decimal)> = holdings
        .iter()
        .filter(|h| belongs(owners, h.account_id, owner))
        .filter_map(|h| {
            let code = h.code.as_deref()?;
            price(code).map(|_| (code.to_string(), h.value))
        })
        .collect();
    plan(&held, targets, amount, price)
}

#[tauri::command]
pub fn set_targets(
    db: State<'_, Db>,
    owner: Option<String>,
    targets: Vec<Target>,
) -> Result<(), String> {
    let mut clean: Vec<Target> = Vec::new();
    for t in targets {
        let ticker = t.ticker.trim().to_uppercase();
        if ticker.is_empty()
            || ticker.len() > 12
            || !ticker.chars().all(|c| c.is_ascii_alphanumeric())
        {
            return Err(format!("\"{ticker}\" is not a ticker like BOVA11"));
        }
        if t.weight <= Decimal::ZERO {
            return Err(format!("give {ticker} a share above 0%"));
        }
        if clean.iter().any(|c| c.ticker == ticker) {
            return Err(format!("{ticker} is listed twice"));
        }
        clean.push(Target {
            ticker,
            weight: t.weight,
        });
    }
    db.0.lock()
        .map_err(err)?
        .set_targets(owner.as_deref().unwrap_or(""), &clean)
        .map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_contribution_buys_only_priced_targets_below_their_share() {
        let mut store = Store::open_in_memory().unwrap();
        let today = Local::now().date_naive();
        load_demo(&mut store, today).unwrap();
        let prices = Prices::load(&store).unwrap();
        let t = |ticker: &str, w: i64| Target {
            ticker: ticker.into(),
            weight: Decimal::from(w),
        };
        let targets = [t("BOVA11", 50), t("HGLG11", 30), t("NOPE11", 20)];
        let p = contribution(
            &store.list_holdings().unwrap(),
            &store.account_owners().unwrap(),
            None,
            &prices,
            &targets,
            Decimal::from(5000),
            today,
        );
        let nope = p.lines.iter().find(|l| l.ticker == "NOPE11").unwrap();
        assert_eq!((nope.price, nope.quantity), (None, Decimal::ZERO));
        assert!(p.invested > Decimal::ZERO && p.invested + p.leftover == Decimal::from(5000));
        // Tesouro and CDBs have no exchange price: not in the mix.
        assert!(
            p.lines
                .iter()
                .all(|l| l.price.is_some() || l.ticker == "NOPE11")
        );
        assert!(
            p.lines
                .iter()
                .any(|l| l.ticker == "TAEE11" && l.target.is_zero())
        );
    }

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
            [
                d(2025, 1, 10),
                d(2025, 1, 31),
                d(2025, 2, 28),
                d(2025, 3, 31)
            ]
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
        assert_eq!(
            missing_month_ends(&store, today).unwrap(),
            [d(2025, 1, 10), d(2025, 3, 31)]
        );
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

    #[test]
    fn returns_chain_month_by_month_next_to_cdi_and_ibovespa() {
        use jabuti_core::b3::TradeKind;
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        let buy = Trade {
            id: jabuti_core::new_id(),
            account_id: Uuid::nil(),
            date: d(2025, 1, 10),
            kind: TradeKind::Buy,
            ticker: "ITSA4".into(),
            broker: "XP".into(),
            quantity: Decimal::from(100),
            signed_qty: Decimal::from(100),
            price: None,
            value: Some(Decimal::from(1000)),
        };
        let q = |code: &str, date, close: i64| Quote {
            code: code.into(),
            date,
            close: Decimal::from(close),
            class: AssetClass::Stock,
        };
        let prices = Prices(HashMap::from([
            (
                "ITSA4".to_string(),
                vec![
                    q("ITSA4", d(2025, 1, 31), 11),
                    q("ITSA4", d(2025, 2, 28), 12),
                    q("ITSA4", d(2025, 3, 7), 13),
                ],
            ),
            (
                IBOV_PROXY.to_string(),
                vec![
                    q(IBOV_PROXY, d(2024, 12, 30), 100),
                    q(IBOV_PROXY, d(2025, 1, 31), 105),
                    q(IBOV_PROXY, d(2025, 2, 28), 110),
                ],
            ),
        ]));
        let cdi: Vec<(NaiveDate, Decimal)> = (0..70)
            .map(|i| (d(2025, 1, 1) + Days::new(i), "0.04".parse().unwrap()))
            .collect();
        let today = d(2025, 3, 10);
        let perf = performance(
            &[buy],
            &prices,
            &cdi,
            &[d(2025, 1, 31), d(2025, 2, 28)],
            today,
        )
        .unwrap();
        let got: Vec<(NaiveDate, String, Option<String>)> = perf
            .points
            .iter()
            .map(|p| {
                (
                    p.date,
                    p.portfolio.normalize().to_string(),
                    p.ibov.map(|v| v.normalize().to_string()),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                (d(2025, 1, 10), "0".into(), Some("0".into())),
                (d(2025, 1, 31), "0.1".into(), Some("0.05".into())),
                (d(2025, 2, 28), "0.2".into(), Some("0.1".into())),
                (today, "0.3".into(), Some("0.1".into())),
            ]
        );
        // CDI: 0.04% a day compounded over the 59 days from 10 Jan to 10 Mar.
        let want = (1.0004f64.powi(59) - 1.0) * 100.0;
        let cdi_pct: f64 = perf.points[3]
            .cdi
            .unwrap()
            .to_string()
            .parse::<f64>()
            .unwrap()
            * 100.0;
        assert!((cdi_pct - want).abs() < 0.001, "{cdi_pct} vs {want}");
        let all = perf.windows.iter().find(|w| w.key == "all").unwrap();
        assert_eq!(
            (all.from, all.portfolio.normalize().to_string()),
            (d(2025, 1, 10), "0.3".into())
        );
    }
}
