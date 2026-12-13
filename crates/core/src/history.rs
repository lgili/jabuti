//! Net worth over time, from daily balance snapshots.

use std::collections::BTreeMap;

use chrono::{Days, NaiveDate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// An account's balance at the end of a day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub account_id: Uuid,
    pub date: NaiveDate,
    pub currency: String,
    pub balance: Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NetWorthPoint {
    pub date: NaiveDate,
    pub currency: String,
    pub total: Decimal,
}

/// Net worth per currency on every day that has a snapshot. An account without a snapshot
/// on some day counts with its last known balance (accounts are not snapshotted daily
/// unless the app runs). Before its first snapshot it counts with that first balance:
/// an account connected today existed before, and starting it at zero would chart its
/// whole balance as a gain or loss on the day it was connected. Accounts whose real start
/// is known (a B3 portfolio before its first purchase) record a zero snapshot there.
pub fn net_worth_history(snapshots: &[Snapshot]) -> Vec<NetWorthPoint> {
    let mut by_date: BTreeMap<NaiveDate, Vec<&Snapshot>> = BTreeMap::new();
    for s in snapshots {
        by_date.entry(s.date).or_default().push(s);
    }
    let mut latest: BTreeMap<Uuid, (&str, Decimal)> = BTreeMap::new();
    for s in by_date.values().flatten() {
        latest
            .entry(s.account_id)
            .or_insert((&s.currency, s.balance));
    }
    let mut out = Vec::new();
    for (date, day) in by_date {
        for s in day {
            latest.insert(s.account_id, (&s.currency, s.balance));
        }
        let mut totals: BTreeMap<&str, Decimal> = BTreeMap::new();
        for (currency, balance) in latest.values() {
            *totals.entry(currency).or_default() += balance;
        }
        out.extend(totals.into_iter().map(|(currency, total)| NetWorthPoint {
            date,
            currency: currency.into(),
            total,
        }));
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Change {
    pub currency: String,
    /// Window length in days; 0 = all history.
    pub days: u32,
    pub start: Decimal,
    pub delta: Decimal,
}

pub const CHANGE_WINDOWS: [u32; 4] = [30, 90, 365, 0];

/// How much net worth moved in each window ending at the latest point. The start is the
/// last point on/before `today - days`; with shorter history, the first point.
pub fn changes(history: &[NetWorthPoint], today: NaiveDate) -> Vec<Change> {
    let mut by_currency: BTreeMap<&str, Vec<&NetWorthPoint>> = BTreeMap::new();
    for p in history {
        by_currency.entry(&p.currency).or_default().push(p);
    }
    let mut out = Vec::new();
    for (currency, points) in by_currency {
        let (Some(first), Some(last)) = (points.first(), points.last()) else {
            continue;
        };
        for days in CHANGE_WINDOWS {
            let from = today.checked_sub_days(Days::new(days.into()));
            let start = match (days, from) {
                (0, _) | (_, None) => first.total,
                (_, Some(from)) => {
                    points
                        .iter()
                        .rev()
                        .find(|p| p.date <= from)
                        .unwrap_or(first)
                        .total
                }
            };
            out.push(Change {
                currency: currency.into(),
                days,
                start,
                delta: last.total - start,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(account: Uuid, date: &str, balance: &str) -> Snapshot {
        Snapshot {
            account_id: account,
            date: date.parse().unwrap(),
            currency: "BRL".into(),
            balance: balance.parse().unwrap(),
        }
    }

    #[test]
    fn carries_balances_forward_and_first_balances_back() {
        let (a, b) = (crate::new_id(), crate::new_id());
        let history = net_worth_history(&[
            snap(a, "2026-12-01", "100.10"),
            snap(a, "2026-12-03", "150.00"),
            snap(b, "2026-12-02", "-20.05"), // card connected on the 2nd
        ]);
        let totals: Vec<_> = history
            .iter()
            .map(|p| (p.date.to_string(), p.total.to_string()))
            .collect();
        assert_eq!(
            totals,
            [
                ("2026-12-01", "80.05"),
                ("2026-12-02", "80.05"),
                ("2026-12-03", "129.95")
            ]
            .map(|(d, t)| (d.to_string(), t.to_string()))
        );
    }

    #[test]
    fn changes_per_window_fall_back_to_first_point() {
        let a = crate::new_id();
        let history = net_worth_history(&[
            snap(a, "2026-10-01", "1000"),
            snap(a, "2026-11-12", "1100"),
            snap(a, "2026-12-12", "1250.50"),
        ]);
        let got: Vec<_> = changes(&history, "2026-12-12".parse().unwrap())
            .into_iter()
            .map(|c| (c.days, c.delta.to_string()))
            .collect();
        // 30d starts on 11-12; 90d and 365d predate history -> first point.
        assert_eq!(
            got,
            vec![
                (30, "150.50".into()),
                (90, "250.50".into()),
                (365, "250.50".into()),
                (0, "250.50".into())
            ]
        );
    }
}
