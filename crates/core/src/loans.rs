//! Loans and financing (car, house, personal credit): the installment schedule from what
//! the contract says (amount, monthly rate, months, first due date, Price or SAC), and where
//! it stands today. Typed by hand: Open Finance doesn't bring contracts in yet.

use std::collections::BTreeMap;

use chrono::{Months, NaiveDate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum System {
    /// Same installment every month (most personal loans and car financing).
    Price,
    /// Same amortization every month, so installments shrink (most house financing).
    Sac,
}

impl System {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Price => "price",
            Self::Sac => "sac",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "price" => Some(Self::Price),
            "sac" => Some(Self::Sac),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Loan {
    pub id: Uuid,
    pub name: String,
    /// Who owes it; `None` = shared.
    pub owner: Option<String>,
    pub currency: String,
    /// What was borrowed (financed).
    pub principal: Decimal,
    /// Interest per month, as a fraction (1.5% = 0.015).
    pub monthly_rate: Decimal,
    pub months: u32,
    pub first_due: NaiveDate,
    pub system: System,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Installment {
    /// 1-based.
    pub number: u32,
    pub due: NaiveDate,
    pub payment: Decimal,
    pub interest: Decimal,
    pub amortization: Decimal,
    /// What is still owed after paying it.
    pub balance: Decimal,
}

fn cents(d: Decimal) -> Decimal {
    d.round_dp(2)
}

/// The whole schedule; the last installment takes whatever rounding left over.
pub fn schedule(loan: &Loan) -> Vec<Installment> {
    let n = loan.months.max(1);
    let i = loan.monthly_rate;
    let p = loan.principal;
    let price_payment = if i.is_zero() {
        cents(p / Decimal::from(n))
    } else {
        // P·i·(1+i)^n / ((1+i)^n − 1), with the power by repeated products (n ≤ a few hundred).
        let growth = (0..n).fold(Decimal::ONE, |g, _| g * (Decimal::ONE + i));
        cents(p * i * growth / (growth - Decimal::ONE))
    };
    let sac_amortization = cents(p / Decimal::from(n));
    let mut balance = p;
    (1..=n)
        .map(|k| {
            let interest = cents(balance * i);
            let amortization = if k == n {
                balance
            } else {
                match loan.system {
                    System::Price => (price_payment - interest).min(balance),
                    System::Sac => sac_amortization.min(balance),
                }
            };
            balance -= amortization;
            Installment {
                number: k,
                due: loan
                    .first_due
                    .checked_add_months(Months::new(k - 1))
                    .unwrap_or(loan.first_due),
                payment: interest + amortization,
                interest,
                amortization,
                balance,
            }
        })
        .collect()
}

/// What was owed at the end of `day`: nothing before the contract (a month before the first
/// installment), then the balance after the installments due by then.
/// shortcut: assumes every installment was paid on its date and none early; record extra
/// payments if people ask for them.
pub fn balance_on(loan: &Loan, schedule: &[Installment], day: NaiveDate) -> Decimal {
    let start = loan
        .first_due
        .checked_sub_months(Months::new(1))
        .unwrap_or(loan.first_due);
    if day < start {
        return Decimal::ZERO;
    }
    schedule
        .iter()
        .take_while(|s| s.due <= day)
        .last()
        .map_or(loan.principal, |s| s.balance)
}

/// A loan as it stands today.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LoanLine {
    pub loan: Loan,
    pub schedule: Vec<Installment>,
    /// Installments due by today.
    pub paid: u32,
    pub balance: Decimal,
    pub next: Option<Installment>,
    pub interest_paid: Decimal,
    pub interest_left: Decimal,
    /// Interest per year, compounded: (1 + monthly)^12 − 1, as a fraction.
    pub yearly_rate: Decimal,
    pub last_due: NaiveDate,
}

pub fn loan_line(loan: &Loan, today: NaiveDate) -> LoanLine {
    let schedule = schedule(loan);
    let (done, left): (Vec<&Installment>, Vec<&Installment>) =
        schedule.iter().partition(|s| s.due <= today);
    let yearly_rate =
        (0..12).fold(Decimal::ONE, |g, _| g * (Decimal::ONE + loan.monthly_rate)) - Decimal::ONE;
    LoanLine {
        paid: done.len() as u32,
        balance: balance_on(loan, &schedule, today),
        next: left.first().map(|s| (*s).clone()),
        interest_paid: done.iter().map(|s| s.interest).sum(),
        interest_left: left.iter().map(|s| s.interest).sum(),
        yearly_rate: yearly_rate.round_dp(6),
        last_due: schedule.last().map_or(loan.first_due, |s| s.due),
        loan: loan.clone(),
        schedule,
    }
}

/// Currency -> what is still owed.
pub fn debt(lines: &[LoanLine]) -> BTreeMap<String, Decimal> {
    lines.iter().fold(BTreeMap::new(), |mut m, l| {
        *m.entry(l.loan.currency.clone()).or_insert(Decimal::ZERO) += l.balance;
        m
    })
}

/// The monthly rate for a yearly one (both fractions): (1 + yearly)^(1/12) − 1.
pub fn monthly_from_yearly(yearly: Decimal) -> Option<Decimal> {
    use rust_decimal::prelude::{FromPrimitive, ToPrimitive};
    let y = yearly.to_f64()?;
    Decimal::from_f64((1.0 + y).powf(1.0 / 12.0) - 1.0).map(|m| m.round_dp(10))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Decimal {
        s.parse().unwrap()
    }

    fn loan(system: System) -> Loan {
        Loan {
            id: Uuid::nil(),
            name: "Carro".into(),
            owner: None,
            currency: "BRL".into(),
            principal: d("10000"),
            monthly_rate: d("0.01"),
            months: 12,
            first_due: NaiveDate::from_ymd_opt(2026, 1, 10).unwrap(),
            system,
        }
    }

    #[test]
    fn price_pays_the_same_every_month_and_ends_at_zero() {
        let s = schedule(&loan(System::Price));
        // The textbook figure: 10,000 at 1% a month over 12 months is 888.49 a month.
        assert!(s[..11].iter().all(|i| i.payment == d("888.49")));
        assert_eq!(s[0].interest, d("100.00"));
        assert_eq!(s[11].balance, Decimal::ZERO);
        let paid: Decimal = s.iter().map(|i| i.amortization).sum();
        assert_eq!(paid, d("10000"));
        assert!((s[11].payment - d("888.49")).abs() <= d("0.05"));
    }

    #[test]
    fn sac_amortizes_the_same_every_month_so_installments_shrink() {
        let s = schedule(&loan(System::Sac));
        assert_eq!(s[0].payment, d("933.33")); // 833.33 + 100 of interest
        assert!(s.windows(2).all(|w| w[1].payment < w[0].payment));
        assert_eq!(s[11].balance, Decimal::ZERO);
    }

    #[test]
    fn today_counts_the_installments_due_and_owes_nothing_before_the_contract() {
        let l = loan(System::Price);
        let s = schedule(&l);
        let day = |m, dd| NaiveDate::from_ymd_opt(2026, m, dd).unwrap();
        assert_eq!(
            balance_on(&l, &s, NaiveDate::from_ymd_opt(2025, 12, 9).unwrap()),
            Decimal::ZERO
        );
        assert_eq!(
            balance_on(&l, &s, NaiveDate::from_ymd_opt(2025, 12, 20).unwrap()),
            d("10000")
        );
        let line = loan_line(&l, day(3, 15));
        assert_eq!(line.paid, 3);
        assert_eq!(line.balance, s[2].balance);
        assert_eq!(line.next.as_ref().unwrap().number, 4);
        assert_eq!(
            line.interest_paid + line.interest_left,
            s.iter().map(|i| i.interest).sum::<Decimal>()
        );
        assert_eq!(line.yearly_rate, d("0.126825"));
        assert_eq!(line.last_due, day(12, 10));
        // A yearly rate turns into the monthly one that compounds to it.
        let m = monthly_from_yearly(d("0.126825")).unwrap();
        assert!((m - d("0.01")).abs() < d("0.000001"));
    }
}
