//! Brazilian real-estate funds (FIIs), scored like the stocks but against funds of the same
//! kind (buildings, real-estate debt, funds of funds, a mix), from the CVM's monthly reports
//! and B3 prices. Ported from quantfolio's `score_fiis`, without vacancy (only in the
//! quarterly report) and the yield's spread over NTN-B (inside one peer group it ranks
//! exactly like the yield).

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::{
    Direction::{Higher, Lower},
    Entry, FactorSpec, Flag, PricePoint, Row, Severity, rank,
};

/// One month of a fund's CVM report. Percentages are fractions of the month: 0.008 = 0.8%.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FundMonth {
    /// First day of the month reported.
    pub month: NaiveDate,
    pub received: NaiveDate,
    pub nav_per_share: Option<f64>,
    pub shares: Option<f64>,
    pub holders: Option<f64>,
    pub assets: Option<f64>,
    pub liabilities: Option<f64>,
    /// Payout declared and not yet paid at the month's end (BRL, the whole fund): the
    /// month's distribution, for funds that pay after the month closes.
    pub payable: Option<f64>,
    /// The report's own yield on the NAV: an accounting result, sometimes negative; only
    /// used for funds that report nothing payable.
    pub dividend_yield: Option<f64>,
    /// The net asset value's own change over the month, distributions aside.
    pub nav_return: Option<f64>,
    pub admin_fee: Option<f64>,
    /// What it holds: buildings (directly or through companies), real-estate debt (CRI,
    /// LCI...) and shares of other funds.
    pub buildings: f64,
    pub paper: f64,
    pub funds: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fund {
    pub cnpj: String,
    pub name: String,
    pub ticker: String,
    /// Oldest first.
    pub months: Vec<FundMonth>,
    /// Share of the rented buildings' area that is empty, from the latest quarterly
    /// report; none for funds without finished buildings for rent.
    #[serde(default)]
    pub vacancy: Option<f64>,
}

/// Average value traded per sampled day below which a fund is left out (BRL).
pub const MIN_TRADED: f64 = 500_000.0;
/// Fewer months than this in the last year and the yield and its stability aren't measured.
const MIN_MONTHS: usize = 6;

/// Quantfólio's FII weights (they sum to 1). Its recurring-income ratio has no CVM source;
/// the NAV's change stands in for it (a fund paying out of capital shrinks its NAV).
const FACTORS: &[FactorSpec] = &[
    FactorSpec {
        key: "valuation",
        weight: 0.35,
        metrics: &[
            ("price_to_nav", Lower),
            ("dy_vs_history", Higher),
            ("yield_spread", Higher),
        ],
    },
    FactorSpec {
        key: "income_quality",
        weight: 0.30,
        metrics: &[
            ("payout_stability", Higher),
            ("nav_change", Higher),
            ("vacancy", Lower),
        ],
    },
    FactorSpec {
        key: "liquidity",
        weight: 0.20,
        metrics: &[("traded", Higher), ("holders", Higher)],
    },
    FactorSpec {
        key: "leverage_mgmt",
        weight: 0.15,
        metrics: &[("leverage", Lower), ("admin_fee", Lower)],
    },
];

/// "brick", "paper", "fund_of_funds" or "hybrid": two thirds of the holdings in one kind,
/// as the FII sites classify.
pub fn kind(m: &FundMonth) -> &'static str {
    let total = m.buildings + m.paper + m.funds;
    let share = |x: f64| if total > 0.0 { x / total } else { 0.0 };
    if share(m.buildings) >= 2.0 / 3.0 {
        "brick"
    } else if share(m.paper) >= 2.0 / 3.0 {
        "paper"
    } else if share(m.funds) >= 2.0 / 3.0 {
        "fund_of_funds"
    } else {
        "hybrid"
    }
}

/// z of the latest value against the series itself (> 0 = above normal); quantfolio's
/// `zscore_latest`. Needs `MIN_MONTHS` points.
fn z_latest(x: &[f64]) -> f64 {
    if x.len() < MIN_MONTHS {
        return f64::NAN;
    }
    let n = x.len() as f64;
    let mean = x.iter().sum::<f64>() / n;
    let sd = (x.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n).sqrt();
    if sd == 0.0 {
        0.0
    } else {
        (x[x.len() - 1] - mean) / sd
    }
}

/// Vacancy of a fund that owns buildings. Paper funds' buildings are repossessed collateral.
fn vacancy(f: &Fund, paid: &[f64]) -> f64 {
    let Some(v) = f.vacancy else { return f64::NAN };
    let kind = f.months.last().map_or("paper", kind);
    if kind != "brick" && kind != "hybrid" {
        return f64::NAN;
    }
    // shortcut: some shopping funds file their occupancy in the vacancy field (0.97); a
    // fund 80%+ empty that still pays out is read as occupancy. Drop it once the CVM checks.
    if v > 0.8 && !paid.is_empty() {
        1.0 - v
    } else {
        v
    }
}

fn metrics(
    f: &Fund,
    points: &[PricePoint],
    traded: f64,
    real_rate: Option<f64>,
) -> BTreeMap<&'static str, f64> {
    let price = points.last().map_or(f64::NAN, |p| p.close);
    let last = f.months.last().expect("checked by the caller");
    let start = last.month - chrono::Months::new(11);
    let year: Vec<&FundMonth> = f.months.iter().filter(|m| m.month >= start).collect();
    let g = |x: Option<f64>| x.unwrap_or(f64::NAN);

    // Paid per share each month: what was payable at the month's end or, for funds that
    // pay before it, the reported yield on the NAV. Zero or negative means not reported.
    let positive = |x: Option<f64>| x.filter(|p| p.is_finite() && *p > 0.0);
    let payout = |m: &FundMonth| {
        positive(m.payable.zip(m.shares).map(|(p, s)| p / s))
            .or_else(|| positive(m.dividend_yield.zip(m.nav_per_share).map(|(d, n)| d * n)))
    };
    let paid: Vec<f64> = year.iter().filter_map(|m| payout(m)).collect();
    // Each month's payout on that month's closing price (the sampled day in the month).
    let monthly_yield: Vec<f64> = year
        .iter()
        .filter_map(|m| {
            let close = points
                .iter()
                .rfind(|p| p.date >= m.month && p.date < m.month + chrono::Months::new(1))?
                .close;
            Some(payout(m)? / close).filter(|y| y.is_finite())
        })
        .collect();
    let n = paid.len() as f64;
    let mean = paid.iter().sum::<f64>() / n;
    let (dividend_yield, payout_stability) = if paid.len() >= MIN_MONTHS && mean > 0.0 {
        let sd = (paid.iter().map(|p| (p - mean).powi(2)).sum::<f64>() / n).sqrt();
        (mean * 12.0 / price, 1.0 - sd / mean)
    } else {
        (f64::NAN, f64::NAN)
    };
    let nav: Vec<f64> = year.iter().filter_map(|m| m.nav_return).collect();
    let nav_change = if nav.len() >= MIN_MONTHS {
        let growth: f64 = nav.iter().map(|r| 1.0 + r).product();
        growth.powf(12.0 / nav.len() as f64) - 1.0
    } else {
        f64::NAN
    };
    let fees: Vec<f64> = year.iter().filter_map(|m| m.admin_fee).collect();
    let admin_fee = if fees.is_empty() {
        f64::NAN
    } else {
        fees.iter().sum::<f64>() / fees.len() as f64 * 12.0
    };
    let assets = g(last.assets);
    BTreeMap::from([
        ("price_to_nav", price / g(last.nav_per_share)),
        ("dividend_yield", dividend_yield),
        ("dy_vs_history", z_latest(&monthly_yield)),
        // Without the NTN-B rate the spread is the yield itself: the same order in a group.
        ("yield_spread", dividend_yield - real_rate.unwrap_or(0.0)),
        ("vacancy", vacancy(f, &paid)),
        ("payout_stability", payout_stability),
        ("nav_change", nav_change),
        ("traded", traded),
        ("holders", g(last.holders)),
        (
            "leverage",
            if assets > 0.0 {
                g(last.liabilities) / assets
            } else {
                f64::NAN
            },
        ),
        ("admin_fee", admin_fee),
    ])
}

/// The scored list of listed funds that trade enough, best first. `real_rate` is the
/// NTN-B's real yield (0.07 = 7% a year), what a fund's yield is compared with.
pub fn screen_fiis(
    funds: &[Fund],
    prices: &BTreeMap<String, Vec<PricePoint>>,
    real_rate: Option<f64>,
) -> Vec<Row> {
    // Two registrations can share a ticker (a fund and its class after CVM 175): keep the
    // one with more holders.
    let mut by_ticker: BTreeMap<&str, &Fund> = BTreeMap::new();
    let holders = |f: &Fund| f.months.last().and_then(|m| m.holders).unwrap_or(0.0);
    for f in funds.iter().filter(|f| !f.months.is_empty()) {
        let keep = by_ticker
            .get(f.ticker.as_str())
            .is_none_or(|o| holders(f) > holders(o));
        if keep {
            by_ticker.insert(&f.ticker, f);
        }
    }
    let mut entries = Vec::new();
    for f in by_ticker.into_values() {
        let Some(points) = prices.get(&f.ticker) else {
            continue;
        };
        let Some(last_price) = points.last().copied() else {
            continue;
        };
        let traded = points.iter().map(|p| p.traded).sum::<f64>() / points.len() as f64;
        let last = f.months.last().expect("filtered above");
        let market_cap = last_price.close * last.shares.unwrap_or(f64::NAN);
        if traded < MIN_TRADED || market_cap.is_nan() || market_cap <= 0.0 {
            continue;
        }
        let raw = metrics(f, points, traded, real_rate);
        // Quantfólio's FII red flags.
        let mut flags = Vec::new();
        for (key, fired, severity) in [
            ("high_vacancy", raw["vacancy"] > 0.15, Severity::Penalty),
            ("high_leverage", raw["leverage"] > 0.40, Severity::Penalty),
            ("dy_trap", raw["dy_vs_history"] > 2.5, Severity::Warning),
        ] {
            if fired {
                flags.push(Flag { key, severity });
            }
        }
        entries.push(Entry {
            cnpj: f.cnpj.clone(),
            name: f.name.clone(),
            sector: kind(last).into(),
            ticker: f.ticker.clone(),
            tickers: vec![f.ticker.clone()],
            last: last_price,
            market_cap,
            traded_avg: traded,
            period_end: last.month + chrono::Months::new(1) - chrono::Days::new(1),
            received: last.received,
            raw,
            flags,
        });
    }
    rank(entries, FACTORS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fund(i: usize, kind: &str, paid: f64, liabilities: f64) -> Fund {
        let months = (0..12)
            .map(|m| FundMonth {
                month: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap() + chrono::Months::new(m),
                received: NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(),
                nav_per_share: Some(100.0),
                shares: Some(1_000_000.0),
                holders: Some(10_000.0),
                assets: Some(100_000_000.0),
                liabilities: Some(liabilities),
                // `paid` per share a month, a bit more every other month.
                payable: Some((paid + (m % 2) as f64 * 0.1) * 1_000_000.0),
                dividend_yield: None,
                nav_return: Some(0.001),
                admin_fee: Some(0.001),
                buildings: if kind == "brick" { 90.0 } else { 10.0 },
                paper: if kind == "paper" { 90.0 } else { 10.0 },
                funds: 0.0,
            })
            .collect();
        Fund {
            cnpj: format!("{i:014}"),
            name: format!("Fund {i}"),
            ticker: format!("FD{i:02}11"),
            months,
            vacancy: None,
        }
    }

    fn prices(funds: &[Fund], close: f64) -> BTreeMap<String, Vec<PricePoint>> {
        funds
            .iter()
            .map(|f| {
                let p = PricePoint {
                    date: NaiveDate::from_ymd_opt(2026, 12, 11).unwrap(),
                    close,
                    traded: 2_000_000.0,
                };
                (f.ticker.clone(), vec![p])
            })
            .collect()
    }

    #[test]
    fn a_yield_far_above_its_own_history_stands_out() {
        let mut x = vec![0.01; 9];
        x.push(0.03);
        // Mean 0.012, standard deviation 0.006: the last month is 3 deviations up.
        assert!((z_latest(&x) - 3.0).abs() < 1e-9);
        assert!(z_latest(&x[..5]).is_nan(), "too few months");
        assert_eq!(z_latest(&[0.01; 8]), 0.0);
    }

    #[test]
    fn kind_follows_two_thirds_of_the_holdings() {
        let m = |b, p, f| FundMonth {
            buildings: b,
            paper: p,
            funds: f,
            ..FundMonth::default()
        };
        assert_eq!(kind(&m(90.0, 10.0, 0.0)), "brick");
        assert_eq!(kind(&m(0.0, 85.0, 15.0)), "paper");
        assert_eq!(kind(&m(0.0, 20.0, 80.0)), "fund_of_funds");
        assert_eq!(kind(&m(50.0, 50.0, 0.0)), "hybrid");
        assert_eq!(kind(&m(0.0, 0.0, 0.0)), "hybrid");
    }

    #[test]
    fn yield_comes_from_the_payouts_and_leverage_costs_a_point() {
        let mut funds: Vec<Fund> = (0..6)
            .map(|i| fund(i, "brick", 0.7 + 0.02 * i as f64, 5e6))
            .collect();
        funds[0] = fund(0, "brick", 1.2, 5e6); // pays the most
        funds[5] = fund(5, "brick", 0.8, 5e7); // half its assets owed
        // Pays before the month closes: nothing payable, so the reported yield is used.
        for m in &mut funds[1].months {
            m.payable = Some(0.0);
            m.dividend_yield = Some(0.0072);
        }
        funds[2].vacancy = Some(0.2);
        funds[3].vacancy = Some(0.97); // occupancy filed as vacancy
        let rows = screen_fiis(&funds, &prices(&funds, 90.0), Some(0.06));
        assert_eq!(rows.len(), 6);
        let row = |t: &str| rows.iter().find(|r| r.ticker == t).unwrap();
        let metric = |t: &str, k: &str| {
            row(t)
                .metrics
                .iter()
                .find(|m| m.key == k)
                .unwrap()
                .value
                .unwrap()
        };
        // 1.2 and 1.3 alternating: 1.25 a month, 15 a year on a price of 90.
        // The spread over a 6% NTN-B.
        assert!((metric("FD0011", "yield_spread") - (15.0 / 90.0 - 0.06)).abs() < 1e-9);
        assert!((metric("FD0011", "price_to_nav") - 0.9).abs() < 1e-9);
        assert!((metric("FD0111", "yield_spread") - (0.72 * 12.0 / 90.0 - 0.06)).abs() < 1e-9);
        assert!((metric("FD0511", "leverage") - 0.5).abs() < 1e-9);
        assert_eq!(rows[0].ticker, "FD0011");
        assert_eq!(rows[0].sector, "brick");
        assert_eq!(row("FD0511").flags[0].key, "high_leverage");
        assert!(row("FD0111").flags.is_empty());
        assert_eq!(row("FD0211").flags[0].key, "high_vacancy");
        assert!((metric("FD0211", "vacancy") - 0.2).abs() < 1e-9);
        assert!((metric("FD0311", "vacancy") - 0.03).abs() < 1e-9);
        assert!(rows.iter().all(|r| r.magic_rank.is_none()));
    }

    #[test]
    fn thin_trading_and_a_shared_ticker_are_handled() {
        let mut funds: Vec<Fund> = (0..3).map(|i| fund(i, "paper", 0.9, 0.0)).collect();
        let mut twin = fund(9, "paper", 0.9, 0.0);
        twin.ticker = funds[0].ticker.clone();
        twin.months.last_mut().unwrap().holders = Some(50_000.0); // more holders: it wins
        funds.push(twin);
        let mut p = prices(&funds, 95.0);
        p.get_mut("FD0211").unwrap()[0].traded = 10_000.0;
        funds[1].vacancy = Some(0.5); // collateral it took back: not a paper fund's vacancy
        let rows = screen_fiis(&funds, &p, None);
        let tickers: Vec<&str> = rows.iter().map(|r| r.ticker.as_str()).collect();
        assert_eq!(tickers.len(), 2, "{tickers:?}");
        assert!(!tickers.contains(&"FD0211"));
        assert!(rows.iter().any(|r| r.name == "Fund 9"));
        let paper = rows.iter().find(|r| r.ticker == "FD0111").unwrap();
        assert!(
            paper
                .metrics
                .iter()
                .any(|m| m.key == "vacancy" && m.value.is_none())
        );
    }
}
