//! Tauri shell: thin. All logic lives in the `jabuti-*` crates; this file maps commands to
//! them, owns the database handle and keeps aggregator credentials in the OS keychain.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{Datelike, Local, Months, NaiveDate};
use jabuti_core::budgets::{budget_lines, parse_amount, parse_quantity, tag_lines};
use jabuti_core::categories::spending_by_category;
use jabuti_core::flows::{MonthFlows, MonthSummary, month_flows};
use jabuti_core::goals::{Goal, GoalLine, goal_lines};
use jabuti_core::history::{changes, net_worth_history};
use jabuti_core::investments::allocation;
use jabuti_core::loans::{self, Loan, LoanLine, System as LoanSystem, loan_line};
use jabuti_core::{
    Account, AccountKind, AssetClass, BankConnection, Budget, BudgetLine, CardBill, Category,
    CategoryKind, Change, ClassTotal, Holding, NetWorthPoint, Recurring, Rule, Snapshot, TagBudget,
    Transaction, demo, net_worth, stable_id,
};
use jabuti_storage::{Store, TransactionRow};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};
use uuid::Uuid;

mod ai;
mod b3;
mod screener;
#[cfg(unix)]
pub mod secrets;
mod sync;

pub use jabuti_sync::DEFAULT_PORT as SYNC_PORT;
pub use sync::{SyncAddr, start as start_sync};

struct Db(Mutex<Store>);
/// Where the daily database copies go.
struct BackupDir(PathBuf);
/// The folder the database and the screener's download live in.
struct DataDir(PathBuf);
/// Where exported files go instead of Downloads: the server has no Downloads folder.
pub struct ExportDir(pub PathBuf);

fn data_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.try_state::<DataDir>()
        .map(|d| d.0.clone())
        .ok_or_else(|| "no data folder".to_owned())
}

fn export_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    match app.try_state::<ExportDir>() {
        Some(dir) => Ok(dir.0.clone()),
        None => app.path().download_dir().map_err(err),
    }
}

/// Opens the database in `dir` (with the day's backup) and hands it to the commands.
pub fn open_data<R: Runtime>(
    app: &impl Manager<R>,
    dir: PathBuf,
) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(&dir)?;
    let store = Store::open(dir.join("jabuti.db"))?;
    let backups = dir.join("backups");
    // A failed backup must not keep the app from opening; the next start tries again.
    if let Err(e) = daily_backup(&store, &backups, Local::now().date_naive()) {
        eprintln!("daily backup failed: {e}");
    }
    app.manage(Db(Mutex::new(store)));
    app.manage(BackupDir(backups));
    app.manage(DataDir(dir));
    app.manage(sync::Pairing::default());
    Ok(())
}

const BACKUPS_KEPT: usize = 30;

const KEYCHAIN_SERVICE: &str = "com.lgili.jabuti";

#[derive(Serialize)]
struct Dashboard {
    /// What to tell the person about today (notifications); see `jabuti_core::alerts`.
    alerts: Vec<jabuti_core::alerts::Alert>,
    /// What the next 30 days will add to them, for a phone to schedule while the app is closed.
    ahead: Vec<jabuti_core::alerts::Ahead>,
    /// Banks connected twice by the same person.
    repeats: Vec<Repeat>,
    accounts: Vec<Account>,
    hidden_accounts: Vec<Account>,
    /// Currency -> total, as decimal strings (summed in Rust, never in JS).
    net_worth: BTreeMap<String, Decimal>,
    /// Daily net worth per currency, oldest first.
    history: Vec<NetWorthPoint>,
    /// Net worth change over 30/90/365 days and all time, per currency.
    changes: Vec<Change>,
    connections: Vec<BankConnection>,
    categories: Vec<Category>,
    rules: Vec<Rule>,
    /// First day of the month `spending` covers (the current one).
    month: chrono::NaiveDate,
    /// This month's spending per category, with budget limits where set.
    spending: Vec<BudgetLine>,
    /// Currency -> total spent this month.
    spending_total: BTreeMap<String, Decimal>,
    /// Currency -> sum of the monthly limits.
    budget_total: BTreeMap<String, Decimal>,
    /// This month's spending under each tag that has a limit.
    tag_spending: Vec<BudgetLine>,
    /// Every `#tag` in this view's notes, to pick one from.
    tags: Vec<String>,
    /// Last full month: where the money came from and went (main currency only).
    flows: Option<MonthFlows>,
    /// The first day of the month `flows` covers.
    flows_month: NaiveDate,
    /// The last 12 months in `currency`, oldest first: in, out, left, and where it went.
    months: Vec<MonthSummary>,
    /// The running month by today's day against the months before; `None` with no history.
    pace: Option<jabuti_core::flows::Pace>,
    /// How the rest of the month's expected spending splits; with `pace` only.
    rest: Option<RestOfMonth>,
    /// `months` added up, with each category's total.
    year: Option<jabuti_core::flows::YearSummary>,
    /// Each person's months beside the household's: only when everyone is in view and the
    /// money is split between two or more owners.
    by_person: Vec<PersonMonths>,
    /// The main currency: the one most of the accounts use.
    currency: String,
    /// One headline worth reading first, if any.
    fact: Option<Fact>,
    /// Account id -> who it belongs to (shared accounts are absent).
    owners: BTreeMap<Uuid, String>,
    /// Everyone in the household: who connected a bank or owns an account.
    people: Vec<String>,
    /// Per card: recent bills and installments already booked for the coming months.
    cards: Vec<CardOutlook>,
    /// Subscriptions and bills still running, priciest first.
    recurring: Vec<Recurring>,
    /// Currency -> what they cost per month.
    recurring_total: BTreeMap<String, Decimal>,
    /// Latest bill per credit card.
    bills: Vec<CardBill>,
    /// Current investment positions, largest first.
    holdings: Vec<HoldingLine>,
    /// Holdings value per currency and asset class.
    allocation: Vec<ClassTotal>,
    /// Currency -> holdings total.
    investments_total: BTreeMap<String, Decimal>,
    /// Everything in reais, when something is kept in another currency and each has a rate.
    converted: Option<Converted>,
    /// Savings goals of the whole household, whatever the view.
    goals: Vec<GoalLine>,
    /// Currency -> average spending per month over the last 3 full months (whole household).
    avg_spending: BTreeMap<String, Decimal>,
    /// Loans and financing in this view, as they stand today.
    loans: Vec<LoanLine>,
    /// Currency -> what is still owed on them (already taken off `net_worth` and `history`).
    debt_total: BTreeMap<String, Decimal>,
    /// Bills, repeating charges, loan installments and expected income in the next 30 days.
    calendar: Vec<jabuti_core::calendar::Event>,
    /// Currency -> what goes out and comes in over those 30 days.
    calendar_total: BTreeMap<String, jabuti_core::calendar::Totals>,
    /// The bank balance over the calendar's days, per currency.
    calendar_balance: BTreeMap<String, jabuti_core::calendar::Projection>,
}

#[derive(Serialize)]
struct HoldingLine {
    #[serde(flatten)]
    holding: Holding,
    gain: Option<Decimal>,
}

/// Where a CSV goes (OFX files name their own accounts).
#[derive(Deserialize)]
struct CsvTarget {
    /// Existing account, or `None` to create one named after the file.
    account_id: Option<Uuid>,
    /// Card exports often list purchases as positive numbers.
    positive_is_spending: bool,
}

#[derive(Serialize)]
struct ImportOutcome {
    accounts: Vec<String>,
    transactions: usize,
    categorized: usize,
    skipped: usize,
}

#[derive(Clone, Serialize, Deserialize)]
struct PluggyCredentials {
    client_id: String,
    client_secret: String,
}

#[derive(Serialize)]
struct SyncOutcome {
    owner: String,
    institution: Option<String>,
    accounts: usize,
    transactions: usize,
    skipped: usize,
    /// Holdings found, and why there are none when Pluggy says (a code like "INV_001").
    investments: usize,
    investments_issue: Option<String>,
    error: Option<String>,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn keychain(owner: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYCHAIN_SERVICE, &format!("pluggy:{owner}")).map_err(err)
}

#[tauri::command]
fn dashboard(db: State<'_, Db>, owner: Option<String>) -> Result<Dashboard, String> {
    let mut store = db.0.lock().map_err(err)?;
    let today = Local::now().date_naive();
    // Opening the app (or refreshing after a sync) is what builds the daily history.
    store.record_snapshots(today).map_err(err)?;
    let owners = store.account_owners().map_err(err)?;
    let view = owner.as_deref();
    let all_accounts = store.list_accounts().map_err(err)?;
    let mut accounts = all_accounts.clone();
    accounts.retain(|a| belongs(&owners, a.id, view));
    let all_snapshots = store.list_snapshots().map_err(err)?;
    let mut snapshots = all_snapshots.clone();
    snapshots.retain(|s| accounts.iter().any(|a| a.id == s.account_id));
    let mut loans_here = store.list_loans().map_err(err)?;
    loans_here.retain(|l| owned_by(l.owner.as_deref(), view));
    let loans: Vec<LoanLine> = loans_here.iter().map(|l| loan_line(l, today)).collect();
    let debt_total = loans::debt(&loans);
    let mut history = net_worth_history(&snapshots);
    // What was owed each day comes off that day's net worth, like an account below zero.
    for p in &mut history {
        for l in loans.iter().filter(|l| l.loan.currency == p.currency) {
            p.total -= loans::balance_on(&l.loan, &l.schedule, p.date);
        }
    }
    let connections = store.list_connections().map_err(err)?;
    let mut people: Vec<String> = connections
        .iter()
        .map(|c| c.owner.clone())
        .chain(owners.values().cloned())
        .collect();
    people.sort();
    people.dedup();
    let categories = store.list_categories().map_err(err)?;
    let month = today.with_day(1).unwrap_or(today);
    let next = month.checked_add_months(Months::new(1)).unwrap_or(month);
    let mut this_month = store.transactions_between(month, next).map_err(err)?;
    this_month.retain(|t| accounts.iter().any(|a| a.id == t.account_id)); // hidden accounts don't count
    let budgets = store.list_budgets().map_err(err)?;
    let spending = budget_lines(&spending_by_category(&this_month, &categories), &budgets);
    let (mut spending_total, mut budget_total) = (BTreeMap::new(), BTreeMap::new());
    for s in &spending {
        *spending_total
            .entry(s.currency.clone())
            .or_insert(Decimal::ZERO) += s.spent;
    }
    for b in &budgets {
        *budget_total
            .entry(b.currency.clone())
            .or_insert(Decimal::ZERO) += b.amount;
    }
    // Goals belong to the household, so they're filled and sized from every account.
    let three_ago = month.checked_sub_months(Months::new(3)).unwrap_or(month);
    let mut recent = store.transactions_between(three_ago, month).map_err(err)?;
    recent.retain(|t| all_accounts.iter().any(|a| a.id == t.account_id));
    let avg_spending = spending_by_category(&recent, &categories)
        .iter()
        .fold(BTreeMap::new(), |mut m, c| {
            *m.entry(c.currency.clone()).or_insert(Decimal::ZERO) += c.spent;
            m
        })
        .into_iter()
        .map(|(c, total)| (c, (total / Decimal::from(3)).round_dp(2)))
        .collect();
    let goals = goal_lines(
        &store.list_goals().map_err(err)?,
        &all_accounts,
        &all_snapshots,
        &avg_spending,
        today,
    );
    let mut holdings = store.list_holdings().map_err(err)?;
    holdings.retain(|h| accounts.iter().any(|a| a.id == h.account_id));
    let mut rows = store.transaction_rows().map_err(err)?;
    rows.retain(|r| accounts.iter().any(|a| a.id == r.transaction.account_id));
    let noted: Vec<(&Transaction, &str)> = rows
        .iter()
        .filter_map(|r| Some((&r.transaction, r.note.as_deref()?)))
        .collect();
    let mut tags: Vec<String> = noted
        .iter()
        .flat_map(|(_, note)| jabuti_core::categories::tags(note))
        .collect();
    tags.sort();
    tags.dedup();
    let tag_spending = tag_lines(
        &noted,
        &(month..next),
        &categories,
        &store.list_tag_budgets().map_err(err)?,
    );
    // Dividends are left out: the B3 statements already tell which ones to expect.
    let dividends = stable_id("default:category:investment_income");
    let income_only: Vec<Transaction> = rows
        .iter()
        .map(|r| &r.transaction)
        .filter(|t| {
            t.category_id.is_some_and(|c| {
                c != dividends
                    && categories
                        .iter()
                        .any(|k| k.id == c && k.kind == CategoryKind::Income)
            })
        })
        .cloned()
        .collect();
    let spending_only: Vec<Transaction> = rows
        .into_iter()
        .map(|r| r.transaction)
        .filter(|t| {
            t.category_id.is_none_or(|c| {
                categories
                    .iter()
                    .any(|k| k.id == c && k.kind == CategoryKind::Expense)
            })
        })
        .collect();
    let recurring = jabuti_core::recurring::detect(&spending_only, today);
    let flows_month = month.checked_sub_months(Months::new(1)).unwrap_or(month);
    let mut last_month = store
        .transactions_between(flows_month, month)
        .map_err(err)?;
    last_month.retain(|t| accounts.iter().any(|a| a.id == t.account_id));
    let currency = main_currency(&accounts);
    let flows = Some(month_flows(&last_month, &categories, &currency))
        .filter(|f| !f.income.is_empty() || !f.spending.is_empty());
    // 12 months to show, plus the 3 before them that the first one is compared with.
    let mut year = store
        .transactions_between(
            month.checked_sub_months(Months::new(14)).unwrap_or(month),
            next,
        )
        .map_err(err)?;
    year.retain(|t| accounts.iter().any(|a| a.id == t.account_id));
    let months = jabuti_core::flows::months(&year, &categories, &currency, month, 12);
    let pace = jabuti_core::flows::pace(&year, &categories, &currency, today);
    let by_person = match view {
        None => months_by_person(&year, &owners, &categories, &currency, month),
        Some(_) => Vec::new(),
    };
    let fact = pick_fact(
        &recurring,
        &this_month,
        &last_month,
        &categories,
        &currency,
        today,
    );
    let mut bills = store.list_bills().map_err(err)?;
    bills.retain(|b| accounts.iter().any(|a| a.id == b.account_id));
    let limits = [spending.as_slice(), tag_spending.as_slice()].concat();
    let mut alerts =
        jabuti_core::alerts::alerts(&bills, &limits, &recurring, &spending_only, today);
    // The calendar's income is in reais: trades abroad are left out.
    let mut trades = b3::home_trades(&store)?;
    trades.retain(|t| accounts.iter().any(|a| a.id == t.account_id));
    let mut calendar = jabuti_core::calendar::upcoming(
        &accounts, &bills, &recurring, &trades, &holdings, today, 30,
    );
    calendar.extend(jabuti_core::calendar::installments(&loans, today, 30));
    jabuti_core::calendar::drop_installment_debits(&mut calendar);
    calendar.extend(jabuti_core::calendar::paydays(
        &accounts,
        &jabuti_core::recurring::detect_income(&income_only, today),
        today,
        30,
    ));
    let darfs = b3::darfs_due(&store, &trades, today)?;
    let darf_alerts = |day: NaiveDate| {
        let soon = move |due: NaiveDate| (due - day).num_days() <= jabuti_core::alerts::DARF_DAYS;
        darfs
            .iter()
            .filter(move |d| soon(d.due))
            .map(|d| jabuti_core::alerts::Alert::Darf {
                key: format!("darf:{}:{}-{:02}", d.account_id, d.year, d.month),
                account_id: d.account_id,
                year: d.year,
                month: d.month,
                due_date: d.due,
                amount: d.amount,
            })
    };
    alerts.extend(darf_alerts(today));
    for d in &darfs {
        if (d.due - today).num_days() <= 30 {
            calendar.push(jabuti_core::calendar::Event {
                date: d.due,
                kind: jabuti_core::calendar::EventKind::Tax,
                name: format!("{}-{:02}", d.year, d.month),
                account_id: d.account_id,
                currency: "BRL".into(),
                amount: -d.amount,
                on_card: false,
                estimated: false,
            });
        }
    }
    calendar.sort_by_key(|e| e.date);
    let calendar_balance = jabuti_core::calendar::projection(&accounts, &calendar, today);
    alerts.extend(jabuti_core::alerts::shortfalls(&calendar_balance));
    let cards = card_outlooks(&store, &accounts, &categories, today)?;
    let closing = |day: NaiveDate| {
        cards.iter().filter_map(move |c| {
            let closes = c.closes.filter(|_| c.closes_exact);
            jabuti_core::alerts::bill_closes(c.account_id, closes, c.open_cycle, day)
        })
    };
    alerts.extend(closing(today));
    // shortcut: a coming alert carries today's amounts (an open bill keeps growing), told again
    // with the right one when the app is opened that day.
    let ahead = jabuti_core::alerts::ahead(today, 30, |day| {
        let mut out = jabuti_core::alerts::alerts(&bills, &[], &[], &[], day);
        out.extend(darf_alerts(day));
        out.extend(closing(day));
        out
    });
    let rest = pace.as_ref().map(|p| {
        let end = next.pred_opt().unwrap_or(next);
        let fixed = jabuti_core::calendar::fixed_ahead(&calendar, &currency, end);
        let free = (p.forecast_spending - p.spent - fixed).max(Decimal::ZERO);
        RestOfMonth {
            fixed,
            free,
            per_day: jabuti_core::calendar::per_day(free, today, end),
        }
    });
    let recurring_total = recurring.iter().fold(BTreeMap::new(), |mut m, r| {
        *m.entry(r.currency.clone()).or_insert(Decimal::ZERO) += r.monthly;
        m
    });
    let net_worth = {
        let mut total = net_worth(&accounts);
        for (currency, owed) in &debt_total {
            *total.entry(currency.clone()).or_insert(Decimal::ZERO) -= owed;
        }
        total
    };
    let investments_total = holdings.iter().fold(BTreeMap::new(), |mut m, h| {
        *m.entry(h.currency.clone()).or_insert(Decimal::ZERO) += h.value;
        m
    });
    Ok(Dashboard {
        alerts,
        ahead,
        repeats: repeats(&store, &connections),
        flows,
        flows_month,
        year: jabuti_core::flows::year_summary(&months),
        months,
        pace,
        rest,
        by_person,
        currency,
        fact,
        owners: owners.into_iter().collect(),
        people,
        cards,
        recurring,
        recurring_total,
        converted: converted(&store, &net_worth, &investments_total)?,
        net_worth,
        changes: changes(&history, today),
        history,
        accounts,
        connections,
        spending,
        spending_total,
        budget_total,
        tag_spending,
        tags,
        categories,
        rules: store.list_rules().map_err(err)?,
        bills: store.list_bills().map_err(err)?,
        hidden_accounts: store.list_hidden_accounts().map_err(err)?,
        allocation: allocation(&holdings),
        investments_total,
        holdings: holdings
            .into_iter()
            .map(|h| HoldingLine {
                gain: h.gain(),
                holding: h,
            })
            .collect(),
        month,
        goals,
        loans,
        debt_total,
        avg_spending,
        calendar_total: jabuti_core::calendar::totals(&calendar),
        calendar_balance,
        calendar,
    })
}

#[tauri::command]
fn load_demo_data(db: State<'_, Db>) -> Result<(), String> {
    let mut store = db.0.lock().map_err(err)?;
    if !store.list_accounts().map_err(err)?.is_empty() {
        return Err("demo data only loads into an empty database".into());
    }
    let accounts = demo::accounts();
    for a in &accounts {
        store.upsert_account(a).map_err(err)?;
    }
    let today = Local::now().date_naive();
    store
        .import_transactions(&demo::transactions(&accounts, today))
        .map_err(err)?;
    store
        .upsert_snapshots(&demo::snapshots(&accounts, today))
        .map_err(err)?;
    store
        .upsert_bills(&demo::bills(&accounts, today))
        .map_err(err)?;
    let investment: Vec<Uuid> = accounts
        .iter()
        .filter(|a| a.kind == jabuti_core::AccountKind::Investment)
        .map(|a| a.id)
        .collect();
    store
        .replace_holdings(&investment, &demo::holdings(&accounts))
        .map_err(err)?;
    for g in demo::goals(&accounts, today) {
        store.set_goal(&g).map_err(err)?;
    }
    for l in demo::loans(today) {
        store.set_loan(&l).map_err(err)?;
        for e in &l.extras {
            store.set_loan_extra(l.id, e).map_err(err)?;
        }
    }
    let rows = store.transaction_rows().map_err(err)?; // newest first
    for (description, latest, note) in demo::NOTES {
        for r in rows
            .iter()
            .filter(|r| r.transaction.description == *description)
            .take(*latest)
        {
            store.set_note(r.transaction.id, Some(note)).map_err(err)?;
        }
    }
    for b in demo::tag_budgets() {
        store.set_tag_budget(&b).map_err(err)?;
    }
    b3::load_demo(&mut store, today).map_err(err)
}

/// Imports an OFX or CSV statement. Re-importing the same file changes nothing.
#[tauri::command]
fn import_file(
    db: State<'_, Db>,
    file_name: String,
    bytes: Vec<u8>,
    csv: Option<CsvTarget>,
) -> Result<ImportOutcome, String> {
    let mut store = db.0.lock().map_err(err)?;
    import_statement(&mut store, &file_name, &bytes, csv)
}

fn import_statement(
    store: &mut Store,
    file_name: &str,
    bytes: &[u8],
    csv: Option<CsvTarget>,
) -> Result<ImportOutcome, String> {
    clear_demo(store)?;
    let text = jabuti_import::decode(bytes);
    let mut out = ImportOutcome {
        accounts: Vec::new(),
        transactions: 0,
        categorized: 0,
        skipped: 0,
    };
    if jabuti_import::ofx::looks_like_ofx(&text) {
        for s in jabuti_import::ofx::parse(&text).map_err(err)? {
            store.upsert_account(&s.account).map_err(err)?;
            out.categorized += store.import_transactions(&s.transactions).map_err(err)?;
            out.transactions += s.transactions.len();
            out.skipped += s.skipped;
            out.accounts
                .push(format!("{} · {}", s.account.institution, s.account.name));
        }
        return Ok(out);
    }

    let target = csv.ok_or("this is not an OFX file; choose where the CSV goes")?;
    let accounts = store.list_accounts().map_err(err)?;
    let account = match target.account_id {
        Some(id) => accounts
            .into_iter()
            .find(|a| a.id == id)
            .ok_or("that account no longer exists")?,
        None => {
            let stem = std::path::Path::new(file_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Imported")
                .to_owned();
            // shortcut: a CSV has no balance; the new account starts at zero until balance
            // editing exists.
            let a = Account {
                id: jabuti_core::stable_id(&format!("csv:account:{stem}")),
                name: stem,
                institution: "Imported".into(),
                kind: if target.positive_is_spending {
                    jabuti_core::AccountKind::CreditCard
                } else {
                    jabuti_core::AccountKind::Checking
                },
                currency: "BRL".into(),
                balance: Decimal::ZERO,
                credit_limit: None,
            };
            store.upsert_account(&a).map_err(err)?;
            a
        }
    };
    let parsed =
        jabuti_import::csv::parse(&text, &account, target.positive_is_spending).map_err(err)?;
    out.categorized = store
        .import_transactions(&parsed.transactions)
        .map_err(err)?;
    out.transactions = parsed.transactions.len();
    out.skipped = parsed.skipped;
    out.accounts
        .push(format!("{} · {}", account.institution, account.name));
    Ok(out)
}

#[tauri::command]
fn set_category(
    db: State<'_, Db>,
    transaction_id: Uuid,
    category_id: Option<Uuid>,
) -> Result<(), String> {
    db.0.lock()
        .map_err(err)?
        .set_category(transaction_id, category_id)
        .map_err(err)
}

/// Returns how many uncategorized transactions the new rule categorized.
#[tauri::command]
fn add_rule(
    db: State<'_, Db>,
    pattern: String,
    category_id: Uuid,
    apply_to_past: Option<bool>,
) -> Result<usize, String> {
    if jabuti_core::categories::normalize(&pattern).is_empty() {
        return Err("type some text to match, e.g. \"padaria\"".into());
    }
    db.0.lock()
        .map_err(err)?
        .add_rule(&pattern, category_id, apply_to_past.unwrap_or(false))
        .map_err(err)
}

/// A headline for the top of the dashboard. Text is built by the UI (so it can be translated).
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Fact {
    /// A subscription or bill got more expensive on its latest charge.
    PriceRise {
        name: String,
        from: Decimal,
        to: Decimal,
        currency: String,
    },
    /// Spending so far this month against the same days of last month.
    Pace {
        spent: Decimal,
        last: Decimal,
        currency: String,
    },
}

fn spent(txs: &[Transaction], categories: &[Category], currency: &str) -> Decimal {
    spending_by_category(txs, categories)
        .iter()
        .filter(|c| c.currency == currency)
        .map(|c| c.spent)
        .sum()
}

/// The newest price rise (last 45 days) beats the spending pace, which needs a month behind it.
fn pick_fact(
    recurring: &[Recurring],
    this_month: &[Transaction],
    last_month: &[Transaction],
    categories: &[Category],
    currency: &str,
    today: NaiveDate,
) -> Option<Fact> {
    let rise = recurring
        .iter()
        .filter(|r| r.previous_amount.is_some() && (today - r.last_date).num_days() <= 45)
        .max_by_key(|r| r.last_date);
    if let Some(r) = rise {
        return Some(Fact::PriceRise {
            name: r.name.clone(),
            from: r.previous_amount.unwrap_or_default(),
            to: r.amount,
            currency: r.currency.clone(),
        });
    }
    let so_far: Vec<Transaction> = this_month
        .iter()
        .filter(|t| t.date <= today)
        .cloned()
        .collect();
    let cutoff = today.day();
    let same_days: Vec<Transaction> = last_month
        .iter()
        .filter(|t| t.date.day() <= cutoff)
        .cloned()
        .collect();
    let last = spent(&same_days, categories, currency);
    (last > Decimal::ZERO).then(|| Fact::Pace {
        spent: spent(&so_far, categories, currency),
        last,
        currency: currency.to_owned(),
    })
}

/// The household view's "Shared" choice (accounts nobody owns alone).
const SHARED_VIEW: &str = "shared";

/// Whether an account shows in the household view `view` (`None`: everyone).
fn belongs(owners: &HashMap<Uuid, String>, account: Uuid, view: Option<&str>) -> bool {
    owned_by(owners.get(&account).map(String::as_str), view)
}

/// Whether something of `owner` (`None` = shared) shows in `view`.
fn owned_by(owner: Option<&str>, view: Option<&str>) -> bool {
    match view {
        None => true,
        Some(SHARED_VIEW) => owner.is_none(),
        Some(person) => owner == Some(person),
    }
}

#[tauri::command]
fn set_account_owner(db: State<'_, Db>, id: Uuid, owner: Option<String>) -> Result<(), String> {
    let owner = owner.as_deref().map(str::trim).filter(|o| !o.is_empty());
    db.0.lock()
        .map_err(err)?
        .set_account_owner(id, owner)
        .map_err(err)
}

#[derive(Deserialize, Default)]
struct TransactionFilter {
    /// Household view: a person, "shared", or everyone when absent.
    owner: Option<String>,
    /// Words to find in the description or the note (accents and case ignored).
    query: Option<String>,
    account_id: Option<Uuid>,
    /// A category id, or "none" for uncategorized.
    category: Option<String>,
    review: Option<bool>,
    /// "YYYY-MM": only that month.
    month: Option<String>,
    /// With `account_id` of a card: only what is on its open bill.
    open_bill: Option<bool>,
}

/// A card's open bill: what it adds up to, and per category, largest first.
#[derive(Serialize)]
struct BillSummary {
    total: Decimal,
    categories: Vec<BillLine>,
}

#[derive(Serialize)]
struct BillLine {
    category_id: Option<Uuid>,
    /// Purchases less refunds; a category that nets to a refund is left out of the lines.
    amount: Decimal,
}

fn bill_summary(rows: &[TransactionRow]) -> BillSummary {
    let mut by: BTreeMap<Option<Uuid>, Decimal> = BTreeMap::new();
    for r in rows {
        *by.entry(r.transaction.category_id).or_default() -= r.transaction.amount;
    }
    let total = by.values().sum();
    let mut categories: Vec<BillLine> = by
        .into_iter()
        .filter(|(_, amount)| *amount > Decimal::ZERO)
        .map(|(category_id, amount)| BillLine {
            category_id,
            amount,
        })
        .collect();
    categories.sort_by_key(|l| std::cmp::Reverse(l.amount));
    BillSummary { total, categories }
}

#[derive(Serialize)]
struct TransactionPage {
    rows: Vec<TransactionRow>,
    /// Matches before the display limit.
    total: usize,
    /// Across all transactions, so the "To review" count stays put while filtering.
    to_review: usize,
    /// What the matches add up to, per currency (all of them, not just the rows shown).
    sums: Vec<Flow>,
    /// Every `#tag` in this view's notes, most used first.
    tags: Vec<TagCount>,
    /// The whole open bill, when the view is one (other filters don't narrow it).
    bill: Option<BillSummary>,
}

#[derive(Serialize)]
struct Flow {
    currency: String,
    spent: Decimal,
    received: Decimal,
}

#[derive(Serialize)]
struct TagCount {
    tag: String,
    count: usize,
}

const PAGE_LIMIT: usize = 300;

fn filter_transactions(all: Vec<TransactionRow>, f: &TransactionFilter) -> TransactionPage {
    use jabuti_core::categories::{normalize, tags};
    let to_review = all.iter().filter(|r| r.needs_review).count();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for r in &all {
        for tag in tags(r.note.as_deref().unwrap_or("")) {
            *counts.entry(tag).or_default() += 1;
        }
    }
    let mut tag_counts: Vec<TagCount> = counts
        .into_iter()
        .map(|(tag, count)| TagCount { tag, count })
        .collect();
    tag_counts.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.tag.cmp(&b.tag)));
    // "#casa" asks for that tag exactly (not "#casamento"); other words match anywhere.
    let query = f.query.as_deref().unwrap_or("");
    let wanted_tags = tags(query);
    let words: Vec<String> = query
        .split_whitespace()
        .filter(|w| !w.starts_with('#'))
        .flat_map(|w| {
            normalize(w)
                .split(' ')
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .filter(|w| !w.is_empty())
        .collect();
    let matching: Vec<TransactionRow> = all
        .into_iter()
        .filter(|r| {
            let t = &r.transaction;
            let text = normalize(&format!(
                "{} {}",
                t.description,
                r.note.as_deref().unwrap_or("")
            ));
            words.iter().all(|w| text.contains(w.as_str()))
                && (wanted_tags.is_empty() || {
                    let have = tags(r.note.as_deref().unwrap_or(""));
                    wanted_tags.iter().all(|t| have.contains(t))
                })
                && f.account_id.is_none_or(|a| a == t.account_id)
                && f.category.as_deref().is_none_or(|c| match c {
                    "none" => t.category_id.is_none(),
                    id => t.category_id.is_some_and(|tc| tc.to_string() == id),
                })
                && (!f.review.unwrap_or(false) || r.needs_review)
                && f.month
                    .as_deref()
                    .is_none_or(|m| t.date.format("%Y-%m").to_string() == m)
        })
        .collect();
    let total = matching.len();
    let mut sums: BTreeMap<String, (Decimal, Decimal)> = BTreeMap::new();
    for r in &matching {
        let t = &r.transaction;
        let s = sums.entry(t.currency.clone()).or_default();
        if t.amount < Decimal::ZERO {
            s.0 -= t.amount;
        } else {
            s.1 += t.amount;
        }
    }
    TransactionPage {
        rows: matching.into_iter().take(PAGE_LIMIT).collect(),
        total,
        to_review,
        sums: sums
            .into_iter()
            .map(|(currency, (spent, received))| Flow {
                currency,
                spent,
                received,
            })
            .collect(),
        tags: tag_counts,
        bill: None,
    }
}

#[tauri::command]
fn search_transactions(
    db: State<'_, Db>,
    filter: Option<TransactionFilter>,
) -> Result<TransactionPage, String> {
    let filter = filter.unwrap_or_default();
    let store = db.0.lock().map_err(err)?;
    let owners = store.account_owners().map_err(err)?;
    let mut all = store.transaction_rows().map_err(err)?;
    all.retain(|r| belongs(&owners, r.transaction.account_id, filter.owner.as_deref()));
    let mut bill = None;
    if let (Some(true), Some(card)) = (filter.open_bill, filter.account_id) {
        let categories = store.list_categories().map_err(err)?;
        let txs: Vec<Transaction> = all.iter().map(|r| r.transaction.clone()).collect();
        let today = Local::now().date_naive();
        let mut bills = store.bill_history().map_err(err)?;
        bills.retain(|b| b.account_id == card);
        // The same days the card on Home adds up.
        let day = closing_day(&store, card)?;
        let dates = jabuti_core::bill_dates(&txs, &categories, card, &bills, day, today);
        let (since, until) = (
            dates.and_then(|d| d.opens),
            dates.map_or(today, |d| d.last_day(today)),
        );
        let open: std::collections::BTreeSet<Uuid> =
            jabuti_core::open_cycle_rows(&txs, &categories, card, since, until)
                .iter()
                .map(|t| t.id)
                .collect();
        all.retain(|r| open.contains(&r.transaction.id));
        bill = Some(bill_summary(&all));
    }
    let mut page = filter_transactions(all, &filter);
    page.bill = bill;
    Ok(page)
}

/// The main currency: the one most of the accounts use.
#[derive(Serialize)]
struct FxRate {
    currency: String,
    /// Reais for one unit, at the central bank's selling rate of `date`.
    rate: Decimal,
    date: NaiveDate,
}

#[derive(Serialize)]
struct Converted {
    net_worth: Decimal,
    investments: Decimal,
    rates: Vec<FxRate>,
}

/// Net worth and investments with every other currency turned into reais; `None` when
/// all is in reais already, or some currency has no rate (currencies are never mixed
/// without one).
fn converted(
    store: &Store,
    net_worth: &BTreeMap<String, Decimal>,
    investments: &BTreeMap<String, Decimal>,
) -> Result<Option<Converted>, String> {
    let others: std::collections::BTreeSet<&String> = net_worth
        .keys()
        .chain(investments.keys())
        .filter(|c| *c != "BRL")
        .collect();
    if others.is_empty() {
        return Ok(None);
    }
    let mut rates = Vec::new();
    for currency in others {
        let Some(&(date, rate)) = store.rates(&b3::fx_series(currency)).map_err(err)?.last() else {
            return Ok(None);
        };
        rates.push(FxRate {
            currency: currency.to_string(),
            rate,
            date,
        });
    }
    let total = |by: &BTreeMap<String, Decimal>| {
        by.iter()
            .map(|(c, v)| match rates.iter().find(|r| r.currency == *c) {
                Some(r) => v * r.rate,
                None => *v,
            })
            .sum::<Decimal>()
            .round_dp(2)
    };
    Ok(Some(Converted {
        net_worth: total(net_worth),
        investments: total(investments),
        rates,
    }))
}

fn main_currency(accounts: &[Account]) -> String {
    let mut by_currency: BTreeMap<&str, usize> = BTreeMap::new();
    for a in accounts {
        *by_currency.entry(a.currency.as_str()).or_default() += 1;
    }
    by_currency
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map_or("BRL", |(c, _)| c)
        .to_owned()
}

/// One category over the last 12 months and who its money went to in `month` ("YYYY-MM"),
/// in the main currency, like the Month page.
#[tauri::command]
fn category_detail(
    db: State<'_, Db>,
    owner: Option<String>,
    category: Uuid,
    month: String,
) -> Result<jabuti_core::flows::CategoryDetail, String> {
    let month = NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d")
        .map_err(|_| "month must be YYYY-MM")?;
    let store = db.0.lock().map_err(err)?;
    let today = Local::now().date_naive();
    let last = today.with_day(1).unwrap_or(today);
    let next = last.checked_add_months(Months::new(1)).unwrap_or(last);
    let owners = store.account_owners().map_err(err)?;
    let mut accounts = store.list_accounts().map_err(err)?;
    accounts.retain(|a| belongs(&owners, a.id, owner.as_deref()));
    let currency = main_currency(&accounts);
    let income = store
        .list_categories()
        .map_err(err)?
        .iter()
        .any(|c| c.id == category && c.kind == CategoryKind::Income);
    let from = last.checked_sub_months(Months::new(11)).unwrap_or(last);
    let mut txs = store
        .transactions_between(from.min(month), next)
        .map_err(err)?;
    txs.retain(|t| {
        t.category_id == Some(category)
            && t.currency == currency
            && accounts.iter().any(|a| a.id == t.account_id)
    });
    Ok(jabuti_core::flows::category_detail(
        &txs, income, month, last, 12,
    ))
}

/// What is left to file, grouped by who it was paid to or came from.
#[tauri::command]
fn unfiled(
    db: State<'_, Db>,
    owner: Option<String>,
) -> Result<Vec<jabuti_core::categories::Unfiled>, String> {
    let store = db.0.lock().map_err(err)?;
    let owners = store.account_owners().map_err(err)?;
    let mut all = store.unfiled_transactions().map_err(err)?;
    all.retain(|t| belongs(&owners, t.account_id, owner.as_deref()));
    Ok(jabuti_core::categories::unfiled(&all))
}

#[tauri::command]
fn confirm_category(db: State<'_, Db>, transaction_id: Uuid) -> Result<(), String> {
    db.0.lock()
        .map_err(err)?
        .confirm_category(transaction_id)
        .map_err(err)
}

#[tauri::command]
fn set_note(db: State<'_, Db>, transaction_id: Uuid, note: Option<String>) -> Result<(), String> {
    db.0.lock()
        .map_err(err)?
        .set_note(transaction_id, note.as_deref())
        .map_err(err)
}

#[derive(Serialize)]
struct RuleOffer {
    pattern: String,
    /// Past transactions the rule would re-file (or file, if uncategorized).
    changes: usize,
}

/// After a manual change: the rule Jabuti would learn from it (or from the edited `pattern`).
#[tauri::command]
fn preview_rule(
    db: State<'_, Db>,
    description: String,
    pattern: Option<String>,
    category_id: Uuid,
) -> Result<Option<RuleOffer>, String> {
    let Some(pattern) = pattern
        .map(|p| jabuti_core::categories::normalize(&p))
        .filter(|p| !p.is_empty())
        .or_else(|| jabuti_core::categories::suggest_pattern(&description))
    else {
        return Ok(None);
    };
    let changes =
        db.0.lock()
            .map_err(err)?
            .preview_rule(&pattern, category_id)
            .map_err(err)?;
    Ok(Some(RuleOffer { pattern, changes }))
}

/// Sets a category's monthly limit. `amount` is what the person typed ("1.200,50" works).
#[tauri::command]
fn set_budget(
    db: State<'_, Db>,
    category_id: Uuid,
    currency: String,
    amount: String,
) -> Result<(), String> {
    let (amount, currency) = read_limit(&amount, &currency)?;
    db.0.lock()
        .map_err(err)?
        .set_budget(&Budget::new(category_id, &currency, amount))
        .map_err(err)
}

/// A limit as typed: a positive amount and a 3-letter currency.
fn read_limit(amount: &str, currency: &str) -> Result<(Decimal, String), String> {
    let amount = parse_amount(amount)
        .filter(|a| *a > Decimal::ZERO)
        .ok_or("type a positive amount, e.g. 800 or 1.200,50")?;
    let currency = currency.trim().to_uppercase();
    if currency.len() != 3 || !currency.chars().all(|c| c.is_ascii_alphabetic()) {
        return Err("currency must be a 3-letter code like BRL".into());
    }
    Ok((amount, currency))
}

/// Sets a tag's limit: per month, or (`whole`) for everything the tag ever adds up to. `tag`
/// is as typed, with or without the `#`.
#[tauri::command]
fn set_tag_budget(
    db: State<'_, Db>,
    tag: String,
    currency: String,
    amount: String,
    whole: bool,
) -> Result<(), String> {
    let (amount, currency) = read_limit(&amount, &currency)?;
    let budget = TagBudget {
        whole,
        ..TagBudget::new(&tag, &currency, amount).ok_or("type a tag, e.g. viagem or casa-nova")?
    };
    db.0.lock()
        .map_err(err)?
        .set_tag_budget(&budget)
        .map_err(err)
}

#[tauri::command]
fn delete_tag_budget(db: State<'_, Db>, tag: String, currency: String) -> Result<(), String> {
    let Some(budget) = TagBudget::new(&tag, &currency, Decimal::ZERO) else {
        return Ok(());
    };
    db.0.lock()
        .map_err(err)?
        .delete_tag_budget(budget.id)
        .map_err(err)
}

#[derive(Deserialize)]
struct GoalInput {
    /// `None` = a new goal.
    id: Option<Uuid>,
    name: String,
    currency: String,
    /// A fixed amount, as typed; or `months` of spending for an emergency fund.
    target: Option<String>,
    months: Option<u32>,
    due: Option<NaiveDate>,
    accounts: Vec<Uuid>,
    /// As typed; only used when no account is linked.
    saved: Option<String>,
}

#[tauri::command]
fn set_goal(db: State<'_, Db>, goal: GoalInput) -> Result<(), String> {
    let name = goal.name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err("give the goal a name (up to 60 characters)".into());
    }
    let currency = goal.currency.trim().to_uppercase();
    if currency.len() != 3 || !currency.chars().all(|c| c.is_ascii_alphabetic()) {
        return Err("currency must be a 3-letter code like BRL".into());
    }
    let (target, months) = match (goal.target.as_deref(), goal.months) {
        (_, Some(m)) if (1..=36).contains(&m) => (None, Some(m)),
        (_, Some(_)) => return Err("an emergency fund covers 1 to 36 months".into()),
        (Some(t), None) => (
            Some(
                parse_amount(t)
                    .filter(|a| *a > Decimal::ZERO)
                    .ok_or("type a positive amount, e.g. 15000 or 15.000,00")?,
            ),
            None,
        ),
        (None, None) => return Err("say how much the goal is".into()),
    };
    let saved = match goal.saved.as_deref().map(str::trim) {
        None | Some("") => Decimal::ZERO,
        Some(s) => parse_amount(s).ok_or("type what you have saved, e.g. 2000 or 2.000,00")?,
    };
    db.0.lock()
        .map_err(err)?
        .set_goal(&Goal {
            id: goal.id.unwrap_or_else(jabuti_core::new_id),
            name: name.into(),
            currency,
            target,
            months,
            due: goal.due,
            accounts: goal.accounts,
            saved,
        })
        .map_err(err)
}

#[derive(Deserialize)]
struct CoinInput {
    id: Option<Uuid>,
    name: String,
    quantity: String,
    /// What it's worth now, in reais, as typed.
    value: String,
}

/// One person's coins, typed by hand: no public price source is used.
fn crypto_account(owner: Option<&str>) -> Account {
    Account {
        id: stable_id(&format!("crypto:account:{}", owner.unwrap_or(""))),
        name: "Crypto".into(),
        institution: "Jabuti".into(),
        kind: AccountKind::Investment,
        currency: "BRL".into(),
        balance: Decimal::ZERO,
        credit_limit: None,
    }
}

/// Stores a crypto account's coins, its balance and today's snapshot for the net worth chart.
fn save_coins(store: &mut Store, mut account: Account, coins: Vec<Holding>) -> Result<(), String> {
    store.replace_holdings(&[account.id], &coins).map_err(err)?;
    account.balance = coins.iter().map(|h| h.value).sum();
    store.upsert_account(&account).map_err(err)?;
    store
        .upsert_snapshots(&[Snapshot {
            account_id: account.id,
            date: Local::now().date_naive(),
            currency: account.currency.clone(),
            balance: account.balance,
        }])
        .map_err(err)
}

#[tauri::command]
fn set_coin(db: State<'_, Db>, owner: Option<String>, coin: CoinInput) -> Result<(), String> {
    let name = coin.name.trim().to_uppercase();
    if name.is_empty() || name.chars().count() > 30 {
        return Err("name the coin, e.g. BTC (up to 30 characters)".into());
    }
    let quantity = jabuti_core::budgets::parse_quantity(&coin.quantity)
        .ok_or("type how many you have, e.g. 0,05 or 0.05")?;
    let value = parse_amount(&coin.value)
        .ok_or("type what it is worth in reais, e.g. 15000 or 15.000,00")?;
    let mut store = db.0.lock().map_err(err)?;
    clear_demo(&mut store)?;
    let owner = owner.as_deref().map(str::trim).filter(|o| !o.is_empty());
    let account = match coin.id {
        // Editing keeps the coin in the account it's in.
        Some(id) => {
            let held = store.list_holdings().map_err(err)?;
            let at = held
                .iter()
                .find(|h| h.id == id)
                .ok_or("that coin is gone")?
                .account_id;
            store
                .list_accounts()
                .map_err(err)?
                .into_iter()
                .find(|a| a.id == at)
                .ok_or("that coin's account is gone")?
        }
        None => {
            let account = crypto_account(owner);
            if !store
                .list_accounts()
                .map_err(err)?
                .iter()
                .any(|a| a.id == account.id)
            {
                store.upsert_account(&account).map_err(err)?;
                store.set_account_owner(account.id, owner).map_err(err)?;
            }
            account
        }
    };
    let id = coin.id.unwrap_or_else(jabuti_core::new_id);
    let mut coins: Vec<Holding> = store
        .list_holdings()
        .map_err(err)?
        .into_iter()
        .filter(|h| h.account_id == account.id && h.id != id)
        .collect();
    coins.push(Holding {
        id,
        account_id: account.id,
        name: name.clone(),
        code: Some(name),
        class: AssetClass::Crypto,
        quantity: Some(quantity),
        value,
        cost: None,
        currency: "BRL".into(),
        due_date: None,
    });
    save_coins(&mut store, account, coins)
}

#[tauri::command]
fn delete_coin(db: State<'_, Db>, id: Uuid) -> Result<(), String> {
    let mut store = db.0.lock().map_err(err)?;
    let held = store.list_holdings().map_err(err)?;
    let Some(at) = held.iter().find(|h| h.id == id).map(|h| h.account_id) else {
        return Ok(());
    };
    let Some(account) = store
        .list_accounts()
        .map_err(err)?
        .into_iter()
        .find(|a| a.id == at)
    else {
        return Ok(());
    };
    let coins = held
        .into_iter()
        .filter(|h| h.account_id == at && h.id != id)
        .collect();
    save_coins(&mut store, account, coins)
}

#[tauri::command]
fn delete_goal(db: State<'_, Db>, id: Uuid) -> Result<(), String> {
    db.0.lock().map_err(err)?.delete_goal(id).map_err(err)
}

#[derive(Deserialize)]
struct LoanInput {
    /// `None` = a new loan.
    id: Option<Uuid>,
    name: String,
    owner: Option<String>,
    currency: String,
    /// As typed, e.g. "45.000,00".
    principal: String,
    /// Percent as typed, e.g. "1,49".
    rate: String,
    /// Whether `rate` is per year (else per month).
    yearly: bool,
    months: u32,
    first_due: NaiveDate,
    system: String,
}

#[tauri::command]
fn set_loan(db: State<'_, Db>, loan: LoanInput) -> Result<(), String> {
    let name = loan.name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err("give the loan a name (up to 60 characters)".into());
    }
    let currency = loan.currency.trim().to_uppercase();
    if currency.len() != 3 || !currency.chars().all(|c| c.is_ascii_alphabetic()) {
        return Err("currency must be a 3-letter code like BRL".into());
    }
    let principal = parse_amount(&loan.principal)
        .filter(|a| *a > Decimal::ZERO)
        .ok_or("type the amount borrowed, e.g. 45000 or 45.000,00")?;
    // A rate's comma is always the decimal mark ("1,495" is 1.495%, not 1495%).
    let typed = loan.rate.trim();
    let zero = !typed.is_empty() && typed.chars().all(|c| matches!(c, '0' | ',' | '.'));
    let percent = (if zero {
        Some(Decimal::ZERO)
    } else {
        parse_quantity(typed)
    })
    .filter(|r| *r >= Decimal::ZERO && *r < Decimal::from(if loan.yearly { 1000 } else { 100 }))
    .ok_or("type the interest rate in percent, e.g. 1,49")?;
    let rate = percent / Decimal::from(100);
    let monthly_rate = if loan.yearly {
        loans::monthly_from_yearly(rate).ok_or("the yearly rate is out of range")?
    } else {
        rate
    };
    if !(1..=600).contains(&loan.months) {
        return Err("a loan runs 1 to 600 months".into());
    }
    let system = LoanSystem::parse(&loan.system).ok_or("the system is Price or SAC")?;
    let owner = loan
        .owner
        .as_deref()
        .map(str::trim)
        .filter(|o| !o.is_empty());
    db.0.lock()
        .map_err(err)?
        .set_loan(&Loan {
            id: loan.id.unwrap_or_else(jabuti_core::new_id),
            name: name.into(),
            owner: owner.map(str::to_owned),
            currency,
            principal,
            monthly_rate,
            months: loan.months,
            first_due: loan.first_due,
            system,
            extras: Vec::new(), // kept apart: see `add_loan_extra`
            unpaid_from: None,  // and so is this: see `mark_loan_installment`
        })
        .map_err(err)
}

#[derive(Deserialize)]
struct ExtraInput {
    loan: Uuid,
    date: NaiveDate,
    /// As typed, e.g. "5.000,00".
    amount: String,
    /// "term" or "installment".
    effect: String,
}

fn read_extra(store: &Store, input: &ExtraInput) -> Result<(Loan, loans::Extra), String> {
    let loan = store
        .list_loans()
        .map_err(err)?
        .into_iter()
        .find(|l| l.id == input.loan)
        .ok_or("that loan no longer exists")?;
    let amount = parse_amount(&input.amount)
        .filter(|a| *a > Decimal::ZERO)
        .ok_or("type the amount of the extra payment, e.g. 5000 or 5.000,00")?;
    let effect = loans::Effect::parse(&input.effect)
        .ok_or("an extra payment shortens the term or the installments")?;
    let start = loan
        .first_due
        .checked_sub_months(chrono::Months::new(1))
        .unwrap_or(loan.first_due);
    if input.date < start {
        return Err("an extra payment comes after the loan starts".into());
    }
    let extra = loans::Extra {
        id: jabuti_core::new_id(),
        date: input.date,
        amount,
        effect,
    };
    Ok((loan, extra))
}

/// What an extra payment would change, without recording it.
#[tauri::command]
fn preview_loan_extra(db: State<'_, Db>, extra: ExtraInput) -> Result<loans::ExtraEffect, String> {
    let (loan, extra) = read_extra(&*db.0.lock().map_err(err)?, &extra)?;
    Ok(loans::extra_effect(&loan, extra))
}

#[tauri::command]
fn add_loan_extra(db: State<'_, Db>, extra: ExtraInput) -> Result<(), String> {
    let store = db.0.lock().map_err(err)?;
    let (loan, extra) = read_extra(&store, &extra)?;
    store.set_loan_extra(loan.id, &extra).map_err(err)
}

#[tauri::command]
fn delete_loan_extra(db: State<'_, Db>, id: Uuid) -> Result<(), String> {
    db.0.lock().map_err(err)?.delete_loan_extra(id).map_err(err)
}

/// An installment missed (`paid: false`: the last one due) or one caught up with.
#[tauri::command]
fn mark_loan_installment(db: State<'_, Db>, id: Uuid, paid: bool) -> Result<(), String> {
    let store = db.0.lock().map_err(err)?;
    let mut loan = store
        .list_loans()
        .map_err(err)?
        .into_iter()
        .find(|l| l.id == id)
        .ok_or("that loan no longer exists")?;
    loan.mark(paid, Local::now().date_naive())?;
    store
        .set_loan_unpaid_from(id, loan.unpaid_from)
        .map_err(err)
}

#[tauri::command]
fn delete_loan(db: State<'_, Db>, id: Uuid) -> Result<(), String> {
    db.0.lock().map_err(err)?.delete_loan(id).map_err(err)
}

#[tauri::command]
fn delete_budget(db: State<'_, Db>, category_id: Uuid, currency: String) -> Result<(), String> {
    let id = Budget::new(category_id, &currency, Decimal::ZERO).id;
    db.0.lock().map_err(err)?.delete_budget(id).map_err(err)
}

#[tauri::command]
fn delete_rule(db: State<'_, Db>, id: Uuid) -> Result<(), String> {
    db.0.lock().map_err(err)?.delete_rule(id).map_err(err)
}

/// Undo for a rule the assistant proposed: removes it and un-files what it filed.
#[tauri::command]
fn undo_rule(db: State<'_, Db>, pattern: String, category_id: Uuid) -> Result<(), String> {
    db.0.lock()
        .map_err(err)?
        .undo_rule(&pattern, category_id)
        .map_err(err)
}

/// Links a Pluggy item to a person whose credentials are already saved. Adding an item that
/// is already linked is a no-op (the widget returns the same id on re-authorization).
// shortcut: deleting a bank in Meu Pluggy and connecting it again yields a new item and new
// account ids, so its accounts would show twice; Re-authorize keeps the item. Match accounts by
// bank + number if people hit this.
#[tauri::command]
fn add_connection(db: State<'_, Db>, owner: String, item_id: String) -> Result<(), String> {
    let (owner, item_id) = (owner.trim(), item_id.trim());
    if owner.is_empty() {
        return Err("owner is required".into());
    }
    // Pluggy item ids are UUIDs; rejecting anything else keeps junk out of request URLs.
    Uuid::parse_str(item_id).map_err(|_| "item id must be a Pluggy item UUID")?;
    if load_credentials(owner).is_err() {
        return Err(format!("save {owner}'s Pluggy credentials first"));
    }
    let mut store = db.0.lock().map_err(err)?;
    clear_demo(&mut store)?;
    if store
        .list_connections()
        .map_err(err)?
        .iter()
        .any(|c| c.item_id == item_id)
    {
        return Ok(());
    }
    store
        .upsert_connection(&BankConnection {
            id: jabuti_core::new_id(),
            owner: owner.into(),
            provider: jabuti_pluggy::PROVIDER.into(),
            item_id: item_id.into(),
            institution: None,
            status: None,
            consent_expires_at: None,
            last_synced_at: None,
            last_error: None,
        })
        .map_err(err)
}

/// Each keychain read can make macOS ask for the login password, so read once per person per run.
static CREDENTIALS: LazyLock<Mutex<HashMap<String, PluggyCredentials>>> =
    LazyLock::new(Default::default);

/// Renames (empty name = the bank's name again) and hides/shows an account.
#[tauri::command]
fn set_account_prefs(
    db: State<'_, Db>,
    id: Uuid,
    name: Option<String>,
    hidden: bool,
) -> Result<(), String> {
    let name = name.as_deref().map(str::trim).filter(|n| !n.is_empty());
    db.0.lock()
        .map_err(err)?
        .set_account_prefs(id, name, hidden)
        .map_err(err)
}

/// Real data replaces the demo: mixing both would make every total wrong.
fn clear_demo(store: &mut Store) -> Result<(), String> {
    let b3 = demo::b3_account().id;
    if store
        .list_accounts()
        .map_err(err)?
        .iter()
        .any(|a| a.id == b3)
    {
        // The demo's prices are made up: real holdings must never be valued with them.
        store.clear_market_data().map_err(err)?;
        store.set_setting(b3::QUOTES_CHECKED, "0").map_err(err)?;
    }
    for g in demo::goals(&[], Local::now().date_naive()) {
        store.delete_goal(g.id).map_err(err)?;
    }
    for l in demo::loans(Local::now().date_naive()) {
        store.delete_loan(l.id).map_err(err)?;
    }
    for b in demo::tag_budgets() {
        store.delete_tag_budget(b.id).map_err(err)?;
    }
    let mut ids: Vec<Uuid> = demo::accounts().iter().map(|a| a.id).collect();
    ids.push(b3);
    store.delete_accounts(&ids).map_err(err)
}

fn load_credentials(owner: &str) -> Result<PluggyCredentials, String> {
    if let Some(c) = CREDENTIALS.lock().map_err(err)?.get(owner) {
        return Ok(c.clone());
    }
    let secret = keychain(owner)?
        .get_password()
        .map_err(|_| format!("no Pluggy credentials saved for {owner}"))?;
    let creds: PluggyCredentials = serde_json::from_str(&secret).map_err(err)?;
    CREDENTIALS
        .lock()
        .map_err(err)?
        .insert(owner.into(), creds.clone());
    Ok(creds)
}

fn login(owner: &str) -> Result<jabuti_pluggy::Client, String> {
    let creds = load_credentials(owner)?;
    jabuti_pluggy::Client::login(&creds.client_id, &creds.client_secret).map_err(err)
}

#[tauri::command]
fn has_pluggy_credentials(owner: String) -> bool {
    load_credentials(owner.trim()).is_ok()
}

/// Checks the credentials against Pluggy, then stores them in the OS keychain.
#[tauri::command]
async fn save_pluggy_credentials(
    owner: String,
    client_id: String,
    client_secret: String,
) -> Result<(), String> {
    let (owner, client_id, client_secret) = (
        owner.trim().to_owned(),
        client_id.trim().to_owned(),
        client_secret.trim().to_owned(),
    );
    if owner.is_empty() || client_id.is_empty() || client_secret.is_empty() {
        return Err("name, Client ID and Client Secret are all required".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        // Never echo the secret: Pluggy's error text is replaced by a plain message.
        jabuti_pluggy::Client::login(&client_id, &client_secret)
            .map_err(|_| "Pluggy did not accept this Client ID / Client Secret pair".to_owned())?;
        let creds = PluggyCredentials {
            client_id,
            client_secret,
        };
        keychain(&owner)?
            .set_password(&serde_json::to_string(&creds).map_err(err)?)
            .map_err(err)?;
        CREDENTIALS.lock().map_err(err)?.insert(owner, creds);
        Ok(())
    })
    .await
    .map_err(err)?
}

#[derive(Serialize)]
struct ConnectStart {
    token: String,
    /// MeuPluggy connector id, so the widget skips the bank list.
    connector_id: Option<i64>,
}

/// Token for the Pluggy Connect widget; with `item_id` the widget re-authorizes that item.
#[tauri::command]
async fn pluggy_connect_start(
    owner: String,
    item_id: Option<String>,
) -> Result<ConnectStart, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let client = login(owner.trim())?;
        Ok(ConnectStart {
            token: client.connect_token(item_id.as_deref()).map_err(err)?,
            connector_id: client.meu_pluggy_connector_id().unwrap_or(None),
        })
    })
    .await
    .map_err(err)?
}

/// Where an item stands. The phone asks this itself after an OAuth login in the browser: the
/// widget stops following the item while the app is in the background.
#[tauri::command]
async fn pluggy_item_status(owner: String, item_id: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        login(owner.trim())?.item_status(&item_id).map_err(err)
    })
    .await
    .map_err(err)?
}

/// Pluggy refreshes banks about once a day: a launch-time sync more often than this only costs.
const SYNC_EVERY_MS: i64 = 6 * 3600 * 1000;

/// Whether this device syncs `c` now. A connection whose person set up Pluggy on another
/// device is that device's to sync (it arrives here through device sync), not an error.
fn sync_due(c: &BankConnection, has_credentials: bool, stale_only: bool, now: i64) -> bool {
    has_credentials && !(stale_only && c.last_synced_at.is_some_and(|t| now - t < SYNC_EVERY_MS))
}

/// Syncs the connections this device holds credentials for; with `stale_only`, only those
/// not synced in the last few hours. Runs off the UI thread; the DB lock is held only while
/// writing.
#[tauri::command]
async fn sync_all<R: Runtime>(
    app: AppHandle<R>,
    stale_only: bool,
) -> Result<Vec<SyncOutcome>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = app.state::<Db>();
        let connections = db.0.lock().map_err(err)?.list_connections().map_err(err)?;
        let now = now_ms();
        let outcomes: Vec<SyncOutcome> = connections
            .iter()
            .filter(|c| sync_due(c, load_credentials(&c.owner).is_ok(), stale_only, now))
            .map(|c| match sync_one(&db, c) {
                Ok(outcome) => outcome,
                Err(e) => {
                    if let Ok(store) = db.0.lock() {
                        let _ = store.record_sync_error(c.id, &e);
                    }
                    SyncOutcome {
                        owner: c.owner.clone(),
                        institution: c.institution.clone(),
                        accounts: 0,
                        transactions: 0,
                        skipped: 0,
                        investments: 0,
                        investments_issue: None,
                        error: Some(e),
                    }
                }
            })
            .collect();
        // The screen refreshes on this, as after a sync with another device.
        if !outcomes.is_empty() {
            let _ = app.emit("synced", ());
        }
        Ok(outcomes)
    })
    .await
    .map_err(err)?
}

fn sync_one(db: &Db, c: &BankConnection) -> Result<SyncOutcome, String> {
    let client = login(&c.owner)?;
    let since = jabuti_pluggy::since_for(c);
    let fetched = client.fetch(&c.item_id, since).map_err(err)?;
    let (updated, accounts, txs, skipped) = jabuti_pluggy::to_domain(c, &fetched, now_ms());
    let bills = jabuti_pluggy::bills_to_domain(&fetched);
    let institution = jabuti_pluggy::item_bank(&fetched)
        .or_else(|| updated.institution.clone())
        .unwrap_or_default();
    let (inv_accounts, holdings) = jabuti_pluggy::investments_to_domain(c, &fetched, &institution);
    let own: Vec<String> = jabuti_pluggy::own_documents(&fetched).into_iter().collect();
    let mut store = db.0.lock().map_err(err)?;
    store.add_own_documents(&c.owner, &own).map_err(err)?;
    store
        .apply_sync(&updated, &accounts, &txs, since)
        .map_err(err)?;
    store.upsert_bills(&bills).map_err(err)?;
    // shortcut: an investments account whose last holding was sold keeps its old balance until
    // Pluggy reports it again; fine while one item has at most one account per currency.
    for a in &inv_accounts {
        store.upsert_account(a).map_err(err)?;
    }
    store
        .assign_owner(inv_accounts.iter().map(|a| a.id), &c.owner)
        .map_err(err)?;
    let ids: Vec<Uuid> = inv_accounts.iter().map(|a| a.id).collect();
    store.replace_holdings(&ids, &holdings).map_err(err)?;
    if !ids.is_empty() {
        // What this broker reports comes out of the same person's B3 portfolio.
        b3::revalue(&mut store, chrono::Local::now().date_naive()).map_err(err)?;
    }
    let link = BankLink {
        keys: jabuti_pluggy::account_keys(&fetched),
        accounts: accounts.iter().map(|a| a.id).chain(ids).collect(),
    };
    store
        .set_connection_link(c.id, &serde_json::to_string(&link).map_err(err)?)
        .map_err(err)?;
    Ok(SyncOutcome {
        owner: c.owner.clone(),
        institution: updated.institution,
        accounts: accounts.len(),
        transactions: txs.len(),
        skipped,
        investments: holdings.len(),
        investments_issue: fetched.investments_issue,
        error: None,
    })
}

/// What a connection brought in, saved with it at each bank sync (and synced to other devices):
/// its accounts, and fingerprints that tell when two connections reach the same bank account.
#[derive(Serialize, Deserialize, Default)]
struct BankLink {
    keys: Vec<String>,
    accounts: Vec<Uuid>,
}

fn bank_link(store: &Store, connection: Uuid) -> BankLink {
    store
        .connection_link(connection)
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}

/// A bank one person connected twice (on two devices, say).
#[derive(Serialize)]
struct Repeat {
    keep: Uuid,
    extra: Uuid,
}

fn repeats(store: &Store, connections: &[BankConnection]) -> Vec<Repeat> {
    let links: Vec<(Uuid, &str, Vec<String>)> = connections
        .iter()
        .map(|c| (c.id, c.owner.as_str(), bank_link(store, c.id).keys))
        .collect();
    let list: Vec<(Uuid, &str, &[String])> = links
        .iter()
        .map(|(id, owner, keys)| (*id, *owner, keys.as_slice()))
        .collect();
    jabuti_pluggy::duplicates(&list)
        .into_iter()
        .map(|(keep, extra)| Repeat { keep, extra })
        .collect()
}

/// Removes a bank connection with its accounts, here and (through sync) on the other devices,
/// and deletes the link at Pluggy. Returns whether Pluggy confirmed; if not (offline, or no
/// keys on this device), the person can remove it in Meu Pluggy.
#[tauri::command]
async fn remove_connection<R: Runtime>(app: AppHandle<R>, id: Uuid) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = app.state::<Db>();
        let (connection, accounts, shared_item) = {
            let store = db.0.lock().map_err(err)?;
            let all = store.list_connections().map_err(err)?;
            let c = all
                .iter()
                .find(|c| c.id == id)
                .cloned()
                .ok_or("this bank connection no longer exists")?;
            let others: Vec<&BankConnection> = all.iter().filter(|o| o.id != id).collect();
            // Two rows for one item (both devices added it) share their accounts: keep those.
            let kept: Vec<Uuid> = others
                .iter()
                .flat_map(|o| bank_link(&store, o.id).accounts)
                .collect();
            let mut accounts = bank_link(&store, id).accounts;
            accounts.retain(|a| !kept.contains(a));
            let shared = others.iter().any(|o| o.item_id == c.item_id);
            (c, accounts, shared)
        };
        // Pluggy first: once the item is gone no device can bring its accounts back.
        let at_pluggy = shared_item
            || login(&connection.owner)
                .and_then(|c| c.delete_item(&connection.item_id).map_err(err))
                .is_ok();
        let mut store = db.0.lock().map_err(err)?;
        store.delete_accounts(&accounts).map_err(err)?;
        store.delete_connection(id).map_err(err)?;
        drop(store);
        let _ = app.emit("synced", ());
        Ok(at_pluggy)
    })
    .await
    .map_err(err)?
}

/// One copy of the database per day in `dir`, keeping the newest 30. Returns the copies on disk,
/// newest first. File names sort by date, so no clock is trusted besides `today`.
fn daily_backup(store: &Store, dir: &Path, today: NaiveDate) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(dir).map_err(err)?;
    let target = dir.join(format!("jabuti-{today}.db"));
    if !target.exists() {
        store.backup_to(&target).map_err(err)?;
    }
    let mut copies = list_backups(dir)?;
    for old in copies.split_off(BACKUPS_KEPT.min(copies.len())) {
        std::fs::remove_file(old).map_err(err)?;
    }
    Ok(copies)
}

fn list_backups(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut copies: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(err)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("jabuti-") && n.ends_with(".db"))
        })
        .collect();
    copies.sort_by(|a, b| b.cmp(a));
    Ok(copies)
}

/// The months of one person's accounts, or of the shared ones (`owner: None`).
#[derive(Serialize)]
struct PersonMonths {
    owner: Option<String>,
    months: Vec<PersonMonth>,
}

#[derive(Serialize)]
struct PersonMonth {
    /// First day of the month.
    month: NaiveDate,
    income: Decimal,
    spending: Decimal,
}

/// `year` split by who owns each account, people first and the shared accounts last; empty
/// when it all belongs to one owner.
fn months_by_person(
    year: &[Transaction],
    owners: &HashMap<Uuid, String>,
    categories: &[Category],
    currency: &str,
    month: NaiveDate,
) -> Vec<PersonMonths> {
    let mut groups: BTreeMap<Option<&str>, Vec<Transaction>> = BTreeMap::new();
    for t in year {
        let owner = owners.get(&t.account_id).map(String::as_str);
        groups.entry(owner).or_default().push(t.clone());
    }
    if groups.len() < 2 {
        return Vec::new();
    }
    let mut out: Vec<PersonMonths> = groups
        .into_iter()
        .map(|(owner, txs)| PersonMonths {
            owner: owner.map(str::to_owned),
            months: jabuti_core::flows::months(&txs, categories, currency, month, 12)
                .into_iter()
                .map(|m| PersonMonth {
                    month: m.month,
                    income: m.income,
                    spending: m.spending,
                })
                .collect(),
        })
        .collect();
    out.sort_by_key(|p| p.owner.is_none());
    out
}

/// What is still expected to go out this month, split in two (main currency).
#[derive(Serialize)]
struct RestOfMonth {
    /// Already spoken for: the charges that repeat and the loan installments still to come.
    fixed: Decimal,
    /// The rest of what is expected, which is still a choice; zero when `fixed` takes it all.
    free: Decimal,
    /// `free` spread over the days left in the month, today included.
    per_day: Decimal,
}

#[derive(Serialize)]
struct MonthTotal {
    /// "2027-01".
    month: String,
    /// Positive: what is owed that month.
    total: Decimal,
}

#[derive(Serialize)]
struct CardOutlook {
    account_id: Uuid,
    /// The last 12 bills, oldest first.
    bills: Vec<CardBill>,
    /// Purchases dated after today (installments the bank already booked), per month.
    upcoming: Vec<MonthTotal>,
    upcoming_total: Decimal,
    /// What the open bill adds up to, with the installments still to land on it before it
    /// closes; `None` when the bank doesn't mark what is open.
    open_cycle: Option<Decimal>,
    /// When the open bill is due: the card's usual day, a month or more after the latest bill.
    next_due: Option<NaiveDate>,
    /// The first day whose purchases go to the bill after the open one, when it can be told.
    closes: Option<NaiveDate>,
    /// Whether `closes` is pinned to within a day: by the card's own purchases, or by the user.
    closes_exact: bool,
    /// The day of the month the user said the bill closes on.
    closing_day: Option<u32>,
}

/// The day of the month the user said a card's bill closes on.
fn closing_day(store: &Store, card: Uuid) -> Result<Option<u32>, String> {
    store.closing_day(card).map_err(err)
}

/// Says which day of the month a card's bill closes on; `None` goes back to reading it from
/// the card's purchases.
#[tauri::command]
fn set_card_closing_day(db: State<'_, Db>, id: Uuid, day: Option<u32>) -> Result<(), String> {
    if day.is_some_and(|d| !(1..=31).contains(&d)) {
        return Err("the closing day is a day of the month, 1 to 31".into());
    }
    db.0.lock()
        .map_err(err)?
        .set_closing_day(id, day)
        .map_err(err)
}

/// The days around today that say where a card's bills begin and end: two months back cover a
/// cycle and the bill before it, and the weeks ahead the installments the open bill still gets.
fn cycle_window(store: &Store, today: NaiveDate) -> Result<Vec<Transaction>, String> {
    store
        .transactions_between(today - chrono::Days::new(62), today + chrono::Days::new(45))
        .map_err(err)
}

fn card_outlooks(
    store: &Store,
    accounts: &[Account],
    categories: &[Category],
    today: NaiveDate,
) -> Result<Vec<CardOutlook>, String> {
    let history = store.bill_history().map_err(err)?;
    let tomorrow = today + chrono::Days::new(1);
    let recent = cycle_window(store, today)?;
    let future = store
        .transactions_between(
            tomorrow,
            NaiveDate::from_ymd_opt(9999, 12, 31).unwrap_or(tomorrow),
        )
        .map_err(err)?;
    let mut out = Vec::new();
    for a in accounts
        .iter()
        .filter(|a| a.kind == AccountKind::CreditCard)
    {
        let mut bills: Vec<CardBill> = history
            .iter()
            .filter(|b| b.account_id == a.id)
            .cloned()
            .collect();
        bills.drain(..bills.len().saturating_sub(12));
        let mut months: BTreeMap<String, Decimal> = BTreeMap::new();
        for t in future.iter().filter(|t| t.account_id == a.id) {
            *months
                .entry(t.date.format("%Y-%m").to_string())
                .or_insert(Decimal::ZERO) -= t.amount;
        }
        let upcoming: Vec<MonthTotal> = months
            .into_iter()
            .filter(|(_, total)| *total > Decimal::ZERO)
            .map(|(month, total)| MonthTotal { month, total })
            .collect();
        let closing_day = closing_day(store, a.id)?;
        let dates = jabuti_core::bill_dates(&recent, categories, a.id, &bills, closing_day, today);
        let until = dates.map_or(today, |d| d.last_day(today));
        let since = dates.and_then(|d| d.opens);
        let open_cycle = jabuti_core::open_cycle(&recent, categories, a.id, since, until);
        if bills.is_empty() && upcoming.is_empty() && open_cycle.is_none() {
            continue;
        }
        let upcoming_total = upcoming.iter().map(|m| m.total).sum();
        out.push(CardOutlook {
            account_id: a.id,
            bills,
            upcoming,
            upcoming_total,
            open_cycle,
            next_due: dates.map(|d| d.due),
            closes: dates.and_then(|d| d.closes),
            closes_exact: dates.is_some_and(|d| d.exact),
            closing_day,
        });
    }
    Ok(out)
}

#[derive(Serialize)]
struct BackupInfo {
    last: Option<String>,
    kept: usize,
}

#[derive(Serialize)]
struct AiAccess {
    level: &'static str,
    /// What an MCP client runs: this very executable.
    command: String,
    /// Claude Desktop: "absent" (not installed), "missing" (installed, Jabuti not added), "added".
    claude: &'static str,
}

fn claude_status(command: &str) -> &'static str {
    let Some(path) = jabuti_mcp::claude_desktop_config() else {
        return "absent";
    };
    if !path.parent().is_some_and(Path::exists) {
        return "absent";
    }
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    if jabuti_mcp::in_claude_config(&text, command) {
        "added"
    } else {
        "missing"
    }
}

/// Adds Jabuti to Claude Desktop's MCP servers, keeping the rest of its settings. The old file
/// is kept next to it (`.jabuti-backup`) and the new one replaces it in one step.
#[tauri::command]
fn add_to_claude_desktop() -> Result<(), String> {
    let path = jabuti_mcp::claude_desktop_config().ok_or("can't find Claude Desktop's settings")?;
    if !path.parent().is_some_and(Path::exists) {
        return Err("Claude Desktop isn't installed on this computer".into());
    }
    let command = std::env::current_exe()
        .map_err(err)?
        .to_string_lossy()
        .into_owned();
    let old = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(err(e)),
    };
    let new = jabuti_mcp::add_to_claude_config(&old, &command)?;
    if !old.is_empty() {
        std::fs::write(path.with_extension("json.jabuti-backup"), &old).map_err(err)?;
    }
    let tmp = path.with_extension("json.jabuti-tmp");
    std::fs::write(&tmp, new).map_err(err)?;
    std::fs::rename(&tmp, &path).map_err(err)
}

#[tauri::command]
fn ai_access(db: State<'_, Db>) -> Result<AiAccess, String> {
    let store = db.0.lock().map_err(err)?;
    let level = jabuti_mcp::Access::parse(
        store
            .setting(jabuti_mcp::ACCESS_KEY)
            .map_err(err)?
            .as_deref(),
    );
    let command = std::env::current_exe()
        .map_err(err)?
        .to_string_lossy()
        .into_owned();
    Ok(AiAccess {
        level: level.as_str(),
        claude: claude_status(&command),
        command,
    })
}

#[tauri::command]
fn set_ai_access(db: State<'_, Db>, level: String) -> Result<(), String> {
    let level = jabuti_mcp::Access::parse(Some(&level));
    db.0.lock()
        .map_err(err)?
        .set_setting(jabuti_mcp::ACCESS_KEY, level.as_str())
        .map_err(err)
}

/// Runs the MCP server on stdin/stdout; returns the process exit code.
pub fn mcp() -> i32 {
    let args: Vec<String> = std::env::args().collect();
    let db = args
        .iter()
        .position(|a| a == "--db")
        .and_then(|i| args.get(i + 1))
        .map(std::path::PathBuf::from)
        .or_else(jabuti_mcp::default_db_path);
    let Some(db) = db else {
        eprintln!("jabuti --mcp: can't find the data folder; pass --db PATH");
        return 2;
    };
    match jabuti_mcp::serve(&db, std::io::stdin().lock(), std::io::stdout().lock()) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("jabuti --mcp: {e}");
            1
        }
    }
}

#[tauri::command]
fn backup_info(dir: State<'_, BackupDir>) -> Result<BackupInfo, String> {
    let copies = list_backups(&dir.0).unwrap_or_default();
    let last = copies.first().and_then(|p| {
        p.file_stem()?
            .to_str()?
            .strip_prefix("jabuti-")
            .map(str::to_owned)
    });
    Ok(BackupInfo {
        last,
        kept: copies.len(),
    })
}

#[tauri::command]
fn open_backups(dir: State<'_, BackupDir>) -> Result<(), String> {
    let newest = list_backups(&dir.0)?
        .into_iter()
        .next()
        .unwrap_or_else(|| dir.0.clone());
    tauri_plugin_opener::reveal_item_in_dir(newest).map_err(err)
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_owned()
    }
}

/// Transactions as a plain CSV any spreadsheet opens (and Jabuti can import back).
fn transactions_csv(store: &Store) -> Result<String, String> {
    let accounts: HashMap<Uuid, Account> = store
        .list_accounts()
        .map_err(err)?
        .into_iter()
        .chain(store.list_hidden_accounts().map_err(err)?)
        .map(|a| (a.id, a))
        .collect();
    let categories: HashMap<Uuid, String> = store
        .list_categories()
        .map_err(err)?
        .into_iter()
        .map(|c| (c.id, c.name))
        .collect();
    let mut out = String::from(
        "date,account,institution,description,amount,currency,category,installment,pending\n",
    );
    for t in store.all_transactions().map_err(err)? {
        let a = accounts.get(&t.account_id);
        let row = [
            t.date.to_string(),
            a.map(|a| a.name.clone()).unwrap_or_default(),
            a.map(|a| a.institution.clone()).unwrap_or_default(),
            t.description.clone(),
            t.amount.to_string(),
            t.currency.clone(),
            t.category_id
                .and_then(|c| categories.get(&c).cloned())
                .unwrap_or_default(),
            t.installment.clone().unwrap_or_default(),
            t.pending.to_string(),
        ];
        out.push_str(
            &row.iter()
                .map(|f| csv_field(f))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push('\n');
    }
    Ok(out)
}

#[derive(Serialize)]
struct FullExport {
    exported_at: String,
    accounts: Vec<Account>,
    hidden_accounts: Vec<Account>,
    transactions: Vec<Transaction>,
    categories: Vec<Category>,
    rules: Vec<Rule>,
    budgets: Vec<Budget>,
    tag_budgets: Vec<TagBudget>,
    holdings: Vec<Holding>,
    connections: Vec<BankConnection>,
}

/// Writes everything to Downloads as CSV (transactions) or JSON (all data) and shows the file.
#[tauri::command]
fn export_data<R: Runtime>(
    app: AppHandle<R>,
    db: State<'_, Db>,
    format: String,
) -> Result<String, String> {
    let store = db.0.lock().map_err(err)?;
    let today = Local::now().date_naive();
    let body = match format.as_str() {
        "csv" => transactions_csv(&store)?,
        "json" => serde_json::to_string_pretty(&FullExport {
            exported_at: Local::now().to_rfc3339(),
            accounts: store.list_accounts().map_err(err)?,
            hidden_accounts: store.list_hidden_accounts().map_err(err)?,
            transactions: store.all_transactions().map_err(err)?,
            categories: store.list_categories().map_err(err)?,
            rules: store.list_rules().map_err(err)?,
            budgets: store.list_budgets().map_err(err)?,
            tag_budgets: store.list_tag_budgets().map_err(err)?,
            holdings: store.list_holdings().map_err(err)?,
            connections: store.list_connections().map_err(err)?,
        })
        .map_err(err)?,
        _ => return Err("Unknown export format".into()),
    };
    let dir = export_dir(&app)?;
    std::fs::create_dir_all(&dir).map_err(err)?;
    let path = dir.join(format!("jabuti-{today}.{format}"));
    std::fs::write(&path, body).map_err(err)?;
    let _ = tauri_plugin_opener::reveal_item_in_dir(&path);
    Ok(path.display().to_string())
}

/// Every command the UI calls, for the app's window and for the web server alike.
pub fn commands<R: Runtime>() -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        sync::sync_invite,
        sync::sync_devices,
        sync::unpair_device,
        sync::pair_with_mac,
        sync::sync_with_mac,
        sync::sync_server,
        sync::sync_relay,
        sync::set_sync_relay,
        dashboard,
        load_demo_data,
        add_connection,
        set_account_prefs,
        set_card_closing_day,
        preview_rule,
        set_account_owner,
        search_transactions,
        unfiled,
        category_detail,
        confirm_category,
        set_note,
        backup_info,
        ai_access,
        set_ai_access,
        open_backups,
        export_data,
        has_pluggy_credentials,
        save_pluggy_credentials,
        pluggy_connect_start,
        pluggy_item_status,
        sync_all,
        set_category,
        add_rule,
        delete_rule,
        undo_rule,
        set_budget,
        delete_budget,
        set_tag_budget,
        delete_tag_budget,
        set_goal,
        set_coin,
        delete_coin,
        b3::tax_sheet,
        b3::export_tax_sheet,
        delete_goal,
        set_loan,
        delete_loan,
        preview_loan_extra,
        add_loan_extra,
        delete_loan_extra,
        mark_loan_installment,
        b3::set_darf_paid,
        b3::delete_broker_note,
        import_file,
        b3::import_b3,
        b3::refresh_quotes,
        b3::abroad_quotes,
        b3::set_abroad_key,
        b3::investment_report,
        b3::contribution_plan,
        b3::set_targets,
        ai::ai_chat,
        ai::set_ai_chat,
        ai::ai_ask,
        remove_connection,
        add_to_claude_desktop,
        screener::screener,
        screener::screener_alerts
    ]
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init());
    // The phone scans the Mac's pairing code.
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_barcode_scanner::init());
    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init());
    builder
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            #[cfg(target_os = "android")]
            keyring::set_default_credential_builder(Box::new(secrets::FileStore(
                dir.join("secrets"),
            )));
            open_data(app, dir)?;
            #[cfg(desktop)]
            sync::start(app.handle());
            // Built here, not from config, to route window.open: bank/Google logins opened by the
            // Pluggy widget go to the real browser, where passkeys work and Google trusts the page.
            // The phone's window is the whole screen: the Mac's sizes and title bar don't apply.
            #[cfg(mobile)]
            tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::default()).build()?;
            #[cfg(desktop)]
            let config = app.config().app.windows[0].clone();
            #[cfg(desktop)]
            tauri::WebviewWindowBuilder::from_config(app.handle(), &config)?
                .on_new_window(|url, _| {
                    if url.scheme() == "https" {
                        let _ = tauri_plugin_opener::open_url(url.as_str(), None::<&str>);
                    }
                    tauri::webview::NewWindowResponse::Deny
                })
                .build()?;
            Ok(())
        })
        .invoke_handler(commands())
        .run(tauri::generate_context!())
        .expect("error while running Jabuti");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The answers the web demo (`pnpm build:demo`) shows instead of calling Rust:
    /// `JABUTI_DEMO_OUT=apps/desktop/src/demo/data.json cargo test -p jabuti-desktop dump_web_demo -- --ignored`
    #[test]
    fn a_missed_installment_is_owed_today_until_it_is_paid() {
        let app = tauri::test::mock_app();
        app.manage(Db(Mutex::new(Store::open_in_memory().unwrap())));
        let today = Local::now().date_naive();
        let loan = demo::loans(today).remove(0);
        app.state::<Db>().0.lock().unwrap().set_loan(&loan).unwrap();
        let owed = dashboard(app.state(), None).unwrap().loans[0].balance;
        mark_loan_installment(app.state(), loan.id, false).unwrap();
        let board = dashboard(app.state(), None).unwrap();
        let line = &board.loans[0];
        assert_eq!(line.overdue, 1);
        assert_eq!(line.balance, owed + line.overdue_amount);
        assert!(board.calendar.iter().any(|e| {
            e.kind == jabuti_core::calendar::EventKind::Installment
                && e.date == today
                && e.amount == -line.overdue_amount
        }));
        mark_loan_installment(app.state(), loan.id, true).unwrap();
        assert_eq!(dashboard(app.state(), None).unwrap().loans[0].overdue, 0);
    }

    #[test]
    fn a_loan_is_typed_the_way_contracts_say_it() {
        let app = tauri::test::mock_app();
        app.manage(Db(Mutex::new(Store::open_in_memory().unwrap())));
        let input = |rate: &str, yearly: bool| LoanInput {
            id: None,
            name: "Carro".into(),
            owner: Some(" ".into()),
            currency: "brl".into(),
            principal: "45.000,00".into(),
            rate: rate.into(),
            yearly,
            months: 48,
            first_due: "2027-01-10".parse().unwrap(),
            system: "price".into(),
        };
        set_loan(app.state(), input("18", true)).unwrap();
        set_loan(app.state(), input("0", false)).unwrap(); // interest-free installments
        for bad in ["", "abc", "-1", "150"] {
            assert!(set_loan(app.state(), input(bad, false)).is_err(), "{bad}");
        }
        let loans = app.state::<Db>().0.lock().unwrap().list_loans().unwrap();
        assert_eq!(loans.len(), 2);
        let yearly = loans.iter().find(|l| !l.monthly_rate.is_zero()).unwrap();
        // 18% a year compounds from 1.3888% a month.
        assert!(
            (yearly.monthly_rate - "0.013888".parse::<Decimal>().unwrap()).abs()
                < "0.000001".parse().unwrap()
        );
        assert_eq!(
            (yearly.currency.as_str(), yearly.owner.as_deref()),
            ("BRL", None)
        );
        assert_eq!(yearly.principal, Decimal::from(45_000));

        // An extra payment is previewed without being kept, then recorded and removed.
        let extra = |amount: &str, date: &str| ExtraInput {
            loan: yearly.id,
            date: date.parse().unwrap(),
            amount: amount.into(),
            effect: "term".into(),
        };
        let effect = preview_loan_extra(app.state(), extra("10.000,00", "2027-06-20")).unwrap();
        assert!(effect.saved.interest > Decimal::ZERO && effect.saved.months > 0);
        let stored = || {
            let loans = app.state::<Db>().0.lock().unwrap().list_loans().unwrap();
            loans
                .into_iter()
                .find(|l| l.id == yearly.id)
                .unwrap()
                .extras
        };
        assert!(stored().is_empty());
        add_loan_extra(app.state(), extra("10.000,00", "2027-06-20")).unwrap();
        assert_eq!(stored()[0].amount, Decimal::from(10_000));
        for (amount, date) in [
            ("0", "2027-06-20"),
            ("abc", "2027-06-20"),
            ("100", "2026-01-01"),
        ] {
            assert!(
                add_loan_extra(app.state(), extra(amount, date)).is_err(),
                "{amount} {date}"
            );
        }
        delete_loan_extra(app.state(), stored()[0].id).unwrap();
        assert!(stored().is_empty());
    }

    #[test]
    #[ignore]
    fn dump_web_demo() {
        use serde_json::{Map, Value, json};
        let out = std::env::var("JABUTI_DEMO_OUT").expect("set JABUTI_DEMO_OUT");
        let app = tauri::test::mock_app();
        app.manage(Db(Mutex::new(Store::open_in_memory().unwrap())));
        load_demo_data(app.state()).unwrap();
        fn v<T: Serialize>(x: Result<T, String>) -> Value {
            serde_json::to_value(x.unwrap()).unwrap()
        }
        let household = v(dashboard(app.state(), None));
        let people: Vec<String> = serde_json::from_value(household["people"].clone()).unwrap();
        // "" = the whole household; then each person.
        let owners: Vec<Option<String>> = std::iter::once(None)
            .chain(people.into_iter().map(Some))
            .collect();
        let key = |o: &Option<String>| o.clone().unwrap_or_default();
        let (mut dash, mut txs, mut reports, mut plans, mut sheets) =
            (Map::new(), Map::new(), Map::new(), Map::new(), Map::new());
        let (mut left, mut details) = (Map::new(), Map::new());
        for o in &owners {
            dash.insert(key(o), v(dashboard(app.state(), o.clone())));
            let filter = TransactionFilter {
                owner: o.clone(),
                ..Default::default()
            };
            let page = v(search_transactions(app.state(), Some(filter)));
            // Each tag's page too, so the demo shows the totals Rust adds up.
            for tag in page["tags"].as_array().unwrap() {
                let query = format!("#{}", tag["tag"].as_str().unwrap());
                let filter = TransactionFilter {
                    owner: o.clone(),
                    query: Some(query.clone()),
                    ..Default::default()
                };
                let tagged = v(search_transactions(app.state(), Some(filter)));
                txs.insert(format!("{}|{query}", key(o)), tagged);
            }
            txs.insert(key(o), page);
            // Each card's open bill, with the totals Rust adds up.
            for card in dash[&key(o)]["cards"].as_array().unwrap() {
                let id = card["account_id"].as_str().unwrap();
                let filter = TransactionFilter {
                    owner: o.clone(),
                    account_id: id.parse().ok(),
                    open_bill: Some(true),
                    ..Default::default()
                };
                let bill = v(search_transactions(app.state(), Some(filter)));
                txs.insert(format!("{}|bill|{id}", key(o)), bill);
            }
            left.insert(key(o), v(unfiled(app.state(), o.clone())));
            // Every category of every month the Month page can open.
            let board = dash[&key(o)].clone();
            for m in board["months"].as_array().unwrap() {
                let month = m["month"].as_str().unwrap()[..7].to_owned();
                for line in m["categories"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .chain(m["sources"].as_array().into_iter().flatten())
                {
                    let Some(id) = line["category_id"].as_str() else {
                        continue;
                    };
                    let detail =
                        category_detail(app.state(), o.clone(), id.parse().unwrap(), month.clone());
                    details.insert(format!("{}|{id}|{month}", key(o)), v(detail));
                }
            }
            let report = v(b3::investment_report(app.state(), o.clone(), None));
            let years: Vec<i32> = serde_json::from_value(report["years"].clone()).unwrap();
            for y in years {
                let r = v(b3::investment_report(app.state(), o.clone(), Some(y)));
                reports.insert(format!("{}|{y}", key(o)), r);
                let db = app.state::<Db>();
                let store = db.0.lock().unwrap();
                if let Ok(sheet) = b3::return_sheet(&Default::default(), &store, o.as_deref(), y) {
                    sheets.insert(
                        format!("{}|{y}", key(o)),
                        serde_json::to_value(sheet).unwrap(),
                    );
                }
            }
            reports.insert(key(o), report);
            plans.insert(
                key(o),
                v(b3::contribution_plan(app.state(), o.clone(), String::new())),
            );
        }
        // Optional: the screener over a saved download of the public CVM and B3 data.
        let screener = std::env::var("JABUTI_SCREENER_JSON").ok().map(|path| {
            let held: Vec<(String, f64)> = app
                .state::<Db>()
                .0
                .lock()
                .unwrap()
                .list_holdings()
                .unwrap()
                .into_iter()
                .filter_map(|h| {
                    Some((
                        h.code?,
                        rust_decimal::prelude::ToPrimitive::to_f64(&h.value)?,
                    ))
                })
                .collect();
            v(screener::screen_file(std::path::Path::new(&path), &held))
        });
        let data = json!({
            // The day these answers are of: the demo sets its clock to it.
            "clock": { "today": Local::now().date_naive() },
            "dashboard": dash,
            "search_transactions": txs,
            "unfiled": left,
            "category_detail": details,
            "investment_report": reports,
            "contribution_plan": plans,
            "tax_sheet": sheets,
            // The real one names this machine's binary path.
            "ai_access": { "level": "off", "claude": "missing", "command": "/Applications/Jabuti.app/Contents/MacOS/jabuti-desktop" },
            "ai_chat": v(ai::ai_chat(app.state())),
            "screener": screener,
        });
        let text: Value = data;
        std::fs::write(&out, serde_json::to_string(&text).unwrap()).unwrap();
    }

    #[test]
    fn filing_a_payee_files_all_of_theirs_and_can_be_undone() {
        let app = tauri::test::mock_app();
        app.manage(Db(Mutex::new(Store::open_in_memory().unwrap())));
        load_demo_data(app.state()).unwrap();
        let left = unfiled(app.state(), None).unwrap();
        let gym = left[0].clone();
        let pattern = gym.pattern.clone().unwrap();
        assert!(gym.ids.len() > 1, "the demo's gym is charged every month");
        let health = jabuti_core::stable_id("default:category:health");
        let filed = add_rule(app.state(), pattern.clone(), health, None).unwrap();
        assert_eq!(filed, gym.ids.len());
        let after = unfiled(app.state(), None).unwrap();
        assert_eq!(after.len(), left.len() - 1);
        assert!(after.iter().all(|g| g.pattern != gym.pattern));
        // A lone one left uncategorized by hand is not asked about again.
        let lone = after[0].ids[0];
        set_category(app.state(), lone, None).unwrap();
        assert!(
            unfiled(app.state(), None)
                .unwrap()
                .iter()
                .all(|g| !g.ids.contains(&lone))
        );
        undo_rule(app.state(), pattern, health).unwrap();
        assert_eq!(unfiled(app.state(), None).unwrap()[0].ids, gym.ids);
    }

    #[test]
    fn a_device_syncs_only_its_own_connections_and_not_too_often() {
        let now = 100 * SYNC_EVERY_MS;
        let c = |last: Option<i64>| BankConnection {
            last_synced_at: last,
            id: Uuid::nil(),
            owner: "Ana".into(),
            provider: "pluggy".into(),
            item_id: "item".into(),
            institution: None,
            status: None,
            consent_expires_at: None,
            last_error: None,
        };
        let fresh = c(Some(now - SYNC_EVERY_MS + 1));
        let old = c(Some(now - SYNC_EVERY_MS));
        assert!(!sync_due(&old, false, false, now), "no credentials here");
        assert!(
            sync_due(&fresh, true, false, now),
            "a button press always syncs"
        );
        assert!(!sync_due(&fresh, true, true, now));
        assert!(sync_due(&old, true, true, now));
        assert!(sync_due(&c(None), true, true, now));
    }

    #[test]
    fn daily_backup_once_a_day_keeps_the_newest_30() {
        let dir =
            std::env::temp_dir().join(format!("jabuti-backup-test-{}", jabuti_core::new_id()));
        let store = Store::open_in_memory().unwrap();
        let day0 = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        for i in 0..35 {
            daily_backup(&store, &dir, day0 + chrono::Days::new(i)).unwrap();
        }
        let copies = daily_backup(&store, &dir, day0 + chrono::Days::new(34)).unwrap(); // same day: no-op
        assert_eq!(copies.len(), BACKUPS_KEPT);
        assert!(copies[0].ends_with("jabuti-2026-02-04.db"));
        assert!(
            Store::open(&copies[0])
                .unwrap()
                .list_categories()
                .unwrap()
                .len()
                > 5
        ); // a real DB
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_tag_gets_a_monthly_limit_and_warns_when_it_runs_out() {
        let app = tauri::test::mock_app();
        app.manage(Db(Mutex::new(Store::open_in_memory().unwrap())));
        let a = demo::accounts().remove(0);
        let today = Local::now().date_naive();
        let tx = |amount: &str| Transaction {
            id: jabuti_core::new_id(),
            account_id: a.id,
            date: today,
            description: "Pousada".into(),
            amount: amount.parse().unwrap(),
            currency: "BRL".into(),
            pending: false,
            category_id: None,
            provider_category: None,
            counterpart: None,
            installment: None,
        };
        let (trip, other) = (tx("-450"), tx("-90"));
        {
            let db = app.state::<Db>();
            let mut store = db.0.lock().unwrap();
            store.upsert_account(&a).unwrap();
            store
                .import_transactions(&[trip.clone(), other.clone()])
                .unwrap();
            store
                .set_note(trip.id, Some("fim de semana #Viagem"))
                .unwrap();
            store.set_note(other.id, Some("#casa")).unwrap();
        }
        set_tag_budget(
            app.state(),
            " #Viagem ".into(),
            "brl".into(),
            "500".into(),
            false,
        )
        .unwrap();
        for (tag, amount) in [("#", "500"), ("viagem", "0"), ("viagem", "abc")] {
            assert!(
                set_tag_budget(app.state(), tag.into(), "BRL".into(), amount.into(), false)
                    .is_err(),
                "{tag} {amount}"
            );
        }
        let board = dashboard(app.state(), None).unwrap();
        assert_eq!(board.tags, ["casa", "viagem"]);
        let line = &board.tag_spending[0];
        assert_eq!(
            (line.tag.as_deref(), line.spent, line.remaining),
            (
                Some("viagem"),
                "450".parse().unwrap(),
                Some("50".parse().unwrap())
            )
        );
        // 90% of the limit: the 80% warning, under the tag's own key.
        assert!(board.alerts.iter().any(|a| matches!(a,
            jabuti_core::alerts::Alert::Budget { key, level: 80, .. } if key.contains("tag:viagem"))));
        // The flight bought months ago counts once the limit is for the whole trip.
        let flight = Transaction {
            date: today - chrono::Days::new(70),
            ..tx("-1000")
        };
        {
            let db = app.state::<Db>();
            let mut store = db.0.lock().unwrap();
            store
                .import_transactions(std::slice::from_ref(&flight))
                .unwrap();
            store.set_note(flight.id, Some("#viagem")).unwrap();
        }
        let month = &dashboard(app.state(), None).unwrap().tag_spending[0];
        assert_eq!((month.whole, month.spent), (false, "450".parse().unwrap()));
        set_tag_budget(
            app.state(),
            "viagem".into(),
            "BRL".into(),
            "2000".into(),
            true,
        )
        .unwrap();
        let board = dashboard(app.state(), None).unwrap();
        assert_eq!(
            (board.tag_spending[0].whole, board.tag_spending[0].spent),
            (true, "1450".parse().unwrap())
        );
        assert_eq!(board.tag_spending.len(), 1);
        delete_tag_budget(app.state(), "viagem".into(), "BRL".into()).unwrap();
        assert!(
            dashboard(app.state(), None)
                .unwrap()
                .tag_spending
                .is_empty()
        );
    }

    #[test]
    fn the_months_split_by_who_owns_each_account() {
        let (ana, bia, joint) = (
            jabuti_core::new_id(),
            jabuti_core::new_id(),
            jabuti_core::new_id(),
        );
        let tx = |account_id, date: &str, amount: &str| Transaction {
            id: jabuti_core::new_id(),
            account_id,
            date: date.parse().unwrap(),
            description: "x".into(),
            amount: amount.parse().unwrap(),
            currency: "BRL".into(),
            pending: false,
            category_id: None,
            provider_category: None,
            counterpart: None,
            installment: None,
        };
        let year = vec![
            tx(joint, "2027-01-02", "-10.00"),
            tx(ana, "2027-01-03", "-30.00"),
            tx(ana, "2027-01-04", "100.00"),
            tx(bia, "2027-01-05", "-7.00"),
        ];
        let owners: HashMap<Uuid, String> =
            [(ana, "Ana".to_owned()), (bia, "Bia".to_owned())].into();
        let month = "2027-01-01".parse().unwrap();
        let split = months_by_person(&year, &owners, &[], "BRL", month);
        let seen: Vec<(Option<&str>, String, String)> = split
            .iter()
            .map(|p| {
                let m = p.months.last().unwrap();
                (
                    p.owner.as_deref(),
                    m.income.to_string(),
                    m.spending.to_string(),
                )
            })
            .collect();
        assert_eq!(
            seen,
            vec![
                (Some("Ana"), "100.00".into(), "30.00".into()),
                (Some("Bia"), "0".into(), "7.00".into()),
                (None, "0".into(), "10.00".into()),
            ]
        );
        // All of one owner: nothing to put side by side.
        assert!(months_by_person(&year[1..3], &owners, &[], "BRL", month).is_empty());
    }

    #[test]
    fn a_bill_adds_up_per_category_with_refunds_netted() {
        let (food, fuel) = (jabuti_core::new_id(), jabuti_core::new_id());
        let row = |amount: &str, category_id| TransactionRow {
            transaction: Transaction {
                id: jabuti_core::new_id(),
                account_id: jabuti_core::new_id(),
                date: "2026-12-01".parse().unwrap(),
                description: "x".into(),
                amount: amount.parse().unwrap(),
                currency: "BRL".into(),
                pending: true,
                category_id,
                provider_category: None,
                counterpart: None,
                installment: None,
            },
            note: None,
            needs_review: false,
        };
        let bill = bill_summary(&[
            row("-30.00", Some(food)),
            row("-100.00", Some(fuel)),
            row("10.00", Some(food)),
            row("-5.00", None),
            row("7.00", None), // nets to a refund: off the lines, still in the total
        ]);
        assert_eq!(bill.total, "118.00".parse().unwrap());
        let lines: Vec<(Option<Uuid>, String)> = bill
            .categories
            .iter()
            .map(|l| (l.category_id, l.amount.to_string()))
            .collect();
        assert_eq!(
            lines,
            vec![(Some(fuel), "100.00".into()), (Some(food), "20.00".into())]
        );
    }

    #[test]
    fn search_matches_words_in_any_order_across_description_and_note() {
        let a = demo::accounts().remove(0);
        let row = |desc: &str, note: Option<&str>| TransactionRow {
            transaction: Transaction {
                id: jabuti_core::new_id(),
                account_id: a.id,
                date: "2026-12-01".parse().unwrap(),
                description: desc.into(),
                amount: "-1".parse().unwrap(),
                currency: "BRL".into(),
                pending: false,
                category_id: None,
                provider_category: None,
                counterpart: None,
                installment: None,
            },
            note: note.map(str::to_owned),
            needs_review: note.is_none(),
        };
        let all = vec![
            row("Padaria Pão Quente", None),
            row("PIX enviado", Some("Presente #Família")),
        ];
        let find = |q: &str| {
            let f = TransactionFilter {
                query: Some(q.into()),
                ..Default::default()
            };
            filter_transactions(all.clone(), &f).rows.len()
        };
        assert_eq!(find("pao padaria"), 1);
        assert_eq!(find("#familia"), 1); // accents ignored
        assert_eq!(find("#fam"), 0); // a tag matches whole
        assert_eq!(find("familia"), 1); // and is a word too
        let page = filter_transactions(all.clone(), &TransactionFilter::default());
        assert_eq!(
            (page.sums.len(), page.sums[0].spent),
            (1, "2".parse().unwrap())
        );
        assert_eq!(page.sums[0].received, Decimal::ZERO);
        assert_eq!(
            page.tags
                .iter()
                .map(|t| (t.tag.as_str(), t.count))
                .collect::<Vec<_>>(),
            [("familia", 1)]
        );
        assert_eq!(find("padaria presente"), 0);
        let f = TransactionFilter {
            review: Some(true),
            ..Default::default()
        };
        let page = filter_transactions(all.clone(), &f);
        assert_eq!((page.total, page.to_review), (1, 1));
    }

    #[test]
    fn household_view_splits_accounts_by_owner() {
        let (luiz, ana, joint) = (
            jabuti_core::new_id(),
            jabuti_core::new_id(),
            jabuti_core::new_id(),
        );
        let owners = HashMap::from([(luiz, "Luiz".to_owned()), (ana, "Ana".to_owned())]);
        let shown = |view| {
            [luiz, ana, joint]
                .into_iter()
                .filter(|&a| belongs(&owners, a, view))
                .count()
        };
        assert_eq!(shown(None), 3);
        assert_eq!(shown(Some("Ana")), 1);
        assert!(
            belongs(&owners, joint, Some(SHARED_VIEW)) && !belongs(&owners, ana, Some(SHARED_VIEW))
        );
    }

    #[test]
    fn csv_quotes_only_what_needs_it() {
        assert_eq!(csv_field("Uber"), "Uber");
        assert_eq!(csv_field("Pao, leite"), "\"Pao, leite\"");
        assert_eq!(csv_field("o \"bom\""), "\"o \"\"bom\"\"\"");
    }

    const OFX: &[u8] = b"OFXHEADER:100\r\nCHARSET:1252\r\n\r\n<OFX><SIGNONMSGSRSV1><SONRS><FI><ORG>Banco Teste</FI></SONRS></SIGNONMSGSRSV1>\
<BANKMSGSRSV1><STMTTRNRS><STMTRS><CURDEF>BRL<BANKACCTFROM><BANKID>0341<ACCTID>98765-4<ACCTTYPE>CHECKING</BANKACCTFROM><BANKTRANLIST>\
<STMTTRN><DTPOSTED>20261208<TRNAMT>-74.90<FITID>T1<MEMO>PADARIA BOM P\xc3O</STMTTRN>\
<STMTTRN><DTPOSTED>20261209<TRNAMT>-120.00<FITID>T2<MEMO>UBER *TRIP</STMTTRN>\
<STMTTRN><DTPOSTED>20261210<TRNAMT>350.00<FITID>T3<MEMO>LOJA DO ZE</STMTTRN>\
</BANKTRANLIST><LEDGERBAL><BALAMT>1520.10</LEDGERBAL></STMTRS></STMTTRNRS></BANKMSGSRSV1></OFX>";

    #[test]
    fn ofx_import_creates_the_account_categorizes_and_is_idempotent() {
        let mut store = Store::open_in_memory().unwrap();
        let out = import_statement(&mut store, "extrato.ofx", OFX, None).unwrap();
        assert_eq!(out.accounts, ["Banco Teste · Checking ••7654"]);
        assert_eq!((out.transactions, out.categorized), (3, 2)); // padaria, uber; "loja do ze" has no rule
        let accounts = store.list_accounts().unwrap();
        assert_eq!(accounts[0].balance.to_string(), "1520.10");

        import_statement(&mut store, "extrato.ofx", OFX, None).unwrap();
        assert_eq!(
            store.recent_transactions(10).unwrap().len(),
            3,
            "re-import duplicated rows"
        );
        assert_eq!(store.list_accounts().unwrap().len(), 1);
    }

    #[test]
    fn real_data_replaces_the_demo() {
        let mut store = Store::open_in_memory().unwrap();
        for a in jabuti_core::demo::accounts() {
            store.upsert_account(&a).unwrap();
        }
        let today = Local::now().date_naive();
        b3::load_demo(&mut store, today).unwrap();
        let demo_b3 = store
            .list_accounts()
            .unwrap()
            .into_iter()
            .find(|a| a.institution == "B3")
            .unwrap();
        assert!(demo_b3.balance > rust_decimal::Decimal::ZERO);
        assert!(!store.list_quotes().unwrap().is_empty());
        import_statement(&mut store, "extrato.ofx", OFX, None).unwrap();
        // The made-up prices go with the demo.
        assert!(store.list_quotes().unwrap().is_empty());
        assert!(store.price_history_days().unwrap().is_empty());
        assert!(store.list_trades().unwrap().is_empty());
        let names: Vec<_> = store
            .list_accounts()
            .unwrap()
            .into_iter()
            .map(|a| a.institution)
            .collect();
        assert_eq!(names, ["Banco Teste"]);
    }

    #[test]
    fn csv_needs_a_target_and_can_create_a_card_account() {
        let mut store = Store::open_in_memory().unwrap();
        let csv = b"date,title,amount\n2026-12-07,IFD*IFOOD CLUB,45.90\n";
        assert!(import_statement(&mut store, "cartao.csv", csv, None).is_err());
        let target = CsvTarget {
            account_id: None,
            positive_is_spending: true,
        };
        let out = import_statement(&mut store, "cartao.csv", csv, Some(target)).unwrap();
        assert_eq!(out.accounts, ["Imported · cartao"]);
        let t = store.recent_transactions(1).unwrap().remove(0);
        assert_eq!(t.amount.to_string(), "-45.90");
        assert!(t.category_id.is_some());
        assert_eq!(
            store.list_accounts().unwrap()[0].kind,
            jabuti_core::AccountKind::CreditCard
        );
    }
}
