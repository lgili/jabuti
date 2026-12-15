//! Monthly budgets: a recurring spending limit per category and currency.

use std::collections::BTreeMap;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{CategoryTotal, stable_id};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Budget {
    pub id: Uuid,
    pub category_id: Uuid,
    pub currency: String,
    /// Limit per month, positive.
    pub amount: Decimal,
}

impl Budget {
    /// One budget per category and currency; the id is derived so devices converge.
    pub fn new(category_id: Uuid, currency: &str, amount: Decimal) -> Self {
        Self {
            id: stable_id(&format!("budget:{category_id}:{currency}")),
            category_id,
            currency: currency.into(),
            amount,
        }
    }
}

/// One row of the monthly view: what was spent and, if budgeted, the limit and what is left.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BudgetLine {
    /// `None` = uncategorized.
    pub category_id: Option<Uuid>,
    pub currency: String,
    pub spent: Decimal,
    pub limit: Option<Decimal>,
    /// `limit - spent`; negative when over budget.
    pub remaining: Option<Decimal>,
}

/// Merges this month's spending with the budgets. Budgeted categories with no spending yet
/// still appear (at zero), after the ones with spending.
pub fn budget_lines(spending: &[CategoryTotal], budgets: &[Budget]) -> Vec<BudgetLine> {
    let mut limits: BTreeMap<(Uuid, &str), Decimal> = budgets
        .iter()
        .map(|b| ((b.category_id, b.currency.as_str()), b.amount))
        .collect();
    let line = |category_id, currency: &str, spent: Decimal, limit: Option<Decimal>| BudgetLine {
        category_id,
        currency: currency.into(),
        spent,
        limit,
        remaining: limit.map(|l| l - spent),
    };
    let mut out: Vec<BudgetLine> = spending
        .iter()
        .map(|s| {
            let limit = s
                .category_id
                .and_then(|id| limits.remove(&(id, s.currency.as_str())));
            line(s.category_id, &s.currency, s.spent, limit)
        })
        .collect();
    out.extend(
        limits
            .into_iter()
            .map(|((id, cur), limit)| line(Some(id), cur, Decimal::ZERO, Some(limit))),
    );
    out
}

/// Parses money typed by a person: "800", "800,50", "1.200,50" (pt-BR) or "1,200.50" (en).
/// The last `,` or `.` is the decimal separator when followed by 1-2 digits; others group.
pub fn parse_amount(input: &str) -> Option<Decimal> {
    let s: String = input
        .trim()
        .trim_start_matches("R$")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if s.is_empty()
        || !s
            .chars()
            .all(|c| c.is_ascii_digit() || c == ',' || c == '.')
    {
        return None;
    }
    let normalized = match s.rfind([',', '.']) {
        Some(i) if (1..=2).contains(&(s.len() - i - 1)) => {
            let int: String = s[..i].chars().filter(char::is_ascii_digit).collect();
            format!("{int}.{}", &s[i + 1..])
        }
        _ => s.chars().filter(char::is_ascii_digit).collect(),
    };
    normalized.parse().ok()
}

/// A quantity as typed, with as many decimals as a coin needs: with a comma, the comma is the
/// decimal point ("0,00123", "1.500,5"); without one, the dot is ("0.00123").
pub fn parse_quantity(input: &str) -> Option<Decimal> {
    let s: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    let s = if s.contains(',') {
        s.replace('.', "").replace(',', ".")
    } else {
        s
    };
    s.parse().ok().filter(|q: &Decimal| *q > Decimal::ZERO)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantities_keep_every_decimal() {
        for (input, want) in [
            ("0,00123", "0.00123"),
            ("0.00123", "0.00123"),
            ("1.500,5", "1500.5"),
            ("2", "2"),
        ] {
            assert_eq!(
                parse_quantity(input),
                Some(want.parse().unwrap()),
                "{input}"
            );
        }
        assert_eq!(parse_quantity("0"), None);
        assert_eq!(parse_quantity("abc"), None);
    }

    #[test]
    fn parses_brazilian_and_english_amounts() {
        for (input, want) in [
            ("800", Some("800")),
            ("800,5", Some("800.5")),
            ("1.200,50", Some("1200.50")),
            ("1,200.50", Some("1200.50")),
            ("R$ 2.000", Some("2000")), // dot + 3 digits groups thousands
            ("12.5", Some("12.5")),
            ("-10", None),
            ("abc", None),
            ("", None),
        ] {
            assert_eq!(
                parse_amount(input).map(|d| d.to_string()),
                want.map(String::from),
                "{input}"
            );
        }
    }

    #[test]
    fn lines_merge_spending_with_budgets() {
        let (food, fun, rent) = (crate::new_id(), crate::new_id(), crate::new_id());
        let d = |s: &str| s.parse::<Decimal>().unwrap();
        let spending = [
            CategoryTotal {
                category_id: Some(food),
                currency: "BRL".into(),
                spent: d("950.00"),
            },
            CategoryTotal {
                category_id: Some(fun),
                currency: "BRL".into(),
                spent: d("40"),
            },
            CategoryTotal {
                category_id: None,
                currency: "BRL".into(),
                spent: d("10"),
            },
        ];
        let budgets = [
            Budget::new(food, "BRL", d("800")),
            Budget::new(rent, "BRL", d("2800")),
            Budget::new(fun, "USD", d("50")), // other currency: not mixed with BRL spending
        ];
        let got = budget_lines(&spending, &budgets);
        assert_eq!(got[0].remaining, Some(d("-150.00"))); // over budget
        assert_eq!((got[1].limit, got[2].limit), (None, None));
        assert_eq!(got.len(), 5);
        let rent_line = got.iter().find(|l| l.category_id == Some(rent)).unwrap();
        assert_eq!(
            (rent_line.spent, rent_line.remaining),
            (Decimal::ZERO, Some(d("2800")))
        );
    }
}
