//! Stock screener for Brazilian companies: quality, value, risk, momentum, growth and low
//! volatility, each explained. Ported from Quantfólio (MIT, same author): robust z-scores
//! (median and MAD) within each sector, factor weights from published evidence, and red
//! flags that override the score. It describes the numbers; it doesn't recommend anything.
//!
//! Ratios here are statistics, so they use `f64`; money elsewhere in Jabuti stays decimal.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// Annual line items as the company reported them (BRL). `None` = not reported.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Financials {
    pub revenue: Option<f64>,
    pub gross_profit: Option<f64>,
    pub ebit: Option<f64>,
    pub net_income: Option<f64>,
    pub total_assets: Option<f64>,
    pub current_assets: Option<f64>,
    pub current_liabilities: Option<f64>,
    pub cash: Option<f64>,
    pub book_equity: Option<f64>,
    pub retained_earnings: Option<f64>,
    /// Gross debt: loans and financing, current plus non-current.
    pub total_debt: Option<f64>,
    pub long_term_debt: Option<f64>,
    pub cfo: Option<f64>,
    /// Positive: what was spent on fixed and intangible assets.
    pub capex: Option<f64>,
    pub dep_amort: Option<f64>,
    /// Positive: dividends and interest on equity paid.
    pub dividends_paid: Option<f64>,
    /// Shares outstanding (treasury shares excluded).
    pub shares: Option<f64>,
}

/// One company's latest annual filing (DFP), with the year before it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Filing {
    pub period_end: NaiveDate,
    /// When the CVM received it: what was known from that day on.
    pub received: NaiveDate,
    pub current: Financials,
    pub prior: Financials,
    /// Shares outstanding per class, to value each class at its own price.
    pub shares_on: f64,
    pub shares_pn: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareKind {
    On,
    Pn,
    Unit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    pub code: String,
    pub kind: ShareKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Company {
    /// CNPJ digits: the key the CVM files share.
    pub cnpj: String,
    pub name: String,
    pub sector: String,
    pub listings: Vec<Listing>,
    pub filing: Option<Filing>,
}

/// A close on one of the sampled days (the latest and the 12 month-ends before it).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PricePoint {
    pub date: NaiveDate,
    pub close: f64,
    /// Value traded that day (BRL).
    pub traded: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    Higher,
    Lower,
}

struct FactorSpec {
    key: &'static str,
    weight: f64,
    metrics: &'static [(&'static str, Direction)],
}

use Direction::{Higher, Lower};

/// Quantfólio's equity weights (they sum to 1), limited to what the CVM filings and B3
/// prices can measure.
const FACTORS: &[FactorSpec] = &[
    FactorSpec {
        key: "quality",
        weight: 0.25,
        metrics: &[
            ("roic", Higher),
            ("piotroski_f", Higher),
            ("accruals", Lower),
            ("gross_margin", Higher),
        ],
    },
    FactorSpec {
        key: "value",
        weight: 0.25,
        metrics: &[
            ("ev_ebit", Lower),
            ("fcf_yield", Higher),
            ("price_to_book", Lower),
            ("dividend_yield", Higher),
        ],
    },
    FactorSpec {
        key: "risk",
        weight: 0.20,
        metrics: &[("altman_z", Higher), ("net_debt_ebitda", Lower)],
    },
    FactorSpec {
        key: "momentum",
        weight: 0.12,
        metrics: &[("momentum_12_1", Higher), ("dist_above_10m_avg", Higher)],
    },
    FactorSpec {
        key: "growth",
        weight: 0.08,
        metrics: &[("revenue_growth", Higher), ("earnings_growth", Higher)],
    },
    FactorSpec {
        key: "low_risk",
        weight: 0.10,
        metrics: &[("volatility", Lower)],
    },
];

const TAX_RATE: f64 = 0.34;
const WINSOR: (f64, f64) = (0.01, 0.99);
const MIN_PEERS: usize = 5;
const Z_CLIP: f64 = 3.0;
const MAD_TO_STD: f64 = 1.4826;
/// Average value traded per sampled day below which a stock is left out (BRL).
pub const MIN_TRADED: f64 = 1_000_000.0;
/// Score points taken per penalty flag (composite units, as in Quantfólio).
const PENALTY: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Sent to the bottom of the list.
    Veto,
    Penalty,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Flag {
    pub key: &'static str,
    pub severity: Severity,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MetricScore {
    pub key: &'static str,
    pub factor: &'static str,
    /// The raw number (a ratio; momentum and growth as fractions, e.g. 0.12 = 12%).
    pub value: Option<f64>,
    /// Oriented so higher is better; `None` when there was no data (counted as average).
    pub z: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FactorScore {
    pub key: &'static str,
    pub weight: f64,
    pub z: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    pub cnpj: String,
    pub name: String,
    pub sector: String,
    /// The most traded of the company's codes.
    pub ticker: String,
    pub tickers: Vec<String>,
    pub price: f64,
    pub price_date: NaiveDate,
    pub market_cap: f64,
    pub traded_avg: f64,
    pub period_end: NaiveDate,
    pub received: NaiveDate,
    pub score: f64,
    /// 1 = best.
    pub rank: usize,
    /// 0-100: share of the list this company scores above.
    pub percentile: f64,
    pub factors: Vec<FactorScore>,
    pub metrics: Vec<MetricScore>,
    pub flags: Vec<Flag>,
}

fn g(x: Option<f64>) -> f64 {
    x.unwrap_or(f64::NAN)
}

fn div(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() || b == 0.0 {
        f64::NAN
    } else {
        a / b
    }
}

/// Like `div`, for multiples a non-positive denominator would turn upside down.
fn div_pos(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() || b <= 0.0 {
        f64::NAN
    } else {
        a / b
    }
}

/// Piotroski F-Score (0-9). A test without data doesn't score.
pub fn piotroski(c: &Financials, p: &Financials) -> u8 {
    let roa = div(g(c.net_income), g(c.total_assets));
    let roa_prev = div(g(p.net_income), g(p.total_assets));
    let lev = div(g(c.long_term_debt), g(c.total_assets));
    let lev_prev = div(g(p.long_term_debt), g(p.total_assets));
    let cr = div(g(c.current_assets), g(c.current_liabilities));
    let cr_prev = div(g(p.current_assets), g(p.current_liabilities));
    let gm = div(g(c.gross_profit), g(c.revenue));
    let gm_prev = div(g(p.gross_profit), g(p.revenue));
    let turn = div(g(c.revenue), g(c.total_assets));
    let turn_prev = div(g(p.revenue), g(p.total_assets));
    let shares = (g(c.shares), g(p.shares));
    [
        roa > 0.0,
        g(c.cfo) > 0.0,
        roa > roa_prev,
        g(c.cfo) > g(c.net_income),
        lev < lev_prev,
        cr > cr_prev,
        !shares.0.is_nan() && !shares.1.is_nan() && shares.0 <= shares.1,
        gm > gm_prev,
        turn > turn_prev,
    ]
    .iter()
    .filter(|&&t| t)
    .count() as u8
}

/// Altman Z'' for emerging markets: safe above 2.6, distress below 1.1.
pub fn altman_z(f: &Financials) -> f64 {
    let ta = g(f.total_assets);
    let liabilities = ta - g(f.book_equity);
    6.56 * div(g(f.current_assets) - g(f.current_liabilities), ta)
        + 3.26 * div(g(f.retained_earnings), ta)
        + 6.72 * div(g(f.ebit), ta)
        + 1.05 * div(g(f.book_equity), liabilities)
}

fn growth(now: f64, before: f64) -> f64 {
    div(now - before, before.abs())
}

/// Month-end closes, oldest first, with probable splits left out: COTAHIST prices aren't
/// adjusted.
// shortcut: a month that jumps above +80% or below -45% is taken as a split or reverse
// split and drops the stock's momentum and volatility to "no data"; use B3's corporate
// actions if real moves that big get lost.
fn clean(prices: &[PricePoint]) -> Option<Vec<f64>> {
    let closes: Vec<f64> = prices.iter().map(|p| p.close).collect();
    let jumpy = closes
        .windows(2)
        .any(|w| w[0] <= 0.0 || !(0.55..=1.8).contains(&(w[1] / w[0])));
    (!jumpy).then_some(closes)
}

/// The raw metrics of one company at `price` (per class) and its sampled closes.
fn metrics(f: &Filing, market_cap: f64, closes: Option<&[f64]>) -> BTreeMap<&'static str, f64> {
    let (c, p) = (&f.current, &f.prior);
    let debt = g(c.total_debt);
    let ev = market_cap + debt - g(c.cash);
    let ebitda = g(c.ebit) + g(c.dep_amort);
    let invested = g(c.book_equity) + debt - g(c.cash);
    let mut m = BTreeMap::from([
        ("roic", div_pos(g(c.ebit) * (1.0 - TAX_RATE), invested)),
        ("piotroski_f", f64::from(piotroski(c, p))),
        (
            "accruals",
            div(g(c.net_income) - g(c.cfo), g(c.total_assets)),
        ),
        ("gross_margin", div(g(c.gross_profit), g(c.revenue))),
        ("ev_ebit", div_pos(ev, g(c.ebit))),
        ("fcf_yield", div(g(c.cfo) - g(c.capex), market_cap)),
        ("price_to_book", div_pos(market_cap, g(c.book_equity))),
        ("dividend_yield", div(g(c.dividends_paid), market_cap)),
        ("altman_z", altman_z(c)),
        ("net_debt_ebitda", div_pos(debt - g(c.cash), ebitda)),
        ("revenue_growth", growth(g(c.revenue), g(p.revenue))),
        ("earnings_growth", growth(g(c.net_income), g(p.net_income))),
    ]);
    let (mut momentum, mut above, mut vol) = (f64::NAN, f64::NAN, f64::NAN);
    if let Some(cl) = closes.filter(|c| c.len() >= 13) {
        let n = cl.len();
        momentum = cl[n - 2] / cl[n - 13] - 1.0;
        let avg = cl[n - 10..].iter().sum::<f64>() / 10.0;
        above = cl[n - 1] / avg - 1.0;
        let r: Vec<f64> = cl[n - 13..].windows(2).map(|w| w[1] / w[0] - 1.0).collect();
        let mean = r.iter().sum::<f64>() / r.len() as f64;
        let var = r.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (r.len() - 1) as f64;
        vol = var.sqrt() * 12f64.sqrt();
    }
    m.insert("momentum_12_1", momentum);
    m.insert("dist_above_10m_avg", above);
    m.insert("volatility", vol);
    m
}

/// numpy's default (linear) quantile of sorted, finite values.
fn quantile(sorted: &[f64], q: f64) -> f64 {
    let pos = q * (sorted.len() - 1) as f64;
    let (lo, hi) = (pos.floor() as usize, pos.ceil() as usize);
    sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo as f64)
}

fn median(sorted: &[f64]) -> f64 {
    quantile(sorted, 0.5)
}

/// `(x - median) / (1.4826 * MAD)`, after winsorizing when asked. NaN stays NaN; no
/// spread gives 0.
pub fn robust_z(x: &[f64], winsor: Option<(f64, f64)>) -> Vec<f64> {
    let mut finite: Vec<f64> = x.iter().copied().filter(|v| !v.is_nan()).collect();
    if finite.is_empty() {
        return vec![f64::NAN; x.len()];
    }
    finite.sort_by(f64::total_cmp);
    let (lo, hi) = winsor.map_or((f64::NEG_INFINITY, f64::INFINITY), |(a, b)| {
        (quantile(&finite, a), quantile(&finite, b))
    });
    let clipped: Vec<f64> = x
        .iter()
        .map(|v| if v.is_nan() { *v } else { v.clamp(lo, hi) })
        .collect();
    let mut kept: Vec<f64> = clipped.iter().copied().filter(|v| !v.is_nan()).collect();
    kept.sort_by(f64::total_cmp);
    let center = median(&kept);
    let mut dev: Vec<f64> = kept.iter().map(|v| (v - center).abs()).collect();
    dev.sort_by(f64::total_cmp);
    let scale = MAD_TO_STD * median(&dev);
    clipped
        .iter()
        .map(|v| match () {
            _ if v.is_nan() => f64::NAN,
            _ if scale > 0.0 => (v - center) / scale,
            _ => 0.0,
        })
        .collect()
}

/// z within each sector, or against everyone when a sector has fewer than `MIN_PEERS`.
fn grouped_z(values: &[f64], groups: &[&str]) -> Vec<f64> {
    let mut z = vec![f64::NAN; values.len()];
    let mut sectors: Vec<&str> = groups.to_vec();
    sectors.sort_unstable();
    sectors.dedup();
    for s in sectors {
        let idx: Vec<usize> = (0..values.len()).filter(|&i| groups[i] == s).collect();
        let sub: Vec<f64> = idx.iter().map(|&i| values[i]).collect();
        if sub.iter().filter(|v| !v.is_nan()).count() >= MIN_PEERS {
            for (k, v) in robust_z(&sub, Some(WINSOR)).into_iter().enumerate() {
                z[idx[k]] = v;
            }
        }
    }
    let all = robust_z(values, Some(WINSOR));
    for i in 0..values.len() {
        if z[i].is_nan() && !values[i].is_nan() {
            z[i] = all[i];
        }
    }
    z
}

/// Average-tie ranks from 1 (smallest) to n.
fn ascending_ranks(x: &[f64]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..x.len()).collect();
    order.sort_by(|&a, &b| x[a].total_cmp(&x[b]));
    let mut ranks = vec![0.0; x.len()];
    let mut i = 0;
    while i < order.len() {
        let mut j = i;
        while j + 1 < order.len() && x[order[j + 1]] == x[order[i]] {
            j += 1;
        }
        for &k in &order[i..=j] {
            ranks[k] = (i + j) as f64 / 2.0 + 1.0;
        }
        i = j + 1;
    }
    ranks
}

/// Scores every liquid company that has a filing and prices. `prices` maps a code to its
/// sampled closes, oldest first.
pub fn screen(companies: &[Company], prices: &BTreeMap<String, Vec<PricePoint>>) -> Vec<Row> {
    struct Candidate<'a> {
        company: &'a Company,
        filing: &'a Filing,
        ticker: String,
        last: PricePoint,
        market_cap: f64,
        traded_avg: f64,
        raw: BTreeMap<&'static str, f64>,
    }
    let latest = |code: &str| prices.get(code).and_then(|p| p.last().copied());
    let traded = |code: &str| {
        prices.get(code).map_or(0.0, |p| {
            p.iter().map(|x| x.traded).sum::<f64>() / p.len().max(1) as f64
        })
    };
    let mut list: Vec<Candidate> = Vec::new();
    for company in companies {
        let Some(filing) = &company.filing else {
            continue;
        };
        let codes: Vec<&Listing> = company
            .listings
            .iter()
            .filter(|l| latest(&l.code).is_some())
            .collect();
        let Some(top) = codes
            .iter()
            .max_by(|a, b| traded(&a.code).total_cmp(&traded(&b.code)))
        else {
            continue;
        };
        let traded_avg: f64 = codes.iter().map(|l| traded(&l.code)).sum();
        if traded_avg < MIN_TRADED {
            continue;
        }
        let class_price = |kind: ShareKind| {
            codes
                .iter()
                .filter(|l| l.kind == kind)
                .max_by(|a, b| traded(&a.code).total_cmp(&traded(&b.code)))
                .and_then(|l| latest(&l.code))
                .map(|p| p.close)
        };
        let (on, pn) = (class_price(ShareKind::On), class_price(ShareKind::Pn));
        // A class with no traded code is valued at the other class's price.
        let mut market_cap = filing.shares_on * on.or(pn).unwrap_or(f64::NAN)
            + filing.shares_pn * pn.or(on).unwrap_or(f64::NAN);
        // shortcut: the CVM's share counts come in units from some companies and in
        // thousands from others (Vale, Itaú), with no column saying which. A price-to-book
        // under 0.02 only happens in thousands; a company with negative equity in
        // thousands stays wrong. Use the FRE's capital table if that bites.
        if g(filing.current.book_equity) > 0.0 && market_cap < 0.02 * g(filing.current.book_equity)
        {
            market_cap *= 1000.0;
        }
        if market_cap.is_nan() || market_cap <= 0.0 {
            continue;
        }
        let last = latest(&top.code).expect("filtered above");
        let closes = prices.get(&top.code).and_then(|p| clean(p));
        list.push(Candidate {
            company,
            filing,
            ticker: top.code.clone(),
            last,
            market_cap,
            traded_avg,
            raw: metrics(filing, market_cap, closes.as_deref()),
        });
    }

    let groups: Vec<&str> = list.iter().map(|c| c.company.sector.as_str()).collect();
    let mut metric_z: BTreeMap<&str, Vec<Option<f64>>> = BTreeMap::new();
    for spec in FACTORS {
        for &(key, dir) in spec.metrics {
            let values: Vec<f64> = list.iter().map(|c| c.raw[key]).collect();
            let z = grouped_z(&values, &groups)
                .into_iter()
                .map(|z| {
                    let z = if dir == Lower { -z } else { z };
                    (!z.is_nan()).then(|| z.clamp(-Z_CLIP, Z_CLIP))
                })
                .collect();
            metric_z.insert(key, z);
        }
    }
    let mut factor_z: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    for spec in FACTORS {
        let mean: Vec<f64> = (0..list.len())
            .map(|i| {
                let zs: Vec<f64> = spec
                    .metrics
                    .iter()
                    .map(|(k, _)| metric_z[k][i].unwrap_or(0.0))
                    .collect();
                zs.iter().sum::<f64>() / zs.len() as f64
            })
            .collect();
        let z = robust_z(&mean, None)
            .into_iter()
            .map(|z| {
                if z.is_nan() {
                    0.0
                } else {
                    z.clamp(-Z_CLIP, Z_CLIP)
                }
            })
            .collect();
        factor_z.insert(spec.key, z);
    }
    let mut score: Vec<f64> = (0..list.len())
        .map(|i| FACTORS.iter().map(|f| f.weight * factor_z[f.key][i]).sum())
        .collect();

    let flags: Vec<Vec<Flag>> = list
        .iter()
        .map(|c| {
            let mut out = Vec::new();
            if c.raw["altman_z"] < 1.1 {
                out.push(Flag {
                    key: "distress",
                    severity: Severity::Veto,
                });
            }
            if c.raw["net_debt_ebitda"] > 4.0 {
                out.push(Flag {
                    key: "over_leverage",
                    severity: Severity::Penalty,
                });
            }
            out
        })
        .collect();
    let floor = score.iter().copied().fold(f64::INFINITY, f64::min) - 1.0;
    for (s, f) in score.iter_mut().zip(&flags) {
        if f.iter().any(|f| f.severity == Severity::Veto) {
            *s = floor;
        } else {
            *s -= PENALTY * f.len() as f64;
        }
    }

    let asc = ascending_ranks(&score);
    let n = list.len();
    let mut rows: Vec<Row> = list
        .into_iter()
        .zip(flags)
        .enumerate()
        .map(|(i, (c, flags))| Row {
            cnpj: c.company.cnpj.clone(),
            name: c.company.name.clone(),
            sector: c.company.sector.clone(),
            ticker: c.ticker,
            tickers: c.company.listings.iter().map(|l| l.code.clone()).collect(),
            price: c.last.close,
            price_date: c.last.date,
            market_cap: c.market_cap,
            traded_avg: c.traded_avg,
            period_end: c.filing.period_end,
            received: c.filing.received,
            score: score[i],
            rank: 1 + score.iter().filter(|&&s| s > score[i]).count(),
            percentile: asc[i] / n as f64 * 100.0,
            factors: FACTORS
                .iter()
                .map(|f| FactorScore {
                    key: f.key,
                    weight: f.weight,
                    z: factor_z[f.key][i],
                })
                .collect(),
            metrics: FACTORS
                .iter()
                .flat_map(|f| f.metrics.iter().map(move |(k, _)| (f.key, *k)))
                .map(|(factor, key)| MetricScore {
                    key,
                    factor,
                    value: Some(c.raw[key]).filter(|v| v.is_finite()),
                    z: metric_z[key][i],
                })
                .collect(),
            flags,
        })
        .collect();
    rows.sort_by_key(|r| r.rank);
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn robust_z_matches_quantfolio() {
        // Reference from quantfolio.factors.normalize.robust_zscore(x, (0.01, 0.99)).
        let z = robust_z(&[1.0, 2.0, 3.0, 4.0, 100.0, f64::NAN], Some(WINSOR));
        let want = [
            -1.3220018885741265,
            -0.6744907594765952,
            0.0,
            0.6744907594765952,
            62.83555915283961,
        ];
        for (a, b) in z.iter().zip(want) {
            assert!(close(*a, b), "{a} vs {b}");
        }
        assert!(z[5].is_nan());
        assert_eq!(robust_z(&[2.0, 2.0, 2.0], None), [0.0, 0.0, 0.0]);
    }

    fn fin(pairs: &[(&str, f64)]) -> Financials {
        let mut f = Financials::default();
        for &(k, v) in pairs {
            let slot = match k {
                "net_income" => &mut f.net_income,
                "total_assets" => &mut f.total_assets,
                "cfo" => &mut f.cfo,
                "long_term_debt" => &mut f.long_term_debt,
                "current_assets" => &mut f.current_assets,
                "current_liabilities" => &mut f.current_liabilities,
                "shares" => &mut f.shares,
                "gross_profit" => &mut f.gross_profit,
                "revenue" => &mut f.revenue,
                "retained_earnings" => &mut f.retained_earnings,
                "ebit" => &mut f.ebit,
                "book_equity" => &mut f.book_equity,
                _ => unreachable!("{k}"),
            };
            *slot = Some(v);
        }
        f
    }

    #[test]
    fn piotroski_and_altman_match_quantfolio() {
        let cur = fin(&[
            ("net_income", 10.0),
            ("total_assets", 100.0),
            ("cfo", 15.0),
            ("long_term_debt", 20.0),
            ("current_assets", 50.0),
            ("current_liabilities", 25.0),
            ("shares", 10.0),
            ("gross_profit", 40.0),
            ("revenue", 80.0),
        ]);
        let pri = fin(&[
            ("net_income", 5.0),
            ("total_assets", 100.0),
            ("long_term_debt", 30.0),
            ("current_assets", 40.0),
            ("current_liabilities", 25.0),
            ("shares", 10.0),
            ("gross_profit", 30.0),
            ("revenue", 70.0),
        ]);
        assert_eq!(piotroski(&cur, &pri), 9);
        assert_eq!(
            piotroski(&Financials::default(), &pri),
            0,
            "no data, no points"
        );
        let z = altman_z(&fin(&[
            ("total_assets", 100.0),
            ("current_assets", 50.0),
            ("current_liabilities", 25.0),
            ("retained_earnings", 10.0),
            ("ebit", 12.0),
            ("book_equity", 40.0),
        ]));
        assert!(close(z, 3.4723999999999995), "{z}");
    }

    fn company(i: usize, sector: &str, ebit: f64, equity: f64) -> Company {
        let f = Financials {
            revenue: Some(1000.0),
            gross_profit: Some(400.0),
            ebit: Some(ebit),
            net_income: Some(ebit * 0.6),
            total_assets: Some(2000.0),
            current_assets: Some(800.0),
            current_liabilities: Some(400.0),
            cash: Some(100.0),
            book_equity: Some(equity),
            retained_earnings: Some(300.0),
            total_debt: Some(500.0),
            cfo: Some(ebit * 0.8),
            capex: Some(50.0),
            dep_amort: Some(40.0),
            dividends_paid: Some(30.0),
            shares: Some(100.0),
            ..Default::default()
        };
        Company {
            cnpj: format!("{i:014}"),
            name: format!("Company {i}"),
            sector: sector.into(),
            listings: vec![Listing {
                code: format!("CO{i}3"),
                kind: ShareKind::On,
            }],
            filing: Some(Filing {
                period_end: NaiveDate::from_ymd_opt(2025, 12, 31).unwrap(),
                received: NaiveDate::from_ymd_opt(2026, 3, 1).unwrap(),
                prior: f.clone(),
                current: f,
                shares_on: 100.0,
                shares_pn: 0.0,
            }),
        }
    }

    fn months(close: f64) -> Vec<PricePoint> {
        (0..13)
            .map(|m| PricePoint {
                date: NaiveDate::from_ymd_opt(2025, 12, 1).unwrap() + chrono::Months::new(m),
                close: close * (1.0 + m as f64 * 0.01),
                traded: 5_000_000.0,
            })
            .collect()
    }

    #[test]
    fn better_numbers_rank_higher_and_red_flags_override() {
        let mut companies: Vec<Company> = (0..6)
            .map(|i| company(i, "Energia", 100.0 + i as f64 * 40.0, 1000.0))
            .collect();
        // Distress: negative working capital and losses push Altman Z'' below 1.1.
        let mut sick = company(9, "Energia", -300.0, 50.0);
        let f = &mut sick.filing.as_mut().unwrap().current;
        f.current_assets = Some(100.0);
        f.current_liabilities = Some(900.0);
        f.retained_earnings = Some(-800.0);
        companies.push(sick);
        let mut illiquid = company(10, "Energia", 900.0, 1000.0);
        illiquid.listings[0].code = "ILQ3".into();
        companies.push(illiquid);

        let mut prices: BTreeMap<String, Vec<PricePoint>> = companies
            .iter()
            .map(|c| (c.listings[0].code.clone(), months(10.0)))
            .collect();
        for p in prices.get_mut("ILQ3").unwrap() {
            p.traded = 10_000.0;
        }

        let rows = screen(&companies, &prices);
        assert_eq!(rows.len(), 7, "the illiquid one is left out");
        assert_eq!(
            rows[0].ticker, "CO53",
            "highest EBIT on the same price wins"
        );
        let last = rows.last().unwrap();
        assert_eq!(last.ticker, "CO93");
        assert_eq!(last.flags[0].key, "distress");
        assert!(rows.windows(2).all(|w| w[0].rank <= w[1].rank));
        assert!(close(rows[0].percentile, 100.0));
        assert_eq!(rows[0].factors.len(), 6);
        let roic = rows[0].metrics.iter().find(|m| m.key == "roic").unwrap();
        assert!(roic.value.unwrap() > 0.0 && roic.z.is_some());
        assert!(
            close(rows[0].market_cap, 1000.0 * 1.12),
            "100 shares x last close"
        );
    }

    #[test]
    fn share_counts_in_thousands_are_scaled() {
        let mut companies: Vec<Company> = (0..6)
            .map(|i| company(i, "Energia", 100.0, 1000.0))
            .collect();
        // Reported as 0.1 thousand shares: 100 x 11.2 would be 1.12, a price-to-book of 0.001.
        companies[0].filing.as_mut().unwrap().shares_on = 0.1;
        let prices = companies
            .iter()
            .map(|c| (c.listings[0].code.clone(), months(10.0)))
            .collect();
        let rows = screen(&companies, &prices);
        let first = rows.iter().find(|r| r.ticker == "CO03").unwrap();
        assert!(close(first.market_cap, 1120.0), "{}", first.market_cap);
    }

    #[test]
    fn a_split_drops_momentum_instead_of_faking_a_crash() {
        let mut p = months(10.0);
        for x in &mut p[8..] {
            x.close /= 2.0;
        }
        assert!(clean(&p).is_none());
        assert!(clean(&months(10.0)).is_some());
    }
}
