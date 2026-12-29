//! Subscriptions and bills found in the history: same merchant, steady rhythm, steady price.

use std::collections::BTreeMap;

use chrono::{Days, NaiveDate};
use rust_decimal::Decimal;
use serde::Serialize;
use uuid::Uuid;

use crate::Transaction;
use crate::categories::normalize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Period {
    Monthly,
    Yearly,
}

impl Period {
    fn days(self) -> u64 {
        match self {
            Period::Monthly => 30,
            Period::Yearly => 365,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Recurring {
    /// The latest description, as the bank wrote it.
    pub name: String,
    pub account_id: Uuid,
    pub currency: String,
    pub period: Period,
    /// Positive: what each charge costs.
    pub amount: Decimal,
    /// The charge before the latest, when the price went up.
    pub previous_amount: Option<Decimal>,
    pub last_date: NaiveDate,
    pub next_date: NaiveDate,
    /// Cost per month (yearly charges divided by 12).
    pub monthly: Decimal,
}

/// Merchant key: the description's words without digits ("NETFLIX.COM 12/03" -> "netflix com").
fn key(description: &str) -> String {
    normalize(description)
        .split(' ')
        .filter(|w| !w.is_empty() && !w.chars().any(|c| c.is_ascii_digit()))
        .take(3)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Recurring outflows still active on `today`. Pass spending only: no transfers, no card
/// installments (a "3/10" purchase is a debt, not a subscription).
pub fn detect(txs: &[Transaction], today: NaiveDate) -> Vec<Recurring> {
    let mut groups: BTreeMap<(String, Uuid, String), Vec<&Transaction>> = BTreeMap::new();
    for t in txs
        .iter()
        .filter(|t| t.amount < Decimal::ZERO && t.installment.is_none())
    {
        let k = key(&t.description);
        if !k.is_empty() {
            groups
                .entry((k, t.account_id, t.currency.clone()))
                .or_default()
                .push(t);
        }
    }
    let mut out = Vec::new();
    for ((_, account_id, currency), charges) in groups {
        // One merchant can bill several plans (an app store); if the whole group has no rhythm,
        // try each price band on its own. Price rises are only seen on the whole group.
        if let Some(r) = analyze(charges.clone(), account_id, &currency, today, true) {
            out.push(r);
            continue;
        }
        out.extend(
            price_bands(charges)
                .into_iter()
                // A yearly "band" inside a busy merchant is two lookalike purchases, not a plan.
                .filter_map(|band| analyze(band, account_id, &currency, today, false)),
        );
    }
    out.sort_by_key(|r| std::cmp::Reverse(r.monthly));
    out
}

/// Income that repeats and is still coming: a salary, a pension, rent received. Pass money
/// filed as income (no transfers). Found like a charge is: same payer, monthly, steady
/// amount; `amount` is what came in last.
pub fn detect_income(txs: &[Transaction], today: NaiveDate) -> Vec<Recurring> {
    let mirrored: Vec<Transaction> = txs
        .iter()
        .filter(|t| t.amount > Decimal::ZERO)
        .cloned()
        .map(|mut t| {
            t.amount = -t.amount;
            t
        })
        .collect();
    detect(&mirrored, today)
}

/// Groups charges whose amounts are within 5% of the band's smallest.
fn price_bands(mut charges: Vec<&Transaction>) -> Vec<Vec<&Transaction>> {
    charges.sort_by_key(|t| std::cmp::Reverse(t.amount)); // smallest charge first
    let mut bands: Vec<Vec<&Transaction>> = Vec::new();
    for t in charges {
        match bands.last_mut() {
            Some(band) if -t.amount <= -band[0].amount * Decimal::new(105, 2) => band.push(t),
            _ => bands.push(vec![t]),
        }
    }
    bands
}

fn analyze(
    mut charges: Vec<&Transaction>,
    account_id: Uuid,
    currency: &str,
    today: NaiveDate,
    allow_yearly: bool,
) -> Option<Recurring> {
    charges.sort_by_key(|t| t.date);
    charges.dedup_by_key(|t| t.date);
    let gaps: Vec<i64> = charges
        .windows(2)
        .map(|w| (w[1].date - w[0].date).num_days())
        .collect();
    let mut sorted = gaps.clone();
    sorted.sort_unstable();
    let median = *sorted.get(sorted.len().saturating_sub(1) / 2)?; // lower median: a skipped month must not set the pace;
    let period = match (median, charges.len()) {
        (26..=35, n) if n >= 3 => Period::Monthly,
        (350..=380, n) if n >= 2 && allow_yearly => Period::Yearly,
        _ => return None,
    };
    // A steady rhythm: every gap near the median, or near twice it (one charge missing).
    let near = |g: i64, target: i64| (g - target).abs() <= median / 4;
    if !gaps.iter().all(|&g| near(g, median) || near(g, 2 * median)) {
        return None;
    }
    let amounts: Vec<Decimal> = charges.iter().map(|t| -t.amount).collect();
    let recent = &amounts[amounts.len().saturating_sub(3)..];
    let (lo, hi) = (recent.iter().min()?, recent.iter().max()?);
    // Bills move with use; a yearly plan costs the same (two café visits a year apart don't).
    let swing = match period {
        Period::Monthly => Decimal::new(15, 1),
        Period::Yearly => Decimal::new(105, 2),
    };
    if *hi > *lo * swing {
        return None;
    }
    let last = charges.last()?;
    let next = last.date + Days::new(period.days());
    if today > next + Days::new((period.days() / 2).min(30)) {
        return None; // stopped: cancelled or moved elsewhere
    }
    let amount = -last.amount;
    let previous = amounts
        .iter()
        .rev()
        .nth(1)
        .copied()
        // Under 5% is usually the exchange rate moving, not a new price.
        .filter(|p| amount > *p * Decimal::new(105, 2));
    Some(Recurring {
        name: last.description.clone(),
        account_id,
        currency: currency.to_owned(),
        period,
        amount,
        previous_amount: previous,
        last_date: last.date,
        next_date: next,
        monthly: match period {
            Period::Monthly => amount,
            Period::Yearly => (amount / Decimal::from(12)).round_dp(2),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tx(desc: &str, date: &str, amount: &str) -> Transaction {
        Transaction {
            id: crate::new_id(),
            account_id: Uuid::nil(),
            date: date.parse().unwrap(),
            description: desc.into(),
            amount: amount.parse().unwrap(),
            currency: "BRL".into(),
            pending: false,
            category_id: None,
            provider_category: None,
            counterpart: None,
            installment: None,
        }
    }

    #[test]
    fn finds_monthly_and_yearly_charges_and_price_rises() {
        let mut txs = vec![
            tx("NETFLIX.COM 0912", "2026-09-12", "-39.90"),
            tx("NETFLIX.COM 1012", "2026-10-12", "-39.90"),
            tx("NETFLIX.COM 1112", "2026-11-12", "-44.90"),
            tx("Amazon Prime anual", "2025-11-20", "-119.00"),
            tx("Amazon Prime anual", "2026-11-20", "-119.00"),
            tx("Cafe Bom", "2025-10-01", "-12.00"), // a year apart, different bill, overdue
            tx("Cafe Bom", "2026-10-03", "-17.15"),
            tx("Cafe Bom", "2026-11-03", "-9.00"),
            tx("Cafe Bom", "2026-11-20", "-17.10"), // lookalike prices a year apart, busy merchant
            tx("Cafe Bom", "2025-11-21", "-17.00"),
            // Not subscriptions: frequent, irregular, swinging, stopped, or installments.
            tx("Uber Trip", "2026-11-01", "-20"),
            tx("Uber Trip", "2026-11-03", "-35"),
            tx("Uber Trip", "2026-11-09", "-18"),
            tx("Mercado Bom", "2026-09-05", "-80"),
            tx("Mercado Bom", "2026-10-04", "-410"),
            tx("Mercado Bom", "2026-11-06", "-150"),
            tx("Spotify", "2026-03-01", "-21.90"),
            tx("Spotify", "2026-04-01", "-21.90"),
            tx("Spotify", "2026-05-01", "-21.90"),
        ];
        for (i, d) in ["2026-09-15", "2026-10-15", "2026-11-15"]
            .iter()
            .enumerate()
        {
            let mut t = tx("Loja Parcelada", d, "-100");
            t.installment = Some(format!("{}/10", i + 1));
            txs.push(t);
        }
        for (d, a) in [
            ("2026-08-03", "-19.90"),
            ("2026-08-10", "-29.90"),
            ("2026-09-03", "-19.90"),
            ("2026-09-10", "-29.90"),
            ("2026-11-03", "-19.90"),
            ("2026-11-10", "-29.90"),
        ] {
            txs.push(tx("APPLE.COM/BILL", d, a)); // two plans; October's charges missing
        }
        let found = detect(&txs, "2026-12-12".parse().unwrap());
        let names: Vec<_> = found.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "NETFLIX.COM 1112",
                "APPLE.COM/BILL",
                "APPLE.COM/BILL",
                "Amazon Prime anual"
            ]
        );
        let netflix = &found[0];
        assert_eq!(netflix.period, Period::Monthly);
        assert_eq!(netflix.previous_amount, Some("39.90".parse().unwrap()));
        assert_eq!(netflix.next_date, "2026-12-12".parse().unwrap());
        assert_eq!(found[1].amount, "29.90".parse().unwrap());
        assert_eq!(found[3].monthly, "9.92".parse().unwrap());
        assert_eq!(found[3].previous_amount, None);
    }

    #[test]
    fn a_salary_is_income_that_repeats() {
        let mut txs = vec![
            tx("Salario ACME LTDA", "2026-09-05", "8500"),
            tx("Salario ACME LTDA", "2026-10-06", "8500"),
            tx("Salario ACME LTDA", "2026-11-05", "8700"),
            tx("PIX recebido Joao", "2026-10-11", "200"), // once: not a pattern
            tx("Estorno Loja", "2026-11-02", "-50"),      // money out never counts here
        ];
        // An advance on the 20th and the rest on the 5th are two paydays.
        for d in ["2026-09-20", "2026-10-20", "2026-11-20"] {
            txs.push(tx("Salario ACME LTDA", d, "3000"));
        }
        let found = detect_income(&txs, "2026-12-01".parse().unwrap());
        let got: Vec<_> = found
            .iter()
            .map(|r| (r.amount.to_string(), r.next_date.to_string()))
            .collect();
        assert_eq!(
            got,
            [
                ("8700".into(), "2026-12-05".into()),
                ("3000".into(), "2026-12-20".into())
            ]
        );
        // Stopped coming (a job left): no longer expected.
        assert!(detect_income(&txs, "2027-03-01".parse().unwrap()).is_empty());
    }
}
