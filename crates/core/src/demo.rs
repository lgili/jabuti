//! Fake data for demo mode and screenshots. Never real people or real balances.

use chrono::{Days, NaiveDate};

use crate::{Account, AccountKind, Transaction, new_id};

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
            },
        )
        .collect()
}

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
