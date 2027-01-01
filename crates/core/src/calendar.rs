//! What's coming in the next weeks: card bills, subscriptions and bills that repeat, and
//! investment income that has been paid every month.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, Days, Months, NaiveDate};
use rust_decimal::Decimal;
use serde::Serialize;
use uuid::Uuid;

use crate::b3::{Trade, TradeKind};
use crate::investments::Holding;
use crate::recurring::{Period, Recurring};
use crate::{Account, AccountKind, CardBill};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Bill,
    Recurring,
    Income,
    /// A loan's installment (`account_id` is the loan's id).
    Installment,
    /// A DARF on stock-exchange sales (`name` is its month, "2026-11").
    Tax,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Event {
    pub date: NaiveDate,
    pub kind: EventKind,
    /// Merchant, ticker or card name.
    pub name: String,
    pub account_id: Uuid,
    pub currency: String,
    /// Signed: money out is negative.
    pub amount: Decimal,
    /// Charged to a credit card, so it's paid with the bill (and not counted twice).
    pub on_card: bool,
    /// A guess from past payments rather than a known amount.
    pub estimated: bool,
}

fn step(date: NaiveDate, period: Period) -> Option<NaiveDate> {
    date.checked_add_months(Months::new(match period {
        Period::Monthly => 1,
        Period::Yearly => 12,
    }))
}

/// The days something that repeats falls on from `today` to `end`.
fn dates(r: &Recurring, today: NaiveDate, end: NaiveDate) -> Vec<NaiveDate> {
    let mut date = Some(r.next_date);
    // A few days late still counts as coming; older ones roll to the next period.
    while let Some(d) = date.filter(|d| *d < today - Days::new(3)) {
        date = step(d, r.period);
    }
    let mut out = Vec::new();
    while let Some(d) = date.filter(|d| *d <= end) {
        out.push(d.max(today));
        date = step(d, r.period);
    }
    out
}

/// Income that repeats (`recurring::detect_income`: a salary, a pension), expected again
/// from `today` to `today + days` at the amount that came in last.
pub fn paydays(
    accounts: &[Account],
    income: &[Recurring],
    today: NaiveDate,
    days: u64,
) -> Vec<Event> {
    let end = today + Days::new(days);
    income
        .iter()
        .filter(|r| accounts.iter().any(|a| a.id == r.account_id))
        .flat_map(|r| {
            dates(r, today, end).into_iter().map(|date| Event {
                date,
                kind: EventKind::Income,
                name: r.name.clone(),
                account_id: r.account_id,
                currency: r.currency.clone(),
                amount: r.amount,
                on_card: false,
                estimated: true,
            })
        })
        .collect()
}

/// Loan installments from `today` to `today + days`; the overdue ones are due today.
pub fn installments(loans: &[crate::loans::LoanLine], today: NaiveDate, days: u64) -> Vec<Event> {
    let end = today + chrono::Days::new(days);
    loans
        .iter()
        .flat_map(|l| {
            l.schedule
                .iter()
                .filter(move |s| (s.due >= today || l.loan.overdue(s, today)) && s.due <= end)
                .map(move |s| Event {
                    date: s.due.max(today),
                    kind: EventKind::Installment,
                    name: l.loan.name.clone(),
                    account_id: l.loan.id,
                    currency: l.loan.currency.clone(),
                    amount: -s.payment,
                    on_card: false,
                    estimated: false,
                })
        })
        .collect()
}

/// Drops the repeating charge that is a loan's installment leaving the bank, so it isn't
/// due twice: same currency, within 5 days and 5% of an installment on the calendar. A card
/// bill's payment isn't a repeating charge to begin with (it's filed as a transfer).
pub fn drop_installment_debits(events: &mut Vec<Event>) {
    let installments: Vec<Event> = events
        .iter()
        .filter(|e| e.kind == EventKind::Installment)
        .cloned()
        .collect();
    for i in installments {
        let same = |e: &Event| {
            e.kind == EventKind::Recurring
                && !e.on_card
                && e.currency == i.currency
                && (e.date - i.date).num_days().abs() <= 5
                && (e.amount - i.amount).abs() * Decimal::from(20) <= i.amount.abs()
        };
        if let Some(at) = events.iter().position(same) {
            events.remove(at);
        }
    }
}

/// Events from `today` to `today + days`, by date.
pub fn upcoming(
    accounts: &[Account],
    bills: &[CardBill],
    recurring: &[Recurring],
    trades: &[Trade],
    holdings: &[Holding],
    today: NaiveDate,
    days: u64,
) -> Vec<Event> {
    let end = today + Days::new(days);
    let account = |id: Uuid| accounts.iter().find(|a| a.id == id);
    let mut out = Vec::new();

    for b in bills.iter().filter(|b| (today..=end).contains(&b.due_date)) {
        let Some(a) = account(b.account_id) else {
            continue;
        };
        out.push(Event {
            date: b.due_date,
            kind: EventKind::Bill,
            name: a.name.clone(),
            account_id: a.id,
            currency: a.currency.clone(),
            amount: -b.total.abs(),
            on_card: false,
            estimated: false,
        });
    }

    for r in recurring {
        let Some(a) = account(r.account_id) else {
            continue;
        };
        for date in dates(r, today, end) {
            out.push(Event {
                date,
                kind: EventKind::Recurring,
                name: r.name.clone(),
                account_id: a.id,
                currency: r.currency.clone(),
                amount: -r.amount,
                on_card: a.kind == AccountKind::CreditCard,
                estimated: false,
            });
        }
    }

    // Income from something still held that comes with a rhythm: paid in at least 2 of the
    // last 3 months (FIIs, mostly), or its last three payments some 3 months apart (a stock
    // that pays by the quarter) and the next not long overdue. What the last payment day
    // brought comes again, one period after it.
    // shortcut: twice-a-year and yearly payers aren't guessed, nor a changed position.
    let month = |d: NaiveDate| d.year() * 12 + d.month() as i32;
    let since = today.with_day(1).unwrap_or(today) - Months::new(10);
    let held: BTreeSet<&str> = holdings
        .iter()
        .filter(|h| h.quantity.is_none_or(|q| q > Decimal::ZERO))
        .filter_map(|h| h.code.as_deref())
        .collect();
    let mut by_ticker: BTreeMap<(&str, Uuid), Vec<&Trade>> = BTreeMap::new();
    for t in trades.iter().filter(|t| {
        matches!(
            t.kind,
            TradeKind::Dividend | TradeKind::Jcp | TradeKind::FiiIncome
        ) && t.date >= since
            && t.value.is_some()
            && held.contains(t.ticker.as_str())
    }) {
        by_ticker
            .entry((&t.ticker, t.account_id))
            .or_default()
            .push(t);
    }
    for ((ticker, account_id), paid) in by_ticker {
        let months: Vec<i32> = paid
            .iter()
            .map(|t| month(t.date))
            .collect::<BTreeSet<i32>>()
            .into_iter()
            .collect();
        let Some(last) = paid.iter().map(|t| t.date).max() else {
            continue;
        };
        let Some(a) = account(account_id) else {
            continue;
        };
        let monthly = months.iter().filter(|m| **m >= month(today) - 3).count() >= 2;
        let quarterly = months.len() >= 3
            && months[months.len() - 3..]
                .windows(2)
                .all(|w| (2..=4).contains(&(w[1] - w[0])))
            && last + Months::new(3) + Days::new(30) >= today;
        let every = Months::new(match (monthly, quarterly) {
            (true, _) => 1,
            (false, true) => 3,
            _ => continue,
        });
        let amount: Decimal = paid
            .iter()
            .filter(|t| t.date == last)
            .filter_map(|t| t.value)
            .sum();
        let mut date = last.checked_add_months(every);
        while let Some(d) = date.filter(|d| *d <= end) {
            if d >= today {
                out.push(Event {
                    date: d,
                    kind: EventKind::Income,
                    name: ticker.to_string(),
                    account_id: a.id,
                    currency: a.currency.clone(),
                    amount,
                    on_card: false,
                    estimated: true,
                });
            }
            date = d.checked_add_months(every);
        }
    }

    out.sort_by(|a, b| a.date.cmp(&b.date).then(a.amount.cmp(&b.amount)));
    out
}

/// What is already spoken for up to `end` (positive), in `currency`: the charges that repeat
/// and the loan installments still to come. A card's bill is not new spending, so it is out.
pub fn fixed_ahead(events: &[Event], currency: &str, end: NaiveDate) -> Decimal {
    events
        .iter()
        .filter(|e| {
            matches!(e.kind, EventKind::Recurring | EventKind::Installment)
                && e.currency == currency
                && e.date <= end
                && e.amount < Decimal::ZERO
        })
        .map(|e| e.amount)
        .sum::<Decimal>()
        .abs() // not a negation: with nothing ahead that would be "-0"
}

/// `amount` spread over the days from `today` to `end`, both counted (at least one day).
pub fn per_day(amount: Decimal, today: NaiveDate, end: NaiveDate) -> Decimal {
    let days = (end - today).num_days().max(0) + 1;
    (amount / Decimal::from(days)).round_dp(2)
}

/// Money out and in per currency. Charges on a card are left out: the bill already has them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Totals {
    pub out: Decimal,
    pub income: Decimal,
}

pub fn totals(events: &[Event]) -> BTreeMap<String, Totals> {
    let mut m: BTreeMap<String, Totals> = BTreeMap::new();
    for e in events.iter().filter(|e| !e.on_card) {
        let t = m.entry(e.currency.clone()).or_default();
        if e.amount < Decimal::ZERO {
            t.out -= e.amount;
        } else {
            t.income += e.amount;
        }
    }
    m
}

/// The money in the bank over the calendar's window, in one currency.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Projection {
    /// In checking, savings and cash today.
    pub start: Decimal,
    /// After the last event.
    pub end: Decimal,
    /// The lowest it gets, and the first day it's there.
    pub lowest: Decimal,
    pub lowest_date: NaiveDate,
    /// The first day it's below zero.
    pub negative_from: Option<NaiveDate>,
    /// What's left at the end of each day that has an event.
    pub days: BTreeMap<NaiveDate, Decimal>,
}

/// Today's balance of the checking, savings and cash accounts, then each event's amount on
/// its day, per currency that has such an account and something on the calendar. Charges on
/// a card are left out (the bill has them), and so is income that lands elsewhere: a
/// dividend stays at the broker.
pub fn projection(
    accounts: &[Account],
    events: &[Event],
    today: NaiveDate,
) -> BTreeMap<String, Projection> {
    let cash = |a: &&Account| {
        matches!(
            a.kind,
            AccountKind::Checking | AccountKind::Savings | AccountKind::Cash
        )
    };
    let mut start: BTreeMap<&str, Decimal> = BTreeMap::new();
    for a in accounts.iter().filter(cash) {
        *start.entry(&a.currency).or_default() += a.balance;
    }
    start
        .into_iter()
        .filter_map(|(currency, start)| {
            let mut moves: BTreeMap<NaiveDate, Decimal> = BTreeMap::new();
            for e in events.iter().filter(|e| e.currency == currency) {
                let lands = e.amount < Decimal::ZERO
                    || accounts.iter().filter(cash).any(|a| a.id == e.account_id);
                let day = moves.entry(e.date).or_default();
                if !e.on_card && lands {
                    *day += e.amount;
                }
            }
            if moves.is_empty() {
                return None;
            }
            let mut p = Projection {
                start,
                end: start,
                lowest: start,
                lowest_date: today,
                negative_from: (start < Decimal::ZERO).then_some(today),
                days: BTreeMap::new(),
            };
            for (date, amount) in moves {
                p.end += amount;
                p.days.insert(date, p.end);
                if p.end < p.lowest {
                    (p.lowest, p.lowest_date) = (p.end, date);
                }
                if p.end < Decimal::ZERO && p.negative_from.is_none() {
                    p.negative_from = Some(date);
                }
            }
            Some((currency.to_owned(), p))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AssetClass;

    fn d(s: &str) -> Decimal {
        s.parse().unwrap()
    }
    #[test]
    fn what_is_fixed_ahead_is_the_repeating_charges_and_installments_of_the_month() {
        let event = |date: &str, kind, currency: &str, amount: &str| Event {
            date: day(date),
            kind,
            name: "x".into(),
            account_id: Uuid::nil(),
            currency: currency.into(),
            amount: d(amount),
            on_card: false,
            estimated: false,
        };
        let events = [
            event("2027-01-10", EventKind::Recurring, "BRL", "-100.00"),
            event("2027-01-20", EventKind::Installment, "BRL", "-50.00"),
            event("2027-01-14", EventKind::Bill, "BRL", "-900.00"),
            event("2027-01-15", EventKind::Income, "BRL", "5000.00"),
            event("2027-01-12", EventKind::Recurring, "USD", "-7.00"),
            event("2027-02-02", EventKind::Recurring, "BRL", "-30.00"),
        ];
        assert_eq!(fixed_ahead(&events, "BRL", day("2027-01-31")), d("150.00"));
        // What is free, a day: today and the last day both count.
        assert_eq!(
            per_day(d("310"), day("2027-01-01"), day("2027-01-31")),
            d("10")
        );
        assert_eq!(
            per_day(d("310"), day("2027-01-31"), day("2027-01-31")),
            d("310")
        );
        // Nothing ahead is a plain zero, not "-0".
        assert_eq!(fixed_ahead(&[], "BRL", day("2027-01-31")).to_string(), "0");
    }

    fn day(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }
    fn account(n: u128, kind: AccountKind) -> Account {
        Account {
            id: Uuid::from_u128(n),
            name: format!("a{n}"),
            institution: "Bank".into(),
            kind,
            currency: "BRL".into(),
            balance: Decimal::ZERO,
            credit_limit: None,
        }
    }
    fn income(ticker: &str, date: &str, value: &str) -> Trade {
        Trade {
            id: crate::new_id(),
            account_id: Uuid::from_u128(3),
            date: day(date),
            kind: TradeKind::FiiIncome,
            ticker: ticker.into(),
            broker: "XP".into(),
            quantity: d("10"),
            signed_qty: Decimal::ZERO,
            price: None,
            value: Some(d(value)),
        }
    }
    fn holding(code: &str) -> Holding {
        Holding {
            id: crate::new_id(),
            account_id: Uuid::from_u128(3),
            name: code.into(),
            code: Some(code.into()),
            class: AssetClass::Reit,
            quantity: Some(d("10")),
            value: d("1000"),
            cost: None,
            currency: "BRL".into(),
            due_date: None,
        }
    }

    #[test]
    fn bills_subscriptions_and_monthly_income_in_order() {
        let today = day("2026-12-15");
        let accounts = [
            account(1, AccountKind::Checking),
            account(2, AccountKind::CreditCard),
            account(3, AccountKind::Investment),
        ];
        let bills = [
            CardBill {
                account_id: Uuid::from_u128(2),
                due_date: day("2026-12-20"),
                total: d("1842.30"),
                minimum: None,
            },
            CardBill {
                account_id: Uuid::from_u128(2),
                due_date: day("2026-11-20"),
                total: d("900"),
                minimum: None,
            },
        ];
        let sub = |name: &str, account: u128, next: &str, period| Recurring {
            name: name.into(),
            account_id: Uuid::from_u128(account),
            currency: "BRL".into(),
            period,
            amount: d("55.90"),
            previous_amount: None,
            last_date: day("2026-11-01"),
            next_date: day(next),
            monthly: d("55.90"),
        };
        let recurring = [
            sub("NETFLIX", 2, "2026-12-28", Period::Monthly),
            sub("ALUGUEL", 1, "2026-12-14", Period::Monthly), // a day late: still coming
            sub("IPVA", 1, "2027-03-01", Period::Yearly),     // outside the window
        ];
        let trades = [
            income("MXRF11", "2026-10-14", "10.00"),
            income("MXRF11", "2026-11-14", "10.50"),
            income("HGLG11", "2026-11-14", "15.00"), // only one month: no guess
            income("KNRI11", "2026-10-14", "8.00"),
            income("KNRI11", "2026-11-14", "8.00"), // sold since: no guess
            // By the quarter: January's is expected, at what October's day brought in all.
            income("ITSA4", "2026-04-10", "18.00"),
            income("ITSA4", "2026-07-10", "19.00"),
            income("ITSA4", "2026-10-10", "20.00"),
            income("ITSA4", "2026-10-10", "5.00"),
            // By the quarter until August, then nothing in November: it stopped.
            income("VALE3", "2026-02-10", "30.00"),
            income("VALE3", "2026-05-10", "30.00"),
            income("VALE3", "2026-08-10", "30.00"),
            // No rhythm: twice in a row, then half a year later.
            income("PETR4", "2026-03-10", "40.00"),
            income("PETR4", "2026-04-10", "40.00"),
            income("PETR4", "2026-10-10", "40.00"),
        ];
        let events = upcoming(
            &accounts,
            &bills,
            &recurring,
            &trades,
            &["MXRF11", "HGLG11", "ITSA4", "VALE3", "PETR4"].map(holding),
            today,
            30,
        );
        let got: Vec<(NaiveDate, &str, bool, bool)> = events
            .iter()
            .map(|e| (e.date, e.name.as_str(), e.on_card, e.estimated))
            .collect();
        assert_eq!(
            got,
            [
                (day("2026-12-15"), "ALUGUEL", false, false),
                (day("2026-12-20"), "a2", false, false),
                (day("2026-12-28"), "NETFLIX", true, false),
                (day("2027-01-10"), "ITSA4", false, true),
                (day("2027-01-14"), "ALUGUEL", false, false),
                (day("2027-01-14"), "MXRF11", false, true),
            ]
        );
        assert_eq!(events[1].amount, d("-1842.30"));
        assert_eq!(events[3].amount, d("25.00"));
        assert_eq!(events[5].amount, d("10.50"));
        // A salary found in the history comes again, as a guess; one of a closed account doesn't.
        let salary = |account: u128| Recurring {
            amount: d("8500"),
            ..sub("Salário ACME", account, "2027-01-05", Period::Monthly)
        };
        let pay = paydays(&accounts, &[salary(1), salary(9)], today, 30);
        assert_eq!(pay.len(), 1);
        assert_eq!(
            (pay[0].date, pay[0].kind, pay[0].amount, pay[0].estimated),
            (day("2027-01-05"), EventKind::Income, d("8500"), true)
        );
        // The Netflix charge is on the card: only the bill and the two rents go out.
        assert_eq!(
            totals(&events)["BRL"],
            Totals {
                out: d("1954.10"),
                income: d("35.50")
            }
        );
    }

    #[test]
    fn the_bank_balance_follows_what_is_due_and_what_comes_in() {
        let today = day("2026-12-15");
        let mut accounts = [
            account(1, AccountKind::Checking),
            account(2, AccountKind::CreditCard),
            account(3, AccountKind::Investment),
            account(4, AccountKind::Savings),
        ];
        accounts[0].balance = d("1000");
        accounts[1].balance = d("-1842.30"); // owed on the card: not money in the bank
        accounts[2].balance = d("50000");
        accounts[3].balance = d("500");
        let event = |date: &str, account: u128, amount: &str, on_card: bool| Event {
            date: day(date),
            kind: EventKind::Recurring,
            name: "x".into(),
            account_id: Uuid::from_u128(account),
            currency: "BRL".into(),
            amount: d(amount),
            on_card,
            estimated: false,
        };
        let events = [
            event("2026-12-20", 2, "-1842.30", false), // the bill: more than there is
            event("2026-12-28", 2, "-55.90", true),    // on the card: next bill's problem
            event("2027-01-05", 1, "8500", false),     // salary
            event("2027-01-05", 1, "-2000", false),    // rent, the same day
            event("2027-01-14", 3, "10.50", false),    // a dividend stays at the broker
            Event {
                currency: "USD".into(), // no account in dollars: nothing to project
                ..event("2026-12-21", 1, "-10", false)
            },
        ];
        let got = projection(&accounts, &events, today);
        assert_eq!(got.len(), 1);
        let p = &got["BRL"];
        assert_eq!((p.start, p.end), (d("1500"), d("6157.70")));
        assert_eq!((p.lowest, p.lowest_date), (d("-342.30"), day("2026-12-20")));
        assert_eq!(p.negative_from, Some(day("2026-12-20")));
        assert_eq!(
            p.days.iter().map(|(k, v)| (*k, *v)).collect::<Vec<_>>(),
            [
                (day("2026-12-20"), d("-342.30")),
                (day("2026-12-28"), d("-342.30")),
                (day("2027-01-05"), d("6157.70")),
                (day("2027-01-14"), d("6157.70")),
            ]
        );
        assert!(matches!(
            crate::alerts::shortfalls(&got).as_slice(),
            [crate::alerts::Alert::Shortfall { date, balance, .. }]
                if *date == day("2026-12-20") && *balance == d("-342.30")
        ));
        // The car loan's debit, found in the history as a charge that repeats, is the
        // installment itself; the rent due the same week is not, nor is a charge on a card.
        let loan = |kind, date: &str, amount: &str, on_card| Event {
            kind,
            ..event(date, 1, amount, on_card)
        };
        let mut both = vec![
            loan(EventKind::Installment, "2027-01-10", "-1491.87", false),
            loan(EventKind::Recurring, "2027-01-08", "-1500.00", false),
            loan(EventKind::Recurring, "2027-01-08", "-2800", false),
            loan(EventKind::Recurring, "2027-01-10", "-1491.87", true),
        ];
        drop_installment_debits(&mut both);
        assert_eq!(
            both.iter().map(|e| e.amount).collect::<Vec<_>>(),
            [d("-1491.87"), d("-2800"), d("-1491.87")]
        );
        // Covered by what's there: nobody is warned. Nothing due: nothing to show.
        let fine = projection(&accounts, &events[1..], today);
        assert_eq!(
            (fine["BRL"].lowest, fine["BRL"].negative_from),
            (d("1500"), None)
        );
        assert!(crate::alerts::shortfalls(&fine).is_empty());
        assert!(projection(&accounts, &[], today).is_empty());
    }
}
