//! Prices over time and the portfolio's time-weighted return next to the CDI and the
//! Ibovespa. Shared by the app and the assistant's tools.

use std::collections::HashMap;

use chrono::{Datelike, Days, NaiveDate};
use rust_decimal::Decimal;
use serde::Serialize;

use crate::AssetClass;
use crate::b3::{Quote, Trade, cash_flow, ledger, period_return};

/// The Ibovespa, as the ETF that tracks it (it is in the exchange's price file).
pub const IBOV_PROXY: &str = "BOVA11";
/// Rates series key for the daily CDI (percent per day).
pub const CDI: &str = "cdi";

/// Closes per ticker over time: today's file plus the month-ends kept in history.
pub struct Prices(pub HashMap<String, Vec<Quote>>);

impl Prices {
    /// Groups quotes per ticker, oldest first.
    pub fn new(quotes: impl IntoIterator<Item = Quote>) -> Self {
        let mut map: HashMap<String, Vec<Quote>> = HashMap::new();
        for q in quotes {
            map.entry(q.code.clone()).or_default().push(q);
        }
        for v in map.values_mut() {
            v.sort_by_key(|q| q.date);
        }
        Self(map)
    }

    /// The latest close on or before `day`. A ticker that left the exchange (renamed,
    /// merged) keeps its last close.
    pub fn at(&self, code: &str, day: NaiveDate) -> Option<&Quote> {
        let v = self.0.get(code)?;
        v[..v.partition_point(|q| q.date <= day)].last()
    }

    /// Market value, or cost when the exchange never priced it.
    pub fn value(&self, code: &str, day: NaiveDate, qty: Decimal, cost: Decimal) -> Decimal {
        self.at(code, day)
            .map_or(cost, |q| (q.close * qty).round_dp(2))
    }

    /// What `trades` held at the end of `day`, at that day's prices.
    pub fn portfolio(&self, trades: &[Trade], day: NaiveDate) -> Decimal {
        let until: Vec<Trade> = trades.iter().filter(|t| t.date <= day).cloned().collect();
        ledger(&until)
            .0
            .iter()
            .filter(|p| p.quantity > Decimal::ZERO)
            .map(|p| self.value(&p.ticker, day, p.quantity, p.cost))
            .sum()
    }

    /// The exchange's own classification; tickers it never listed (bonds) are other.
    pub fn class(&self, code: &str) -> AssetClass {
        self.0
            .get(code)
            .and_then(|v| v.last())
            .map_or(AssetClass::Other, |q| q.class)
    }
}

/// The first day shares were held: statements often list income from before the first
/// purchase they show, and a portfolio worth zero is not history.
pub fn first_position(trades: &[Trade]) -> Option<NaiveDate> {
    trades
        .iter()
        .filter(|t| t.signed_qty > Decimal::ZERO && t.kind.changes_quantity())
        .map(|t| t.date)
        .min()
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
pub fn performance(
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

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn returns_chain_month_by_month_next_to_cdi_and_ibovespa() {
        use crate::b3::TradeKind;
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        let buy = Trade {
            id: crate::new_id(),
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
