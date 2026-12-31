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

/// What an extra payment shortens: the bank asks which when you make one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    /// Same installments, fewer of them.
    Term,
    /// Same number of installments, each smaller.
    Installment,
}

impl Effect {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Term => "term",
            Self::Installment => "installment",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "term" => Some(Self::Term),
            "installment" => Some(Self::Installment),
            _ => None,
        }
    }
}

/// A payment on top of the installments, straight off what is owed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Extra {
    pub id: Uuid,
    pub date: NaiveDate,
    pub amount: Decimal,
    pub effect: Effect,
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
    /// Extra payments made (or planned), in any order.
    #[serde(default)]
    pub extras: Vec<Extra>,
    /// Behind on it: the installments from this number on haven't been paid.
    #[serde(default)]
    pub unpaid_from: Option<u32>,
}

impl Loan {
    /// Whether an installment is due and unpaid on `day`.
    pub fn overdue(&self, s: &Installment, day: NaiveDate) -> bool {
        s.due <= day && self.unpaid_from.is_some_and(|k| s.number >= k)
    }

    /// One installment missed (`paid: false`: the last one due by `today`, unless already
    /// behind) or one caught up with; `Err` when none is due yet.
    pub fn mark(&mut self, paid: bool, today: NaiveDate) -> Result<(), &'static str> {
        let due = schedule(self).iter().filter(|s| s.due <= today).count() as u32;
        self.unpaid_from = match (self.unpaid_from, paid) {
            (None, false) if due == 0 => return Err("no installment is due yet"),
            (None, false) => Some(due),
            (Some(k), true) => Some(k + 1).filter(|k| *k <= due),
            (kept, _) => kept,
        };
        Ok(())
    }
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

/// The Price installment for `balance` over `n` months: P·i·(1+i)^n / ((1+i)^n − 1), with
/// the power by repeated products (n ≤ a few hundred).
fn price_payment(balance: Decimal, i: Decimal, n: u32) -> Decimal {
    if i.is_zero() {
        return cents(balance / Decimal::from(n));
    }
    let growth = (0..n).fold(Decimal::ONE, |g, _| g * (Decimal::ONE + i));
    cents(balance * i * growth / (growth - Decimal::ONE))
}

/// How many installments of the current size it takes to clear `balance`.
fn months_to_clear(
    mut balance: Decimal,
    i: Decimal,
    system: System,
    price: Decimal,
    sac: Decimal,
) -> u32 {
    let mut n = 0;
    while balance > Decimal::ZERO {
        let amortization = match system {
            System::Price => price - cents(balance * i),
            System::Sac => sac,
        };
        if amortization <= Decimal::ZERO {
            return u32::MAX; // the installment doesn't cover the interest: keep the term
        }
        balance -= amortization;
        n += 1;
    }
    n
}

/// The whole schedule; the last installment takes whatever rounding left over. An extra
/// payment comes off what is owed before the next installment, then either the term
/// shrinks (same installment) or the installments do (same term).
/// shortcut: an extra payment counts from the installment date before it, not its own day,
/// so that month's interest is a few reais off the bank's; count interest by the day if the
/// difference bothers someone.
pub fn schedule(loan: &Loan) -> Vec<Installment> {
    let i = loan.monthly_rate;
    let mut left = loan.months.max(1);
    let mut balance = loan.principal;
    let mut price = price_payment(balance, i, left);
    let mut sac = cents(balance / Decimal::from(left));
    let mut extras: Vec<&Extra> = loan.extras.iter().collect();
    extras.sort_by_key(|e| e.date);
    let mut extras = extras.into_iter().peekable();
    let mut out = Vec::new();
    while left > 0 {
        let number = out.len() as u32 + 1;
        let due = loan
            .first_due
            .checked_add_months(Months::new(number - 1))
            .unwrap_or(loan.first_due);
        while let Some(e) = extras.next_if(|e| e.date < due) {
            balance -= e.amount.min(balance);
            if balance.is_zero() {
                return out; // paid off early
            }
            match e.effect {
                Effect::Installment => {
                    price = price_payment(balance, i, left);
                    sac = cents(balance / Decimal::from(left));
                }
                Effect::Term => {
                    left = left.min(months_to_clear(balance, i, loan.system, price, sac))
                }
            }
        }
        let interest = cents(balance * i);
        let amortization = if left == 1 {
            balance
        } else {
            match loan.system {
                System::Price => (price - interest).min(balance),
                System::Sac => sac.min(balance),
            }
        };
        balance -= amortization;
        left -= 1;
        out.push(Installment {
            number,
            due,
            payment: interest + amortization,
            interest,
            amortization,
            balance,
        });
    }
    out
}

/// What was owed at the end of `day`: nothing before the contract (a month before the first
/// installment), then the balance after the installments due and the extra payments made
/// by then, plus the installments overdue that day.
/// shortcut: an overdue installment is owed at its own amount; the bank's fine and late
/// interest aren't guessed.
pub fn balance_on(loan: &Loan, schedule: &[Installment], day: NaiveDate) -> Decimal {
    let start = loan
        .first_due
        .checked_sub_months(Months::new(1))
        .unwrap_or(loan.first_due);
    if day < start {
        return Decimal::ZERO;
    }
    // An installment's balance is before the extra payments that came after it.
    let (owed, since) = schedule
        .iter()
        .take_while(|s| s.due <= day)
        .last()
        .map_or((loan.principal, NaiveDate::MIN), |s| (s.balance, s.due));
    let extra: Decimal = loan
        .extras
        .iter()
        .filter(|e| e.date >= since && e.date <= day)
        .map(|e| e.amount)
        .sum();
    let overdue: Decimal = schedule
        .iter()
        .filter(|s| loan.overdue(s, day))
        .map(|s| s.payment)
        .sum();
    (owed - extra).max(Decimal::ZERO) + overdue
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
    /// What the extra payments spare, against the contract paid as written.
    pub saved_interest: Decimal,
    pub saved_months: u32,
    /// Installments due and not paid, what they add up to and since when.
    pub overdue: u32,
    pub overdue_amount: Decimal,
    pub overdue_since: Option<NaiveDate>,
}

pub fn loan_line(loan: &Loan, today: NaiveDate) -> LoanLine {
    let schedule = schedule(loan);
    let saved = if loan.extras.is_empty() {
        saved(&schedule, &schedule)
    } else {
        let plain = Loan {
            extras: Vec::new(),
            ..loan.clone()
        };
        saved(&self::schedule(&plain), &schedule)
    };
    let (due, left): (Vec<&Installment>, Vec<&Installment>) =
        schedule.iter().partition(|s| s.due <= today);
    let (late, done): (Vec<&Installment>, Vec<&Installment>) =
        due.into_iter().partition(|s| loan.overdue(s, today));
    let interest = |s: &[&Installment]| s.iter().map(|s| s.interest).sum::<Decimal>();
    let yearly_rate =
        (0..12).fold(Decimal::ONE, |g, _| g * (Decimal::ONE + loan.monthly_rate)) - Decimal::ONE;
    LoanLine {
        paid: done.len() as u32,
        balance: balance_on(loan, &schedule, today),
        next: left.first().map(|s| (*s).clone()),
        interest_paid: interest(&done),
        interest_left: interest(&left) + interest(&late),
        overdue: late.len() as u32,
        overdue_amount: late.iter().map(|s| s.payment).sum(),
        overdue_since: late.first().map(|s| s.due),
        yearly_rate: yearly_rate.round_dp(6),
        last_due: schedule.last().map_or(loan.first_due, |s| s.due),
        saved_interest: saved.interest,
        saved_months: saved.months,
        loan: loan.clone(),
        schedule,
    }
}

/// Interest and installments one schedule spares against another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Saved {
    pub interest: Decimal,
    pub months: u32,
}

fn saved(before: &[Installment], after: &[Installment]) -> Saved {
    let interest = |s: &[Installment]| s.iter().map(|i| i.interest).sum::<Decimal>();
    Saved {
        interest: interest(before) - interest(after),
        months: before.len().saturating_sub(after.len()) as u32,
    }
}

/// What one more extra payment would change, against the loan as it stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExtraEffect {
    pub saved: Saved,
    /// When the loan ends with it; `None`: it pays the loan off.
    pub last_due: Option<NaiveDate>,
    /// The first installment after it, without and with the payment.
    pub payment_before: Option<Decimal>,
    pub payment: Option<Decimal>,
}

pub fn extra_effect(loan: &Loan, extra: Extra) -> ExtraEffect {
    let before = schedule(loan);
    let date = extra.date;
    let mut with = loan.clone();
    with.extras.push(extra);
    let after = schedule(&with);
    let next = |s: &[Installment]| s.iter().find(|i| i.due > date).map(|i| i.payment);
    ExtraEffect {
        saved: saved(&before, &after),
        last_due: after.last().map(|i| i.due).filter(|d| *d > date),
        payment_before: next(&before),
        payment: next(&after),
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
            extras: Vec::new(),
            unpaid_from: None,
        }
    }

    fn extra(date: &str, amount: &str, effect: Effect) -> Extra {
        Extra {
            id: Uuid::nil(),
            date: date.parse().unwrap(),
            amount: d(amount),
            effect,
        }
    }

    #[test]
    fn an_extra_payment_shortens_the_term_or_the_installments() {
        for system in [System::Price, System::Sac] {
            let plain = loan(system);
            let before = schedule(&plain);
            // Paid between the 3rd and 4th installments.
            let owed = before[2].balance;
            let mut term = plain.clone();
            term.extras = vec![extra("2026-03-20", "3000", Effect::Term)];
            let s = schedule(&term);
            assert_eq!(s[..3], before[..3]);
            assert_eq!(s[3].interest, cents((owed - d("3000")) * d("0.01")));
            assert!(s.len() < before.len(), "{system:?}");
            assert_eq!(s.last().unwrap().balance, Decimal::ZERO);
            // The principal is all paid: installments plus the extra.
            let amortized: Decimal = s.iter().map(|i| i.amortization).sum();
            assert_eq!(amortized + d("3000"), d("10000"));
            if system == System::Price {
                assert_eq!(s[3].payment, before[3].payment);
            }

            let mut smaller = plain.clone();
            smaller.extras = vec![extra("2026-03-20", "3000", Effect::Installment)];
            let s = schedule(&smaller);
            assert_eq!(s.len(), before.len());
            assert!(s[3].payment < before[3].payment);
            assert_eq!(s.last().unwrap().balance, Decimal::ZERO);

            // What is owed drops on the day of the payment, not at the next installment.
            let day = |dd| NaiveDate::from_ymd_opt(2026, 3, dd).unwrap();
            assert_eq!(balance_on(&term, &schedule(&term), day(19)), owed);
            assert_eq!(
                balance_on(&term, &schedule(&term), day(20)),
                owed - d("3000")
            );

            let line = loan_line(&term, day(25));
            assert!(line.saved_interest > Decimal::ZERO && line.saved_months > 0);
            let effect = extra_effect(&plain, extra("2026-03-20", "3000", Effect::Term));
            assert_eq!(effect.saved.interest, line.saved_interest);
            assert_eq!(effect.last_due, Some(line.last_due));
        }
    }

    #[test]
    fn an_extra_payment_of_all_that_is_owed_ends_the_loan() {
        let mut l = loan(System::Price);
        l.extras = vec![extra("2026-03-20", "999999", Effect::Term)];
        let s = schedule(&l);
        assert_eq!(s.len(), 3);
        let today = NaiveDate::from_ymd_opt(2026, 4, 1).unwrap();
        let line = loan_line(&l, today);
        assert_eq!((line.balance, line.next), (Decimal::ZERO, None));
        let effect = extra_effect(&loan(System::Price), l.extras[0].clone());
        assert_eq!((effect.last_due, effect.payment), (None, None));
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

    #[test]
    fn a_missed_installment_is_still_owed_until_it_is_caught_up_with() {
        let mut l = loan(System::Price);
        let s = schedule(&l);
        let day = |m, dd| NaiveDate::from_ymd_opt(2026, m, dd).unwrap();
        assert!(l.mark(false, day(1, 9)).is_err()); // nothing due yet
        // March's installment (the 3rd) wasn't paid.
        l.mark(false, day(3, 15)).unwrap();
        l.mark(false, day(3, 16)).unwrap(); // said twice: still the same one
        assert_eq!(l.unpaid_from, Some(3));
        let line = loan_line(&l, day(3, 15));
        assert_eq!((line.paid, line.overdue), (2, 1));
        assert_eq!(line.overdue_amount, s[2].payment);
        assert_eq!(line.overdue_since, Some(day(3, 10)));
        assert_eq!(line.balance, s[2].balance + s[2].payment);
        assert_eq!(
            line.interest_paid + line.interest_left,
            s.iter().map(|i| i.interest).sum::<Decimal>()
        );
        // Before it fell due nothing was late; a month on, April's is late too.
        assert_eq!(balance_on(&l, &s, day(3, 9)), s[1].balance);
        let later = loan_line(&l, day(4, 20));
        assert_eq!(
            (later.overdue, later.overdue_amount),
            (2, s[2].payment + s[3].payment)
        );
        // Both are due today on the calendar, ahead of May's.
        let events = crate::calendar::installments(std::slice::from_ref(&later), day(4, 20), 30);
        assert_eq!(
            events.iter().map(|e| e.date).collect::<Vec<_>>(),
            [day(4, 20), day(4, 20), day(5, 10)]
        );
        // One paid: April's is left. The other paid: up to date again.
        l.mark(true, day(4, 20)).unwrap();
        assert_eq!(loan_line(&l, day(4, 20)).overdue, 1);
        l.mark(true, day(4, 20)).unwrap();
        assert_eq!(l.unpaid_from, None);
        assert_eq!(loan_line(&l, day(4, 20)).balance, s[3].balance);
        l.mark(true, day(4, 20)).unwrap(); // nothing to catch up with
        assert_eq!(l.unpaid_from, None);
    }
}
