//! "I have R$ X this month: what do I buy?" New money only, never a sale: it goes to the
//! assets below the person's own target, in proportion to how far below they are, in whole
//! shares; the change left over buys one more share of the biggest gap it still covers.
//!
//! Ported from quantfolio's `plan_contribution` (the tests use its outputs), without its
//! risk-based targets and timing signals: here the targets are the person's.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    pub ticker: String,
    /// Any scale (percent, usually): weights are taken relative to their sum.
    pub weight: Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlanLine {
    pub ticker: String,
    /// Market value held now.
    pub value: Decimal,
    /// Share of the portfolio now, and the target (fractions: 0.25 = 25%).
    pub weight: Decimal,
    pub target: Decimal,
    /// Latest close; none for a ticker the exchange data doesn't know.
    pub price: Option<Decimal>,
    /// Whole shares to buy and what they cost.
    pub quantity: Decimal,
    pub buy: Decimal,
    pub weight_after: Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Plan {
    /// Targets first, in their order; then what is held without a target, largest first.
    pub lines: Vec<PlanLine>,
    pub invested: Decimal,
    /// Too little for one more share of anything still below target.
    pub leftover: Decimal,
}

pub fn plan(
    held: &[(String, Decimal)],
    targets: &[Target],
    amount: Decimal,
    price: impl Fn(&str) -> Option<Decimal>,
) -> Plan {
    let value = |t: &str| {
        held.iter()
            .filter(|(h, _)| h == t)
            .map(|(_, v)| *v)
            .sum::<Decimal>()
    };
    let total: Decimal = held.iter().map(|(_, v)| *v).sum();
    let new_total = total + amount;
    let sum: Decimal = targets.iter().map(|t| t.weight.max(Decimal::ZERO)).sum();
    let share = |w: Decimal| {
        if sum.is_zero() {
            Decimal::ZERO
        } else {
            w.max(Decimal::ZERO) / sum
        }
    };

    // Below target: the gap to fill. A ticker with no price still claims its share of the
    // money, which then goes back to the leftover pass (as in quantfolio).
    let gaps: Vec<(usize, Decimal)> = targets
        .iter()
        .enumerate()
        .map(|(i, t)| (i, share(t.weight) * new_total - value(&t.ticker)))
        .filter(|(_, g)| *g > Decimal::ZERO)
        .collect();
    let gap_sum: Decimal = gaps.iter().map(|(_, g)| *g).sum();
    let prices: Vec<Option<Decimal>> = targets
        .iter()
        .map(|t| price(&t.ticker).filter(|p| *p > Decimal::ZERO))
        .collect();
    let mut qty = vec![Decimal::ZERO; targets.len()];
    if gap_sum > Decimal::ZERO {
        for &(i, gap) in &gaps {
            if let Some(p) = prices[i] {
                qty[i] = (amount * gap / gap_sum / p).floor();
            }
        }
    }
    let cost = |i: usize, q: Decimal| q * prices[i].unwrap_or_default();
    let mut leftover = amount - (0..targets.len()).map(|i| cost(i, qty[i])).sum::<Decimal>();
    let mut remaining: Vec<(usize, Decimal)> = gaps
        .iter()
        .map(|&(i, g)| (i, g - cost(i, qty[i])))
        .collect();
    loop {
        // The biggest gap one more share still fits; the first one on a tie.
        let mut best: Option<(usize, Decimal)> = None;
        for (j, &(i, rem)) in remaining.iter().enumerate() {
            let fits = prices[i].is_some_and(|p| p <= leftover);
            if rem > Decimal::ZERO && fits && best.is_none_or(|(_, b)| rem > b) {
                best = Some((j, rem));
            }
        }
        let Some((j, _)) = best else { break };
        let (i, _) = remaining[j];
        let p = prices[i].unwrap_or_default();
        qty[i] += Decimal::ONE;
        leftover -= p;
        remaining[j].1 -= p;
    }

    let invested = amount - leftover;
    let after_total = total + invested;
    let fraction = |v: Decimal, of: Decimal| {
        if of.is_zero() {
            Decimal::ZERO
        } else {
            (v / of).round_dp(4)
        }
    };
    let mut lines: Vec<PlanLine> = targets
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let (v, buy) = (value(&t.ticker), cost(i, qty[i]));
            PlanLine {
                ticker: t.ticker.clone(),
                value: v,
                weight: fraction(v, total),
                target: share(t.weight).round_dp(4),
                price: prices[i],
                quantity: qty[i],
                buy,
                weight_after: fraction(v + buy, after_total),
            }
        })
        .collect();
    let mut others: Vec<&(String, Decimal)> = held
        .iter()
        .filter(|(h, _)| !targets.iter().any(|t| &t.ticker == h))
        .collect();
    others.sort_by_key(|o| std::cmp::Reverse(o.1));
    lines.extend(others.into_iter().map(|(t, v)| PlanLine {
        ticker: t.clone(),
        value: *v,
        weight: fraction(*v, total),
        target: Decimal::ZERO,
        price: price(t),
        quantity: Decimal::ZERO,
        buy: Decimal::ZERO,
        weight_after: fraction(*v, after_total),
    }));
    Plan {
        lines,
        invested,
        leftover,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Decimal {
        s.parse().unwrap()
    }

    fn run(
        held: &[(&str, &str)],
        targets: &[(&str, &str)],
        amount: &str,
        prices: &[(&str, &str)],
    ) -> Plan {
        let held: Vec<(String, Decimal)> =
            held.iter().map(|(t, v)| (t.to_string(), d(v))).collect();
        let targets: Vec<Target> = targets
            .iter()
            .map(|(t, w)| Target {
                ticker: t.to_string(),
                weight: d(w),
            })
            .collect();
        plan(&held, &targets, d(amount), |t| {
            prices.iter().find(|(p, _)| *p == t).map(|(_, v)| d(v))
        })
    }

    fn bought(p: &Plan) -> Vec<(&str, Decimal, Decimal)> {
        p.lines
            .iter()
            .filter(|l| !l.quantity.is_zero())
            .map(|l| (l.ticker.as_str(), l.quantity, l.buy))
            .collect()
    }

    // Expected values: quantfolio's plan_contribution on the same inputs.
    #[test]
    fn matches_quantfolio_and_spends_the_change_on_the_cheapest_gap_that_fits() {
        let p = run(
            &[("A", "10000"), ("B", "5000"), ("D", "3000")],
            &[("A", "40"), ("B", "30"), ("C", "30")],
            "3000",
            &[("A", "25.30"), ("B", "10.15"), ("C", "98.40")],
        );
        assert_eq!(
            bought(&p),
            [("B", d("53"), d("537.95")), ("C", d("25"), d("2460.00"))]
        );
        assert_eq!(p.leftover, d("2.05"));
        // D has no target: shown, never bought.
        let last = p.lines.last().unwrap();
        assert_eq!((last.ticker.as_str(), last.target), ("D", d("0")));
        // A is above target (40% of 21,000 = 8,400 < 10,000): nothing, no sale.
        assert_eq!(p.lines[0].quantity, d("0"));
    }

    #[test]
    fn leftover_goes_to_the_biggest_gap_it_still_covers() {
        let p = run(
            &[("A", "1000"), ("B", "1000")],
            &[("A", "0.5"), ("B", "0.3"), ("C", "0.2")],
            "500",
            &[("A", "37"), ("B", "120"), ("C", "260")],
        );
        assert_eq!(
            bought(&p),
            [("A", d("6"), d("222")), ("C", d("1"), d("260"))]
        );
        assert_eq!(p.leftover, d("18"));
    }

    #[test]
    fn unpriced_targets_and_overweight_assets_get_nothing() {
        let p = run(
            &[("A", "2000")],
            &[("A", "50"), ("X", "50")],
            "1000",
            &[("A", "19.9")],
        );
        assert_eq!((bought(&p).len(), p.leftover), (0, d("1000")));
        let p = run(
            &[("A", "9000"), ("B", "1000")],
            &[("A", "50"), ("B", "50")],
            "2000",
            &[("A", "10"), ("B", "33")],
        );
        assert_eq!(bought(&p), [("B", d("60"), d("1980"))]);
        assert_eq!(p.leftover, d("20"));
        let b = &p.lines[1];
        // 1000 of 10,000 now; 2,980 of 11,980 after.
        assert_eq!(
            (b.weight, b.weight_after, b.target),
            (d("0.1"), d("0.2487"), d("0.5"))
        );
    }
}
