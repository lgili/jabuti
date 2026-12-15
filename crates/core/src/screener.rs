//! Stock screener for Brazilian companies: quality, value, risk, momentum, growth and low
//! volatility, each explained. Ported from Quantfólio (MIT, same author): robust z-scores
//! (median and MAD) within each sector, factor weights from published evidence, and red
//! flags that override the score. It describes the numbers; it doesn't recommend anything.
//!
//! Ratios here are statistics, so they use `f64`; money elsewhere in Jabuti stays decimal.

use std::collections::{BTreeMap, HashMap};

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
    pub receivables: Option<f64>,
    /// Property, plant and equipment, net.
    pub ppe: Option<f64>,
    /// Selling, general and administrative expenses (positive).
    pub sga: Option<f64>,
    /// Financial expenses (positive).
    pub interest_expense: Option<f64>,
    /// Positive: spent buying back the company's own shares.
    pub buybacks: Option<f64>,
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

pub mod fii;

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
            ("interest_coverage", Higher),
        ],
    },
    FactorSpec {
        key: "value",
        weight: 0.25,
        metrics: &[
            ("ev_ebit", Lower),
            ("fcf_yield", Higher),
            ("price_to_book", Lower),
            ("shareholder_yield", Higher),
        ],
    },
    FactorSpec {
        key: "risk",
        weight: 0.20,
        metrics: &[
            ("altman_z", Higher),
            ("beneish_m", Lower),
            ("net_debt_ebitda", Lower),
        ],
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
/// Resamplings of the list behind each score's uncertainty band.
const BOOTSTRAP: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Sent to the bottom of the list.
    Veto,
    Penalty,
    /// Shown, but the score is left alone.
    Warning,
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
    /// The 10th-90th percentile of the score when the list is resampled.
    pub score_low: f64,
    pub score_high: f64,
    /// Even the low end of the band beats the median score: not a fluke of the sample.
    pub conviction: bool,
    /// 1 = best.
    pub rank: usize,
    /// Greenblatt's Magic Formula rank (earnings yield + return on capital), as a cross
    /// check; `None` without the numbers it needs.
    pub magic_rank: Option<usize>,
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

/// Beneish M-Score: above -1.78 the accounts look like those of companies caught
/// inflating earnings. Needs every component in both years.
pub fn beneish_m(c: &Financials, p: &Financials) -> f64 {
    let (sales_t, sales_p) = (g(c.revenue), g(p.revenue));
    let dsri = div(
        div(g(c.receivables), sales_t),
        div(g(p.receivables), sales_p),
    );
    let gmi = div(
        div(g(p.gross_profit), sales_p),
        div(g(c.gross_profit), sales_t),
    );
    let aq = |f: &Financials| 1.0 - div(g(f.current_assets) + g(f.ppe), g(f.total_assets));
    let aqi = div(aq(c), aq(p));
    let sgi = div(sales_t, sales_p);
    let dep = |f: &Financials| div(g(f.dep_amort), g(f.dep_amort) + g(f.ppe));
    let depi = div(dep(p), dep(c));
    let sgai = div(div(g(c.sga), sales_t), div(g(p.sga), sales_p));
    let lev = |f: &Financials| {
        div(
            g(f.current_liabilities) + g(f.long_term_debt),
            g(f.total_assets),
        )
    };
    let lvgi = div(lev(c), lev(p));
    let tata = div(g(c.net_income) - g(c.cfo), g(c.total_assets));
    -4.84 + 0.920 * dsri + 0.528 * gmi + 0.404 * aqi + 0.892 * sgi + 0.115 * depi - 0.172 * sgai
        + 4.679 * tata
        - 0.327 * lvgi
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
        ("interest_coverage", div(g(c.ebit), g(c.interest_expense))),
        // No line for dividends or buybacks means none paid, once either is reported.
        (
            "shareholder_yield",
            match (c.dividends_paid, c.buybacks) {
                (None, None) => f64::NAN,
                (d, b) => (d.unwrap_or(0.0) + b.unwrap_or(0.0)) / market_cap,
            },
        ),
        ("beneish_m", beneish_m(c, p)),
        ("earnings_yield", div(g(c.ebit), ev)),
        (
            "return_on_capital",
            div(
                g(c.ebit),
                g(c.current_assets) - g(c.current_liabilities) + g(c.ppe),
            ),
        ),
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

    let entries = list
        .into_iter()
        .map(|c| {
            let mut flags = Vec::new();
            if c.raw["altman_z"] < 1.1 {
                flags.push(Flag {
                    key: "distress",
                    severity: Severity::Veto,
                });
            }
            if c.raw["beneish_m"] > -1.78 {
                flags.push(Flag {
                    key: "manipulation",
                    severity: Severity::Penalty,
                });
            }
            if c.raw["net_debt_ebitda"] > 4.0 {
                flags.push(Flag {
                    key: "over_leverage",
                    severity: Severity::Penalty,
                });
            }
            Entry {
                cnpj: c.company.cnpj.clone(),
                name: c.company.name.clone(),
                sector: c.company.sector.clone(),
                ticker: c.ticker,
                tickers: c.company.listings.iter().map(|l| l.code.clone()).collect(),
                last: c.last,
                market_cap: c.market_cap,
                traded_avg: c.traded_avg,
                period_end: c.filing.period_end,
                received: c.filing.received,
                raw: c.raw,
                flags,
            }
        })
        .collect();
    rank(entries, FACTORS)
}

/// One listed security ready to be scored, whatever kind it is.
struct Entry {
    cnpj: String,
    name: String,
    /// Peers it is compared with.
    sector: String,
    ticker: String,
    tickers: Vec<String>,
    last: PricePoint,
    market_cap: f64,
    traded_avg: f64,
    period_end: NaiveDate,
    received: NaiveDate,
    raw: BTreeMap<&'static str, f64>,
    flags: Vec<Flag>,
}

/// Scores, red flags, conviction and ranks: the part stocks and REITs share.
fn rank(list: Vec<Entry>, factors: &[FactorSpec]) -> Vec<Row> {
    let groups: Vec<&str> = list.iter().map(|c| c.sector.as_str()).collect();
    let raws: Vec<&BTreeMap<&'static str, f64>> = list.iter().map(|c| &c.raw).collect();
    let (metric_z, factor_z, mut score) = score_all(factors, &raws, &groups);
    let mut band = bands(factors, &raws, &groups, &score);
    let floor = score.iter().copied().fold(f64::INFINITY, f64::min) - 1.0;
    // The band moves with the score, or conviction would outlive a red flag.
    for ((s, b), c) in score.iter_mut().zip(&mut band).zip(&list) {
        if c.flags.iter().any(|f| f.severity == Severity::Veto) {
            *s = floor;
            *b = (floor, floor);
        } else {
            let penalties = c.flags.iter().filter(|f| f.severity == Severity::Penalty);
            let delta = PENALTY * penalties.count() as f64;
            *s -= delta;
            *b = (b.0 - delta, b.1 - delta);
        }
    }
    let mut sorted = score.clone();
    sorted.sort_by(f64::total_cmp);
    let mid = if sorted.is_empty() {
        0.0
    } else {
        median(&sorted)
    };
    let conviction: Vec<bool> = (0..score.len())
        .map(|i| {
            let has_data = metric_z.values().any(|z| z[i].is_some());
            score.len() >= MIN_PEERS
                && has_data
                && !list[i].flags.iter().any(|f| f.severity == Severity::Veto)
                && band[i].0 > mid
        })
        .collect();
    let magic = magic_ranks(&raws);

    let asc = ascending_ranks(&score);
    let n = list.len();
    let mut rows: Vec<Row> = list
        .into_iter()
        .enumerate()
        .map(|(i, c)| Row {
            cnpj: c.cnpj,
            name: c.name,
            sector: c.sector,
            ticker: c.ticker,
            tickers: c.tickers,
            price: c.last.close,
            price_date: c.last.date,
            market_cap: c.market_cap,
            traded_avg: c.traded_avg,
            period_end: c.period_end,
            received: c.received,
            score: score[i],
            score_low: band[i].0,
            score_high: band[i].1,
            conviction: conviction[i],
            rank: 1 + score.iter().filter(|&&s| s > score[i]).count(),
            magic_rank: magic[i],
            percentile: asc[i] / n as f64 * 100.0,
            factors: factors
                .iter()
                .map(|f| FactorScore {
                    key: f.key,
                    weight: f.weight,
                    z: factor_z[f.key][i],
                })
                .collect(),
            metrics: factors
                .iter()
                .flat_map(|f| f.metrics.iter().map(move |(k, _)| (f.key, *k)))
                .map(|(factor, key)| MetricScore {
                    key,
                    factor,
                    value: Some(c.raw[key]).filter(|v| v.is_finite()),
                    z: metric_z[key][i],
                })
                .collect(),
            flags: c.flags,
        })
        .collect();
    rows.sort_by_key(|r| r.rank);
    rows
}

type Scores = (
    BTreeMap<&'static str, Vec<Option<f64>>>,
    BTreeMap<&'static str, Vec<f64>>,
    Vec<f64>,
);

/// Metric z-scores, factor z-scores and the composite of each row, before red flags.
fn score_all(
    factors: &[FactorSpec],
    raw: &[&BTreeMap<&'static str, f64>],
    groups: &[&str],
) -> Scores {
    let mut metric_z: BTreeMap<&'static str, Vec<Option<f64>>> = BTreeMap::new();
    for spec in factors {
        for &(key, dir) in spec.metrics {
            let values: Vec<f64> = raw.iter().map(|r| r[key]).collect();
            let z = grouped_z(&values, groups)
                .into_iter()
                .map(|z| {
                    let z = if dir == Lower { -z } else { z };
                    (!z.is_nan()).then(|| z.clamp(-Z_CLIP, Z_CLIP))
                })
                .collect();
            metric_z.insert(key, z);
        }
    }
    let mut factor_z: BTreeMap<&'static str, Vec<f64>> = BTreeMap::new();
    for spec in factors {
        let mean: Vec<f64> = (0..raw.len())
            .map(|i| {
                let sum: f64 = spec
                    .metrics
                    .iter()
                    .map(|(k, _)| metric_z[k][i].unwrap_or(0.0))
                    .sum();
                sum / spec.metrics.len() as f64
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
    let score = (0..raw.len())
        .map(|i| factors.iter().map(|f| f.weight * factor_z[f.key][i]).sum())
        .collect();
    (metric_z, factor_z, score)
}

/// How much each score depends on who else is in the list: rescore resamples of the list
/// (with replacement) and keep each company's 10th and 90th percentile.
fn bands(
    factors: &[FactorSpec],
    raw: &[&BTreeMap<&'static str, f64>],
    groups: &[&str],
    point: &[f64],
) -> Vec<(f64, f64)> {
    let n = raw.len();
    let mut seen: Vec<Vec<f64>> = vec![Vec::new(); n];
    // splitmix64 with a fixed seed: the same data always gives the same bands.
    let mut state: u64 = 0;
    let mut next = || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };
    for _ in 0..if n >= 2 { BOOTSTRAP } else { 0 } {
        let take: Vec<usize> = (0..n).map(|_| (next() % n as u64) as usize).collect();
        let r: Vec<_> = take.iter().map(|&i| raw[i]).collect();
        let gr: Vec<&str> = take.iter().map(|&i| groups[i]).collect();
        for (&i, s) in take.iter().zip(score_all(factors, &r, &gr).2) {
            seen[i].push(s);
        }
    }
    seen.into_iter()
        .zip(point)
        .map(|(mut v, &p)| {
            if v.is_empty() {
                return (p, p);
            }
            v.sort_by(f64::total_cmp);
            (quantile(&v, 0.10), quantile(&v, 0.90))
        })
        .collect()
}

/// Greenblatt's ranking: rank by earnings yield and by return on capital (highest = 1),
/// add the two, rank the sum. Companies missing either number get none.
fn magic_ranks(raw: &[&BTreeMap<&'static str, f64>]) -> Vec<Option<usize>> {
    // REITs have neither number, so neither gets a rank.
    let get = |i: usize, key: &str| raw[i].get(key).copied().unwrap_or(f64::NAN);
    let ok: Vec<usize> = (0..raw.len())
        .filter(|&i| {
            get(i, "earnings_yield").is_finite() && get(i, "return_on_capital").is_finite()
        })
        .collect();
    let desc = |key: &str| ascending_ranks(&ok.iter().map(|&i| -get(i, key)).collect::<Vec<_>>());
    let (ey, roc) = (desc("earnings_yield"), desc("return_on_capital"));
    let sum: Vec<f64> = ey.iter().zip(&roc).map(|(a, b)| a + b).collect();
    let mut out = vec![None; raw.len()];
    for (k, &i) in ok.iter().enumerate() {
        out[i] = Some(1 + sum.iter().filter(|&&s| s < sum[k]).count());
    }
    out
}

/// Up to `n` stocks the person doesn't hold that would spread the portfolio: high
/// conviction first, then the sectors they hold least of, then score; never one with a red
/// flag, and at most two per sector. `held` is (code, value). Ported from quantfolio's
/// `candidate_diversifiers`, without its market-signal tilt.
pub fn diversifiers(rows: &[Row], held: &[(String, f64)], n: usize) -> Vec<String> {
    let value = |r: &Row| -> f64 {
        held.iter()
            .filter(|(h, _)| r.tickers.contains(h))
            .map(|(_, v)| v)
            .sum()
    };
    // Amount held per sector: the same order as the share of the portfolio.
    let mut sector: HashMap<&str, f64> = HashMap::new();
    for r in rows {
        *sector.entry(&r.sector).or_default() += value(r);
    }
    let owns = |r: &Row| r.tickers.iter().any(|t| held.iter().any(|(h, _)| h == t));
    let mut picks: Vec<&Row> = rows
        .iter()
        .filter(|r| !owns(r) && r.flags.is_empty())
        .collect();
    picks.sort_by(|a, b| {
        b.conviction
            .cmp(&a.conviction)
            .then(sector[a.sector.as_str()].total_cmp(&sector[b.sector.as_str()]))
            .then(b.score.total_cmp(&a.score))
    });
    let mut per: HashMap<&str, usize> = HashMap::new();
    picks
        .into_iter()
        .filter(|r| {
            let c = per.entry(&r.sector).or_default();
            *c += 1;
            *c <= 2
        })
        .take(n)
        .map(|r| r.ticker.clone())
        .collect()
}

/// A row's place and factor z-scores at one download, kept to compare the next with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub percentile: f64,
    pub factors: BTreeMap<String, f64>,
}

/// CNPJ -> snapshot, for every row.
pub fn snapshot(rows: &[Row]) -> BTreeMap<String, Snapshot> {
    rows.iter()
        .map(|r| {
            let factors = r.factors.iter().map(|f| (f.key.to_owned(), f.z)).collect();
            let s = Snapshot {
                percentile: r.percentile,
                factors,
            };
            (r.cnpj.clone(), s)
        })
        .collect()
}

/// Percentile points a held asset must lose between downloads to be worth a nudge.
pub const DROP: f64 = 25.0;

/// What changed for something the person holds: a red flag, or a score that fell.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Watch {
    Flag {
        /// The same while the flag stays, so a device tells the person once.
        key: String,
        ticker: String,
        name: String,
        flag: &'static str,
    },
    Drop {
        key: String,
        ticker: String,
        name: String,
        from: f64,
        to: f64,
        /// The factor that fell the most.
        factor: Option<&'static str>,
    },
}

/// Alerts for the held codes among `rows`, against the `before` snapshot of the previous
/// download (`fetched` is this one's date, so each drop is told once).
pub fn watch(
    rows: &[Row],
    before: &BTreeMap<String, Snapshot>,
    held: &[String],
    fetched: NaiveDate,
) -> Vec<Watch> {
    let mut out = Vec::new();
    for r in rows {
        let Some(ticker) = r.tickers.iter().find(|t| held.contains(t)) else {
            continue;
        };
        for f in &r.flags {
            out.push(Watch::Flag {
                key: format!("screener:{}:{}", r.cnpj, f.key),
                ticker: ticker.clone(),
                name: r.name.clone(),
                flag: f.key,
            });
        }
        let Some(b) = before.get(&r.cnpj) else {
            continue;
        };
        if b.percentile - r.percentile >= DROP {
            let fall = |f: &FactorScore| b.factors.get(f.key).map(|z| z - f.z);
            let factor = r
                .factors
                .iter()
                .filter_map(|f| Some((f.key, fall(f)?)))
                .filter(|(_, d)| *d > 0.0)
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(k, _)| k);
            out.push(Watch::Drop {
                key: format!("screener-drop:{}:{fetched}", r.cnpj),
                ticker: ticker.clone(),
                name: r.name.clone(),
                from: b.percentile,
                to: r.percentile,
                factor,
            });
        }
    }
    out
}

/// Spearman correlation between the score's rank and the Magic Formula's: well above
/// zero means two independent methods broadly agree. `None` with fewer than 3 in common.
pub fn magic_agreement(rows: &[Row]) -> Option<f64> {
    let both: Vec<(f64, f64)> = rows
        .iter()
        .filter_map(|r| Some((r.rank as f64, r.magic_rank? as f64)))
        .collect();
    if both.len() < 3 {
        return None;
    }
    let a = ascending_ranks(&both.iter().map(|x| x.0).collect::<Vec<_>>());
    let b = ascending_ranks(&both.iter().map(|x| x.1).collect::<Vec<_>>());
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let (ma, mb) = (mean(&a), mean(&b));
    let cov: f64 = a.iter().zip(&b).map(|(x, y)| (x - ma) * (y - mb)).sum();
    let va: f64 = a.iter().map(|x| (x - ma).powi(2)).sum();
    let vb: f64 = b.iter().map(|y| (y - mb).powi(2)).sum();
    (va > 0.0 && vb > 0.0).then(|| cov / (va * vb).sqrt())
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
                "receivables" => &mut f.receivables,
                "ppe" => &mut f.ppe,
                "dep_amort" => &mut f.dep_amort,
                "sga" => &mut f.sga,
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
    fn beneish_matches_quantfolio() {
        let cur = fin(&[
            ("revenue", 1200.0),
            ("receivables", 200.0),
            ("gross_profit", 420.0),
            ("current_assets", 500.0),
            ("ppe", 300.0),
            ("total_assets", 1100.0),
            ("dep_amort", 40.0),
            ("sga", 150.0),
            ("current_liabilities", 250.0),
            ("long_term_debt", 200.0),
            ("net_income", 110.0),
            ("cfo", 90.0),
        ]);
        let pri = fin(&[
            ("revenue", 1000.0),
            ("receivables", 150.0),
            ("gross_profit", 380.0),
            ("current_assets", 450.0),
            ("ppe", 280.0),
            ("total_assets", 1000.0),
            ("dep_amort", 35.0),
            ("sga", 130.0),
            ("current_liabilities", 240.0),
            ("long_term_debt", 210.0),
        ]);
        // Reference from quantfolio.factors.fundamentals.beneish_m_score.
        let m = beneish_m(&cur, &pri);
        assert!(close(m, -2.035013331113331), "{m}");
        assert!(beneish_m(&cur, &Financials::default()).is_nan());
    }

    #[test]
    fn magic_formula_and_conviction() {
        let companies: Vec<Company> = (0..8)
            .map(|i| {
                let mut c = company(i, "Energia", 60.0 + i as f64 * 30.0, 1000.0);
                c.filing.as_mut().unwrap().current.ppe = Some(500.0);
                c
            })
            .collect();
        let prices = companies
            .iter()
            .map(|c| (c.listings[0].code.clone(), months(10.0)))
            .collect();
        let rows = screen(&companies, &prices);
        // Same price and capital: the highest EBIT is cheapest and most profitable.
        assert_eq!(rows[0].ticker, "CO73");
        assert_eq!(rows[0].magic_rank, Some(1));
        assert!(magic_agreement(&rows).unwrap() > 0.9);
        assert!(
            rows.iter()
                .all(|r| r.score_low <= r.score + 1e-9 || r.score_high >= r.score)
        );
        assert!(
            rows[0].conviction,
            "a clear best keeps its lead in every resample"
        );
        assert!(!rows.last().unwrap().conviction);
    }

    #[test]
    fn diversifiers_skip_what_is_held_flagged_or_crowded() {
        let companies: Vec<Company> = (0..8)
            .map(|i| company(i, "Energia", 60.0 + i as f64 * 30.0, 1000.0))
            .collect();
        let prices = companies
            .iter()
            .map(|c| (c.listings[0].code.clone(), months(10.0)))
            .collect();
        let mut rows = screen(&companies, &prices);
        for (i, r) in rows.iter_mut().enumerate() {
            r.sector = ["A", "A", "A", "B", "B", "B", "C", "C"][i].into();
            r.conviction = [1, 2, 3, 6].contains(&i);
            r.flags.clear();
        }
        rows[6].flags.push(Flag {
            key: "debt",
            severity: Severity::Penalty,
        });
        let held = [(rows[0].ticker.clone(), 500.0)];
        let t = |i: usize| rows[i].ticker.clone();
        // Conviction first (B before A: A is already held); then score; B's third is cut.
        assert_eq!(
            diversifiers(&rows, &held, 5),
            vec![t(3), t(1), t(2), t(4), t(7)]
        );
    }

    #[test]
    fn held_assets_report_flags_and_big_drops_once() {
        let companies: Vec<Company> = (0..6)
            .map(|i| company(i, "Energia", 60.0 + i as f64 * 30.0, 1000.0))
            .collect();
        let prices = companies
            .iter()
            .map(|c| (c.listings[0].code.clone(), months(10.0)))
            .collect();
        let mut rows = screen(&companies, &prices);
        let mut before = snapshot(&rows);
        let day = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        assert!(watch(&rows, &before, &[rows[0].ticker.clone()], day).is_empty());
        // The top row was 30 points higher, its quality much better; another held row
        // fell 10 points; a row not held fell a lot and carries a flag.
        let top = &rows[0];
        let was = before.get_mut(&top.cnpj).unwrap();
        was.percentile = top.percentile + 30.0;
        was.factors
            .insert(top.factors[0].key.into(), top.factors[0].z + 2.0);
        before.get_mut(&rows[1].cnpj).unwrap().percentile = rows[1].percentile + 10.0;
        before.get_mut(&rows[5].cnpj).unwrap().percentile = 100.0;
        rows[0].flags.push(Flag {
            key: "distress",
            severity: Severity::Veto,
        });
        rows[5].flags.push(Flag {
            key: "distress",
            severity: Severity::Veto,
        });
        let held = [rows[0].ticker.clone(), rows[1].ticker.clone()];
        let w = watch(&rows, &before, &held, day);
        assert_eq!(w.len(), 2, "{w:?}");
        assert!(
            matches!(&w[0], Watch::Flag { flag: "distress", ticker, .. } if *ticker == held[0])
        );
        let Watch::Drop {
            key, from, factor, ..
        } = &w[1]
        else {
            panic!("{w:?}")
        };
        assert_eq!(*key, format!("screener-drop:{}:2026-12-14", rows[0].cnpj));
        assert!((from - rows[0].percentile - 30.0).abs() < 1e-9);
        assert_eq!(*factor, Some(rows[0].factors[0].key));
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
