//! Jabuti domain types. Pure: no I/O, no clock, no network.
//!
//! Money is always `Decimal` (never `f64`) and serializes as a string, so the UI never
//! does float math on balances.

use std::collections::BTreeMap;
use std::str::FromStr;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub mod demo;

/// Time-ordered id (UUIDv7): sortable, and safe to create on any device without a server.
pub fn new_id() -> Uuid {
    Uuid::now_v7()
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
}
