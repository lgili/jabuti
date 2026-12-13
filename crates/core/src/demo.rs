//! Fake data for demo mode and screenshots. Never real people or real balances.

use chrono::{Days, NaiveDate};

use crate::{Account, AccountKind, AssetClass, Holding, Snapshot, Transaction, new_id, stable_id};

/// A month of fake activity on the demo checking account and card, dated relative to `today`.
pub fn transactions(accounts: &[Account], today: NaiveDate) -> Vec<Transaction> {
    let find = |kind| accounts.iter().find(|a| a.kind == kind);
    let (Some(checking), Some(card)) = (find(AccountKind::Checking), find(AccountKind::CreditCard))
    else {
        return Vec::new();
    };
    #[rustfmt::skip]
    let rows: &[(&Account, u64, &str, &str, bool)] = &[
        (checking, 1, "Pix enviado - Maria Souza", "-150.00", false),
        (checking, 2, "Supermercado Pão de Açúcar", "-387.42", false),
        (checking, 4, "Enel Distribuição SP", "-212.80", false),
        (checking, 5, "Pagamento de fatura", "-1500.00", false),
        (checking, 6, "Aluguel apartamento", "-2800.00", false),
        (checking, 9, "Salário ACME LTDA", "8500.00", false),
        (checking, 12, "Rendimentos poupança", "61.37", false),
        (card, 0, "Loja do Zé", "-45.00", true),
        (card, 1, "IFD*IFOOD CLUB", "-68.90", false),
        (card, 2, "UBER *TRIP", "-23.45", false),
        (card, 3, "NETFLIX.COM", "-55.90", false),
        (card, 5, "Pagamento de fatura", "1500.00", false),
        (card, 7, "Drogasil 1234", "-89.10", false),
        (card, 8, "Amazon Marketplace", "-249.00", false),
        (card, 10, "Posto Shell", "-250.00", false),
        (card, 13, "Cinema Kinoplex", "-64.00", false),
        (card, 15, "IFD*IFOOD CLUB", "-92.40", false),
    ];
    rows.iter()
        .map(
            |&(account, days_ago, description, amount, pending)| Transaction {
                id: new_id(),
                account_id: account.id,
                date: today - Days::new(days_ago),
                description: description.into(),
                amount: amount.parse().expect("valid demo decimal"),
                currency: account.currency.clone(),
                pending,
                category_id: None,
                provider_category: None,
                counterpart: None,
                installment: None,
            },
        )
        .collect()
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
            "85320.10",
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
    let rows: [DemoHolding; 6] = [
        ("Tesouro IPCA+ 2035", None, AssetClass::Treasury, None, "20512.30", Some("18200.00"), Some("2035-05-15")),
        ("CDB Banco Inter 110% CDI", None, AssetClass::FixedIncome, None, "16590.00", Some("15000.00"), Some("2027-08-02")),
        ("iShares Ibovespa", Some("BOVA11"), AssetClass::Etf, Some("120"), "15840.00", Some("14650.00"), None),
        ("Itaúsa PN", Some("ITSA4"), AssetClass::Stock, Some("1500"), "15375.00", Some("13980.00"), None),
        ("XP Malls FII", Some("XPML11"), AssetClass::Reit, Some("80"), "8812.80", Some("9120.00"), None),
        ("CSHG Logística FII", Some("HGLG11"), AssetClass::Reit, Some("50"), "8190.00", Some("7950.00"), None),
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

#[cfg(test)]
mod tests {
    use super::*;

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
