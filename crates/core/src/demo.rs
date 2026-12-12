//! Fake data for demo mode and screenshots. Never real people or real balances.

use crate::{Account, AccountKind, new_id};

pub fn accounts() -> Vec<Account> {
    let a = |name: &str, institution: &str, kind, currency: &str, balance: &str| Account {
        id: new_id(),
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
