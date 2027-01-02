//! Fake data for demo mode and screenshots. Never real people or real balances.

use chrono::{Datelike, Days, Months, NaiveDate, Weekday};
use rust_decimal::Decimal;

use crate::b3::{Quote, Trade, TradeKind};
use crate::{Account, AccountKind, AssetClass, Holding, Snapshot, Transaction, new_id, stable_id};

/// Four months of fake activity on the demo checking account and card, dated relative to
/// `today`: salary, rent and bills every month, subscriptions (one got pricier), and
/// everyday spending that varies.
pub fn transactions(accounts: &[Account], today: NaiveDate) -> Vec<Transaction> {
    let find = |kind| accounts.iter().find(|a| a.kind == kind);
    let (Some(checking), Some(card)) = (find(AccountKind::Checking), find(AccountKind::CreditCard))
    else {
        return Vec::new();
    };
    let this_month = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
    // (account, day of month, description, amount, wobble)
    #[rustfmt::skip]
    let monthly: &[(&Account, u64, &str, f64, f64)] = &[
        (checking, 5, "Salário ACME LTDA", 8500.0, 0.0),
        (checking, 6, "Aluguel apartamento", -2800.0, 0.0),
        (checking, 8, "Pagamento de fatura", -1650.0, 0.12),
        (card, 8, "Pagamento de fatura", 1650.0, 0.12),
        (checking, 10, "Enel Distribuição SP", -212.8, 0.15),
        (checking, 12, "Vivo Fibra", -129.99, 0.0),
        (checking, 12, "Rendimentos poupança", 61.37, 0.05),
        (card, 3, "NETFLIX.COM", -55.9, 0.0),
        (card, 7, "Spotify", -21.9, 0.0),
        (card, 15, "Smart Fit", -119.9, 0.0),
        (card, 22, "Amazon Marketplace", -249.0, 0.5),
    ];
    // (account, every n days, first one n days ago, description, amount, wobble)
    #[rustfmt::skip]
    let routine: &[(&Account, u64, u64, &str, f64, f64)] = &[
        (checking, 7, 2, "Supermercado Pão de Açúcar", -387.42, 0.25),
        (card, 4, 1, "IFD*IFOOD CLUB", -68.9, 0.35),
        (card, 3, 2, "UBER *TRIP", -23.45, 0.4),
        (card, 14, 10, "Posto Shell", -250.0, 0.1),
        (card, 21, 13, "Cinema Kinoplex", -64.0, 0.0),
        (card, 17, 6, "Drogasil 1234", -89.1, 0.4),
    ];
    let mut rows: Vec<(&Account, NaiveDate, String, f64)> = Vec::new();
    for m in 0..4u32 {
        let month = this_month - Months::new(m);
        for (k, &(account, day, description, amount, wobble)) in monthly.iter().enumerate() {
            let date = month + Days::new(day - 1);
            let mut amount = amount * (1.0 + wobble * ((m * 7 + k as u32) as f64).sin());
            if description == "NETFLIX.COM" && m > 0 {
                amount = -44.9; // the price went up this month
            }
            rows.push((account, date, description.into(), amount));
        }
    }
    for (k, &(account, every, first, description, amount, wobble)) in routine.iter().enumerate() {
        for n in 0..(120 / every) {
            // Irregular on purpose: everyday spending must not look like a subscription.
            let date = today - Days::new(first + n * every + (n * n + k as u64) % 3);
            let amount = amount * (1.0 + wobble * ((n * n) as f64 * 0.7 + k as f64 * 1.3).sin());
            rows.push((account, date, description.into(), amount));
        }
    }
    rows.push((
        checking,
        today - Days::new(1),
        "Pix enviado - Maria Souza".into(),
        -150.0,
    ));
    rows.push((card, today, "Loja do Zé".into(), -45.0));
    // The card's bill closes on the 7th: what was bought since then is still open.
    let closed = [this_month, this_month - Months::new(1)]
        .map(|m| m + Days::new(6))
        .into_iter()
        .find(|d| *d <= today)
        .unwrap_or(today);
    rows.into_iter()
        .filter(|(_, date, ..)| *date <= today)
        .map(|(account, date, description, amount)| Transaction {
            id: new_id(),
            account_id: account.id,
            date,
            pending: date == today || (account.id == card.id && date > closed),
            description,
            amount: format!("{amount:.2}").parse().expect("formatted decimal"),
            currency: account.currency.clone(),
            category_id: None,
            provider_category: None,
            counterpart: None,
            installment: None,
        })
        .collect()
}

/// The demo card's last closed bill: closed on the latest 7th (as [`transactions`] marks its
/// purchases) and due a week later, which may be behind `today`.
pub fn bills(accounts: &[Account], today: NaiveDate) -> Vec<crate::CardBill> {
    let Some(card) = accounts.iter().find(|a| a.kind == AccountKind::CreditCard) else {
        return Vec::new();
    };
    let this_month = NaiveDate::from_ymd_opt(today.year(), today.month(), 14).unwrap_or(today);
    let due = if this_month - Days::new(7) <= today {
        this_month
    } else {
        this_month - Months::new(1)
    };
    vec![crate::CardBill {
        account_id: card.id,
        due_date: due,
        total: -card.balance,
        minimum: Some((-card.balance * Decimal::new(15, 2)).round_dp(2)),
    }]
}

/// Stable ids, so demo data can be found and removed once real data arrives.
pub fn accounts() -> Vec<Account> {
    let a = |name: &str, institution: &str, kind, currency: &str, balance: &str| Account {
        id: stable_id(&format!("demo:account:{institution}:{name}")),
        name: name.into(),
        institution: institution.into(),
        kind,
        currency: currency.into(),
        balance: balance.parse().expect("valid demo decimal"),
        credit_limit: (kind == AccountKind::CreditCard).then(|| Decimal::from(8000)),
    };
    vec![
        a(
            "Conta corrente",
            "Nubank",
            AccountKind::Checking,
            "BRL",
            "4231.57",
        ),
        a("Poupança", "Itaú", AccountKind::Savings, "BRL", "12500.00"),
        a(
            "Cartão de crédito",
            "Nubank",
            AccountKind::CreditCard,
            "BRL",
            "-1842.30",
        ),
        a(
            "Investimentos",
            "XP",
            AccountKind::Investment,
            "BRL",
            "37102.30",
        ),
        a(
            "Conta global",
            "Wise",
            AccountKind::Checking,
            "USD",
            "1250.00",
        ),
    ]
}

/// A year of daily balances per demo account, ending at each account's current balance.
/// Fake curves: investments grow with some wobble, savings get monthly deposits, checking and
/// card swing with the monthly salary/bill cycle.
pub fn snapshots(accounts: &[Account], today: NaiveDate) -> Vec<Snapshot> {
    use std::f64::consts::TAU;
    let mut out = Vec::new();
    for a in accounts {
        let now: f64 = a.balance.to_string().parse().unwrap_or(0.0);
        for d in 0..=365u64 {
            let t = d as f64;
            let cycle = (TAU * t / 30.0).cos(); // 1 today, swings monthly
            let v = match a.kind {
                AccountKind::Investment => {
                    now * (1.0 - 0.14 * t / 365.0) * (1.0 + 0.02 * (t / 9.0).sin())
                }
                AccountKind::Savings => (now - 500.0 * (t / 30.0).floor()).max(0.0),
                AccountKind::CreditCard => now * (0.6 + 0.4 * cycle),
                AccountKind::Checking | AccountKind::Cash => {
                    now * (1.0 - 0.1 * t / 365.0) * (0.8 + 0.2 * cycle)
                }
            };
            out.push(Snapshot {
                account_id: a.id,
                date: today - Days::new(d),
                currency: a.currency.clone(),
                balance: format!("{v:.2}").parse().expect("formatted decimal"),
            });
        }
    }
    out
}

/// (name, code, class, quantity, value, cost, maturity)
type DemoHolding = (
    &'static str,
    Option<&'static str>,
    AssetClass,
    Option<&'static str>,
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
);

/// Positions of the demo investment account; they sum exactly to its balance.
pub fn holdings(accounts: &[Account]) -> Vec<Holding> {
    let Some(account) = accounts.iter().find(|a| a.kind == AccountKind::Investment) else {
        return Vec::new();
    };
    let dec = |s: &str| s.parse().expect("valid demo decimal");
    #[rustfmt::skip]
    let rows: [DemoHolding; 2] = [
        ("Tesouro IPCA+ 2035", None, AssetClass::Treasury, None, "20512.30", Some("18200.00"), Some("2035-05-15")),
        ("CDB Banco Inter 110% CDI", None, AssetClass::FixedIncome, None, "16590.00", Some("15000.00"), Some("2027-08-02")),
    ];
    rows.iter()
        .map(|&(name, code, class, quantity, value, cost, due)| Holding {
            id: stable_id(&format!("demo:holding:{name}")),
            account_id: account.id,
            name: name.into(),
            code: code.map(Into::into),
            class,
            quantity: quantity.map(dec),
            value: dec(value),
            cost: cost.map(dec),
            currency: account.currency.clone(),
            due_date: due
                .map(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").expect("valid demo date")),
        })
        .collect()
}

/// The demo B3 portfolio; its holdings and history come from `b3_trades` and `b3_prices`.
/// An emergency fund filled by the savings account, and a trip typed by hand.
/// The demo's one tag budget: the trip's notes carry `#viagem`.
pub fn tag_budgets() -> Vec<crate::TagBudget> {
    let whole = |b: crate::TagBudget| crate::TagBudget { whole: true, ..b };
    crate::TagBudget::new("viagem", "BRL", Decimal::from(600))
        .into_iter()
        .chain(crate::TagBudget::new("casa-nova", "BRL", Decimal::from(3000)).map(whole))
        .collect()
}

/// Notes for the demo's transactions: (description, how many of the latest, note).
pub const NOTES: &[(&str, usize, &str)] = &[
    ("Posto Shell", 2, "Viagem para a praia #viagem"),
    ("UBER *TRIP", 3, "#viagem"),
    ("Amazon Marketplace", 2, "Cortinas e luminária #casa-nova"),
    (
        "Pix enviado - Maria Souza",
        1,
        "Presente de aniversário #familia",
    ),
];

/// A car financed a little over a year ago, with one extra payment.
pub fn loans(today: NaiveDate) -> Vec<crate::loans::Loan> {
    let first_due = today
        .with_day(10)
        .and_then(|d| d.checked_sub_months(chrono::Months::new(14)))
        .unwrap_or(today);
    vec![crate::loans::Loan {
        id: stable_id("demo:loan:car"),
        name: "Financiamento do carro".into(),
        owner: None,
        currency: "BRL".into(),
        principal: Decimal::from(52_000),
        monthly_rate: Decimal::new(139, 4),
        months: 48,
        first_due,
        system: crate::loans::System::Price,
        // A bonus went into it half a year ago: fewer installments since.
        extras: vec![crate::loans::Extra {
            id: stable_id("demo:loan:car:extra"),
            date: first_due + chrono::Months::new(8) + chrono::Days::new(5),
            amount: Decimal::from(6_000),
            effect: crate::loans::Effect::Term,
        }],
        unpaid_from: None,
    }]
}

pub fn goals(accounts: &[Account], today: NaiveDate) -> Vec<crate::goals::Goal> {
    let savings = accounts
        .iter()
        .filter(|a| a.kind == AccountKind::Savings)
        .map(|a| a.id)
        .collect();
    vec![
        crate::goals::Goal {
            id: stable_id("demo:goal:emergency"),
            name: "Reserva de emergência".into(),
            currency: "BRL".into(),
            target: None,
            months: Some(6),
            due: None,
            accounts: savings,
            saved: Decimal::ZERO,
        },
        crate::goals::Goal {
            id: stable_id("demo:goal:trip"),
            name: "Viagem ao Japão".into(),
            currency: "BRL".into(),
            target: Some(Decimal::from(30_000)),
            months: None,
            due: today.checked_add_months(chrono::Months::new(18)),
            accounts: Vec::new(),
            saved: Decimal::from(8_400),
        },
    ]
}

pub fn b3_account() -> Account {
    Account {
        id: stable_id("demo:account:B3:B3 portfolio"),
        name: "B3 portfolio".into(),
        institution: "B3".into(),
        kind: AccountKind::Investment,
        currency: "BRL".into(),
        balance: Decimal::ZERO,
        credit_limit: None,
    }
}

/// (ticker, class, price two years ago, growth over the two years, wobble, income per share)
const DEMO_TICKERS: [(&str, AssetClass, f64, f64, f64, f64); 6] = [
    ("ITSA4", AssetClass::Stock, 9.4, 0.18, 0.05, 0.12),
    ("BBAS3", AssetClass::Stock, 26.0, -0.08, 0.07, 0.55),
    ("TAEE11", AssetClass::Stock, 33.5, 0.10, 0.03, 0.95),
    ("BOVA11", AssetClass::Etf, 118.0, 0.12, 0.06, 0.0),
    ("HGLG11", AssetClass::Reit, 158.0, 0.03, 0.04, 1.10),
    ("XPML11", AssetClass::Reit, 108.0, -0.02, 0.05, 0.92),
];

fn demo_start(today: NaiveDate) -> NaiveDate {
    let month = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
    month - Months::new(24)
}

/// Back to Friday when `d` falls on a weekend.
fn weekday(d: NaiveDate) -> NaiveDate {
    match d.weekday() {
        Weekday::Sat => d - Days::new(1),
        Weekday::Sun => d - Days::new(2),
        _ => d,
    }
}

/// A smooth fake price curve per ticker.
fn demo_close(i: usize, start: NaiveDate, day: NaiveDate) -> Decimal {
    let (_, _, base, growth, wobble, _) = DEMO_TICKERS[i];
    let t = (day - start).num_days() as f64 / 730.0;
    let k = i as f64;
    let noise =
        (t * 9.0 + k).sin() + 0.5 * (t * 37.0 + 2.0 * k).sin() + 0.3 * (t * 113.0 + 3.0 * k).sin();
    let v = base * (1.0 + growth * t) * (1.0 + wobble * noise);
    format!("{v:.2}").parse().expect("formatted decimal")
}

/// Daily closes (weekdays) over the last two years for the demo tickers.
pub fn b3_prices(today: NaiveDate) -> Vec<Quote> {
    let start = demo_start(today);
    let days: Vec<NaiveDate> = start
        .iter_days()
        .take_while(|d| *d <= today)
        .filter(|d| !matches!(d.weekday(), Weekday::Sat | Weekday::Sun))
        .collect();
    days.iter()
        .flat_map(|&day| {
            DEMO_TICKERS
                .iter()
                .enumerate()
                .map(move |(i, &(code, class, ..))| Quote {
                    code: code.into(),
                    date: day,
                    close: demo_close(i, start, day),
                    class,
                })
        })
        .collect()
}

/// Two years of fake activity: a first buy of everything, then one purchase a month in
/// turn, monthly fund income, quarterly dividends, three sales (one exempt stock sale,
/// one taxable fund sale, one recent) and one ETF day trade.
pub fn b3_trades(today: NaiveDate) -> Vec<Trade> {
    let account = b3_account().id;
    let start = demo_start(today);
    let mut held = [Decimal::ZERO; 6];
    let mut out = Vec::new();
    let mut push = |date: NaiveDate, kind, i: usize, qty: Decimal, value: Decimal| {
        if date >= today {
            return;
        }
        let signed = match kind {
            TradeKind::Buy => qty,
            TradeKind::Sell => -qty,
            _ => Decimal::ZERO,
        };
        out.push(Trade {
            id: stable_id(&format!("demo:trade:{}", out.len())),
            account_id: account,
            date,
            kind,
            ticker: DEMO_TICKERS[i].0.into(),
            broker: "XP Investimentos".into(),
            quantity: qty,
            signed_qty: signed,
            price: (!kind.is_income()).then(|| (value / qty).round_dp(2)),
            value: Some(value),
        });
    };
    for m in 0..24u32 {
        let month = start + Months::new(m);
        let buy_day = weekday(month + Days::new(9));
        let buys: Vec<(usize, f64)> = if m == 0 {
            (0..6).map(|i| (i, 5000.0)).collect()
        } else {
            vec![((m as usize) % 6, 2500.0)]
        };
        for (i, budget) in buys {
            let price = demo_close(i, start, buy_day);
            let qty =
                Decimal::from((budget / price.to_string().parse::<f64>().unwrap_or(1.0)) as i64);
            held[i] += qty;
            push(buy_day, TradeKind::Buy, i, qty, (qty * price).round_dp(2));
        }
        // (month, ticker, share of the position sold)
        // The last one, a fund sold last month, leaves a DARF due this month.
        for &(when, i, part) in &[(9u32, 1usize, 2i64), (19, 5, 3), (22, 0, 4), (23, 4, 2)] {
            if m == when {
                let day = weekday(month + Days::new(20));
                let qty = (held[i] / Decimal::from(part)).floor();
                held[i] -= qty;
                push(
                    day,
                    TradeKind::Sell,
                    i,
                    qty,
                    (qty * demo_close(i, start, day)).round_dp(2),
                );
            }
        }
        if m == 21 {
            // Bought and sold the same day, 2% up: a day trade, taxed at 20%.
            let day = weekday(month + Days::new(5));
            let cost = (Decimal::from(100) * demo_close(3, start, day)).round_dp(2);
            push(day, TradeKind::Buy, 3, Decimal::from(100), cost);
            let proceeds = (cost * Decimal::new(102, 2)).round_dp(2);
            push(day, TradeKind::Sell, 3, Decimal::from(100), proceeds);
        }
        let pay_day = weekday(month + Days::new(14));
        for (i, &(_, class, .., per_share)) in DEMO_TICKERS.iter().enumerate() {
            let per_share = Decimal::try_from(per_share).unwrap_or_default();
            let kind = match class {
                AssetClass::Reit => TradeKind::FiiIncome,
                _ if m % 3 != 2 || per_share.is_zero() => continue,
                _ if i == 0 => TradeKind::Jcp,
                _ => TradeKind::Dividend,
            };
            if held[i] > Decimal::ZERO {
                push(pay_day, kind, i, held[i], (held[i] * per_share).round_dp(2));
            }
        }
    }
    out
}

/// The brokerage note of the demo's latest sale: its fees, and too little tax withheld to
/// be collected.
pub fn b3_notes(today: NaiveDate) -> Vec<crate::b3::BrokerNote> {
    b3_trades(today)
        .iter()
        .rev()
        .find(|t| t.kind == TradeKind::Sell)
        .map(|t| {
            let value = t.value.unwrap_or_default();
            let fees = (value * Decimal::new(3, 4)).round_dp(2);
            crate::b3::BrokerNote {
                account_id: t.account_id,
                date: t.date,
                fees,
                withheld: Decimal::ZERO,
                net: value - fees,
            }
        })
        .into_iter()
        .collect()
}

/// Daily CDI (percent per day) for the demo period: about 13% a year.
pub fn cdi(today: NaiveDate) -> Vec<(NaiveDate, Decimal)> {
    let rate: Decimal = "0.049".parse().expect("valid demo decimal");
    demo_start(today)
        .iter_days()
        .take_while(|d| *d < today)
        .filter(|d| !matches!(d.weekday(), Weekday::Sat | Weekday::Sun))
        .map(|d| (d, rate))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demo_cards_bill_dates_line_up_on_any_day() {
        let accounts = accounts();
        let card = accounts
            .iter()
            .find(|a| a.kind == AccountKind::CreditCard)
            .unwrap()
            .id;
        let first: NaiveDate = "2026-12-01".parse().unwrap();
        for today in (0..62).map(|d| first + Days::new(d)) {
            let txs = transactions(&accounts, today);
            let closed = bills(&accounts, today);
            let dates = crate::bill_dates(&txs, &[], card, &closed, None, today).unwrap();
            // The closed bill fell due on the 14th after it closed (the latest 7th); the open
            // one is due a month later and closes about a week before.
            assert!(dates.due >= today, "{today}");
            assert_eq!(dates.due, closed[0].due_date + Months::new(1), "{today}");
            let closes = dates
                .closes
                .unwrap_or_else(|| panic!("{today}: no closing day"));
            assert!(
                (6..=9).contains(&closes.day()) && closes >= today,
                "{today}: {closes}"
            );
            assert!(crate::open_cycle(&txs, &[], card, None, dates.last_day(today)).is_some());
        }
    }

    #[test]
    fn demo_holdings_sum_to_the_investment_balance() {
        let accounts = accounts();
        let investment = accounts
            .iter()
            .find(|a| a.kind == AccountKind::Investment)
            .unwrap();
        let sum: rust_decimal::Decimal = holdings(&accounts).iter().map(|h| h.value).sum();
        assert_eq!(sum, investment.balance);
    }

    #[test]
    fn demo_b3_portfolio_holds_what_it_bought_and_sells_only_what_it_has() {
        let today: NaiveDate = "2026-12-12".parse().unwrap();
        let trades = b3_trades(today);
        let (positions, sales) = crate::b3::ledger(&trades);
        assert!(positions.iter().all(|p| p.oversold.is_zero()));
        assert_eq!(
            positions
                .iter()
                .filter(|p| p.quantity > Decimal::ZERO)
                .count(),
            6
        );
        assert_eq!(sales.len(), 5);
        assert_eq!(sales.iter().filter(|s| s.day_trade).count(), 1);
        // The day trade shows in the tax report with its 20% DARF.
        let class = |t: &str| {
            DEMO_TICKERS
                .iter()
                .find(|d| d.0 == t)
                .map_or(AssetClass::Other, |d| d.1)
        };
        let year = crate::b3::tax_year(&trades, 2026, class);
        let day = year
            .months
            .iter()
            .find(|m| !m.day_trade.is_zero())
            .expect("a day-trade month");
        assert!(day.day_trade > Decimal::ZERO && day.darf.is_some());
        // Last month's fund sale leaves a DARF still to pay: the demo has one to show.
        let last = year.months.last().expect("a sale last month");
        assert_eq!((last.month, last.fii > Decimal::ZERO), (11, true));
        assert!(
            last.darf.as_ref().is_some_and(|d| d.due > today),
            "{last:?}"
        );
        assert!(trades.iter().all(|t| t.date < today));
        assert!(trades.iter().any(|t| t.kind == TradeKind::FiiIncome));
        let prices = b3_prices(today);
        assert!(prices.iter().all(|q| q.date <= today));
        assert!(prices.iter().filter(|q| q.code == "BOVA11").count() > 500);
    }

    #[test]
    fn demo_subscriptions_are_the_real_ones() {
        let accounts = accounts();
        let today: NaiveDate = "2026-12-12".parse().unwrap();
        let mut names: Vec<String> =
            crate::recurring::detect(&transactions(&accounts, today), today)
                .into_iter()
                .map(|r| r.name)
                .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "Aluguel apartamento",
                "Enel Distribuição SP",
                "NETFLIX.COM",
                "Pagamento de fatura",
                "Smart Fit",
                "Spotify",
                "Vivo Fibra"
            ]
        );
    }

    #[test]
    fn demo_history_ends_at_current_balances() {
        let accounts = accounts();
        let today: NaiveDate = "2026-12-12".parse().unwrap();
        let snaps = snapshots(&accounts, today);
        for a in &accounts {
            let last = snaps
                .iter()
                .find(|s| s.account_id == a.id && s.date == today)
                .unwrap();
            assert_eq!(last.balance, a.balance, "{}", a.name);
        }
    }
}
