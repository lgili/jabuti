//! Jabuti domain types. Pure: no I/O, no clock, no network.
//!
//! Money is always `Decimal` (never `f64`) and serializes as a string, so the UI never
//! does float math on balances.

use std::collections::BTreeMap;
use std::str::FromStr;

pub use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub mod alerts;
pub mod b3;
pub mod budgets;
pub mod calendar;
pub mod categories;
pub mod demo;
pub mod flows;
pub mod goals;
pub mod history;
pub mod investments;
pub mod irpf;
pub mod loans;
pub mod plan;
pub mod recurring;
pub mod returns;
pub mod screener;
pub mod tax;

pub use budgets::{Budget, BudgetLine, TagBudget};
pub use categories::{Category, CategoryKind, CategoryTotal, Rule};
pub use flows::{Flow, MonthFlows};
pub use history::{Change, NetWorthPoint, Snapshot};
pub use investments::{AssetClass, ClassTotal, Holding};
pub use recurring::{Period, Recurring};

/// Time-ordered id (UUIDv7): sortable, and safe to create on any device without a server.
pub fn new_id() -> Uuid {
    Uuid::now_v7()
}

const NAMESPACE: Uuid = Uuid::from_u128(0x6a61_6275_7469_4f4e_a7c1_9d2b_3e5f_0001);

/// Deterministic id for data that comes from an outside source (UUIDv5 of `key`).
/// Re-syncing the same record never duplicates it, and two devices syncing the same bank
/// produce the same id. Key format: `"<provider>:<kind>:<external id>"`.
pub fn stable_id(key: &str) -> Uuid {
    Uuid::new_v5(&NAMESPACE, key.as_bytes())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountKind {
    Checking,
    Savings,
    CreditCard,
    Investment,
    Cash,
}

impl AccountKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Checking => "checking",
            Self::Savings => "savings",
            Self::CreditCard => "credit_card",
            Self::Investment => "investment",
            Self::Cash => "cash",
        }
    }
}

impl FromStr for AccountKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "checking" => Self::Checking,
            "savings" => Self::Savings,
            "credit_card" => Self::CreditCard,
            "investment" => Self::Investment,
            "cash" => Self::Cash,
            other => return Err(format!("unknown account kind: {other}")),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: Uuid,
    pub name: String,
    pub institution: String,
    pub kind: AccountKind,
    /// ISO 4217 code, e.g. "BRL".
    pub currency: String,
    /// Signed: what you owe (credit card) is negative.
    pub balance: Decimal,
    /// A credit card's total limit, when the bank says it.
    #[serde(default)]
    pub credit_limit: Option<Decimal>,
}

/// A credit card's latest bill (fatura). The card's balance is the whole used limit, which
/// also counts purchases in the open cycle and future installments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardBill {
    pub account_id: Uuid,
    pub due_date: NaiveDate,
    pub total: Decimal,
    pub minimum: Option<Decimal>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transaction {
    pub id: Uuid,
    pub account_id: Uuid,
    pub date: NaiveDate,
    pub description: String,
    /// Signed from the account's point of view: money out (spending) is negative.
    pub amount: Decimal,
    pub currency: String,
    /// Not settled yet (open card bill, scheduled debit). May still change or vanish.
    pub pending: bool,
    /// Set by a rule or by hand. A re-sync never overwrites it.
    pub category_id: Option<Uuid>,
    /// The source's own category code (Pluggy's 8-digit id), used when no rule matches.
    #[serde(default)]
    pub provider_category: Option<String>,
    /// Document (CPF/CNPJ digits) of the other side of a PIX/TED, when the bank reports it.
    #[serde(default)]
    pub counterpart: Option<String>,
    /// Card installment as "3/10".
    #[serde(default)]
    pub installment: Option<String>,
}

/// A link to a bank aggregator item (one bank login of one person).
/// The provider credentials live in the OS keychain under `owner`, never here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BankConnection {
    pub id: Uuid,
    /// Whose aggregator account this is (e.g. "Luiz", "Ana"); the keychain key.
    pub owner: String,
    pub provider: String,
    pub item_id: String,
    pub institution: Option<String>,
    pub status: Option<String>,
    /// When the user must re-authorize (yearly for Meu Pluggy). ISO 8601.
    pub consent_expires_at: Option<String>,
    /// Unix ms of the last successful sync.
    pub last_synced_at: Option<i64>,
    pub last_error: Option<String>,
}

/// Net worth per currency. Currencies are never mixed without an explicit FX rate.
pub fn net_worth(accounts: &[Account]) -> BTreeMap<String, Decimal> {
    let mut totals = BTreeMap::new();
    for a in accounts {
        *totals.entry(a.currency.clone()).or_insert(Decimal::ZERO) += a.balance;
    }
    totals
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acct(currency: &str, balance: &str) -> Account {
        Account {
            id: new_id(),
            name: "x".into(),
            institution: "x".into(),
            kind: AccountKind::Checking,
            currency: currency.into(),
            balance: balance.parse().unwrap(),
            credit_limit: None,
        }
    }

    #[test]
    fn net_worth_is_exact_and_per_currency() {
        let accounts = [acct("BRL", "0.1"), acct("BRL", "0.2"), acct("USD", "-5.00")];
        let nw = net_worth(&accounts);
        assert_eq!(nw["BRL"], "0.3".parse::<Decimal>().unwrap()); // no float drift
        assert_eq!(nw["USD"], "-5.00".parse::<Decimal>().unwrap());
        assert_eq!(nw.len(), 2);
    }

    #[test]
    fn account_kind_roundtrips_through_text() {
        for k in [
            AccountKind::Checking,
            AccountKind::Savings,
            AccountKind::CreditCard,
            AccountKind::Investment,
            AccountKind::Cash,
        ] {
            assert_eq!(k.as_str().parse::<AccountKind>().unwrap(), k);
        }
        assert!("bogus".parse::<AccountKind>().is_err());
    }

    #[test]
    fn balance_serializes_as_string_for_the_ui() {
        let json = serde_json::to_string(&acct("BRL", "1234.50")).unwrap();
        assert!(json.contains(r#""balance":"1234.50""#), "{json}");
        assert!(json.contains(r#""kind":"checking""#), "{json}");
    }

    #[test]
    fn stable_id_is_deterministic_and_distinct() {
        assert_eq!(stable_id("pluggy:account:a"), stable_id("pluggy:account:a"));
        assert_ne!(stable_id("pluggy:account:a"), stable_id("pluggy:account:b"));
    }
}
