//! Pluggy (Open Finance Brasil) bank sync, including the free personal Meu Pluggy connector.
//!
//! Two halves, so the money rules are testable without a network:
//! - [`Client`]: blocking HTTP (`/auth`, `/items`, `/accounts`, cursor-paged `/v2/transactions`);
//! - [`to_domain`]: pure mapping from Pluggy JSON to Jabuti types.
//!
//! Sign rules (docs.pluggy.ai, Dec 2026):
//! - credit card `balance` is the amount owed (positive) -> stored negative;
//! - credit card transaction `amount`: purchase positive, bill payment negative -> negated.
//!   The `type` field (DEBIT/CREDIT) is not reliable for cards, so it is ignored;
//! - bank account transaction `amount`: outflow negative -> kept as is.

use std::collections::BTreeSet;
use std::time::Duration;

use chrono::{DateTime, Days, NaiveDate};
use jabuti_core::{
    Account, AccountKind, AssetClass, BankConnection, CardBill, Holding, Transaction, stable_id,
};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use uuid::Uuid;

pub const PROVIDER: &str = "pluggy";
const BASE: &str = "https://api.pluggy.ai";
/// Days re-fetched before the last sync, so pending transactions that settle are picked up.
const OVERLAP_DAYS: u64 = 10;
const MAX_PAGES: usize = 1000;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Pluggy request failed: {0}")]
    Http(#[from] ureq::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

// ---- Pluggy API shapes (only the fields Jabuti uses) ----

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    pub status: Option<String>,
    pub consent_expires_at: Option<String>,
    pub connector: Option<Connector>,
    pub error: Option<ItemError>,
    /// Products collected by the item, e.g. "INVESTMENTS".
    pub products: Option<Vec<String>>,
    /// Per product: `isUpdated`, `lastUpdatedAt`, `warnings` (codes like "INV_001").
    pub status_detail: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Connector {
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ItemError {
    pub message: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PAccount {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub subtype: Option<String>,
    pub name: String,
    pub marketing_name: Option<String>,
    pub balance: f64,
    pub currency_code: Option<String>,
    pub bank_data: Option<BankData>,
    pub credit_data: Option<CreditData>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BankData {
    /// "260/0001/12345678-9": COMPE bank code / branch / account.
    pub transfer_number: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditData {
    pub brand: Option<String>,
    pub level: Option<String>,
    pub credit_limit: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PTransaction {
    pub id: String,
    /// Open Finance provider id: stabler than `id` across re-authorizations.
    pub provider_id: Option<String>,
    pub date: String,
    pub description: String,
    pub amount: f64,
    pub amount_in_account_currency: Option<f64>,
    pub currency_code: Option<String>,
    pub status: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub category_id: Option<String>,
    pub payment_data: Option<PaymentData>,
    pub credit_card_metadata: Option<CardMetadata>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentData {
    pub payment_method: Option<String>,
    pub payer: Option<Party>,
    pub receiver: Option<Party>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Party {
    pub name: Option<String>,
    pub document_number: Option<Document>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Document {
    pub value: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardMetadata {
    pub installment_number: Option<u32>,
    pub total_installments: Option<u32>,
}

#[derive(Deserialize)]
struct Page<T> {
    results: Vec<T>,
    next: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Auth {
    api_key: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConnectToken {
    access_token: String,
}

#[derive(Deserialize)]
struct PConnector {
    id: i64,
    name: String,
}

/// The free personal-use connector that mirrors a person's Meu Pluggy banks.
pub fn is_meu_pluggy(name: &str) -> bool {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .eq_ignore_ascii_case("meupluggy")
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PBill {
    pub due_date: String,
    pub total_amount: f64,
    pub minimum_payment_amount: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PInvestment {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub subtype: Option<String>,
    pub name: String,
    pub code: Option<String>,
    pub quantity: Option<f64>,
    /// Net of withholding tax; `amount` is gross.
    pub balance: Option<f64>,
    pub amount: Option<f64>,
    pub amount_original: Option<f64>,
    pub currency_code: Option<String>,
    pub due_date: Option<String>,
    pub status: Option<String>,
}

/// Everything fetched for one item in one sync.
#[derive(Debug, Clone)]
pub struct Fetched {
    pub item: Item,
    pub accounts: Vec<(PAccount, Vec<PTransaction>)>,
    /// Every bill the bank reports per card, keyed by Pluggy account id.
    pub bills: Vec<(String, PBill)>,
    pub investments: Vec<PInvestment>,
    /// Why there are no investments, when Pluggy says (see [`investments_issue`]).
    pub investments_issue: Option<String>,
}

// ---- HTTP ----

pub struct Client {
    agent: ureq::Agent,
    api_key: String,
}

impl Client {
    /// Exchanges the app credentials for an API key (valid ~2 h: enough for one sync).
    pub fn login(client_id: &str, client_secret: &str) -> Result<Self> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .into();
        let auth: Auth = agent
            .post(format!("{BASE}/auth"))
            .send_json(serde_json::json!({ "clientId": client_id, "clientSecret": client_secret }))?
            .body_mut()
            .read_json()?;
        Ok(Self {
            agent,
            api_key: auth.api_key,
        })
    }

    fn get<T: DeserializeOwned>(&self, url: &str, query: &[(&str, &str)]) -> Result<T> {
        let mut req = self.agent.get(url).header("X-API-KEY", &self.api_key);
        for (k, v) in query {
            req = req.query(k, v);
        }
        Ok(req.call()?.body_mut().read_json()?)
    }

    /// Short-lived (30 min) token for the Pluggy Connect widget. With `item_id`, the widget
    /// re-authorizes that item instead of creating a new one.
    pub fn connect_token(&self, item_id: Option<&str>) -> Result<String> {
        let body = match item_id {
            Some(id) => serde_json::json!({ "itemId": id }),
            None => serde_json::json!({}),
        };
        let token: ConnectToken = self
            .agent
            .post(format!("{BASE}/connect_token"))
            .header("X-API-KEY", &self.api_key)
            .send_json(body)?
            .body_mut()
            .read_json()?;
        Ok(token.access_token)
    }

    /// Id of the MeuPluggy connector, so the widget can open straight on it.
    pub fn meu_pluggy_connector_id(&self) -> Result<Option<i64>> {
        let page: Page<PConnector> =
            self.get(&format!("{BASE}/connectors"), &[("name", "MeuPluggy")])?;
        Ok(page
            .results
            .into_iter()
            .find(|c| is_meu_pluggy(&c.name))
            .map(|c| c.id))
    }

    /// Fetches the item, its accounts and their transactions dated on/after `since`
    /// (all available history when `None`).
    /// Deletes the item at Pluggy (its bank link); one already gone is fine.
    pub fn delete_item(&self, item_id: &str) -> Result<()> {
        match self
            .agent
            .delete(format!("{BASE}/items/{item_id}"))
            .header("X-API-KEY", &self.api_key)
            .call()
        {
            Ok(_) | Err(ureq::Error::StatusCode(404)) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    /// The item's status alone (e.g. "WAITING_USER_INPUT", "UPDATING", "UPDATED").
    pub fn item_status(&self, item_id: &str) -> Result<Option<String>> {
        let item: Item = self.get(&format!("{BASE}/items/{item_id}"), &[])?;
        Ok(item.status)
    }

    pub fn fetch(&self, item_id: &str, since: Option<NaiveDate>) -> Result<Fetched> {
        let item: Item = self.get(&format!("{BASE}/items/{item_id}"), &[])?;
        let accounts: Page<PAccount> =
            self.get(&format!("{BASE}/accounts"), &[("itemId", item_id)])?;
        let (mut out, mut bills) = (Vec::with_capacity(accounts.results.len()), Vec::new());
        for account in accounts.results {
            if is_card(&account) {
                // Bills are an extra: a connector without them must not fail the whole sync.
                let page: Option<Page<PBill>> = self
                    .get(&format!("{BASE}/bills"), &[("accountId", &account.id)])
                    .ok();
                let all = page.map(|p| p.results).unwrap_or_default();
                bills.extend(all.into_iter().map(|b| (account.id.clone(), b)));
            }
            let txs = self.transactions(&account.id, since)?;
            out.push((account, txs));
        }
        // Like bills, an extra: items without the investments product must still sync, but
        // the reason is kept so "0 investments" can say why.
        let (investments, failed) = match self.investments(item_id) {
            Ok(v) => (v, None),
            Err(e) => (Vec::new(), Some(e)),
        };
        let investments_issue = investments_issue(&item, &investments, failed.as_ref());
        Ok(Fetched {
            item,
            accounts: out,
            bills,
            investments,
            investments_issue,
        })
    }

    fn transactions(
        &self,
        account_id: &str,
        since: Option<NaiveDate>,
    ) -> Result<Vec<PTransaction>> {
        let from = since.map(|d| d.to_string());
        let mut query = vec![("accountId", account_id)];
        if let Some(from) = &from {
            query.push(("dateFrom", from));
        }
        let mut page: Page<PTransaction> = self.get(&format!("{BASE}/v2/transactions"), &query)?;
        let mut out = std::mem::take(&mut page.results);
        for _ in 0..MAX_PAGES {
            let Some(next) = page.next.take() else { break };
            // `next` is the full query string of the following page.
            let next = next.trim_start_matches('?');
            page = self.get(&format!("{BASE}/v2/transactions?{next}"), &[])?;
            out.append(&mut page.results);
        }
        Ok(out)
    }

    /// Investments of an item (numbered pages, unlike transactions).
    fn investments(&self, item_id: &str) -> Result<Vec<PInvestment>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Numbered {
            results: Vec<PInvestment>,
            total_pages: Option<u32>,
        }
        let mut out = Vec::new();
        for page in 1..=MAX_PAGES as u32 {
            let n = page.to_string();
            let got: Numbered = self.get(
                &format!("{BASE}/investments"),
                &[("itemId", item_id), ("pageSize", "500"), ("page", &n)],
            )?;
            out.extend(got.results);
            if page >= got.total_pages.unwrap_or(1) {
                break;
            }
        }
        Ok(out)
    }
}

// ---- Pure mapping ----

/// Why an item has no investments: a Pluggy warning code ("INV_001": no permission,
/// "INV_002": pending authorization at the bank, "INV_003"/"INV_005": not shared,
/// "INV_004": monthly limit), "not_collected" when the item doesn't collect them, or
/// "http_<status>" / "unreadable" when the request failed. `None` when there are investments
/// or nothing explains their absence (the person just has none there).
pub fn investments_issue(
    item: &Item,
    investments: &[PInvestment],
    failed: Option<&Error>,
) -> Option<String> {
    if let Some(Error::Http(e)) = failed {
        return Some(match e {
            ureq::Error::StatusCode(code) => format!("http_{code}"),
            _ => "unreadable".into(),
        });
    }
    if !investments.is_empty() {
        return None;
    }
    fn codes(v: &serde_json::Value, out: &mut Vec<String>) {
        match v {
            serde_json::Value::Object(map) => {
                if let Some(serde_json::Value::String(c)) = map.get("code") {
                    out.push(c.clone());
                }
                map.values().for_each(|v| codes(v, out));
            }
            serde_json::Value::Array(items) => items.iter().for_each(|v| codes(v, out)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    if let Some(detail) = item
        .status_detail
        .as_ref()
        .and_then(|d| d.get("investments"))
    {
        codes(detail, &mut found);
    }
    found.sort();
    found.dedup();
    if !found.is_empty() {
        return Some(found.join(","));
    }
    let collects = item
        .products
        .as_ref()
        .is_none_or(|p| p.iter().any(|p| p.eq_ignore_ascii_case("INVESTMENTS")));
    (!collects).then(|| "not_collected".into())
}

/// Start date for an incremental sync: a few days before the last one, or full history.
pub fn since_for(connection: &BankConnection) -> Option<NaiveDate> {
    let last = DateTime::from_timestamp_millis(connection.last_synced_at?)?.date_naive();
    last.checked_sub_days(Days::new(OVERLAP_DAYS))
}

/// Maps one fetch to Jabuti types. Returns the updated connection (stamped `now_ms`), the
/// accounts, the transactions and how many transactions were skipped as unreadable.
pub fn to_domain(
    connection: &BankConnection,
    fetched: &Fetched,
    now_ms: i64,
) -> (BankConnection, Vec<Account>, Vec<Transaction>, usize) {
    let institution = fetched
        .item
        .connector
        .as_ref()
        .map_or_else(|| "Pluggy".to_owned(), |c| c.name.clone());
    let updated = BankConnection {
        institution: Some(institution.clone()),
        status: fetched.item.status.clone(),
        consent_expires_at: fetched.item.consent_expires_at.clone(),
        last_synced_at: Some(now_ms),
        last_error: fetched.item.error.as_ref().map(|e| e.message.clone()),
        ..connection.clone()
    };

    let bank = item_bank(fetched);
    let (mut accounts, mut txs, mut skipped) = (Vec::new(), Vec::new(), 0);
    for (pa, ptxs) in &fetched.accounts {
        // A card says nothing of its bank: it takes the one its login's accounts agree on.
        let own = account_institution(pa, &institution);
        let own = bank.clone().filter(|_| is_meu_pluggy(&own)).unwrap_or(own);
        let account = map_account(pa, &own);
        for pt in ptxs {
            match map_transaction(pt, pa, &account) {
                Some(t) => txs.push(t),
                None => skipped += 1,
            }
        }
        accounts.push(account);
    }
    (updated, accounts, txs, skipped)
}

fn asset_class(inv: &PInvestment) -> AssetClass {
    let sub = inv.subtype.as_deref().unwrap_or("").to_ascii_uppercase();
    match inv.kind.to_ascii_uppercase().as_str() {
        "EQUITY" if sub.contains("REAL_ESTATE") => AssetClass::Reit,
        "EQUITY" => AssetClass::Stock,
        "ETF" => AssetClass::Etf,
        "FIXED_INCOME" if sub.contains("TREASURY") => AssetClass::Treasury,
        "FIXED_INCOME" => AssetClass::FixedIncome,
        "MUTUAL_FUND" if sub.contains("PENSION") => AssetClass::Pension,
        "MUTUAL_FUND" => AssetClass::Fund,
        "SECURITY" => AssetClass::Pension, // Pluggy files PGBL/VGBL plans under SECURITY
        _ if sub.contains("CRYPTO") => AssetClass::Crypto,
        _ => AssetClass::Other,
    }
}

/// Holdings of one item, each currency in its own "Investments" account whose balance is
/// the holdings' sum (so net worth and its history need nothing special).
pub fn investments_to_domain(
    connection: &BankConnection,
    fetched: &Fetched,
    institution: &str,
) -> (Vec<Account>, Vec<Holding>) {
    let mut accounts: Vec<Account> = Vec::new();
    let mut holdings = Vec::new();
    for inv in &fetched.investments {
        if inv
            .status
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case("TOTAL_WITHDRAWAL"))
        {
            continue;
        }
        let Some(value) = inv.balance.or(inv.amount).map(decimal) else {
            continue;
        };
        let currency = inv
            .currency_code
            .clone()
            .unwrap_or_else(|| "BRL".to_owned());
        let account_id = stable_id(&format!(
            "{PROVIDER}:investments:{}:{currency}",
            connection.item_id
        ));
        match accounts.iter_mut().find(|a| a.id == account_id) {
            Some(a) => a.balance += value,
            None => accounts.push(Account {
                id: account_id,
                name: "Investments".into(),
                institution: institution.to_owned(),
                kind: AccountKind::Investment,
                currency: currency.clone(),
                balance: value,
                credit_limit: None,
            }),
        }
        holdings.push(Holding {
            id: stable_id(&format!("{PROVIDER}:investment:{}", inv.id)),
            account_id,
            name: inv.name.clone(),
            code: inv.code.clone().filter(|c| !c.trim().is_empty()),
            class: asset_class(inv),
            quantity: inv.quantity.map(decimal),
            value,
            cost: inv.amount_original.map(decimal),
            currency,
            due_date: inv
                .due_date
                .as_deref()
                .and_then(|d| NaiveDate::parse_from_str(d.get(..10)?, "%Y-%m-%d").ok()),
        });
    }
    (accounts, holdings)
}

/// Card bills (all reported, oldest to newest per card), on the Jabuti account ids
/// `to_domain` produces.
pub fn bills_to_domain(fetched: &Fetched) -> Vec<CardBill> {
    fetched
        .bills
        .iter()
        .filter_map(|(account, b)| {
            Some(CardBill {
                account_id: stable_id(&format!("{PROVIDER}:account:{account}")),
                due_date: NaiveDate::parse_from_str(b.due_date.get(..10)?, "%Y-%m-%d").ok()?,
                total: decimal(b.total_amount),
                minimum: b.minimum_payment_amount.map(decimal),
            })
        })
        .collect()
}

fn is_card(pa: &PAccount) -> bool {
    pa.kind.eq_ignore_ascii_case("CREDIT")
        || pa
            .subtype
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case("CREDIT_CARD"))
}

/// COMPE codes of the banks people in Brazil use most.
#[rustfmt::skip]
const BANKS: &[(&str, &str)] = &[
    ("001", "Banco do Brasil"), ("033", "Santander"), ("041", "Banrisul"), ("070", "BRB"),
    ("077", "Inter"), ("102", "XP"), ("104", "Caixa"), ("197", "Stone"), ("208", "BTG Pactual"),
    ("212", "Banco Original"), ("237", "Bradesco"), ("260", "Nubank"), ("290", "PagBank"),
    ("323", "Mercado Pago"), ("336", "C6 Bank"), ("341", "Itaú"), ("380", "PicPay"),
    ("403", "Cora"), ("422", "Safra"), ("655", "Neon"), ("748", "Sicredi"), ("756", "Sicoob"),
];

/// The bank behind a Meu Pluggy login, when the accounts that name one all name the same. A
/// card or an investments account carries no bank code of its own.
pub fn item_bank(fetched: &Fetched) -> Option<String> {
    let connector = fetched.item.connector.as_ref().map(|c| c.name.as_str())?;
    if !is_meu_pluggy(connector) {
        return None;
    }
    let mut banks: Vec<String> = fetched
        .accounts
        .iter()
        .map(|(pa, _)| account_institution(pa, connector))
        .filter(|b| !is_meu_pluggy(b))
        .collect();
    banks.sort();
    banks.dedup();
    (banks.len() == 1).then(|| banks.remove(0))
}

/// Card product names that give away the issuer when the aggregator does not.
const CARD_PRODUCTS: &[(&str, &str)] = &[("ultraviolet", "Nubank"), ("nubank", "Nubank")];

/// Meu Pluggy reports every bank as "MeuPluggy": find the real one from the account itself.
fn account_institution(pa: &PAccount, connector: &str) -> String {
    if !is_meu_pluggy(connector) {
        return connector.to_owned();
    }
    let code = pa
        .bank_data
        .as_ref()
        .and_then(|b| b.transfer_number.as_deref())
        .and_then(|t| t.split('/').next())
        .map(|c| format!("{:0>3}", c.trim()));
    let by_code = code.and_then(|c| BANKS.iter().find(|(k, _)| *k == c).map(|(_, n)| *n));
    let name = pa.name.to_lowercase();
    let by_product = || {
        CARD_PRODUCTS
            .iter()
            .find(|(k, _)| name.contains(k))
            .map(|(_, n)| *n)
    };
    by_code.or_else(by_product).unwrap_or(connector).to_owned()
}

/// A readable account name: "Ultraviolet Black Mastercard" instead of "ultraviolet-black",
/// "Prepaid account" instead of the institution's legal name.
fn account_name(pa: &PAccount, kind: AccountKind) -> String {
    let raw = pa.marketing_name.as_deref().unwrap_or(&pa.name);
    let title = |s: &str| {
        s.split(['-', '_', ' '])
            .filter(|w| !w.is_empty())
            .map(|w| {
                let mut c = w.chars();
                c.next().map_or_else(String::new, |f| {
                    f.to_uppercase()
                        .chain(c.flat_map(char::to_lowercase))
                        .collect()
                })
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    if kind == AccountKind::CreditCard {
        let slug = !raw.contains(' ') && raw.chars().all(|c| !c.is_uppercase());
        let base = if slug { title(raw) } else { raw.to_owned() };
        return match pa.credit_data.as_ref().and_then(|c| c.brand.as_deref()) {
            Some(brand) if !base.to_lowercase().contains(&brand.to_lowercase()) => {
                format!("{base} {}", title(brand))
            }
            _ => base,
        };
    }
    let lower = raw.to_lowercase();
    let legal = [
        "s.a.",
        "s/a",
        "ltda",
        "instituição de pagamento",
        "instituicao de pagamento",
    ];
    if !legal.iter().any(|l| lower.contains(l)) {
        return raw.to_owned();
    }
    if lower.contains("pré-paga") || lower.contains("pre-paga") || lower.contains("pre paga") {
        "Prepaid account".into()
    } else if kind == AccountKind::Savings {
        "Savings account".into()
    } else {
        "Checking account".into()
    }
}

fn map_account(pa: &PAccount, institution: &str) -> Account {
    let kind = if is_card(pa) {
        AccountKind::CreditCard
    } else if pa
        .subtype
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("SAVINGS_ACCOUNT"))
    {
        AccountKind::Savings
    } else {
        AccountKind::Checking
    };
    let balance = decimal(pa.balance);
    Account {
        id: stable_id(&format!("{PROVIDER}:account:{}", pa.id)),
        name: account_name(pa, kind),
        institution: institution.to_owned(),
        kind,
        currency: pa.currency_code.clone().unwrap_or_else(|| "BRL".to_owned()),
        balance: if kind == AccountKind::CreditCard {
            -balance
        } else {
            balance
        },
        // Zero is what some banks send for "not informed".
        credit_limit: pa
            .credit_data
            .as_ref()
            .and_then(|c| c.credit_limit)
            .filter(|l| kind == AccountKind::CreditCard && *l > 0.0)
            .map(decimal),
    }
}

fn map_transaction(pt: &PTransaction, pa: &PAccount, account: &Account) -> Option<Transaction> {
    // shortcut: takes the date part of the UTC timestamp; revisit if real data shows
    // transactions landing one day off in Brazilian time.
    let date = NaiveDate::parse_from_str(pt.date.get(..10)?, "%Y-%m-%d").ok()?;
    // International purchases: book the amount in the account's own currency.
    let (raw, currency) = match pt.amount_in_account_currency {
        Some(a) => (a, account.currency.clone()),
        None => (
            pt.amount,
            pt.currency_code
                .clone()
                .unwrap_or_else(|| account.currency.clone()),
        ),
    };
    let amount = if is_card(pa) {
        -decimal(raw)
    } else {
        decimal(raw)
    };
    let source_id = pt.provider_id.as_deref().unwrap_or(&pt.id);
    // The other side of a PIX/TED: who received money we sent, or who sent money we got.
    let incoming = amount > Decimal::ZERO;
    let other = pt.payment_data.as_ref().and_then(|p| {
        if incoming {
            p.payer.as_ref()
        } else {
            p.receiver.as_ref()
        }
    });
    let counterpart = other.and_then(party_document);
    let installment = pt.credit_card_metadata.as_ref().and_then(|m| {
        match (m.installment_number, m.total_installments) {
            (Some(n), Some(t)) if t > 1 => Some(format!("{n}/{t}")),
            _ => None,
        }
    });
    Some(Transaction {
        id: stable_id(&format!("{PROVIDER}:tx:{}:{source_id}", pa.id)),
        account_id: account.id,
        date,
        description: with_counterpart_name(
            &pt.description,
            other.and_then(|o| o.name.as_deref()),
            incoming,
        ),
        amount,
        currency,
        pending: pt
            .status
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case("PENDING")),
        category_id: None, // rules run when the sync is stored
        provider_category: pt.category_id.clone(),
        counterpart,
        installment,
    })
}

/// Opaque fingerprints of an item's accounts, the same for one bank account whichever item or
/// device fetched it: a hash of the bank account's transfer number (bank/branch/account), or of
/// a card's bank, name and level. Not the numbers themselves: they're kept in synced settings.
pub fn account_keys(fetched: &Fetched) -> Vec<String> {
    let bank = fetched
        .item
        .connector
        .as_ref()
        .map_or("", |c| c.name.as_str());
    let mut keys: Vec<String> = fetched
        .accounts
        .iter()
        .filter_map(|(pa, _)| {
            let number = pa
                .bank_data
                .as_ref()
                .and_then(|b| b.transfer_number.as_deref())
                .map(|n| {
                    n.chars()
                        .filter(char::is_ascii_alphanumeric)
                        .collect::<String>()
                })
                .filter(|n| !n.is_empty());
            let key = match number {
                Some(n) => format!("bank:{n}"),
                None if is_card(pa) => {
                    let credit = pa.credit_data.as_ref();
                    format!(
                        "card:{}:{}:{}:{}",
                        account_institution(pa, bank),
                        pa.marketing_name.as_deref().unwrap_or(&pa.name),
                        credit.and_then(|c| c.brand.as_deref()).unwrap_or(""),
                        credit.and_then(|c| c.level.as_deref()).unwrap_or(""),
                    )
                }
                None => return None,
            };
            Some(stable_id(&format!("{PROVIDER}:account-key:{key}")).to_string())
        })
        .collect();
    keys.sort();
    keys.dedup();
    keys
}

/// Connections of one person that reach the same bank accounts twice (each device connected
/// the bank on its own): (the one to keep, the repeat). Only a connection whose accounts are all
/// in another one counts as a repeat, so removing it loses nothing; with equal sets the older is
/// kept (ids are time-ordered). `connections` is (id, owner, account keys).
// shortcut: two connections that only partly overlap (a Meu Pluggy item with several banks plus a
// direct one) aren't flagged; their shared accounts show twice until one is removed by hand.
pub fn duplicates(connections: &[(Uuid, &str, &[String])]) -> Vec<(Uuid, Uuid)> {
    let mut sorted: Vec<&(Uuid, &str, &[String])> = connections.iter().collect();
    sorted.sort_by_key(|c| c.0);
    let within = |a: &[String], b: &[String]| !a.is_empty() && a.iter().all(|k| b.contains(k));
    let mut out: Vec<(Uuid, Uuid)> = Vec::new();
    for (i, a) in sorted.iter().enumerate() {
        for b in &sorted[i + 1..] {
            let taken = |id: Uuid| out.iter().any(|(_, extra)| *extra == id);
            if a.1 != b.1 || taken(a.0) || taken(b.0) {
                continue;
            }
            if within(b.2, a.2) {
                out.push((a.0, b.0));
            } else if within(a.2, b.2) {
                out.push((b.0, a.0));
            }
        }
    }
    out
}

/// CPF/CNPJ digits of the account holder: the payer of money sent, the receiver of money got.
/// Kept so a PIX between the couple's own accounts is recognized as a transfer.
pub fn own_documents(fetched: &Fetched) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (pa, txs) in &fetched.accounts {
        if is_card(pa) {
            continue;
        }
        for pt in txs {
            let Some(p) = &pt.payment_data else { continue };
            let sent = pt
                .kind
                .as_deref()
                .map_or(pt.amount < 0.0, |k| k.eq_ignore_ascii_case("DEBIT"));
            let me = if sent {
                p.payer.as_ref()
            } else {
                p.receiver.as_ref()
            };
            if let Some(d) = me.and_then(party_document) {
                out.insert(d);
            }
        }
    }
    out
}

fn party_document(p: &Party) -> Option<String> {
    let d: String = p
        .document_number
        .as_ref()?
        .value
        .as_deref()?
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    // Full CPF (11) or CNPJ (14) only: masked or partial numbers would match the wrong person.
    matches!(d.len(), 11 | 14).then_some(d)
}

/// Some banks describe a PIX only as "PIX ENVIADO"; add the person's name so lists and keyword
/// rules can tell payments apart. Descriptions that already name them are kept as they are.
fn with_counterpart_name(description: &str, name: Option<&str>, incoming: bool) -> String {
    let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) else {
        return description.to_owned();
    };
    let norm = |s: &str| jabuti_core::categories::normalize(s);
    if norm(description).contains(&norm(name)) {
        return description.to_owned();
    }
    format!(
        "{description} · {} {name}",
        if incoming { "de" } else { "para" }
    )
}

/// JSON numbers arrive as f64. Rust prints an f64 as the shortest text that round-trips, so
/// `-212.45` becomes "-212.45" and parses to the exact decimal the bank sent.
fn decimal(value: f64) -> Decimal {
    value.to_string().parse().unwrap_or(Decimal::ZERO)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_bank_account_in_two_items_is_a_repeat() {
        let mut a = fixture();
        let number = |f: &mut Fetched, n: &str| {
            f.accounts[0].0.bank_data = Some(BankData {
                transfer_number: Some(n.into()),
            });
        };
        number(&mut a, "260/0001/12345678-9");
        let mut b = a.clone();
        b.item.id = "item-2".into();
        number(&mut b, "260 0001 123456789"); // spelled differently, same account
        let mut pj = a.clone();
        number(&mut pj, "260/0001/99999999-0");
        pj.accounts.truncate(1); // another account at the same bank, no card in common
        let keys = [account_keys(&a), account_keys(&b), account_keys(&pj)];
        assert_eq!(keys[0], keys[1]);
        assert_eq!(keys[0].len(), 2, "the account and the card");
        let ids: Vec<Uuid> = (0..5).map(|_| jabuti_core::new_id()).collect();
        let list = [
            (ids[0], "Ana", keys[0].as_slice()),
            (ids[1], "Ana", keys[2].as_slice()), // her other account: kept
            (ids[2], "Ana", keys[1].as_slice()), // the repeat
            (ids[3], "Luiz", keys[0].as_slice()), // someone else's link: not hers
        ];
        assert_eq!(duplicates(&list), vec![(ids[0], ids[2])]);
        // A newer link that holds more than the old one: the old one is the repeat.
        let more: Vec<String> = keys[0].iter().chain(&keys[2]).cloned().collect();
        let list = [
            (ids[0], "Ana", &keys[0][..1]),
            (ids[4], "Ana", more.as_slice()),
        ];
        assert_eq!(duplicates(&list), vec![(ids[4], ids[0])]);
        // Partial overlap: removing either would lose an account, so nothing is flagged.
        let other = vec![keys[0][0].clone(), keys[2][0].clone()];
        let list = [
            (ids[1], "Ana", keys[0].as_slice()),
            (ids[2], "Ana", other.as_slice()),
        ];
        assert!(duplicates(&list).is_empty());
        assert!(
            !keys[0].iter().any(|k| k.contains("12345678")),
            "no numbers in the keys"
        );
    }

    fn conn(last_synced_at: Option<i64>) -> BankConnection {
        BankConnection {
            id: jabuti_core::new_id(),
            owner: "Ana".into(),
            provider: PROVIDER.into(),
            item_id: "item-1".into(),
            institution: None,
            status: None,
            consent_expires_at: None,
            last_synced_at,
            last_error: None,
        }
    }

    fn fixture() -> Fetched {
        let item: Item = serde_json::from_str(
            r#"{"id":"item-1","status":"UPDATED","executionStatus":"SUCCESS",
                "consentExpiresAt":"2027-12-01T00:00:00.000Z","connector":{"name":"Nubank"}}"#,
        )
        .unwrap();
        let bank: PAccount = serde_json::from_str(
            r#"{"id":"acc-bank","type":"BANK","subtype":"CHECKING_ACCOUNT","name":"Conta 1234",
                "balance":4231.57,"currencyCode":"BRL"}"#,
        )
        .unwrap();
        let card: PAccount = serde_json::from_str(
            r#"{"id":"acc-card","type":"CREDIT","subtype":"CREDIT_CARD","name":"Mastercard",
                "marketingName":"Nubank Ultravioleta","balance":1842.3,"currencyCode":"BRL"}"#,
        )
        .unwrap();
        let bank_txs: Vec<PTransaction> = serde_json::from_str(
            r#"[{"id":"b1","date":"2026-12-03T00:00:00.000Z","description":"Mercado","amount":-212.45,"type":"DEBIT","status":"POSTED"},
                {"id":"b2","date":"2026-12-05T00:00:00.000Z","description":"Salário","amount":2482.26,"type":"CREDIT","status":"POSTED"},
                {"id":"b3","date":"garbage","description":"?","amount":1},
                {"id":"b4","date":"2026-12-08T00:00:00.000Z","description":"PIX ENVIADO","amount":-80,"type":"DEBIT","categoryId":"05090004",
                 "paymentData":{"paymentMethod":"PIX","payer":{"documentNumber":{"value":"111.222.333-44"}},"receiver":{"name":"Maria Souza","documentNumber":{"type":"CPF","value":"123.456.789-00"}}}}]"#,
        )
        .unwrap();
        let card_txs: Vec<PTransaction> = serde_json::from_str(
            r#"[{"id":"c1","providerId":"of-1","date":"2026-12-04T00:00:00.000Z","description":"MERCADOLIVRE","amount":159.2,"type":"CREDIT","status":"PENDING"},
                {"id":"c2","date":"2026-12-06T00:00:00.000Z","description":"Pagamento fatura","amount":-1000,"status":"POSTED"},
                {"id":"c3","date":"2026-12-07T00:00:00.000Z","description":"AMAZON US","amount":58,"amountInAccountCurrency":298.19,"currencyCode":"USD","status":"POSTED"}]"#,
        )
        .unwrap();
        let bill: PBill = serde_json::from_str(
            r#"{"id":"bill-1","dueDate":"2026-12-14T00:00:00.000Z","totalAmount":10786.2915,"minimumPaymentAmount":2344.831}"#,
        )
        .unwrap();
        Fetched {
            item,
            accounts: vec![(bank, bank_txs), (card, card_txs)],
            bills: vec![("acc-card".into(), bill)],
            investments: serde_json::from_str(
                r#"[{"id":"i1","type":"EQUITY","subtype":"REAL_ESTATE_FUND","name":"FII X","code":"XPML11","quantity":10,"balance":1050.5,"amountOriginal":1000,"currencyCode":"BRL"},
                    {"id":"i2","type":"FIXED_INCOME","subtype":"CDB","name":"CDB Banco","balance":2000.25,"amount":2100,"dueDate":"2028-01-03T00:00:00.000Z"},
                    {"id":"i3","type":"MUTUAL_FUND","name":"Fundo resgatado","balance":0,"status":"TOTAL_WITHDRAWAL"}]"#,
            )
            .unwrap(),
            investments_issue: None,
        }
    }

    #[test]
    fn empty_investments_say_why_when_pluggy_does() {
        let item = |json: &str| -> Item { serde_json::from_str(json).unwrap() };
        let none: Vec<PInvestment> = Vec::new();
        let warned = item(
            r#"{"id":"it","products":["ACCOUNTS","INVESTMENTS"],"statusDetail":{"investments":{"isUpdated":false,"warnings":[{"code":"INV_001","message":"x"},{"code":"INV_001"}]}}}"#,
        );
        assert_eq!(
            investments_issue(&warned, &none, None).as_deref(),
            Some("INV_001")
        );
        let not_asked = item(r#"{"id":"it","products":["ACCOUNTS","TRANSACTIONS"]}"#);
        assert_eq!(
            investments_issue(&not_asked, &none, None).as_deref(),
            Some("not_collected")
        );
        let fine = item(r#"{"id":"it","products":["INVESTMENTS"],"statusDetail":null}"#);
        assert_eq!(investments_issue(&fine, &none, None), None);
        let failed = Error::Http(ureq::Error::StatusCode(403));
        assert_eq!(
            investments_issue(&fine, &none, Some(&failed)).as_deref(),
            Some("http_403")
        );
        // Having investments wins over a stale warning.
        assert_eq!(
            investments_issue(&warned, &fixture().investments, None),
            None
        );
    }

    #[test]
    fn investments_become_holdings_under_one_account_per_currency() {
        let (accounts, holdings) = investments_to_domain(&conn(None), &fixture(), "Nubank");
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].kind, AccountKind::Investment);
        assert_eq!(accounts[0].balance.to_string(), "3050.75"); // net values, withdrawn one skipped
        let classes: Vec<_> = holdings.iter().map(|h| h.class).collect();
        assert_eq!(classes, [AssetClass::Reit, AssetClass::FixedIncome]);
        assert_eq!(holdings[0].gain().unwrap().to_string(), "50.5");
        assert_eq!(holdings[1].due_date.unwrap().to_string(), "2028-01-03");
    }

    #[test]
    fn keeps_pluggy_category_and_pix_counterpart() {
        let (_, _, txs, _) = to_domain(&conn(None), &fixture(), 42);
        let pix = txs
            .iter()
            .find(|t| t.description.starts_with("PIX ENVIADO"))
            .unwrap();
        assert_eq!(pix.description, "PIX ENVIADO · para Maria Souza");
        assert_eq!(pix.counterpart.as_deref(), Some("12345678900"));
        assert_eq!(pix.provider_category.as_deref(), Some("05090004"));
        assert_eq!(
            own_documents(&fixture()),
            BTreeSet::from(["11122233344".to_owned()])
        );
        assert_eq!(
            with_counterpart_name("Pix enviado MARIA SOUZA", Some("Maria Souza"), false),
            "Pix enviado MARIA SOUZA"
        );
    }

    #[test]
    fn meu_pluggy_accounts_get_real_bank_and_readable_names() {
        let checking: PAccount = serde_json::from_str(
            r#"{"id":"a","type":"BANK","subtype":"CHECKING_ACCOUNT","balance":1,
                "name":"Nu Pagamentos S.A. - Instituição de Pagamento",
                "marketingName":"Nu Pagamentos S.A. - Instituição de Pagamento (Conta Pré-paga)",
                "bankData":{"transferNumber":"260/0001/12345678-1"}}"#,
        )
        .unwrap();
        let card: PAccount = serde_json::from_str(
            r#"{"id":"b","type":"CREDIT","subtype":"CREDIT_CARD","balance":1,"name":"ultraviolet-black",
                "creditData":{"brand":"MASTERCARD","level":"BLACK","creditLimit":12000.5}}"#,
        )
        .unwrap();
        // The card's limit comes along; a bank account has none.
        assert_eq!(
            map_account(&card, "Nubank").credit_limit,
            Some("12000.5".parse().unwrap())
        );
        assert_eq!(map_account(&checking, "Nubank").credit_limit, None);
        assert_eq!(account_institution(&checking, "MeuPluggy"), "Nubank");
        assert_eq!(account_institution(&card, "MeuPluggy"), "Nubank");
        assert_eq!(account_institution(&card, "Itaú"), "Itaú"); // direct connectors keep theirs
        assert_eq!(
            account_name(&checking, AccountKind::Checking),
            "Prepaid account"
        );
        assert_eq!(
            account_name(&card, AccountKind::CreditCard),
            "Ultraviolet Black Mastercard"
        );
    }

    #[test]
    fn a_card_takes_the_bank_of_its_meu_pluggy_login() {
        let mut fetched = fixture();
        fetched.item.connector = Some(Connector {
            name: "MeuPluggy".into(),
        });
        fetched.accounts[0].0.bank_data = Some(BankData {
            transfer_number: Some("208/0001/12345-6".into()),
        });
        fetched.accounts[1].0.name = "BTG BLACK".into();
        fetched.accounts[1].0.marketing_name = None;
        assert_eq!(item_bank(&fetched).as_deref(), Some("BTG Pactual"));
        let (connection, accounts, _, _) = to_domain(&conn(None), &fetched, 42);
        assert!(accounts.iter().all(|a| a.institution == "BTG Pactual"));
        assert_eq!(connection.institution.as_deref(), Some("MeuPluggy"));

        // Two banks behind one login: nothing to go by, the card keeps the connector's name.
        let mut other = fetched.accounts[0].clone();
        other.0.bank_data = Some(BankData {
            transfer_number: Some("260/0001/1-1".into()),
        });
        fetched.accounts.push(other);
        assert_eq!(item_bank(&fetched), None);
        // A direct connector already names its bank.
        assert_eq!(item_bank(&fixture()), None);
    }

    #[test]
    fn card_bill_lands_on_the_mapped_card_account() {
        let fetched = fixture();
        let (_, accounts, _, _) = to_domain(&conn(None), &fetched, 42);
        let bills = bills_to_domain(&fetched);
        let card = accounts
            .iter()
            .find(|a| a.kind == AccountKind::CreditCard)
            .unwrap();
        assert_eq!(bills.len(), 1);
        assert_eq!(bills[0].account_id, card.id);
        assert_eq!(bills[0].due_date.to_string(), "2026-12-14");
        assert_eq!(bills[0].total.to_string(), "10786.2915");
    }

    fn amount_of(txs: &[Transaction], description: &str) -> String {
        txs.iter()
            .find(|t| t.description == description)
            .unwrap()
            .amount
            .to_string()
    }

    #[test]
    fn maps_signs_by_account_type_not_by_type_field() {
        let (_, accounts, txs, skipped) = to_domain(&conn(None), &fixture(), 42);
        assert_eq!(accounts[0].balance.to_string(), "4231.57");
        assert_eq!(accounts[1].balance.to_string(), "-1842.3"); // owed on the card
        assert_eq!(accounts[1].kind, AccountKind::CreditCard);
        assert_eq!(accounts[1].name, "Nubank Ultravioleta");

        assert_eq!(amount_of(&txs, "Mercado"), "-212.45");
        assert_eq!(amount_of(&txs, "Salário"), "2482.26");
        // Card purchase is positive in Pluggy (and tagged CREDIT!), spending for us.
        assert_eq!(amount_of(&txs, "MERCADOLIVRE"), "-159.2");
        assert_eq!(amount_of(&txs, "Pagamento fatura"), "1000");
        assert_eq!(skipped, 1); // "garbage" date is skipped, not booked as zero
    }

    #[test]
    fn international_purchase_uses_account_currency() {
        let (_, _, txs, _) = to_domain(&conn(None), &fixture(), 42);
        let t = txs.iter().find(|t| t.description == "AMAZON US").unwrap();
        assert_eq!(
            (t.amount.to_string().as_str(), t.currency.as_str()),
            ("-298.19", "BRL")
        );
    }

    #[test]
    fn pending_flag_ids_and_connection_metadata() {
        let (c, _, txs, _) = to_domain(&conn(None), &fixture(), 42);
        assert_eq!(c.institution.as_deref(), Some("Nubank"));
        assert_eq!(
            c.consent_expires_at.as_deref(),
            Some("2027-12-01T00:00:00.000Z")
        );
        assert_eq!(c.last_synced_at, Some(42));
        let ml = txs
            .iter()
            .find(|t| t.description == "MERCADOLIVRE")
            .unwrap();
        assert!(ml.pending);
        assert_eq!(ml.id, stable_id("pluggy:tx:acc-card:of-1")); // provider id preferred
        // Same input, same ids: re-syncing never duplicates.
        let (_, _, again, _) = to_domain(&conn(None), &fixture(), 99);
        assert_eq!(txs, again);
    }

    #[test]
    fn finds_the_meu_pluggy_connector_by_name() {
        assert!(is_meu_pluggy("MeuPluggy"));
        assert!(is_meu_pluggy("Meu Pluggy"));
        assert!(!is_meu_pluggy("Nubank"));
        let page: Page<PConnector> = serde_json::from_str(
            r#"{"results":[{"id":1,"name":"Nubank"},{"id":200,"name":"MeuPluggy"}],"next":null}"#,
        )
        .unwrap();
        assert_eq!(
            page.results
                .iter()
                .find(|c| is_meu_pluggy(&c.name))
                .map(|c| c.id),
            Some(200)
        );
    }

    #[test]
    fn decimals_survive_the_f64_json_hop() {
        for (f, s) in [
            (0.1, "0.1"),
            (159.2, "159.2"),
            (-212.45, "-212.45"),
            (85320.1, "85320.1"),
        ] {
            assert_eq!(decimal(f).to_string(), s);
        }
    }

    #[test]
    fn incremental_sync_overlaps_the_last_one() {
        assert_eq!(since_for(&conn(None)), None);
        let dec_15 = DateTime::parse_from_rfc3339("2026-12-15T12:00:00Z")
            .unwrap()
            .timestamp_millis();
        assert_eq!(since_for(&conn(Some(dec_15))), "2026-12-05".parse().ok());
    }

    /// Real API smoke test. Run with your Pluggy app credentials:
    /// `PLUGGY_CLIENT_ID=… PLUGGY_CLIENT_SECRET=… PLUGGY_ITEM_ID=… cargo test -p jabuti-pluggy -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_fetch() {
        let env = |k| std::env::var(k).unwrap_or_else(|_| panic!("set {k}"));
        let client = Client::login(&env("PLUGGY_CLIENT_ID"), &env("PLUGGY_CLIENT_SECRET")).unwrap();
        let fetched = client.fetch(&env("PLUGGY_ITEM_ID"), None).unwrap();
        let (c, accounts, txs, skipped) = to_domain(&conn(None), &fetched, 0);
        println!(
            "{:?}: {} accounts, {} transactions, {skipped} skipped",
            c.institution,
            accounts.len(),
            txs.len()
        );
        for a in &accounts {
            println!("  {} [{:?}] {} {}", a.name, a.kind, a.balance, a.currency);
        }
    }
}
