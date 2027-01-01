//! Where a month's money came from and where it went (for a Sankey diagram).

use std::collections::BTreeMap;

use chrono::{Datelike, Months, NaiveDate};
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

/// One spending category in a month, against what it usually takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CategoryLine {
    /// `None`: uncategorized.
    pub category_id: Option<Uuid>,
    pub amount: Decimal,
    /// Its average over the three months before (those with any data); `None` with no history.
    pub usual: Option<Decimal>,
    /// `amount - usual`: positive when this month took more.
    pub over: Option<Decimal>,
}

/// A month at a glance: what came in, what went out, what was left.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MonthSummary {
    /// First day of the month.
    pub month: NaiveDate,
    pub income: Decimal,
    pub spending: Decimal,
    /// `income - spending`: negative when more went out than came in.
    pub left: Decimal,
    /// Against the month before; `None` when that month has no data.
    pub income_change: Option<Decimal>,
    pub spending_change: Option<Decimal>,
    /// Income per category, largest first.
    pub sources: Vec<Flow>,
    /// Spending per category, largest first.
    pub categories: Vec<CategoryLine>,
}

/// Several months added up: what came in, went out and was left, and each category's total.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct YearSummary {
    /// How many months it adds up.
    pub months: usize,
    pub income: Decimal,
    pub spending: Decimal,
    pub left: Decimal,
    /// Spending per category, largest first.
    pub categories: Vec<YearLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct YearLine {
    /// `None`: uncategorized.
    pub category_id: Option<Uuid>,
    pub amount: Decimal,
    /// `amount` over the number of months.
    pub monthly: Decimal,
}

/// `None` with fewer than two months: one month is already the Month page itself.
pub fn year_summary(months: &[MonthSummary]) -> Option<YearSummary> {
    if months.len() < 2 {
        return None;
    }
    let count = Decimal::from(months.len());
    let mut by: BTreeMap<Option<Uuid>, Decimal> = BTreeMap::new();
    for line in months.iter().flat_map(|m| &m.categories) {
        *by.entry(line.category_id).or_default() += line.amount;
    }
    let mut categories: Vec<YearLine> = by
        .into_iter()
        .map(|(category_id, amount)| YearLine {
            category_id,
            amount,
            monthly: (amount / count).round_dp(2),
        })
        .collect();
    categories.sort_by_key(|l| std::cmp::Reverse(l.amount));
    let (income, spending) = months.iter().fold((Decimal::ZERO, Decimal::ZERO), |t, m| {
        (t.0 + m.income, t.1 + m.spending)
    });
    Some(YearSummary {
        months: months.len(),
        income,
        spending,
        left: income - spending,
        categories,
    })
}

/// One category in one month.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CategoryMonth {
    /// First day of the month.
    pub month: NaiveDate,
    /// What it took (or brought, for income), refunds netted out; never below zero.
    pub amount: Decimal,
}

/// Who a category's money went to (or came from) in a month.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Payee {
    /// The newest description, as the bank wrote it.
    pub name: String,
    /// Words that find all of theirs; `None` when the description names nobody.
    pub pattern: Option<String>,
    pub count: usize,
    pub amount: Decimal,
}

/// A category over the year and inside one month.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CategoryDetail {
    /// Oldest first, up to `count` months ending at `last`, from the first with anything in it
    /// (or from `month`, if that comes earlier).
    pub months: Vec<CategoryMonth>,
    /// The payees of `month`, the largest first.
    pub payees: Vec<Payee>,
}

/// `txs`: the category's transactions in one currency. `income`: whether money in is what
/// counts (else money out). `month` and `last` are first days of months.
pub fn category_detail(
    txs: &[Transaction],
    income: bool,
    month: NaiveDate,
    last: NaiveDate,
    count: u32,
) -> CategoryDetail {
    let signed = |t: &Transaction| if income { t.amount } else { -t.amount };
    let same =
        |t: &Transaction, m: NaiveDate| (t.date.year(), t.date.month()) == (m.year(), m.month());
    let months: Vec<CategoryMonth> = (0..count)
        .rev()
        .filter_map(|back| last.checked_sub_months(Months::new(back)))
        .map(|m| CategoryMonth {
            month: m,
            amount: txs
                .iter()
                .filter(|t| same(t, m))
                .map(signed)
                .sum::<Decimal>()
                .max(Decimal::ZERO),
        })
        .skip_while(|m| m.amount.is_zero() && m.month < month)
        .collect();
    let mut payees: Vec<Payee> = Vec::new();
    // Newest first, so a payee is named by its latest description.
    let mut of_month: Vec<&Transaction> = txs.iter().filter(|t| same(t, month)).collect();
    of_month.sort_by_key(|t| std::cmp::Reverse(t.date));
    for t in of_month {
        let pattern = crate::categories::suggest_pattern(&t.description);
        let found = payees.iter().position(|p| match &pattern {
            Some(_) => p.pattern == pattern,
            None => p.pattern.is_none() && p.name == t.description,
        });
        let at = found.unwrap_or_else(|| {
            payees.push(Payee {
                name: t.description.clone(),
                pattern,
                count: 0,
                amount: Decimal::ZERO,
            });
            payees.len() - 1
        });
        payees[at].count += 1;
        payees[at].amount += signed(t);
    }
    payees.sort_by_key(|p| std::cmp::Reverse(p.amount));
    CategoryDetail { months, payees }
}

/// The running month by today's day, against the same days of the months before it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Pace {
    /// Today's day of the month.
    pub day: u32,
    /// What went out so far this month.
    pub spent: Decimal,
    /// What had usually gone out by this day: the average of the three months before (those
    /// with any data).
    pub usual: Decimal,
    /// `spent - usual`: positive when this month is ahead.
    pub over: Decimal,
    /// Where the month ends if the rest of it goes as the rest of those months did.
    pub forecast_income: Decimal,
    pub forecast_spending: Decimal,
    /// Negative when more would go out than come in.
    pub forecast_left: Decimal,
}

/// `None` without a month of history to compare with.
pub fn pace(
    txs: &[Transaction],
    categories: &[Category],
    currency: &str,
    today: NaiveDate,
) -> Option<Pace> {
    // (income, spending) of a month's transactions that pass `keep`.
    type InOut = (Decimal, Decimal);
    let totals = |back: u32, keep: &dyn Fn(u32) -> bool| -> Option<InOut> {
        let m = today.with_day(1)?.checked_sub_months(Months::new(back))?;
        let of: Vec<Transaction> = txs
            .iter()
            .filter(|t| {
                (t.date.year(), t.date.month()) == (m.year(), m.month()) && keep(t.date.day())
            })
            .cloned()
            .collect();
        let f = month_flows(&of, categories, currency);
        let sum = |f: &[Flow]| -> Decimal { f.iter().map(|f| f.amount).sum() };
        Some((sum(&f.income), sum(&f.spending)))
    };
    let day = today.day();
    let before: Vec<(InOut, InOut)> = (1..=3)
        .filter_map(|back| Some((totals(back, &|_| true)?, totals(back, &|d| d <= day)?)))
        .filter(|(whole, _)| *whole != (Decimal::ZERO, Decimal::ZERO))
        .collect();
    if before.is_empty() {
        return None;
    }
    let mean = |pick: &dyn Fn(&(InOut, InOut)) -> Decimal| {
        (before.iter().map(pick).sum::<Decimal>() / Decimal::from(before.len())).round_dp(2)
    };
    let (income, spent) = totals(0, &|d| d <= day)?;
    let forecast_income = income + mean(&|(whole, by_day)| whole.0 - by_day.0);
    let forecast_spending = spent + mean(&|(whole, by_day)| whole.1 - by_day.1);
    let usual = mean(&|(_, by_day)| by_day.1);
    Some(Pace {
        day,
        spent,
        usual,
        over: spent - usual,
        forecast_income,
        forecast_spending,
        forecast_left: forecast_income - forecast_spending,
    })
}

/// The `count` months ending at `last` (the first day of a month), oldest first, without the
/// empty months before the first one with data. `txs` should reach three months further back,
/// for the first month's comparisons.
pub fn months(
    txs: &[Transaction],
    categories: &[Category],
    currency: &str,
    last: NaiveDate,
    count: u32,
) -> Vec<MonthSummary> {
    let mut by_month: BTreeMap<(i32, u32), Vec<Transaction>> = BTreeMap::new();
    for t in txs {
        by_month
            .entry((t.date.year(), t.date.month()))
            .or_default()
            .push(t.clone());
    }
    // Oldest first, with the three months of history ahead of the first one shown.
    let flows: Vec<(NaiveDate, MonthFlows)> = (0..count + 3)
        .rev()
        .filter_map(|back| last.checked_sub_months(Months::new(back)))
        .map(|m| {
            let txs = by_month.remove(&(m.year(), m.month())).unwrap_or_default();
            (m, month_flows(&txs, categories, currency))
        })
        .collect();
    let total = |f: &[Flow]| -> Decimal { f.iter().map(|f| f.amount).sum() };
    let empty = |f: &MonthFlows| f.income.is_empty() && f.spending.is_empty();
    flows
        .iter()
        .enumerate()
        .skip(3)
        .skip_while(|(_, (_, f))| empty(f))
        .map(|(i, (month, f))| {
            let before: Vec<&MonthFlows> = flows[i - 3..i]
                .iter()
                .map(|(_, f)| f)
                .filter(|f| !empty(f))
                .collect();
            let previous = Some(&flows[i - 1].1).filter(|p| !empty(p));
            let (income, spending) = (total(&f.income), total(&f.spending));
            MonthSummary {
                month: *month,
                income,
                spending,
                left: income - spending,
                income_change: previous.map(|p| income - total(&p.income)),
                spending_change: previous.map(|p| spending - total(&p.spending)),
                sources: f.income.clone(),
                categories: f
                    .spending
                    .iter()
                    .map(|c| {
                        let usual = (!before.is_empty()).then(|| {
                            let sum: Decimal = before
                                .iter()
                                .flat_map(|b| &b.spending)
                                .filter(|b| b.category_id == c.category_id)
                                .map(|b| b.amount)
                                .sum();
                            (sum / Decimal::from(before.len())).round_dp(2)
                        });
                        CategoryLine {
                            category_id: c.category_id,
                            amount: c.amount,
                            usual,
                            over: usual.map(|u| c.amount - u),
                        }
                    })
                    .collect(),
            }
        })
        .collect()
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

    #[test]
    fn months_compare_with_the_month_before_and_with_the_usual() {
        let cats = defaults().0;
        let id = |slug: &str| Some(crate::stable_id(&format!("default:category:{slug}")));
        let tx = |date: &str, slug: &str, amount: &str| Transaction {
            id: crate::new_id(),
            account_id: Uuid::nil(),
            date: date.parse().unwrap(),
            description: "x".into(),
            amount: amount.parse().unwrap(),
            currency: "BRL".into(),
            pending: false,
            category_id: id(slug),
            provider_category: None,
            counterpart: None,
            installment: None,
        };
        let txs = [
            tx("2026-10-05", "salary", "5000"),
            tx("2026-10-09", "groceries", "-1000"),
            tx("2026-11-05", "salary", "5000"),
            tx("2026-11-09", "groceries", "-1400"),
            tx("2026-12-05", "salary", "6000"),
            tx("2026-12-09", "groceries", "-1500"),
            tx("2026-12-20", "restaurants", "-300"),
        ];
        let got = months(&txs, &cats, "BRL", "2026-12-01".parse().unwrap(), 12);
        let dec = |s: &str| -> Decimal { s.parse().unwrap() };

        // The three months added up, with each category's total and what it takes a month.
        let year = year_summary(&got).unwrap();
        assert_eq!(
            (year.months, year.income, year.spending, year.left),
            (3, dec("16000"), dec("4200"), dec("11800"))
        );
        let lines: Vec<(Option<Uuid>, Decimal, Decimal)> = year
            .categories
            .iter()
            .map(|l| (l.category_id, l.amount, l.monthly))
            .collect();
        assert_eq!(
            lines,
            vec![
                (id("groceries"), dec("3900"), dec("1300")),
                (id("restaurants"), dec("300"), dec("100")),
            ]
        );
        assert_eq!(year_summary(&got[..1]), None);

        // Groceries over the year, and who they went to in December.
        let groceries: Vec<Transaction> = [
            ("2026-10-09", "Mercado Bom 01", "-1000"),
            ("2026-12-03", "Mercado Bom 01", "-700"),
            ("2026-12-09", "MERCADO BOM 02", "-900"),
            ("2026-12-12", "Mercado Bom 01", "100"), // a refund
            ("2026-12-15", "Feira", "-50"),
        ]
        .into_iter()
        .map(|(date, description, amount)| Transaction {
            description: description.into(),
            ..tx(date, "groceries", amount)
        })
        .collect();
        let dec_1 = "2026-12-01".parse().unwrap();
        let detail = category_detail(&groceries, false, dec_1, dec_1, 12);
        let series: Vec<(String, Decimal)> = detail
            .months
            .iter()
            .map(|m| (m.month.to_string(), m.amount))
            .collect();
        assert_eq!(
            series,
            [
                ("2026-10-01".to_owned(), dec("1000")),
                ("2026-11-01".to_owned(), dec("0")),
                ("2026-12-01".to_owned(), dec("1550")),
            ]
        );
        let payees: Vec<(&str, usize, Decimal)> = detail
            .payees
            .iter()
            .map(|p| (p.name.as_str(), p.count, p.amount))
            .collect();
        assert_eq!(
            payees,
            [("Mercado Bom 01", 3, dec("1500")), ("Feira", 1, dec("50"))]
        );
        assert_eq!(detail.payees[0].pattern.as_deref(), Some("mercado bom"));

        // On the 10th of December: 1500 out so far, against 1000 and 1400 by the 10th before.
        let p = pace(&txs, &cats, "BRL", "2026-12-10".parse().unwrap()).unwrap();
        assert_eq!((p.day, p.spent, p.usual), (10, dec("1500"), dec("1200")));
        assert_eq!(p.over, dec("300"));
        // Nothing more came in or went out after the 10th in those months.
        assert_eq!(
            (p.forecast_income, p.forecast_spending, p.forecast_left),
            (dec("6000"), dec("1500"), dec("4500"))
        );
        // On the 4th nothing has moved yet: the salary and the groceries are still to come.
        let p = pace(&txs, &cats, "BRL", "2026-12-04".parse().unwrap()).unwrap();
        assert_eq!((p.spent, p.usual), (dec("0"), dec("0")));
        assert_eq!(
            (p.forecast_income, p.forecast_spending),
            (dec("5000"), dec("1200"))
        );
        // The first month has nothing to compare with.
        assert_eq!(
            pace(&txs, &cats, "BRL", "2026-10-10".parse().unwrap()),
            None
        );

        // The empty months before the first statement are left out.
        let shown: Vec<String> = got.iter().map(|m| m.month.to_string()).collect();
        assert_eq!(shown, ["2026-10-01", "2026-11-01", "2026-12-01"]);
        // Nothing to compare the first month with.
        assert_eq!(
            (got[0].income_change, got[0].categories[0].usual),
            (None, None)
        );

        let last = &got[2];
        assert_eq!(
            (last.income, last.spending, last.left),
            (dec("6000"), dec("1800"), dec("4200"))
        );
        assert_eq!(
            (last.income_change, last.spending_change),
            (Some(dec("1000")), Some(dec("400")))
        );
        // Groceries averaged 1200 over the two months with data; restaurants are new.
        let lines: Vec<(Option<Decimal>, Option<Decimal>)> =
            last.categories.iter().map(|c| (c.usual, c.over)).collect();
        assert_eq!(
            lines,
            [
                (Some(dec("1200")), Some(dec("300"))),
                (Some(dec("0")), Some(dec("300")))
            ]
        );
    }
}
