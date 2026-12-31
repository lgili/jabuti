//! Budgets: a monthly spending limit per category (or `#tag`) and currency, and a limit on
//! everything a `#tag` ever adds up to (a trip, a renovation).

use std::collections::BTreeMap;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::categories::{is_spending, tags};
use crate::{Category, CategoryKind, CategoryTotal, Transaction, stable_id};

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

/// A limit on what is spent under a `#tag`, whatever the category.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagBudget {
    pub id: Uuid,
    /// As `categories::tags` returns it: no `#`, no accents, lowercase.
    pub tag: String,
    pub currency: String,
    pub amount: Decimal,
    /// The limit is for everything the tag ever adds up to, not for each month.
    #[serde(default)]
    pub whole: bool,
}

impl TagBudget {
    /// One budget per tag and currency; the id is derived so devices converge. `None` when
    /// `tag` has nothing a tag can be made of ("#" or blank).
    pub fn new(tag: &str, currency: &str, amount: Decimal) -> Option<Self> {
        let tag = tags(&format!("#{}", tag.trim().trim_start_matches('#'))).pop()?;
        Some(Self {
            id: stable_id(&format!("budget:tag:{tag}:{currency}")),
            tag,
            currency: currency.into(),
            amount,
            whole: false,
        })
    }
}

/// One row of the monthly view: what was spent and, if budgeted, the limit and what is left.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BudgetLine {
    /// `None` = uncategorized, or a tag's line.
    pub category_id: Option<Uuid>,
    /// Set on the line of a tag budget.
    pub tag: Option<String>,
    pub currency: String,
    pub spent: Decimal,
    pub limit: Option<Decimal>,
    /// `limit - spent`; negative when over budget.
    pub remaining: Option<Decimal>,
    /// A tag budget for all time: `spent` is not just this month's.
    pub whole: bool,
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
        tag: None,
        currency: currency.into(),
        spent,
        limit,
        remaining: limit.map(|l| l - spent),
        whole: false,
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

/// One line per tag budget: what the spending carrying that tag adds up to, in `month` or
/// (a `whole` budget) ever, against its limit. `txs` pairs each transaction with its note,
/// all of them. A transaction with two budgeted tags counts in both.
pub fn tag_lines(
    txs: &[(&Transaction, &str)],
    month: &std::ops::Range<NaiveDate>,
    categories: &[Category],
    budgets: &[TagBudget],
) -> Vec<BudgetLine> {
    let kind: BTreeMap<Uuid, CategoryKind> = categories.iter().map(|c| (c.id, c.kind)).collect();
    // (tag, currency, whole) -> spent.
    let mut spent: BTreeMap<(String, &str, bool), Decimal> = BTreeMap::new();
    for (t, note) in txs {
        if is_spending(t, &kind) {
            for tag in tags(note) {
                if month.contains(&t.date) {
                    *spent
                        .entry((tag.clone(), t.currency.as_str(), false))
                        .or_default() -= t.amount;
                }
                *spent.entry((tag, t.currency.as_str(), true)).or_default() -= t.amount;
            }
        }
    }
    let mut out: Vec<BudgetLine> = budgets
        .iter()
        .map(|b| {
            let spent = spent
                .get(&(b.tag.clone(), b.currency.as_str(), b.whole))
                .map_or(Decimal::ZERO, |s| (*s).max(Decimal::ZERO));
            BudgetLine {
                category_id: None,
                tag: Some(b.tag.clone()),
                currency: b.currency.clone(),
                spent,
                limit: Some(b.amount),
                remaining: Some(b.amount - spent),
                whole: b.whole,
            }
        })
        .collect();
    out.sort_by(|a, b| a.currency.cmp(&b.currency).then(b.spent.cmp(&a.spent)));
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
    fn a_tag_budget_adds_up_the_spending_that_carries_the_tag() {
        let d = |s: &str| s.parse::<Decimal>().unwrap();
        let (categories, _) = crate::categories::defaults();
        let income = categories
            .iter()
            .find(|c| c.kind == CategoryKind::Income)
            .unwrap()
            .id;
        let tx = |amount: &str, category_id| Transaction {
            id: crate::new_id(),
            account_id: crate::new_id(),
            date: chrono::NaiveDate::from_ymd_opt(2026, 12, 5).unwrap(),
            description: "x".into(),
            amount: d(amount),
            currency: "BRL".into(),
            pending: false,
            category_id,
            provider_category: None,
            counterpart: None,
            installment: None,
        };
        let (hotel, gas, refund, salary, other) = (
            tx("-900", None),
            tx("-150.50", None),
            tx("50", None),
            tx("3000", Some(income)),
            tx("-70", None),
        );
        let flight = Transaction {
            date: chrono::NaiveDate::from_ymd_opt(2026, 9, 20).unwrap(),
            ..tx("-2000", None)
        };
        let month = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()
            ..chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        let txs = [
            (&flight, "#viagem"), // months ago: only a budget for the whole of it counts this
            (&hotel, "Pousada #Viagem #familia"),
            (&gas, "#viagem"),
            (&refund, "estorno #viagem"), // money in, uncategorized: not spending
            (&salary, "#viagem"),         // income never counts
            (&other, "#viagens"),         // another tag
        ];
        let budgets = [
            TagBudget::new("#Viagem", "BRL", d("1000")).unwrap(),
            TagBudget::new("família", "BRL", d("2000")).unwrap(),
            TagBudget::new("viagem", "USD", d("100")).unwrap(),
        ];
        assert_eq!(budgets[0].tag, "viagem"); // typed with or without the #, any case
        assert_eq!(budgets[1].tag, "familia");
        assert_eq!(TagBudget::new(" # ", "BRL", d("1")), None);
        let got = tag_lines(&txs, &month, &categories, &budgets);
        let whole = TagBudget {
            whole: true,
            amount: d("5000"),
            ..budgets[0].clone()
        };
        let all = &tag_lines(&txs, &month, &categories, &[whole])[0];
        assert_eq!(
            (all.whole, all.spent, all.remaining),
            (true, d("3050.50"), Some(d("1949.50")))
        );
        let line = |tag: &str, cur: &str| {
            got.iter()
                .find(|l| l.tag.as_deref() == Some(tag) && l.currency == cur)
                .unwrap()
        };
        assert_eq!(line("viagem", "BRL").spent, d("1050.50"));
        assert_eq!(line("viagem", "BRL").remaining, Some(d("-50.50")));
        assert_eq!(line("familia", "BRL").spent, d("900")); // the hotel counts in both
        assert_eq!(line("viagem", "USD").spent, Decimal::ZERO);
        assert_eq!(got.len(), 3);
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
