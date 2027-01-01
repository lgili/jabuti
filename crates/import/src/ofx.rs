//! OFX statements (what Brazilian banks call "extrato OFX / Money").
//!
//! Handles OFX 1.x SGML (leaf tags never closed) and 2.x XML with the same reader: a leaf's
//! value is the text after `<TAG>` up to the next `<`. Amounts are already signed from the
//! account holder's view in both bank and card statements (debit / purchase negative).

use std::collections::HashMap;

use jabuti_core::{Account, AccountKind, Transaction, stable_id};
use rust_decimal::Decimal;

use crate::{ImportError, date, signed_amount};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statement {
    pub account: Account,
    pub transactions: Vec<Transaction>,
    /// Rows that could not be read (bad date or amount); reported, never booked as zero.
    pub skipped: usize,
}

pub fn looks_like_ofx(text: &str) -> bool {
    let head = text
        .get(..2048.min(text.len()))
        .unwrap_or(text)
        .to_ascii_uppercase();
    head.contains("OFXHEADER") || head.contains("<OFX>")
}

pub fn parse(text: &str) -> Result<Vec<Statement>, ImportError> {
    let doc = Doc::new(text);
    let institution = doc
        .blocks("FI")
        .first()
        .and_then(|fi| fi.leaf("ORG"))
        .unwrap_or_default();
    let mut out = Vec::new();
    for (aggregate, kind) in [
        ("STMTRS", None),
        ("CCSTMTRS", Some(AccountKind::CreditCard)),
    ] {
        for stmt in doc.blocks(aggregate) {
            out.push(statement(&stmt, kind, &institution)?);
        }
    }
    if out.is_empty() {
        return Err(ImportError(
            "no bank or card statement found in this OFX file".into(),
        ));
    }
    Ok(out)
}

fn statement(stmt: &Doc, kind: Option<AccountKind>, org: &str) -> Result<Statement, ImportError> {
    let from = stmt
        .blocks("BANKACCTFROM")
        .into_iter()
        .chain(stmt.blocks("CCACCTFROM"))
        .next()
        .ok_or_else(|| ImportError("statement without an account number".into()))?;
    let acct = from
        .leaf("ACCTID")
        .filter(|a| !a.is_empty())
        .ok_or_else(|| ImportError("statement without an account number".into()))?;
    let bank = from.leaf("BANKID").unwrap_or_default();
    let kind = kind.unwrap_or(match from.leaf("ACCTTYPE").as_deref() {
        Some("SAVINGS") => AccountKind::Savings,
        _ => AccountKind::Checking,
    });
    let currency = stmt
        .leaf("CURDEF")
        .filter(|c| c.len() == 3)
        .unwrap_or_else(|| "BRL".into());
    let digits: Vec<char> = acct.chars().filter(char::is_ascii_digit).collect();
    let last4: String = digits[digits.len().saturating_sub(4)..].iter().collect();
    let label = match kind {
        AccountKind::CreditCard => "Credit card",
        AccountKind::Savings => "Savings",
        _ => "Checking",
    };
    let institution = [org, bank.as_str()]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or("Imported");
    let account = Account {
        id: stable_id(&format!("ofx:account:{bank}:{acct}")),
        name: format!("{label} ••{last4}"),
        institution: institution.to_owned(),
        kind,
        currency: currency.clone(),
        balance: stmt
            .blocks("LEDGERBAL")
            .first()
            .and_then(|b| b.leaf("BALAMT"))
            .and_then(|b| signed_amount(&b))
            .unwrap_or(Decimal::ZERO),
        credit_limit: None,
    };

    let mut seen: HashMap<String, usize> = HashMap::new();
    let (mut transactions, mut skipped) = (Vec::new(), 0);
    for t in stmt.blocks("STMTTRN") {
        let parsed = t
            .leaf("DTPOSTED")
            .and_then(|d| date(&d))
            .zip(t.leaf("TRNAMT").and_then(|a| signed_amount(&a)));
        let Some((day, amount)) = parsed else {
            skipped += 1;
            continue;
        };
        let parts: Vec<String> = [t.leaf("NAME"), t.leaf("MEMO")]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .collect();
        let mut description = parts.first().cloned().unwrap_or_default();
        if let Some(memo) = parts.get(1).filter(|m| **m != description) {
            description = format!("{description} · {memo}");
        }
        // Some banks repeat FITIDs, so date and amount join the key; exact repeats get a counter.
        let key = format!("{}:{day}:{amount}", t.leaf("FITID").unwrap_or_default());
        let n = seen.entry(key.clone()).or_default();
        *n += 1;
        transactions.push(Transaction {
            id: stable_id(&format!("ofx:tx:{bank}:{acct}:{key}:{n}")),
            account_id: account.id,
            date: day,
            description: if description.is_empty() {
                "(no description)".into()
            } else {
                description
            },
            amount,
            currency: currency.clone(),
            pending: false,
            category_id: None,
            provider_category: None,
            counterpart: None,
            installment: None,
        });
    }
    Ok(Statement {
        account,
        transactions,
        skipped,
    })
}

/// A slice of the OFX text plus an ASCII-uppercased copy for case-insensitive tag search
/// (same byte offsets, so indices found in one slice the other).
struct Doc<'a> {
    text: &'a str,
    upper: String,
}

impl<'a> Doc<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            upper: text.to_ascii_uppercase(),
        }
    }

    /// Every `<TAG>…</TAG>` aggregate (aggregates are closed in SGML OFX too).
    fn blocks(&self, tag: &str) -> Vec<Doc<'a>> {
        let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
        let mut out = Vec::new();
        let mut from = 0;
        while let Some(start) = self.upper[from..]
            .find(&open)
            .map(|i| from + i + open.len())
        {
            let end = self.upper[start..]
                .find(&close)
                .map_or(self.text.len(), |i| start + i);
            out.push(Doc::new(&self.text[start..end]));
            from = end;
        }
        out
    }

    /// Value of a leaf element: text after `<TAG>` up to the next tag, trimmed.
    fn leaf(&self, tag: &str) -> Option<String> {
        let open = format!("<{tag}>");
        let start = self.upper.find(&open)? + open.len();
        let rest = &self.text[start..];
        let value = rest[..rest.find('<').unwrap_or(rest.len())].trim();
        Some(unescape(value))
    }
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    // Shape of a real Brazilian bank export: OFX 1.02 SGML, Latin-1, unclosed leaves.
    const SGML: &[u8] = b"OFXHEADER:100\r\nDATA:OFXSGML\r\nVERSION:102\r\nCHARSET:1252\r\n\r\n\
<OFX><SIGNONMSGSRSV1><SONRS><FI><ORG>Banco Exemplo<FID>999</FI></SONRS></SIGNONMSGSRSV1>\
<BANKMSGSRSV1><STMTTRNRS><STMTRS><CURDEF>BRL\
<BANKACCTFROM><BANKID>0341<ACCTID>12345-6<ACCTTYPE>CHECKING</BANKACCTFROM>\
<BANKTRANLIST><DTSTART>20261201\
<STMTTRN><TRNTYPE>DEBIT<DTPOSTED>20261203120000[-3:BRT]<TRNAMT>-212.45<FITID>A1<MEMO>SUPERMERCADO P\xc3O DE A\xc7UCAR</STMTTRN>\
<STMTTRN><TRNTYPE>CREDIT<DTPOSTED>20261205<TRNAMT>8500,00<FITID>A2<NAME>ACME LTDA<MEMO>SAL\xc1RIO</STMTTRN>\
<STMTTRN><TRNTYPE>DEBIT<DTPOSTED>20261206<TRNAMT>-10.00<FITID>A3<MEMO>TARIFA</STMTTRN>\
<STMTTRN><TRNTYPE>DEBIT<DTPOSTED>20261206<TRNAMT>-10.00<FITID>A3<MEMO>TARIFA</STMTTRN>\
<STMTTRN><DTPOSTED>bad<TRNAMT>-1<FITID>A4</STMTTRN>\
</BANKTRANLIST><LEDGERBAL><BALAMT>4231.57<DTASOF>20261212</LEDGERBAL></STMTRS></STMTTRNRS></BANKMSGSRSV1></OFX>";

    const XML_CARD: &str = r#"<?xml version="1.0"?><?OFX OFXHEADER="200" VERSION="211"?>
<OFX><CREDITCARDMSGSRSV1><CCSTMTTRNRS><CCSTMTRS><CURDEF>BRL</CURDEF>
<CCACCTFROM><ACCTID>5555444433332222</ACCTID></CCACCTFROM>
<BANKTRANLIST><STMTTRN><TRNTYPE>DEBIT</TRNTYPE><DTPOSTED>20261204</DTPOSTED><TRNAMT>-159.20</TRNAMT><FITID>c1</FITID><MEMO>MERCADOLIVRE &amp; CIA</MEMO></STMTTRN></BANKTRANLIST>
<LEDGERBAL><BALAMT>-1842.30</BALAMT></LEDGERBAL></CCSTMTRS></CCSTMTTRNRS></CREDITCARDMSGSRSV1></OFX>"#;

    #[test]
    fn reads_a_brazilian_sgml_bank_statement() {
        let text = crate::decode(SGML);
        assert!(looks_like_ofx(&text));
        let s = parse(&text).unwrap().remove(0);
        assert_eq!(s.account.institution, "Banco Exemplo");
        assert_eq!(
            (s.account.name.as_str(), s.account.kind),
            ("Checking ••3456", AccountKind::Checking)
        );
        assert_eq!(s.account.balance.to_string(), "4231.57");
        let rows: Vec<_> = s
            .transactions
            .iter()
            .map(|t| {
                (
                    t.date.to_string(),
                    t.amount.to_string(),
                    t.description.as_str(),
                )
            })
            .collect();
        assert_eq!(
            rows[0],
            (
                "2026-12-03".into(),
                "-212.45".into(),
                "SUPERMERCADO PÃO DE AÇUCAR"
            )
        );
        assert_eq!(
            rows[1],
            ("2026-12-05".into(), "8500.00".into(), "ACME LTDA · SALÁRIO")
        );
        assert_eq!(s.transactions.len(), 4); // the bad-date row is skipped, not zeroed
        assert_eq!(s.skipped, 1);
        assert_ne!(
            s.transactions[2].id, s.transactions[3].id,
            "identical rows are both kept"
        );
    }

    #[test]
    fn reads_an_xml_card_statement_and_reimport_is_stable() {
        let s = parse(XML_CARD).unwrap().remove(0);
        assert_eq!(s.account.kind, AccountKind::CreditCard);
        assert_eq!(s.account.balance.to_string(), "-1842.30");
        assert_eq!(s.transactions[0].amount.to_string(), "-159.20");
        assert_eq!(s.transactions[0].description, "MERCADOLIVRE & CIA");
        assert_eq!(parse(XML_CARD).unwrap().remove(0), s);
    }

    #[test]
    fn rejects_files_without_a_statement() {
        assert!(parse("<OFX></OFX>").is_err());
    }
}
