//! B3 statements and the exchange's daily prices, kept as one "B3 portfolio" investment
//! account per person: its holdings and balance are recomputed from the trades whenever
//! trades or prices change. Trades in another currency (a table of one's own) are kept the
//! same way in one more portfolio per currency, priced with the person's own Tiingo key and
//! turned into reais with the central bank's rates; Brazil's tax figures leave them out.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use chrono::{Datelike, Days, Local, NaiveDate, Weekday};
use jabuti_core::b3::{BrokerNote, Quote, TaxYear, Trade, ledger, monthly_income, tax_year};
use jabuti_core::budgets::parse_amount;
use jabuti_core::plan::{Plan, Target, plan};
use jabuti_core::returns::{CDI, Performance, Prices, first_position, performance};
use jabuti_core::tax::{TaxGroup, exemption_room, monthly_tax, tax_group};
use jabuti_core::{Account, AccountKind, Holding, Snapshot, stable_id};
use jabuti_storage::Store;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, State};
use uuid::Uuid;

use crate::{Db, MonthTotal, belongs, clear_demo, err, now_ms};

pub const QUOTES_CHECKED: &str = "quotes_checked_at";

fn account_for(owner: Option<&str>) -> Account {
    Account {
        id: stable_id(&format!("b3:account:{}", owner.unwrap_or(""))),
        name: "B3 portfolio".into(),
        institution: "B3".into(),
        kind: AccountKind::Investment,
        currency: "BRL".into(),
        balance: Decimal::ZERO,
        credit_limit: None,
    }
}

/// `owner`'s portfolio kept in `currency`, for trades made abroad.
fn abroad_account(owner: Option<&str>, currency: &str) -> Account {
    Account {
        id: stable_id(&format!("b3:account:{}:{currency}", owner.unwrap_or(""))),
        name: if currency == "USD" {
            "US portfolio".into()
        } else {
            format!("Portfolio in {currency}")
        },
        institution: "Abroad".into(),
        kind: AccountKind::Investment,
        currency: currency.into(),
        balance: Decimal::ZERO,
        credit_limit: None,
    }
}

/// The portfolios kept in another currency.
fn abroad_ids(store: &Store) -> jabuti_storage::Result<BTreeSet<Uuid>> {
    let mut accounts = store.list_accounts()?;
    accounts.extend(store.list_hidden_accounts()?);
    Ok(accounts
        .into_iter()
        .filter(|a| a.kind == AccountKind::Investment && a.currency != "BRL")
        .map(|a| a.id)
        .collect())
}

/// The trades Brazil's figures are about (tax, DARF, CDI and Ibovespa): those in reais.
pub(crate) fn home_trades(store: &Store) -> Result<Vec<Trade>, String> {
    let abroad = abroad_ids(store).map_err(err)?;
    let mut trades = store.list_trades().map_err(err)?;
    trades.retain(|t| !abroad.contains(&t.account_id));
    Ok(trades)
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
    /// Brokerage notes read (new or already known).
    notes: usize,
    /// Notes for days with no trades here yet: their B3 statement is still to import.
    notes_waiting: usize,
}

/// Imports B3 "Negociação"/"Movimentação" spreadsheets, and brokerage notes in PDF, into
/// `owner`'s B3 portfolio.
#[tauri::command]
pub fn import_b3(
    db: State<'_, Db>,
    owner: Option<String>,
    files: Vec<B3File>,
) -> Result<B3Outcome, String> {
    let mut store = db.0.lock().map_err(err)?;
    import_files(&mut store, owner.as_deref(), &files)
}

fn import_files(
    store: &mut Store,
    owner: Option<&str>,
    files: &[B3File],
) -> Result<B3Outcome, String> {
    let owner = owner.map(str::trim).filter(|o| !o.is_empty());
    clear_demo(store)?;
    let account = account_for(owner);
    let mut out = B3Outcome {
        added: 0,
        known: 0,
        skipped: 0,
        rejected: Vec::new(),
        notes: 0,
        notes_waiting: 0,
    };
    let mut parsed = Vec::new();
    let mut notes = Vec::new();
    // A row in another currency goes to that currency's portfolio, made on first use.
    let abroad: std::cell::RefCell<BTreeMap<String, Account>> = Default::default();
    let account_of = |currency: Option<&str>| {
        Some(match currency {
            None => account.id,
            Some(c) => {
                abroad
                    .borrow_mut()
                    .entry(c.to_owned())
                    .or_insert_with(|| abroad_account(owner, c))
                    .id
            }
        })
    };
    for f in files {
        if jabuti_import::note::looks_like_pdf(&f.bytes) {
            match jabuti_import::note::parse_pdf(&f.bytes) {
                Ok(read) => notes.extend(read.into_iter().map(|n| BrokerNote {
                    account_id: account.id,
                    date: n.date,
                    fees: n.fees,
                    withheld: n.withheld,
                    net: n.net,
                })),
                Err(e) => out.rejected.push(format!("{}: {e}", f.name)),
            }
            continue;
        }
        match jabuti_import::b3::parse_with(&f.bytes, &account_of) {
            Ok(p) => parsed.push(p),
            Err(e) => out.rejected.push(format!("{}: {e}", f.name)),
        }
    }
    if parsed.is_empty() && notes.is_empty() {
        return Ok(out);
    }
    // Each portfolio that got something, made when it isn't there yet.
    let mut known = store.list_accounts().map_err(err)?;
    known.extend(store.list_hidden_accounts().map_err(err)?);
    let used = |id: Uuid| {
        parsed
            .iter()
            .any(|p| p.trades.iter().any(|t| t.account_id == id))
    };
    let home = Some(account.clone()).filter(|a| !notes.is_empty() || used(a.id));
    let abroad = abroad.into_inner().into_values().filter(|a| used(a.id));
    for a in home.into_iter().chain(abroad) {
        if !known.iter().any(|k| k.id == a.id) {
            store.upsert_account(&a).map_err(err)?;
            store.set_account_owner(a.id, owner).map_err(err)?;
        }
    }
    for p in parsed {
        let added = store.import_trades(&p.trades).map_err(err)?;
        out.added += added;
        out.known += p.trades.len() - added;
        out.skipped += p.skipped;
    }
    store.import_notes(&notes).map_err(err)?;
    let traded: BTreeSet<NaiveDate> = store
        .list_trades()
        .map_err(err)?
        .iter()
        .filter(|t| t.account_id == account.id && t.kind.changes_quantity())
        .map(|t| t.date)
        .collect();
    out.notes = notes.len();
    out.notes_waiting = notes.iter().filter(|n| !traded.contains(&n.date)).count();
    revalue(store, Local::now().date_naive()).map_err(err)?;
    Ok(out)
}

/// Recomputes every B3 portfolio from its trades: today's holdings and balance at the
/// latest close, plus one balance per stored month-end so the net worth chart has the
/// real past (cost when the exchange has no price, e.g. Treasury bonds via a broker).
pub fn revalue(store: &mut Store, today: NaiveDate) -> jabuti_storage::Result<()> {
    let trades = store.list_trades()?;
    let prices = store.prices()?;
    let days = store.price_history_days()?;
    let mut by_account: BTreeMap<Uuid, Vec<Trade>> = BTreeMap::new();
    for t in trades {
        by_account.entry(t.account_id).or_default().push(t);
    }
    let shown = store.list_accounts()?;
    // What each person's connected broker already reports, and since when: their B3 portfolio
    // leaves those tickers out, or the same shares count twice (statement + Open Finance).
    // shortcut: a ticker held at two brokers with only one connected counts at the connected
    // one's quantity alone; split positions by broker if people hit this.
    let owners = store.account_owners()?;
    let mut first_seen: HashMap<Uuid, NaiveDate> = HashMap::new();
    for s in store.list_snapshots()? {
        first_seen.entry(s.account_id).or_insert(s.date);
    }
    let mut elsewhere: HashMap<Option<&String>, (BTreeSet<String>, NaiveDate)> = HashMap::new();
    for h in store.list_holdings()? {
        let visible = shown.iter().any(|a| a.id == h.account_id);
        let Some(code) = h
            .code
            .filter(|_| visible && !by_account.contains_key(&h.account_id))
        else {
            continue;
        };
        let (codes, since) = elsewhere
            .entry(owners.get(&h.account_id))
            .or_insert((BTreeSet::new(), today));
        codes.insert(code);
        *since = (*since).min(first_seen.get(&h.account_id).copied().unwrap_or(today));
    }
    let nothing = (BTreeSet::new(), today);
    let mut known = shown;
    known.extend(store.list_hidden_accounts()?);
    for (account_id, trades) in by_account {
        let Some(mut account) = known.iter().find(|a| a.id == account_id).cloned() else {
            continue;
        };
        let (taken, since) = elsewhere.get(&owners.get(&account_id)).unwrap_or(&nothing);
        let (positions, _) = ledger(&trades);
        let holdings: Vec<Holding> = positions
            .into_iter()
            .filter(|p| p.quantity > Decimal::ZERO && !taken.contains(&p.ticker))
            .map(|p| Holding {
                id: stable_id(&format!("b3:holding:{account_id}:{}", p.ticker)),
                account_id,
                name: p.ticker.clone(),
                class: prices.class(&p.ticker),
                quantity: Some(p.quantity),
                value: prices.value(&p.ticker, today, p.quantity, p.cost),
                cost: Some(p.cost),
                currency: account.currency.clone(),
                due_date: None,
                code: Some(p.ticker),
            })
            .collect();
        store.replace_holdings(&[account_id], &holdings)?;
        account.balance = holdings.iter().map(|h| h.value).sum();
        store.upsert_account(&account)?;

        let first = first_position(&trades).unwrap_or(today);
        let rest: Vec<Trade> = trades
            .iter()
            .filter(|t| !taken.contains(&t.ticker))
            .cloned()
            .collect();
        let mut snapshots: Vec<Snapshot> = days
            .iter()
            .filter(|d| **d >= first && **d < today)
            .map(|&day| {
                let balance = prices.portfolio(if day >= *since { &rest } else { &trades }, day);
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
    jabuti_import::cotahist::parse_zip(&fetch_day(agent, day)?).map_err(err)
}

/// The zipped COTAHIST of the newest trading day on or before `day`.
pub(crate) fn fetch_day(agent: &ureq::Agent, day: NaiveDate) -> Result<Vec<u8>, String> {
    for back in 0..8 {
        let day = day - Days::new(back);
        if matches!(day.weekday(), Weekday::Sat | Weekday::Sun) {
            continue;
        }
        let url = format!(
            "https://bvmf.bmfbovespa.com.br/InstDados/SerHist/COTAHIST_D{}.ZIP",
            day.format("%d%m%Y")
        );
        if let Some(bytes) = download(agent, &url)? {
            return Ok(bytes);
        }
    }
    Err(format!("B3 has no price file for the week before {day}"))
}

/// The body of `url`, or `None` when the server has no such file.
pub(crate) fn download(agent: &ureq::Agent, url: &str) -> Result<Option<Vec<u8>>, String> {
    let mut res = agent.get(url).call().map_err(err)?;
    if res.status() == 404 {
        return Ok(None);
    }
    if !res.status().is_success() {
        let host = url.split('/').nth(2).unwrap_or(url);
        return Err(format!("{host}: HTTP {}", res.status()));
    }
    res.body_mut()
        .with_config()
        .limit(100 * 1024 * 1024)
        .read_to_vec()
        .map(Some)
        .map_err(err)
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
    store.import_notes(&demo::b3_notes(today))?;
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
pub async fn refresh_quotes<R: Runtime>(
    app: AppHandle<R>,
    force: bool,
) -> Result<Option<NaiveDate>, String> {
    tauri::async_runtime::spawn_blocking(move || refresh(&app.state::<Db>(), force))
        .await
        .map_err(err)?
}

pub fn refresh(db: &Db, force: bool) -> Result<Option<NaiveDate>, String> {
    let today = Local::now().date_naive();
    let (stale, abroad, months) = {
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
        (
            stale,
            abroad_new(&store)?,
            missing_month_ends(&store, today)?,
        )
    };
    let no_cdi =
        db.0.lock()
            .map_err(err)?
            .rates(CDI)
            .map_err(err)?
            .is_empty();
    if !stale && !abroad && months.is_empty() && !no_cdi {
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
    let backfilled = !months.is_empty();
    for month_end in months {
        let quotes = fetch_file(&agent, month_end)?;
        db.0.lock()
            .map_err(err)?
            .add_price_history(&quotes)
            .map_err(err)?;
    }
    // Like the CDI, a Treasury site that's down leaves the bonds at their last price.
    if stale || backfilled {
        let _ = refresh_treasury(db, &agent);
    }
    if stale || backfilled || abroad {
        let _ = refresh_abroad(db, &agent, today);
    }
    let mut store = db.0.lock().map_err(err)?;
    revalue(&mut store, today).map_err(err)?;
    latest_quote(&store)
}

/// Tesouro Direto bonds from B3 statements: their prices from the Treasury's public file
/// (about 15 MB, only when some are held), today's and on the month-ends already kept.
fn refresh_treasury(db: &Db, agent: &ureq::Agent) -> Result<(), String> {
    let (names, days) = {
        let store = db.0.lock().map_err(err)?;
        let names: BTreeSet<String> = store
            .list_trades()
            .map_err(err)?
            .into_iter()
            .map(|t| t.ticker)
            .filter(|t| jabuti_import::tesouro::bond(t).is_some())
            .collect();
        (names, store.price_history_days().map_err(err)?)
    };
    if names.is_empty() {
        return Ok(());
    }
    let Some(csv) = download(agent, crate::screener::TESOURO)? else {
        return Ok(());
    };
    let names: Vec<String> = names.into_iter().collect();
    // Only days the history has: a new day there would count as a month's B3 file.
    let (latest, history) =
        jabuti_import::tesouro::bond_prices(&csv, &names, &days.into_iter().collect());
    let mut store = db.0.lock().map_err(err)?;
    store.upsert_quotes(&latest).map_err(err)?;
    store.add_price_history(&history).map_err(err)
}

/// Daily CDI (percent per day) from the central bank's public series 12.
fn fetch_cdi(
    agent: &ureq::Agent,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<(NaiveDate, Decimal)>, String> {
    fetch_sgs(agent, 12, from, to)
}

/// A daily series of the central bank's public time series (SGS).
fn fetch_sgs(
    agent: &ureq::Agent,
    series: u32,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<(NaiveDate, Decimal)>, String> {
    #[derive(Deserialize)]
    struct Row {
        data: String,
        valor: String,
    }
    let url = format!(
        "https://api.bcb.gov.br/dados/serie/bcdata.sgs.{series}/dados?formato=json&dataInicial={}&dataFinal={}",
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

/// The name the rates of `currency` against the real are kept under.
pub(crate) fn fx_series(currency: &str) -> String {
    format!("fx:{currency}")
}

/// The central bank's daily selling rate (PTAX) of a currency against the real.
fn fx_sgs(currency: &str) -> Option<u32> {
    match currency {
        "USD" => Some(1),
        "EUR" => Some(21619),
        _ => None,
    }
}

const QUOTES_KEY: &str = "tiingo";
const TIINGO: &str = "https://api.tiingo.com/tiingo/daily";

fn quotes_key_entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new(crate::KEYCHAIN_SERVICE, QUOTES_KEY).map_err(err)
}

fn quotes_key() -> Option<String> {
    quotes_key_entry().ok()?.get_password().ok()
}

/// A US ticker as Tiingo writes it (`BRK.B` is `brk-b`); `None` for anything that is not
/// one, so nothing else ever reaches the address.
fn tiingo_symbol(ticker: &str) -> Option<String> {
    let ok = !ticker.is_empty()
        && ticker.len() <= 10
        && ticker
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    ok.then(|| ticker.to_lowercase().replace('.', "-"))
}

/// Tiingo's answer for `symbol` from `from` on; the key goes in a header, never the address.
fn tiingo(agent: &ureq::Agent, key: &str, symbol: &str, from: NaiveDate) -> Result<String, String> {
    agent
        .get(&format!("{TIINGO}/{symbol}/prices?startDate={from}"))
        .header("Authorization", &format!("Token {key}"))
        .header("Content-Type", "application/json")
        .call()
        .map_err(|_| "could not reach Tiingo".to_string())?
        .body_mut()
        .read_to_string()
        .map_err(|_| "could not read Tiingo's answer".to_string())
}

#[derive(Serialize)]
pub struct AbroadQuotes {
    /// Whether a Tiingo key is kept on this device.
    has_key: bool,
}

#[tauri::command]
pub fn abroad_quotes() -> AbroadQuotes {
    AbroadQuotes {
        has_key: quotes_key().is_some(),
    }
}

/// Keeps the person's Tiingo key (in the system's keychain) once Tiingo accepts it; an
/// empty one removes it.
#[tauri::command]
pub async fn set_abroad_key(key: String) -> Result<(), String> {
    let key = key.trim().to_owned();
    if key.is_empty() {
        return match quotes_key_entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(err(e)),
        };
    }
    if key.len() > 100 || !key.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("this does not look like a Tiingo key".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let from = Local::now().date_naive() - Days::new(7);
        let answer = tiingo(&agent(), &key, "aapl", from)?;
        jabuti_import::tiingo::prices(&answer, "AAPL", &BTreeSet::new())
            .map_err(|_| "Tiingo did not accept this key".to_string())?;
        quotes_key_entry()?.set_password(&key).map_err(err)?;
        // With a key, what was asked for without one is asked for again.
        if let Ok(mut a) = ASKED.lock() {
            a.clear();
        }
        Ok(())
    })
    .await
    .map_err(err)?
}

/// Per other currency, the tickers its portfolios traded and the day each first was.
fn abroad_tickers(store: &Store) -> Result<BTreeMap<String, BTreeMap<String, NaiveDate>>, String> {
    let mut accounts = store.list_accounts().map_err(err)?;
    accounts.extend(store.list_hidden_accounts().map_err(err)?);
    let mut out: BTreeMap<String, BTreeMap<String, NaiveDate>> = BTreeMap::new();
    for t in store.list_trades().map_err(err)? {
        let Some(a) = accounts
            .iter()
            .find(|a| a.id == t.account_id && a.currency != "BRL")
        else {
            continue;
        };
        let first = out
            .entry(a.currency.clone())
            .or_default()
            .entry(t.ticker)
            .or_insert(t.date);
        *first = (*first).min(t.date);
    }
    Ok(out)
}

/// The currencies and US tickers already asked for since the app opened: one the source
/// doesn't know is not asked for again at every refresh.
static ASKED: std::sync::Mutex<BTreeSet<String>> = std::sync::Mutex::new(BTreeSet::new());

fn asked(name: &str) -> bool {
    ASKED.lock().is_ok_and(|a| a.contains(name))
}

/// Whether something abroad was never fetched: a currency without a rate, or (with a key)
/// a US ticker without a price. A refresh then doesn't wait for the six hours.
fn abroad_new(store: &Store) -> Result<bool, String> {
    let abroad = abroad_tickers(store)?;
    for currency in abroad.keys() {
        if fx_sgs(currency).is_some()
            && !asked(&fx_series(currency))
            && store.rates(&fx_series(currency)).map_err(err)?.is_empty()
        {
            return Ok(true);
        }
    }
    let Some(us) = abroad.get("USD").filter(|_| quotes_key().is_some()) else {
        return Ok(false);
    };
    let priced: BTreeSet<String> = store
        .list_quotes()
        .map_err(err)?
        .into_iter()
        .map(|q| q.code)
        .collect();
    Ok(us.keys().any(|t| !priced.contains(t) && !asked(t)))
}

/// Rates of the currencies held abroad against the real, and the prices of US tickers when
/// the person has a Tiingo key. One ticker Tiingo doesn't know leaves the others alone.
fn refresh_abroad(db: &Db, agent: &ureq::Agent, today: NaiveDate) -> Result<(), String> {
    let (abroad, days, rated, quoted) = {
        let store = db.0.lock().map_err(err)?;
        let abroad = abroad_tickers(&store)?;
        let mut rated = BTreeMap::new();
        for currency in abroad.keys() {
            let last = store
                .rates(&fx_series(currency))
                .map_err(err)?
                .last()
                .map(|r| r.0);
            rated.insert(currency.clone(), last);
        }
        let quoted: BTreeMap<String, NaiveDate> = store
            .list_quotes()
            .map_err(err)?
            .into_iter()
            .map(|q| (q.code, q.date))
            .collect();
        let days: BTreeSet<NaiveDate> = store
            .price_history_days()
            .map_err(err)?
            .into_iter()
            .collect();
        (abroad, days, rated, quoted)
    };
    let note = |name: &str| {
        if let Ok(mut a) = ASKED.lock() {
            a.insert(name.to_owned());
        }
    };
    for (currency, tickers) in &abroad {
        let (Some(series), Some(first)) = (fx_sgs(currency), tickers.values().min()) else {
            continue;
        };
        note(&fx_series(currency));
        let from = match rated.get(currency).copied().flatten() {
            Some(last) => last + Days::new(1),
            None => *first - Days::new(7),
        };
        if from <= today
            && let Ok(rates) = fetch_sgs(agent, series, from, today)
        {
            db.0.lock()
                .map_err(err)?
                .add_rates(&fx_series(currency), &rates)
                .map_err(err)?;
        }
    }
    let (Some(us), Some(key)) = (abroad.get("USD"), quotes_key()) else {
        return Ok(());
    };
    for (ticker, first) in us {
        let Some(symbol) = tiingo_symbol(ticker) else {
            continue;
        };
        note(ticker);
        // Already priced: only what the last six weeks bring (the newest month-end is there).
        let from = match quoted.get(ticker) {
            Some(last) => *last - Days::new(45),
            None => *first - Days::new(7),
        };
        let Ok((latest, history)) = tiingo(agent, &key, &symbol, from)
            .and_then(|json| jabuti_import::tiingo::prices(&json, ticker, &days).map_err(err))
        else {
            continue;
        };
        let mut store = db.0.lock().map_err(err)?;
        store
            .upsert_quotes(&latest.into_iter().collect::<Vec<_>>())
            .map_err(err)?;
        store.add_price_history(&history).map_err(err)?;
    }
    Ok(())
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
    /// What this month's stock exemption still leaves, for one person who holds stocks.
    exemption: Option<jabuti_core::tax::Room>,
    /// The view also has trades abroad, which none of these figures count.
    abroad: bool,
    /// The B3 account in view, when it is one person's: what "paid" marks go on.
    account_id: Option<Uuid>,
    /// Months ("2026-11") whose DARF that account marked as paid.
    paid: Vec<String>,
    /// The brokerage notes of the tax year in view, oldest first.
    notes: Vec<NoteRow>,
}

#[derive(Serialize)]
pub struct NoteRow {
    id: Uuid,
    date: NaiveDate,
    fees: Decimal,
    withheld: Decimal,
    /// No trades here that day: the B3 statement that covers it is still to import.
    waiting: bool,
}

/// A DARF not yet due and not marked as paid.
#[derive(Serialize, Clone)]
pub struct NextDarf {
    /// The B3 account (one per person) whose sales it is for.
    pub account_id: Uuid,
    pub year: i32,
    pub month: u32,
    pub amount: Decimal,
    pub due: NaiveDate,
}

/// Each B3 account's DARFs due from `today` on that aren't marked as paid, soonest first.
/// A DARF is one person's, and so is a B3 account: `trades` may mix several.
pub(crate) fn darfs_due(
    store: &Store,
    trades: &[Trade],
    today: NaiveDate,
) -> Result<Vec<NextDarf>, String> {
    if !trades
        .iter()
        .any(|t| t.kind == jabuti_core::b3::TradeKind::Sell)
    {
        return Ok(Vec::new());
    }
    let prices = store.prices().map_err(err)?;
    let paid = store.paid_darfs().map_err(err)?;
    let mut by_account: BTreeMap<Uuid, Vec<Trade>> = BTreeMap::new();
    for t in trades {
        by_account.entry(t.account_id).or_default().push(t.clone());
    }
    let mut due: Vec<NextDarf> = by_account
        .into_iter()
        .flat_map(|(account_id, trades)| {
            monthly_tax(&ledger(&trades).1, |t| tax_group(t, prices.class(t)))
                .into_iter()
                .filter_map(move |m| {
                    m.darf.map(|d| NextDarf {
                        account_id,
                        year: m.year,
                        month: m.month,
                        amount: d.amount,
                        due: d.due,
                    })
                })
        })
        .filter(|d| d.due >= today && !paid.contains(&(d.account_id, d.year, d.month)))
        .collect();
    due.sort_by_key(|d| d.due);
    Ok(due)
}

#[tauri::command]
pub fn set_darf_paid(
    db: State<'_, Db>,
    account_id: Uuid,
    year: i32,
    month: u32,
    paid: bool,
) -> Result<(), String> {
    if !(1..=12).contains(&month) {
        return Err("month must be 1 to 12".into());
    }
    db.0.lock()
        .map_err(err)?
        .set_darf_paid(account_id, year, month, paid)
        .map_err(err)
}

/// Removes a brokerage note: its day goes back to the statement's values and the
/// estimate of what was withheld.
#[tauri::command]
pub fn delete_broker_note(db: State<'_, Db>, id: Uuid) -> Result<(), String> {
    let mut store = db.0.lock().map_err(err)?;
    store.delete_note(id).map_err(err)?;
    revalue(&mut store, Local::now().date_naive()).map_err(err)
}

#[tauri::command]
pub fn investment_report(
    db: State<'_, Db>,
    owner: Option<String>,
    year: Option<i32>,
) -> Result<InvestmentReport, String> {
    let store = db.0.lock().map_err(err)?;
    let owners = store.account_owners().map_err(err)?;
    let all = home_trades(&store)?;
    let abroad = {
        let ids = abroad_ids(&store).map_err(err)?;
        store.list_trades().map_err(err)?.iter().any(|t| {
            ids.contains(&t.account_id) && belongs(&owners, t.account_id, owner.as_deref())
        })
    };
    let b3_owners: BTreeSet<String> = all
        .iter()
        .filter_map(|t| owners.get(&t.account_id).cloned())
        .collect();
    let trades: Vec<Trade> = all
        .into_iter()
        .filter(|t| belongs(&owners, t.account_id, owner.as_deref()))
        .collect();
    let notes: Vec<BrokerNote> = store
        .list_notes()
        .map_err(err)?
        .into_iter()
        .filter(|n| belongs(&owners, n.account_id, owner.as_deref()))
        .collect();
    let prices = store.prices().map_err(err)?;
    let mut years: Vec<i32> = trades
        .iter()
        .map(|t| t.date.year())
        .chain(notes.iter().map(|n| n.date.year()))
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
    // Notes alone still get the section: it is where a note imported by mistake is removed.
    let tax = year
        .filter(|_| !trades.is_empty() || !notes.is_empty())
        .map(|y| tax_year(&trades, y, |t| prices.class(t)));
    let traded: BTreeSet<(Uuid, NaiveDate)> = trades
        .iter()
        .filter(|t| t.kind.changes_quantity())
        .map(|t| (t.account_id, t.date))
        .collect();
    let notes = notes
        .iter()
        .filter(|n| Some(n.date.year()) == year)
        .map(|n| NoteRow {
            id: n.id(),
            date: n.date,
            fees: n.fees,
            withheld: n.withheld,
            waiting: !traded.contains(&(n.account_id, n.date)),
        })
        .collect();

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
    let (positions, _) = ledger(&trades);
    let oversold = positions
        .into_iter()
        .filter(|p| p.oversold > Decimal::ZERO)
        .map(|p| p.ticker)
        .collect();
    // A DARF is per person: none for a view mixing several people's portfolios.
    let one_person = owner.is_some() || b3_owners.len() <= 1;
    let account_id = trades.first().map(|t| t.account_id).filter(|_| one_person);
    let next_darf = match account_id {
        Some(_) => darfs_due(&store, &trades, today)?.into_iter().next(),
        None => None,
    };
    let (held, sales) = ledger(&trades);
    let group = |t: &str| tax_group(t, prices.class(t));
    let holds_stock = held
        .iter()
        .any(|p| p.quantity > Decimal::ZERO && group(&p.ticker) == TaxGroup::Stock);
    let exemption = (account_id.is_some() && holds_stock)
        .then(|| exemption_room(&monthly_tax(&sales, group), today));
    let paid = store
        .paid_darfs()
        .map_err(err)?
        .into_iter()
        .filter(|(a, ..)| Some(*a) == account_id)
        .map(|(_, y, m)| format!("{y:04}-{m:02}"))
        .collect();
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
        exemption,
        abroad,
        account_id,
        paid,
        notes,
    })
}

/// The trades of one view, or an error when the view mixes people (a return is per person).
fn one_persons_trades(store: &Store, owner: Option<&str>) -> Result<Vec<Trade>, String> {
    let owners = store.account_owners().map_err(err)?;
    let all = home_trades(store)?;
    let people: BTreeSet<&String> = all
        .iter()
        .filter_map(|t| owners.get(&t.account_id))
        .collect();
    if owner.is_none() && people.len() > 1 {
        return Err("income tax is per person: pick someone first".into());
    }
    Ok(all
        .into_iter()
        .filter(|t| belongs(&owners, t.account_id, owner))
        .collect())
}

pub(crate) fn return_sheet(
    issuers: &BTreeMap<String, jabuti_core::irpf::Issuer>,
    store: &Store,
    owner: Option<&str>,
    year: i32,
) -> Result<jabuti_core::irpf::Sheet, String> {
    let trades = one_persons_trades(store, owner)?;
    let prices = store.prices().map_err(err)?;
    Ok(jabuti_core::irpf::sheet(
        &trades,
        year,
        |t| prices.class(t),
        |t| issuers.get(t).cloned(),
    ))
}

/// The tax return's fields for one person's B3 assets and income in `year`.
#[tauri::command]
pub async fn tax_sheet<R: Runtime>(
    app: AppHandle<R>,
    owner: Option<String>,
    year: i32,
) -> Result<jabuti_core::irpf::Sheet, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = app.state::<Db>();
        let store = db.0.lock().map_err(err)?;
        return_sheet(
            &crate::screener::issuers(&app),
            &store,
            owner.as_deref(),
            year,
        )
    })
    .await
    .map_err(err)?
}

/// The same, as a CSV in Downloads; returns its path.
#[tauri::command]
pub async fn export_tax_sheet<R: Runtime>(
    app: AppHandle<R>,
    owner: Option<String>,
    year: i32,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let csv = {
            let db = app.state::<Db>();
            let store = db.0.lock().map_err(err)?;
            jabuti_core::irpf::sheet_csv(&return_sheet(
                &crate::screener::issuers(&app),
                &store,
                owner.as_deref(),
                year,
            )?)
        };
        let dir = crate::export_dir(&app)?;
        std::fs::create_dir_all(&dir).map_err(err)?;
        let path = dir.join(format!("jabuti-ir-{year}.csv"));
        // A BOM so Excel reads the accents as UTF-8.
        std::fs::write(&path, format!("\u{feff}{csv}")).map_err(err)?;
        #[cfg(desktop)]
        let _ = tauri_plugin_opener::reveal_item_in_dir(&path);
        Ok(path.display().to_string())
    })
    .await
    .map_err(err)?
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
    let prices = store.prices().map_err(err)?;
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
        // The plan is in reais, for what B3 trades.
        .filter(|h| belongs(owners, h.account_id, owner) && h.currency == "BRL")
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
    use jabuti_core::AssetClass;

    #[test]
    fn demo_contribution_buys_only_priced_targets_below_their_share() {
        let mut store = Store::open_in_memory().unwrap();
        let today = Local::now().date_naive();
        load_demo(&mut store, today).unwrap();
        let prices = store.prices().unwrap();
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
    fn trades_abroad_get_their_own_portfolio_and_stay_out_of_brazils_figures() {
        let mut store = Store::open_in_memory().unwrap();
        let csv = "date,type,ticker,quantity,price,currency\n\
                   2024-03-10,buy,PETR4,100,35.50,\n\
                   2024-05-20,buy,AAPL,3,190.00,USD\n\
                   2024-06-01,dividend,AAPL,,0.75,USD\n";
        let files = [B3File {
            name: "trades.csv".into(),
            bytes: csv.as_bytes().to_vec(),
        }];
        let out = import_files(&mut store, None, &files).unwrap();
        assert_eq!((out.added, out.skipped), (3, 0));
        let us = abroad_account(None, "USD");
        let accounts = store.list_accounts().unwrap();
        let find = |id| accounts.iter().find(|a| a.id == id).unwrap();
        // At cost until there is a price: 3 x 190 dollars, apart from the reais.
        assert_eq!(
            (find(us.id).currency.as_str(), find(us.id).balance),
            ("USD", Decimal::from(570))
        );
        assert_eq!(find(account_for(None).id).balance, Decimal::from(3550));
        let home = home_trades(&store).unwrap();
        assert!(home.len() == 1 && home[0].ticker == "PETR4");
        assert_eq!(abroad_tickers(&store).unwrap()["USD"].len(), 1);

        // A price and a rate: the position is worth its close, and everything adds up in reais.
        let today = Local::now().date_naive();
        store
            .upsert_quotes(&[Quote {
                code: "AAPL".into(),
                date: today,
                close: Decimal::from(200),
                class: AssetClass::Stock,
            }])
            .unwrap();
        store
            .add_rates(&fx_series("USD"), &[(today, Decimal::from(5))])
            .unwrap();
        revalue(&mut store, today).unwrap();
        let held = store.list_holdings().unwrap();
        let aapl = held
            .iter()
            .find(|h| h.code.as_deref() == Some("AAPL"))
            .unwrap();
        assert_eq!(
            (aapl.currency.as_str(), aapl.value),
            ("USD", Decimal::from(600))
        );
        let totals = |currency: &str| {
            held.iter()
                .filter(|h| h.currency == currency)
                .map(|h| h.value)
                .sum::<Decimal>()
        };
        let by_currency = BTreeMap::from([
            ("BRL".to_string(), totals("BRL")),
            ("USD".to_string(), totals("USD")),
        ]);
        let all = crate::converted(&store, &by_currency, &by_currency)
            .unwrap()
            .unwrap();
        assert_eq!(all.investments, Decimal::from(3550 + 600 * 5));

        // The same file again adds nothing; a second portfolio is not made.
        assert_eq!(import_files(&mut store, None, &files).unwrap().added, 0);
        assert_eq!(store.list_accounts().unwrap().len(), 2);
    }

    #[test]
    fn only_a_us_ticker_reaches_tiingos_address() {
        assert_eq!(tiingo_symbol("BRK.B").as_deref(), Some("brk-b"));
        assert_eq!(tiingo_symbol("AAPL").as_deref(), Some("aapl"));
        assert_eq!(tiingo_symbol("A/../B"), None);
        assert_eq!(tiingo_symbol("AAPL?token=x"), None);
        assert_eq!(tiingo_symbol(""), None);
    }

    #[test]
    fn a_ticker_the_connected_broker_reports_is_not_counted_twice() {
        let mut store = Store::open_in_memory().unwrap();
        let account = account_for(Some("Ana"));
        store.upsert_account(&account).unwrap();
        store.set_account_owner(account.id, Some("Ana")).unwrap();
        let bytes = include_bytes!("../../../../crates/import/tests/fixtures/b3-movimentacao.xlsx");
        let parsed = jabuti_import::b3::parse(bytes, account.id).unwrap();
        store.import_trades(&parsed.trades).unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        // The broker connected by Open Finance reports the same BOVA11.
        let broker = |owner: &str| Account {
            id: stable_id(&format!("test:broker:{owner}")),
            name: "Investments".into(),
            institution: "Broker".into(),
            ..account_for(None)
        };
        let reports = |a: &Account| Holding {
            id: stable_id(&format!("test:holding:{}", a.id)),
            account_id: a.id,
            name: "BOVA11".into(),
            class: AssetClass::Etf,
            quantity: Some(Decimal::from(4)),
            value: Decimal::from(650),
            cost: None,
            currency: "BRL".into(),
            due_date: None,
            code: Some("BOVA11".into()),
        };
        let b3_holdings = |store: &Store| {
            let all = store.list_holdings().unwrap();
            all.iter().filter(|h| h.account_id == account.id).count()
        };

        // Someone else's broker takes nothing from Ana's portfolio.
        let other = broker("Luiz");
        store.upsert_account(&other).unwrap();
        store.set_account_owner(other.id, Some("Luiz")).unwrap();
        store
            .replace_holdings(&[other.id], &[reports(&other)])
            .unwrap();
        revalue(&mut store, day).unwrap();
        assert_eq!(b3_holdings(&store), 1);

        let own = broker("Ana");
        store.upsert_account(&own).unwrap();
        store.set_account_owner(own.id, Some("Ana")).unwrap();
        store.replace_holdings(&[own.id], &[reports(&own)]).unwrap();
        revalue(&mut store, day).unwrap();
        assert_eq!(b3_holdings(&store), 0);
        let b3 = store.list_accounts().unwrap();
        let b3 = b3.iter().find(|a| a.id == account.id).unwrap();
        assert_eq!(b3.balance, Decimal::ZERO);

        // Hidden, the broker's account is out of the totals, so the statement counts again.
        store.set_account_prefs(own.id, None, true).unwrap();
        revalue(&mut store, day).unwrap();
        assert_eq!(b3_holdings(&store), 1);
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
    fn a_darf_is_due_until_it_is_paid_or_its_date_passes() {
        use jabuti_core::b3::TradeKind;
        let mut store = Store::open_in_memory().unwrap();
        let account = account_for(None);
        store.upsert_account(&account).unwrap();
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        let trade = |date, kind, qty: i64, value: i64| Trade {
            id: jabuti_core::new_id(),
            account_id: account.id,
            date,
            kind,
            ticker: "BOVA11".into(),
            broker: "XP".into(),
            quantity: Decimal::from(qty),
            signed_qty: Decimal::from(if kind == TradeKind::Sell { -qty } else { qty }),
            price: None,
            value: Some(Decimal::from(value)),
        };
        store
            .import_trades(&[
                trade(d(2025, 1, 10), TradeKind::Buy, 100, 10_000),
                trade(d(2025, 3, 10), TradeKind::Sell, 100, 12_000), // 2000 x 15%
            ])
            .unwrap();
        store
            .upsert_quotes(&[Quote {
                code: "BOVA11".into(),
                date: d(2025, 3, 10),
                close: "120".parse().unwrap(),
                class: AssetClass::Etf,
            }])
            .unwrap();
        let trades = store.list_trades().unwrap();
        let due = darfs_due(&store, &trades, d(2025, 3, 20)).unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(
            (due[0].account_id, due[0].month, due[0].amount, due[0].due),
            (account.id, 3, Decimal::from(300), d(2025, 4, 30))
        );
        // The day after it was due it is no longer "next": nobody is nagged about the past.
        assert!(
            darfs_due(&store, &trades, d(2025, 5, 1))
                .unwrap()
                .is_empty()
        );
        store.set_darf_paid(account.id, 2025, 3, true).unwrap();
        assert!(
            darfs_due(&store, &trades, d(2025, 3, 20))
                .unwrap()
                .is_empty()
        );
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
}
