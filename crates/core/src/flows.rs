//! Where a month's money came from and where it went (for a Sankey diagram).

use std::collections::BTreeMap;

use rust_decimal::Decimal;
use serde::Serialize;
use uuid::Uuid;

use crate::{Category, CategoryKind, Transaction};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Flow {
    /// `None`: uncategorized.
    pub category_id: Option<Uuid>,
    /// Positive.
    pub amount: Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MonthFlows {
    pub currency: String,
    /// Money in, largest first.
    pub income: Vec<Flow>,
    /// Money out, largest first.
    pub spending: Vec<Flow>,
    /// Income left over (0 when spending was larger).
    pub saved: Decimal,
    /// Spending beyond income, paid from balances or credit (0 when there was a surplus).
    pub from_savings: Decimal,
}

/// Flows of `txs` in `currency`. Transfers (between own accounts, card bill payments,
/// investments) are left out so nothing counts twice. Refunds reduce their category.
pub fn month_flows(txs: &[Transaction], categories: &[Category], currency: &str) -> MonthFlows {
    let kind: BTreeMap<Uuid, CategoryKind> = categories.iter().map(|c| (c.id, c.kind)).collect();
    let (mut income, mut spending): (
        BTreeMap<Option<Uuid>, Decimal>,
        BTreeMap<Option<Uuid>, Decimal>,
    ) = Default::default();
    for t in txs.iter().filter(|t| t.currency == currency) {
        match t.category_id.map(|c| kind.get(&c).copied()) {
            Some(Some(CategoryKind::Income)) => {
                *income.entry(t.category_id).or_default() += t.amount
            }
            Some(Some(CategoryKind::Expense)) => {
                *spending.entry(t.category_id).or_default() -= t.amount
            }
            Some(_) => {} // transfers, or a deleted category
            None if t.amount > Decimal::ZERO => *income.entry(None).or_default() += t.amount,
            None => *spending.entry(None).or_default() -= t.amount,
        }
    }
    let sorted = |m: BTreeMap<Option<Uuid>, Decimal>| {
        let mut v: Vec<Flow> = m
            .into_iter()
            .filter(|(_, a)| *a > Decimal::ZERO)
            .map(|(category_id, amount)| Flow {
                category_id,
                amount,
            })
            .collect();
        v.sort_by_key(|f| std::cmp::Reverse(f.amount));
        v
    };
    let (income, spending) = (sorted(income), sorted(spending));
    let total_in: Decimal = income.iter().map(|f| f.amount).sum();
    let total_out: Decimal = spending.iter().map(|f| f.amount).sum();
    MonthFlows {
        currency: currency.to_owned(),
        income,
        spending,
        saved: (total_in - total_out).max(Decimal::ZERO),
        from_savings: (total_out - total_in).max(Decimal::ZERO),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::categories::defaults;

    #[test]
    fn balances_in_and_out_and_skips_transfers() {
        let cats = defaults().0;
        let id = |slug: &str| Some(crate::stable_id(&format!("default:category:{slug}")));
        let tx = |cat: Option<Uuid>, amount: &str| Transaction {
            id: crate::new_id(),
            account_id: Uuid::nil(),
            date: "2026-11-05".parse().unwrap(),
            description: "x".into(),
            amount: amount.parse().unwrap(),
            currency: "BRL".into(),
            pending: false,
            category_id: cat,
            provider_category: None,
            counterpart: None,
            installment: None,
        };
        let txs = [
            tx(id("salary"), "5000"),
            tx(id("groceries"), "-1200"),
            tx(id("groceries"), "200"), // refund
            tx(id("card_payment"), "-3000"),
            tx(None, "-300"),
            tx(id("restaurants"), "-500"),
        ];
        let f = month_flows(&txs, &cats, "BRL");
        assert_eq!(
            f.income,
            vec![Flow {
                category_id: id("salary"),
                amount: "5000".parse().unwrap()
            }]
        );
        let out: Vec<String> = f.spending.iter().map(|s| s.amount.to_string()).collect();
        assert_eq!(out, ["1000", "500", "300"]);
        assert_eq!(
            (f.saved.to_string(), f.from_savings),
            ("3200".into(), Decimal::ZERO)
        );
    }
}
