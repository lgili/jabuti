//! Savings goals: an amount to reach, maybe by a date, filled by chosen accounts' balances or
//! by an amount typed by hand. An emergency fund is a goal whose target is some months of
//! average spending, so it follows the household's cost of living.

use std::collections::BTreeMap;

use chrono::{Datelike, Months, NaiveDate};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::Account;
use crate::history::Snapshot;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Goal {
    pub id: Uuid,
    pub name: String,
    pub currency: String,
    /// The amount to reach; `None` for an emergency fund (see `months`).
    pub target: Option<Decimal>,
    /// Emergency fund: this many months of average spending.
    pub months: Option<u32>,
    pub due: Option<NaiveDate>,
    /// Accounts whose balances fill it; empty = `saved` is typed by hand.
    pub accounts: Vec<Uuid>,
    pub saved: Decimal,
}

/// A goal as it stands today.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GoalLine {
    pub goal: Goal,
    pub target: Decimal,
    pub saved: Decimal,
    /// What is still missing (zero once reached).
    pub remaining: Decimal,
    /// Per month until `due`, when there is one and something is missing.
    pub monthly_needed: Option<Decimal>,
    /// How much the linked accounts grew per month lately (from the daily history).
    pub monthly_pace: Option<Decimal>,
    /// When it gets there at that pace.
    pub eta: Option<NaiveDate>,
}

fn cents_up(d: Decimal) -> Decimal {
    d.round_dp_with_strategy(2, RoundingStrategy::AwayFromZero)
}

/// Whole months from `today` to `due`, at least 1.
fn months_until(today: NaiveDate, due: NaiveDate) -> u32 {
    let m = (due.year() - today.year()) * 12 + due.month() as i32 - today.month() as i32;
    m.max(1) as u32
}

/// The linked accounts' total on `day`: each account's latest snapshot on or before it.
/// `None` when an account has no history that far back.
fn total_on(snapshots: &[Snapshot], accounts: &[Uuid], day: NaiveDate) -> Option<Decimal> {
    accounts
        .iter()
        .map(|id| {
            snapshots
                .iter()
                .filter(|s| s.account_id == *id && s.date <= day)
                .max_by_key(|s| s.date)
                .map(|s| s.balance)
        })
        .sum()
}

pub fn goal_lines(
    goals: &[Goal],
    accounts: &[Account],
    snapshots: &[Snapshot],
    avg_spending: &BTreeMap<String, Decimal>,
    today: NaiveDate,
) -> Vec<GoalLine> {
    goals
        .iter()
        .map(|g| {
            let target = match (g.target, g.months) {
                (Some(t), _) => t,
                (None, Some(m)) => cents_up(
                    avg_spending.get(&g.currency).copied().unwrap_or_default() * Decimal::from(m),
                ),
                (None, None) => Decimal::ZERO,
            };
            // Only accounts still here and in the goal's currency count.
            let linked: Vec<Uuid> = g
                .accounts
                .iter()
                .copied()
                .filter(|id| {
                    accounts
                        .iter()
                        .any(|a| a.id == *id && a.currency == g.currency)
                })
                .collect();
            let saved = if g.accounts.is_empty() {
                g.saved
            } else {
                accounts
                    .iter()
                    .filter(|a| linked.contains(&a.id))
                    .map(|a| a.balance)
                    .sum()
            };
            let remaining = (target - saved).max(Decimal::ZERO);
            let monthly_needed = g
                .due
                .filter(|_| remaining > Decimal::ZERO)
                .map(|d| cents_up(remaining / Decimal::from(months_until(today, d))));
            // shortcut: pace from the last 90/60/30 days of balances only; a goal typed by hand
            // has none. Upgrade if people ask "when do I get there" for those too.
            let monthly_pace = (!linked.is_empty())
                .then(|| {
                    [90u32, 60, 30].into_iter().find_map(|days| {
                        let past =
                            total_on(snapshots, &linked, today - chrono::Days::new(days.into()))?;
                        Some((saved - past) * Decimal::from(30) / Decimal::from(days))
                    })
                })
                .flatten()
                .map(|p| p.round_dp(2));
            let eta = monthly_pace
                .filter(|p| *p > Decimal::ZERO && remaining > Decimal::ZERO)
                .and_then(|p| (remaining / p).ceil().to_u32())
                .filter(|m| *m <= 600) // past 50 years it's not a plan worth a date
                .and_then(|m| today.checked_add_months(Months::new(m)));
            GoalLine {
                goal: g.clone(),
                target,
                saved,
                remaining,
                monthly_needed,
                monthly_pace,
                eta,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AccountKind;

    fn d(s: &str) -> Decimal {
        s.parse().unwrap()
    }
    fn day(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn account(n: u128, currency: &str, balance: &str) -> Account {
        Account {
            id: Uuid::from_u128(n),
            name: format!("a{n}"),
            institution: "Bank".into(),
            kind: AccountKind::Savings,
            currency: currency.into(),
            balance: d(balance),
            credit_limit: None,
        }
    }

    fn goal(accounts: Vec<Uuid>) -> Goal {
        Goal {
            id: Uuid::from_u128(99),
            name: "Viagem".into(),
            currency: "BRL".into(),
            target: Some(d("12000")),
            months: None,
            due: None,
            accounts,
            saved: d("0"),
        }
    }

    #[test]
    fn a_goal_by_hand_needs_so_much_a_month_until_its_date() {
        let today = day("2026-12-15");
        let g = Goal {
            saved: d("2000"),
            due: Some(day("2027-12-01")),
            ..goal(vec![])
        };
        let line = &goal_lines(&[g], &[], &[], &BTreeMap::new(), today)[0];
        assert_eq!((line.saved, line.remaining), (d("2000"), d("10000")));
        assert_eq!(line.monthly_needed, Some(d("833.34"))); // 10000 / 12, rounded up
        assert_eq!((line.monthly_pace, line.eta), (None, None));
    }

    #[test]
    fn linked_accounts_fill_it_and_their_growth_dates_it() {
        let today = day("2026-12-15");
        let accounts = [
            account(1, "BRL", "4000"),
            account(2, "BRL", "2000"),
            account(3, "USD", "999"),
        ];
        let snap = |n, date: &str, balance: &str| Snapshot {
            account_id: Uuid::from_u128(n),
            date: day(date),
            currency: "BRL".into(),
            balance: d(balance),
        };
        // 90 days ago the two accounts held 4500: +1500 in 3 months = 500 a month.
        let snapshots = [snap(1, "2026-09-01", "3000"), snap(2, "2026-09-10", "1500")];
        let line = &goal_lines(
            &[goal(vec![
                Uuid::from_u128(1),
                Uuid::from_u128(2),
                Uuid::from_u128(3),
            ])],
            &accounts,
            &snapshots,
            &BTreeMap::new(),
            today,
        )[0];
        assert_eq!(line.saved, d("6000")); // the USD account doesn't count toward a BRL goal
        assert_eq!(line.monthly_pace, Some(d("500.00")));
        assert_eq!(line.eta, Some(day("2027-12-15"))); // 6000 missing at 500 a month
    }

    #[test]
    fn an_emergency_fund_is_months_of_spending_and_can_be_reached() {
        let g = Goal {
            target: None,
            months: Some(6),
            saved: d("40000"),
            ..goal(vec![])
        };
        let avg = BTreeMap::from([("BRL".to_string(), d("4856.333"))]);
        let line = &goal_lines(&[g], &[], &[], &avg, day("2026-12-15"))[0];
        assert_eq!(line.target, d("29138.00"));
        assert_eq!((line.remaining, line.monthly_needed), (d("0"), None));
    }

    #[test]
    fn no_history_or_a_shrinking_balance_gives_no_date() {
        let today = day("2026-12-15");
        let accounts = [account(1, "BRL", "1000")];
        let falling = [Snapshot {
            account_id: Uuid::from_u128(1),
            date: day("2026-09-01"),
            currency: "BRL".into(),
            balance: d("3000"),
        }];
        for snaps in [&[][..], &falling[..]] {
            let line = &goal_lines(
                &[goal(vec![Uuid::from_u128(1)])],
                &accounts,
                snaps,
                &BTreeMap::new(),
                today,
            )[0];
            assert_eq!(line.eta, None);
        }
    }
}
