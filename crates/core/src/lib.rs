//! Jabuti domain types. Pure: no I/O, no clock, no network.
//!
//! Money is always `Decimal` (never `f64`) and serializes as a string, so the UI never
//! does float math on balances.

use std::collections::BTreeMap;
use std::str::FromStr;

pub use chrono::NaiveDate;
use chrono::{Datelike, Days, Months};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub mod alerts;
pub mod b3;
pub mod budgets;
pub mod calendar;
pub mod categories;
pub mod demo;
pub mod flows;
pub mod goals;
pub mod history;
pub mod investments;
pub mod irpf;
pub mod loans;
pub mod plan;
pub mod recurring;
pub mod returns;
pub mod screener;
pub mod tax;

pub use budgets::{Budget, BudgetLine, TagBudget};
pub use categories::{Category, CategoryKind, CategoryTotal, Rule};
pub use flows::{Flow, MonthFlows};
pub use history::{Change, NetWorthPoint, Snapshot};
pub use investments::{AssetClass, ClassTotal, Holding};
pub use recurring::{Period, Recurring};

/// Time-ordered id (UUIDv7): sortable, and safe to create on any device without a server.
pub fn new_id() -> Uuid {
    Uuid::now_v7()
}

const NAMESPACE: Uuid = Uuid::from_u128(0x6a61_6275_7469_4f4e_a7c1_9d2b_3e5f_0001);

/// Deterministic id for data that comes from an outside source (UUIDv5 of `key`).
/// Re-syncing the same record never duplicates it, and two devices syncing the same bank
/// produce the same id. Key format: `"<provider>:<kind>:<external id>"`.
pub fn stable_id(key: &str) -> Uuid {
    Uuid::new_v5(&NAMESPACE, key.as_bytes())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountKind {
    Checking,
    Savings,
    CreditCard,
    Investment,
    Cash,
}

impl AccountKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Checking => "checking",
            Self::Savings => "savings",
            Self::CreditCard => "credit_card",
            Self::Investment => "investment",
            Self::Cash => "cash",
        }
    }
}

impl FromStr for AccountKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "checking" => Self::Checking,
            "savings" => Self::Savings,
            "credit_card" => Self::CreditCard,
            "investment" => Self::Investment,
            "cash" => Self::Cash,
            other => return Err(format!("unknown account kind: {other}")),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: Uuid,
    pub name: String,
    pub institution: String,
    pub kind: AccountKind,
    /// ISO 4217 code, e.g. "BRL".
    pub currency: String,
    /// Signed: what you owe (credit card) is negative.
    pub balance: Decimal,
    /// A credit card's total limit, when the bank says it.
    #[serde(default)]
    pub credit_limit: Option<Decimal>,
}

/// A credit card's latest bill (fatura). The card's balance is the whole used limit, which
/// also counts purchases in the open cycle and future installments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardBill {
    pub account_id: Uuid,
    pub due_date: NaiveDate,
    pub total: Decimal,
    pub minimum: Option<Decimal>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transaction {
    pub id: Uuid,
    pub account_id: Uuid,
    pub date: NaiveDate,
    pub description: String,
    /// Signed from the account's point of view: money out (spending) is negative.
    pub amount: Decimal,
    pub currency: String,
    /// Not settled yet (open card bill, scheduled debit). May still change or vanish.
    pub pending: bool,
    /// Set by a rule or by hand. A re-sync never overwrites it.
    pub category_id: Option<Uuid>,
    /// The source's own category code (Pluggy's 8-digit id), used when no rule matches.
    #[serde(default)]
    pub provider_category: Option<String>,
    /// Document (CPF/CNPJ digits) of the other side of a PIX/TED, when the bank reports it.
    #[serde(default)]
    pub counterpart: Option<String>,
    /// Card installment as "3/10".
    #[serde(default)]
    pub installment: Option<String>,
}

/// A link to a bank aggregator item (one bank login of one person).
/// The provider credentials live in the OS keychain under `owner`, never here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BankConnection {
    pub id: Uuid,
    /// Whose aggregator account this is (e.g. "Luiz", "Ana"); the keychain key.
    pub owner: String,
    pub provider: String,
    pub item_id: String,
    pub institution: Option<String>,
    pub status: Option<String>,
    /// When the user must re-authorize (yearly for Meu Pluggy). ISO 8601.
    pub consent_expires_at: Option<String>,
    /// Unix ms of the last successful sync.
    pub last_synced_at: Option<i64>,
    pub last_error: Option<String>,
}

/// Net worth per currency. Currencies are never mixed without an explicit FX rate.
pub fn net_worth(accounts: &[Account]) -> BTreeMap<String, Decimal> {
    let mut totals = BTreeMap::new();
    for a in accounts {
        *totals.entry(a.currency.clone()).or_insert(Decimal::ZERO) += a.balance;
    }
    totals
}

/// Money coming in to a card and filed as a transfer: the payment of an earlier bill.
fn is_payment(t: &Transaction, categories: &[Category]) -> bool {
    t.amount > Decimal::ZERO
        && t.category_id.is_some_and(|id| {
            categories
                .iter()
                .any(|c| c.id == id && c.kind == CategoryKind::Transfer)
        })
}

/// What a card's open bill adds up to (positive: owed): the purchases the bank still marks as
/// pending, so not yet on a closed bill, from the last purchase it closed up to `until` (today,
/// or the day before the bill closes, so the installments still to land on it count). Payments
/// of earlier bills are left out and refunds net out; a purchase stays whatever its category.
/// `None` when the bank marks none as pending (not every bank does), unless the day the bill
/// opened is known (`since`): then the cycle is every purchase from that day on.
pub fn open_cycle(
    txs: &[Transaction],
    categories: &[Category],
    card: Uuid,
    since: Option<NaiveDate>,
    until: NaiveDate,
) -> Option<Decimal> {
    let open = open_cycle_rows(txs, categories, card, since, until);
    (!open.is_empty()).then(|| -open.iter().map(|t| t.amount).sum::<Decimal>())
}

/// The transactions [`open_cycle`] adds up.
pub fn open_cycle_rows<'a>(
    txs: &'a [Transaction],
    categories: &[Category],
    card: Uuid,
    since: Option<NaiveDate>,
    until: NaiveDate,
) -> Vec<&'a Transaction> {
    let bought = || {
        txs.iter()
            .filter(|t| t.account_id == card && t.date <= until && !is_payment(t, categories))
    };
    // A pending row older than the last closed purchase is a leftover, not this cycle.
    let closed = bought().filter(|t| !t.pending).map(|t| t.date).max();
    match since {
        // Which bill the closing day's own purchases go to is in `since` and `until`
        // already: see `BillDates::closing_day_in`.
        Some(since) if !bought().any(|t| t.pending) => {
            bought().filter(|t| t.date >= since).collect()
        }
        _ => bought()
            .filter(|t| t.pending && closed.is_none_or(|c| t.date >= c))
            .collect(),
    }
}

/// When a card's open bill is due and when it closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BillDates {
    pub due: NaiveDate,
    /// The first day whose purchases go to the following bill; `None` when it can't be told.
    pub closes: Option<NaiveDate>,
    /// The first day of the open bill, when the user said which day the card closes on.
    pub opens: Option<NaiveDate>,
    /// Whether this bank puts a purchase made on the closing day itself on the bill that
    /// closes, not on the next (the usual): read from the last closed bill.
    pub closing_day_in: bool,
    /// Whether the card's own purchases pin `closes` to within a day.
    pub exact: bool,
}

impl BillDates {
    /// The last day whose purchases land on the open bill, for [`open_cycle`].
    pub fn last_day(&self, today: NaiveDate) -> NaiveDate {
        self.closes
            .and_then(|c| {
                if self.closing_day_in {
                    Some(c)
                } else {
                    c.pred_opt()
                }
            })
            .map_or(today, |d| d.max(today))
    }
}

/// Days from closing to due date when the card's purchases don't say: most Brazilian issuers
/// close about a week before.
const USUAL_CLOSING_GAP: i64 = 7;

/// Reads a card's dates from what the bank does send, as Open Finance has no closing date: the
/// past bills' due dates (`dues`) give the day of the month, and the line the bank draws
/// between purchases on a closed bill and pending ones gives how long before it a bill closes.
/// A card used every day pins that to the day; one used rarely only bounds it, so the user can
/// say the day instead (`closing_day`, 1 to 31). With that day, the last closed bill's total
/// tells which bill the closing day's own purchases go to: only one way of cutting the
/// purchases by date adds up to it.
pub fn bill_dates(
    txs: &[Transaction],
    categories: &[Category],
    card: Uuid,
    bills: &[CardBill],
    closing_day: Option<u32>,
    today: NaiveDate,
) -> Option<BillDates> {
    let dues: Vec<NaiveDate> = bills.iter().map(|b| b.due_date).collect();
    let last = *dues.iter().max()?;
    // The usual day is the earliest: a due date on a weekend or holiday is pushed later (past
    // the end of the month, for a card due on its last days).
    let wraps = dues.iter().any(|d| d.day() >= 26) && dues.iter().any(|d| d.day() <= 5);
    let day = dues
        .iter()
        .map(|d| d.day())
        .filter(|d| !wraps || *d >= 26)
        .min()?;
    let closed_due = (0..6)
        .filter_map(|k| last.checked_sub_days(Days::new(k)))
        .find(|d| d.day() == day)
        .unwrap_or(last);
    // A bill still to be paid is the closed one: the open bill's comes a month or more after.
    let due = (1..=12)
        .filter_map(|k| closed_due.checked_add_months(Months::new(k)))
        .find(|d| *d >= today)?;
    if let Some(day) = closing_day {
        // That day of the month (its last day, in a shorter one), the last before the due date.
        let on = |month: NaiveDate| {
            let last = (month.with_day(1)? + Months::new(1)).pred_opt()?;
            month.with_day(day.clamp(1, last.day()))
        };
        let before = |due: NaiveDate| {
            on(due)
                .filter(|c| *c < due)
                .or_else(|| on(due.checked_sub_months(Months::new(1))?))
        };
        // Already behind us: the bank has closed that bill, and the open one is the next.
        let due = match before(due) {
            Some(c) if c < today => due.checked_add_months(Months::new(1))?,
            _ => due,
        };
        let closes = before(due);
        let opens = closes.and_then(before);
        // The bill the bank closed last, when it is the one right before the open bill.
        let closed = bills
            .iter()
            .filter(|b| b.account_id == card && b.due_date == last)
            .map(|b| b.total)
            .next()
            .filter(|_| last < due && (due - last).num_days() <= 40);
        let bought = |from: NaiveDate, to: NaiveDate| {
            -txs.iter()
                .filter(|t| t.account_id == card && !is_payment(t, categories))
                .filter(|t| t.date >= from && t.date <= to)
                .map(|t| t.amount)
                .sum::<Decimal>()
        };
        let closing_day_in = (|| {
            let (closed, opens) = (closed?, opens?);
            let (from, next) = (before(opens)?, Days::new(1));
            Some(bought(from + next, opens) == closed && bought(from, opens - next) != closed)
        })()
        .unwrap_or(false);
        return Some(BillDates {
            due,
            closes,
            opens: opens.map(|o| if closing_day_in { o + Days::new(1) } else { o }),
            closing_day_in,
            exact: true,
        });
    }

    let mine = || {
        txs.iter()
            .filter(|t| t.account_id == card && t.date <= today && !is_payment(t, categories))
    };
    let posted = mine().filter(|t| !t.pending).map(|t| t.date).max();
    let pending = || mine().filter(|t| t.pending && posted.is_none_or(|p| t.date >= p));
    let (first, latest) = (
        pending().map(|t| t.date).min(),
        pending().map(|t| t.date).max(),
    );
    // Days from closing to due. At most: the bill closed after its last purchase, and the open
    // one has not closed before its latest. At least: it closed by the first pending purchase.
    let most = [
        posted
            .filter(|p| *p < closed_due)
            .map(|p| (closed_due - p).num_days() - 1),
        latest.map(|p| (due - p).num_days()),
    ]
    .into_iter()
    .flatten()
    .min();
    let least = first
        .filter(|p| *p < closed_due)
        .map_or(0, |p| (closed_due - p).num_days());
    let closes = first
        .and(most)
        .filter(|most| *most >= 1)
        .and_then(|most| {
            let gap = USUAL_CLOSING_GAP.max(least).min(most);
            due.checked_sub_days(Days::new(gap as u64))
        })
        // Earlier than today means the bank has closed it and this data is from before.
        .filter(|c| *c >= today);
    Some(BillDates {
        due,
        closes,
        opens: None,
        closing_day_in: false,
        exact: closes.is_some() && most.is_some_and(|most| most - least <= 1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cards_open_cycle_is_what_the_bank_has_not_closed() {
        let (card, other, transfers) = (new_id(), new_id(), new_id());
        let categories = [Category {
            id: transfers,
            name: "Transfers".into(),
            kind: CategoryKind::Transfer,
        }];
        let day = |d: &str| d.parse::<NaiveDate>().unwrap();
        let tx = |account, date: &str, amount: &str, pending, category_id| Transaction {
            id: new_id(),
            account_id: account,
            date: day(date),
            description: "x".into(),
            amount: amount.parse().unwrap(),
            currency: "BRL".into(),
            pending,
            category_id,
            provider_category: None,
            counterpart: None,
            installment: None,
        };
        let txs = [
            tx(card, "2026-10-03", "-10.00", true, None), // a leftover the bank never settled
            tx(card, "2026-12-04", "-99.00", false, None), // on the closed bill
            tx(card, "2026-12-10", "-100.00", true, None),
            tx(card, "2026-12-11", "-5.00", true, Some(transfers)), // a purchase filed as a transfer
            tx(card, "2026-12-14", "500.00", true, Some(transfers)), // paying the closed bill
            tx(card, "2026-12-20", "30.00", true, None),            // a refund
            tx(card, "2027-01-07", "-40.00", true, None),           // a later installment
            tx(other, "2026-12-11", "-7.00", true, None),
        ];
        let today = day("2027-01-01");
        assert_eq!(
            open_cycle(&txs, &categories, card, None, today),
            Some("75.00".parse().unwrap())
        );
        // A bank that marks nothing as pending gives no open cycle, not a zero.
        assert_eq!(open_cycle(&txs[1..2], &categories, card, None, today), None);
    }

    #[test]
    fn a_card_used_every_day_tells_when_its_bill_closes() {
        let card = new_id();
        let day = |d: &str| d.parse::<NaiveDate>().unwrap();
        let tx = |date: &str, pending| Transaction {
            id: new_id(),
            account_id: card,
            date: day(date),
            description: "x".into(),
            amount: "-10.00".parse().unwrap(),
            currency: "BRL".into(),
            pending,
            category_id: None,
            provider_category: None,
            counterpart: None,
            installment: None,
        };
        let billed = |dues: &[NaiveDate], total: &str| -> Vec<CardBill> {
            dues.iter()
                .map(|d| CardBill {
                    account_id: card,
                    due_date: *d,
                    total: total.parse().unwrap(),
                    minimum: None,
                })
                .collect()
        };
        let bills = |dues: &[NaiveDate]| billed(dues, "0");
        // Due on the 12th, pushed to Monday when it falls on a weekend.
        let dues = ["2026-09-14", "2026-10-13", "2026-11-12", "2026-12-14"].map(day);
        let today = day("2027-01-01");
        let txs = vec![
            tx("2026-12-03", false),
            tx("2026-12-04", false), // the last purchase on the closed bill
            tx("2026-12-04", true),
            tx("2026-12-30", true),
            tx("2027-01-03", true), // an installment that lands before the bill closes
            tx("2027-01-07", true), // and one for the bill after
        ];
        let dates = bill_dates(&txs, &[], card, &bills(&dues), None, today).unwrap();
        assert_eq!(
            (dates.due, dates.closes, dates.exact),
            (day("2027-01-12"), Some(day("2027-01-05")), true)
        );
        assert_eq!(
            open_cycle(&txs, &[], card, None, dates.last_day(today)),
            Some("30.00".parse().unwrap())
        );

        // A card used rarely: the usual week, within what its purchases allow, and not exact.
        let dues = ["2026-11-11", "2026-12-11"].map(day);
        let rare = vec![tx("2026-11-27", false), tx("2026-12-18", true)];
        let dates = bill_dates(&rare, &[], card, &bills(&dues), None, today).unwrap();
        assert_eq!(
            (dates.due, dates.closes, dates.exact),
            (day("2027-01-11"), Some(day("2027-01-04")), false)
        );
        // A purchase today says the bill has not closed: a closing day behind us is dropped.
        let late = vec![tx("2026-11-27", false), tx("2026-12-18", true)];
        let dates = bill_dates(&late, &[], card, &bills(&dues), None, day("2027-01-06")).unwrap();
        assert_eq!((dates.due, dates.closes), (day("2027-01-11"), None));
        // The user's own day wins: the last one before the due date, or the next once it passed.
        let set =
            |day, today| bill_dates(&rare, &[], card, &bills(&dues), Some(day), today).unwrap();
        let dates = set(1, today);
        assert_eq!(
            (dates.due, dates.closes, dates.exact),
            (day("2027-01-11"), Some(day("2027-01-01")), true)
        );
        let dates = set(1, day("2027-01-02"));
        assert_eq!(
            (dates.due, dates.closes),
            (day("2027-02-11"), Some(day("2027-02-01")))
        );
        let dates = set(31, day("2027-02-12")); // after the due day: the month before, clamped
        assert_eq!(
            (dates.due, dates.closes),
            (day("2027-03-11"), Some(day("2027-02-28")))
        );
        // No bills, no dates; nothing pending, no closing day.
        assert_eq!(bill_dates(&txs, &[], card, &[], None, today), None);
        let dates = bill_dates(&txs[..2], &[], card, &bills(&dues), None, today).unwrap();
        assert_eq!(dates.closes, None);

        // A bank that marks nothing as pending: with the user's closing day, the open bill is
        // the purchases from the day it opened to the day before it closes.
        let plain = ["2026-12-03", "2026-12-04", "2026-12-20", "2027-01-04"].map(|d| tx(d, false));
        let dates = set(4, today);
        assert_eq!(
            (dates.opens, dates.closes),
            (Some(day("2026-12-04")), Some(day("2027-01-04")))
        );
        let until = dates.last_day(today);
        assert_eq!(
            open_cycle(&plain, &[], card, dates.opens, until),
            Some("20.00".parse().unwrap())
        );
        // The last closed bill adds up only with the closing day's own purchase on it
        // (11-04 to 12-04: two of 10.00): so this bank puts that day on the bill that closes.
        let dates = bill_dates(&plain, &[], card, &billed(&dues, "20.00"), Some(4), today).unwrap();
        assert_eq!(
            (dates.opens, dates.last_day(today), dates.closing_day_in),
            (Some(day("2026-12-05")), day("2027-01-04"), true)
        );
        assert_eq!(
            open_cycle(&plain, &[], card, dates.opens, dates.last_day(today)),
            Some("20.00".parse().unwrap())
        );
        // A total neither cut adds up to says nothing: the usual stays.
        let dates = bill_dates(&plain, &[], card, &billed(&dues, "99.00"), Some(4), today).unwrap();
        assert!(!dates.closing_day_in);
        // Where the bank does mark them, its own line between the bills is the one used.
        let marked = [
            tx("2026-12-03", false),
            tx("2026-12-20", false),
            tx("2026-12-30", true),
        ];
        assert_eq!(
            open_cycle(&marked, &[], card, dates.opens, until),
            Some("10.00".parse().unwrap())
        );
    }

    fn acct(currency: &str, balance: &str) -> Account {
        Account {
            id: new_id(),
            name: "x".into(),
            institution: "x".into(),
            kind: AccountKind::Checking,
            currency: currency.into(),
            balance: balance.parse().unwrap(),
            credit_limit: None,
        }
    }

    #[test]
    fn net_worth_is_exact_and_per_currency() {
        let accounts = [acct("BRL", "0.1"), acct("BRL", "0.2"), acct("USD", "-5.00")];
        let nw = net_worth(&accounts);
        assert_eq!(nw["BRL"], "0.3".parse::<Decimal>().unwrap()); // no float drift
        assert_eq!(nw["USD"], "-5.00".parse::<Decimal>().unwrap());
        assert_eq!(nw.len(), 2);
    }

    #[test]
    fn account_kind_roundtrips_through_text() {
        for k in [
            AccountKind::Checking,
            AccountKind::Savings,
            AccountKind::CreditCard,
            AccountKind::Investment,
            AccountKind::Cash,
        ] {
            assert_eq!(k.as_str().parse::<AccountKind>().unwrap(), k);
        }
        assert!("bogus".parse::<AccountKind>().is_err());
    }

    #[test]
    fn balance_serializes_as_string_for_the_ui() {
        let json = serde_json::to_string(&acct("BRL", "1234.50")).unwrap();
        assert!(json.contains(r#""balance":"1234.50""#), "{json}");
        assert!(json.contains(r#""kind":"checking""#), "{json}");
    }

    #[test]
    fn stable_id_is_deterministic_and_distinct() {
        assert_eq!(stable_id("pluggy:account:a"), stable_id("pluggy:account:a"));
        assert_ne!(stable_id("pluggy:account:a"), stable_id("pluggy:account:b"));
    }
}
