//! What deserves a nudge today: a card bill about to fall due, a budget running out, a
//! subscription that got pricier, a charge far above what its category usually costs. Each
//! alert has a `key` that stays the same while the situation does, so a device tells the
//! person once.

use std::collections::BTreeMap;

use chrono::{Datelike, Duration, NaiveDate};
use rust_decimal::Decimal;
use serde::Serialize;
use uuid::Uuid;

use crate::budgets::BudgetLine;
use crate::calendar::Projection;
use crate::recurring::Recurring;
use crate::{CardBill, Transaction};

/// Days before a bill's due date to warn.
const BILL_DAYS: i64 = 3;
/// Days before a DARF's due date to warn: paying it takes a visit to the bank's app.
pub const DARF_DAYS: i64 = 5;
/// A charge counts as unusual from this many times its category's median...
const UNUSUAL_TIMES: i64 = 3;
/// ...and at least this much above it (in the account's currency), so small categories stay quiet.
const UNUSUAL_ABOVE: i64 = 100;
/// Charges per category needed before "usual" means anything.
const UNUSUAL_SAMPLES: usize = 5;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Alert {
    Bill {
        key: String,
        account_id: Uuid,
        due_date: NaiveDate,
        total: Decimal,
    },
    /// A card's open bill closes today or tomorrow: the last chance to see what is on it.
    BillCloses {
        key: String,
        account_id: Uuid,
        closes: NaiveDate,
        /// What the open bill adds up to so far.
        total: Decimal,
    },
    /// `level` is 80 (80% of the limit spent) or 100 (limit reached).
    Budget {
        key: String,
        category_id: Option<Uuid>,
        /// Set when the budget is a tag's.
        tag: Option<String>,
        /// A tag's budget for all time, not this month's.
        whole: bool,
        currency: String,
        spent: Decimal,
        limit: Decimal,
        level: u8,
    },
    PriceRise {
        key: String,
        name: String,
        currency: String,
        from: Decimal,
        to: Decimal,
    },
    /// Tax on a month's stock-exchange sales, still to pay.
    Darf {
        key: String,
        account_id: Uuid,
        year: i32,
        month: u32,
        due_date: NaiveDate,
        amount: Decimal,
    },
    /// What's due won't be covered by the money in the bank: the first day it runs out.
    Shortfall {
        key: String,
        currency: String,
        date: NaiveDate,
        /// Negative: how far below zero the balance ends that day.
        balance: Decimal,
    },
    Unusual {
        key: String,
        description: String,
        currency: String,
        date: NaiveDate,
        /// Positive: what was spent.
        amount: Decimal,
        /// The category's median charge over the 90 days before.
        typical: Decimal,
    },
}

impl Alert {
    /// What tells one alert from another, so each is told once.
    pub fn key(&self) -> &str {
        match self {
            Alert::Bill { key, .. }
            | Alert::BillCloses { key, .. }
            | Alert::Budget { key, .. }
            | Alert::PriceRise { key, .. }
            | Alert::Darf { key, .. }
            | Alert::Shortfall { key, .. }
            | Alert::Unusual { key, .. } => key,
        }
    }
}

/// An alert a coming day will bring, so a phone can schedule it while the app is closed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ahead {
    /// The first day the alert would be told.
    pub on: NaiveDate,
    pub alert: Alert,
}

/// What the next `days` days add to today's alerts, going by what is known today. `at` gives
/// the alerts a day brings that depend only on the date (a bill due or closing, a DARF).
pub fn ahead(today: NaiveDate, days: i64, at: impl Fn(NaiveDate) -> Vec<Alert>) -> Vec<Ahead> {
    let mut seen: Vec<String> = at(today).iter().map(|a| a.key().to_string()).collect();
    let mut out = Vec::new();
    for on in (1..=days).map(|d| today + Duration::days(d)) {
        for alert in at(on) {
            if !seen.iter().any(|k| k == alert.key()) {
                seen.push(alert.key().to_string());
                out.push(Ahead { on, alert });
            }
        }
    }
    out
}

/// `bills` and `expenses` should already be limited to the accounts in view; `expenses` are
/// spending transactions (negative amounts) over at least the last 90 days.
pub fn alerts(
    bills: &[CardBill],
    budgets: &[BudgetLine],
    recurring: &[Recurring],
    expenses: &[Transaction],
    today: NaiveDate,
) -> Vec<Alert> {
    let mut out = Vec::new();
    for b in bills {
        let days = (b.due_date - today).num_days();
        if (0..=BILL_DAYS).contains(&days) && b.total > Decimal::ZERO {
            out.push(Alert::Bill {
                key: format!("bill:{}:{}", b.account_id, b.due_date),
                account_id: b.account_id,
                due_date: b.due_date,
                total: b.total,
            });
        }
    }
    let month = format!("{}-{:02}", today.year(), today.month());
    for l in budgets {
        let Some(limit) = l.limit.filter(|l| *l > Decimal::ZERO) else {
            continue;
        };
        let level = if l.spent >= limit {
            100
        } else if l.spent * Decimal::from(10) >= limit * Decimal::from(8) {
            80
        } else {
            continue;
        };
        let category = match &l.tag {
            Some(tag) => format!("tag:{tag}"),
            None => l.category_id.map_or("none".into(), |c| c.to_string()),
        };
        let period = if l.whole { "whole" } else { &month };
        out.push(Alert::Budget {
            key: format!("budget:{category}:{}:{period}:{level}", l.currency),
            category_id: l.category_id,
            tag: l.tag.clone(),
            whole: l.whole,
            currency: l.currency.clone(),
            spent: l.spent,
            limit,
            level,
        });
    }
    for r in recurring {
        if let Some(from) = r.previous_amount
            && (today - r.last_date).num_days() <= 30
        {
            out.push(Alert::PriceRise {
                key: format!("price:{}:{}:{}", r.account_id, r.name, r.amount),
                name: r.name.clone(),
                currency: r.currency.clone(),
                from,
                to: r.amount,
            });
        }
    }
    out.extend(unusual(expenses, today));
    out
}

/// One alert per currency whose balance is above zero today and falls below it.
/// A card's open bill (`total`) about to close. `closes` is the day known for sure (the user's,
/// or pinned by the card's purchases): an estimate is no reason to notify.
pub fn bill_closes(
    account_id: Uuid,
    closes: Option<NaiveDate>,
    total: Option<Decimal>,
    today: NaiveDate,
) -> Option<Alert> {
    let (closes, total) = (closes?, total.filter(|t| *t > Decimal::ZERO)?);
    (0..=1)
        .contains(&(closes - today).num_days())
        .then(|| Alert::BillCloses {
            key: format!("bill-closes:{account_id}:{closes}"),
            account_id,
            closes,
            total,
        })
}

pub fn shortfalls(projections: &BTreeMap<String, Projection>) -> Vec<Alert> {
    projections
        .iter()
        .filter(|(_, p)| p.start >= Decimal::ZERO)
        .filter_map(|(currency, p)| {
            let date = p.negative_from?;
            Some(Alert::Shortfall {
                key: format!("shortfall:{currency}:{date}"),
                currency: currency.clone(),
                date,
                balance: p.days[&date],
            })
        })
        .collect()
}

fn unusual(expenses: &[Transaction], today: NaiveDate) -> Vec<Alert> {
    let recent = today - Duration::days(7);
    let mut by_category: BTreeMap<(Uuid, &str), Vec<&Transaction>> = BTreeMap::new();
    for t in expenses.iter().filter(|t| t.amount < Decimal::ZERO) {
        if let Some(c) = t.category_id {
            by_category.entry((c, &t.currency)).or_default().push(t);
        }
    }
    let mut out = Vec::new();
    for txs in by_category.values() {
        for t in txs.iter().filter(|t| t.date > recent && t.date <= today) {
            let from = t.date - Duration::days(90);
            let mut before: Vec<Decimal> = txs
                .iter()
                .filter(|o| o.date < t.date && o.date >= from)
                .map(|o| -o.amount)
                .collect();
            if before.len() < UNUSUAL_SAMPLES {
                continue;
            }
            before.sort();
            let typical = before[before.len() / 2];
            let amount = -t.amount;
            if amount >= typical * Decimal::from(UNUSUAL_TIMES)
                && amount - typical >= Decimal::from(UNUSUAL_ABOVE)
            {
                out.push(Alert::Unusual {
                    key: format!("unusual:{}", t.id),
                    description: t.description.clone(),
                    currency: t.currency.clone(),
                    date: t.date,
                    amount,
                    typical,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recurring::Period;

    fn dec(s: &str) -> Decimal {
        s.parse().unwrap()
    }

    fn day(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn what_the_coming_days_bring_is_told_on_the_first_day_it_would_be() {
        let card = Uuid::nil();
        let at = |d: NaiveDate| {
            bill_closes(card, Some(day("2027-01-10")), Some(dec("50")), d)
                .into_iter()
                .chain(bill_closes(
                    card,
                    Some(day("2027-01-03")),
                    Some(dec("9")),
                    d,
                ))
                .collect::<Vec<_>>()
        };
        let coming = ahead(day("2027-01-02"), 30, at);
        // The bill closing tomorrow is already today's; the other comes once, the day before.
        assert_eq!(coming.len(), 1);
        assert_eq!(coming[0].on, day("2027-01-09"));
        assert_eq!(
            coming[0].alert.key(),
            format!("bill-closes:{card}:2027-01-10")
        );
        assert!(ahead(day("2027-01-02"), 5, at).is_empty());
    }

    #[test]
    fn an_open_bill_about_to_close_is_told_once_per_closing() {
        let card = Uuid::nil();
        let on = |today: &str, total: &str| {
            bill_closes(card, Some(day("2027-01-05")), Some(dec(total)), day(today))
        };
        assert!(matches!(
            on("2027-01-04", "120.50"),
            Some(Alert::BillCloses { total, .. }) if total == dec("120.50")
        ));
        // The same key the day it closes, so it is not told twice.
        let key = |a: Option<Alert>| match a {
            Some(Alert::BillCloses { key, .. }) => key,
            _ => String::new(),
        };
        assert_eq!(key(on("2027-01-04", "1")), key(on("2027-01-05", "1")));
        // Too early, already closed, nothing on it, or no day known for sure.
        assert_eq!(on("2027-01-03", "1"), None);
        assert_eq!(on("2027-01-06", "1"), None);
        assert_eq!(on("2027-01-04", "0"), None);
        assert_eq!(
            bill_closes(card, None, Some(dec("1")), day("2027-01-04")),
            None
        );
    }

    fn tx(date: &str, amount: Decimal, category: Uuid) -> Transaction {
        Transaction {
            id: crate::new_id(),
            account_id: Uuid::nil(),
            date: day(date),
            description: "MERCADO".into(),
            amount,
            currency: "BRL".into(),
            pending: false,
            category_id: Some(category),
            provider_category: None,
            counterpart: None,
            installment: None,
        }
    }

    #[test]
    fn bills_warn_in_the_last_three_days_only() {
        let bill = |due: &str| CardBill {
            account_id: Uuid::nil(),
            due_date: day(due),
            total: dec("500"),
            minimum: None,
        };
        let today = day("2026-12-10");
        let got = alerts(
            &[bill("2026-12-13"), bill("2026-12-14"), bill("2026-12-09")],
            &[],
            &[],
            &[],
            today,
        );
        assert_eq!(got.len(), 1);
        assert!(matches!(&got[0], Alert::Bill { key, .. } if key.ends_with("2026-12-13")));
    }

    #[test]
    fn budgets_warn_at_80_and_100_percent_with_a_key_per_level_and_month() {
        let line = |spent: Decimal| BudgetLine {
            category_id: None,
            tag: None,
            currency: "BRL".into(),
            spent,
            limit: Some(dec("1000")),
            remaining: Some(dec("1000") - spent),
            whole: false,
        };
        let today = day("2026-12-10");
        let got = alerts(
            &[],
            &[line(dec("799")), line(dec("800")), line(dec("1200"))],
            &[],
            &[],
            today,
        );
        let levels: Vec<(u8, String)> = got
            .iter()
            .map(|a| match a {
                Alert::Budget { level, key, .. } => (*level, key.clone()),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(levels[0], (80, "budget:none:BRL:2026-12:80".into()));
        assert_eq!(levels[1].0, 100);
        assert_eq!(levels.len(), 2);
    }

    #[test]
    fn a_price_rise_is_news_for_a_month() {
        let sub = |last: &str| Recurring {
            name: "NETFLIX".into(),
            account_id: Uuid::nil(),
            currency: "BRL".into(),
            period: Period::Monthly,
            amount: dec("59.90"),
            previous_amount: Some(dec("44.90")),
            last_date: day(last),
            next_date: day("2027-01-05"),
            monthly: dec("59.90"),
        };
        let today = day("2026-12-10");
        assert_eq!(alerts(&[], &[], &[sub("2026-11-10")], &[], today).len(), 1);
        assert!(alerts(&[], &[], &[sub("2026-11-09")], &[], today).is_empty());
    }

    #[test]
    fn a_charge_far_above_its_category_this_week_is_unusual() {
        let food = crate::new_id();
        let mut txs: Vec<Transaction> = (1..=6)
            .map(|i| tx(&format!("2026-11-{:02}", i * 3), dec("-300"), food))
            .collect();
        txs.push(tx("2026-12-08", dec("-900"), food)); // 3x the usual: unusual
        txs.push(tx("2026-12-09", dec("-850"), food)); // under 3x
        txs.push(tx("2026-11-30", dec("-950"), food)); // older than a week
        let got = alerts(&[], &[], &[], &txs, day("2026-12-10"));
        assert_eq!(got.len(), 1);
        assert!(matches!(
            &got[0],
            Alert::Unusual { amount, typical, .. } if *amount == dec("900") && *typical == dec("300")
        ));
        // Small categories stay quiet: 3x of R$ 20 is not worth a nudge.
        let coffee = crate::new_id();
        let mut small: Vec<Transaction> = (1..=6)
            .map(|i| tx(&format!("2026-11-{:02}", i * 3), dec("-20"), coffee))
            .collect();
        small.push(tx("2026-12-08", dec("-80"), coffee));
        assert!(alerts(&[], &[], &[], &small, day("2026-12-10")).is_empty());
    }
}
