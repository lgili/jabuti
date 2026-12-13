//! Investment holdings: what someone owns today, grouped into asset classes.

use std::collections::BTreeMap;
use std::str::FromStr;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::NaiveDate;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetClass {
    Stock,
    Reit,
    Etf,
    FixedIncome,
    Treasury,
    Fund,
    Pension,
    Crypto,
    Other,
}

impl AssetClass {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stock => "stock",
            Self::Reit => "reit",
            Self::Etf => "etf",
            Self::FixedIncome => "fixed_income",
            Self::Treasury => "treasury",
            Self::Fund => "fund",
            Self::Pension => "pension",
            Self::Crypto => "crypto",
            Self::Other => "other",
        }
    }
}

impl FromStr for AssetClass {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "stock" => Self::Stock,
            "reit" => Self::Reit,
            "etf" => Self::Etf,
            "fixed_income" => Self::FixedIncome,
            "treasury" => Self::Treasury,
            "fund" => Self::Fund,
            "pension" => Self::Pension,
            "crypto" => Self::Crypto,
            "other" => Self::Other,
            _ => return Err(format!("unknown asset class {s:?}")),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Holding {
    pub id: Uuid,
    /// The investment account whose balance is the sum of its holdings.
    pub account_id: Uuid,
    pub name: String,
    /// Ticker or product code, when the source has one.
    pub code: Option<String>,
    pub class: AssetClass,
    pub quantity: Option<Decimal>,
    /// Current value (net of withholding tax when the source reports it).
    pub value: Decimal,
    /// Amount originally invested, when known.
    pub cost: Option<Decimal>,
    pub currency: String,
    pub due_date: Option<NaiveDate>,
}

impl Holding {
    pub fn gain(&self) -> Option<Decimal> {
        self.cost.filter(|c| !c.is_zero()).map(|c| self.value - c)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ClassTotal {
    pub class: AssetClass,
    pub currency: String,
    pub value: Decimal,
}

/// Value per (currency, class), largest first within each currency.
pub fn allocation(holdings: &[Holding]) -> Vec<ClassTotal> {
    let mut totals: BTreeMap<(String, AssetClass), Decimal> = BTreeMap::new();
    for h in holdings {
        *totals
            .entry((h.currency.clone(), h.class))
            .or_insert(Decimal::ZERO) += h.value;
    }
    let mut out: Vec<ClassTotal> = totals
        .into_iter()
        .map(|((currency, class), value)| ClassTotal {
            class,
            currency,
            value,
        })
        .collect();
    out.sort_by(|a, b| a.currency.cmp(&b.currency).then(b.value.cmp(&a.value)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(class: AssetClass, value: &str, cost: Option<&str>) -> Holding {
        Holding {
            id: Uuid::nil(),
            account_id: Uuid::nil(),
            name: "x".into(),
            code: None,
            class,
            quantity: None,
            value: value.parse().unwrap(),
            cost: cost.map(|c| c.parse().unwrap()),
            currency: "BRL".into(),
            due_date: None,
        }
    }

    #[test]
    fn allocation_sums_per_class_largest_first() {
        let got = allocation(&[
            h(AssetClass::Stock, "100.10", None),
            h(AssetClass::Reit, "500", None),
            h(AssetClass::Stock, "0.20", None),
        ]);
        let pairs: Vec<_> = got.iter().map(|t| (t.class, t.value.to_string())).collect();
        assert_eq!(
            pairs,
            [
                (AssetClass::Reit, "500".into()),
                (AssetClass::Stock, "100.30".into())
            ]
        );
    }

    #[test]
    fn gain_needs_a_known_nonzero_cost() {
        assert_eq!(
            h(AssetClass::Fund, "110.50", Some("100"))
                .gain()
                .unwrap()
                .to_string(),
            "10.50"
        );
        assert_eq!(h(AssetClass::Fund, "110.50", None).gain(), None);
        assert_eq!(h(AssetClass::Fund, "110.50", Some("0")).gain(), None);
        assert_eq!(
            "fixed_income".parse::<AssetClass>(),
            Ok(AssetClass::FixedIncome)
        );
    }
}
