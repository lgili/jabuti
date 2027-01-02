//! Bank statement import: the no-signup way to get data in. Pure parsing, no I/O.
//!
//! Ids are derived from the file's own identifiers (OFX `FITID`, or the row content for
//! CSV), so importing the same statement twice never duplicates anything.

use chrono::NaiveDate;
use jabuti_core::budgets::parse_amount;
use rust_decimal::Decimal;

pub mod b3;
pub mod cotahist;
pub mod csv;
pub mod cvm;
pub mod note;
pub mod ofx;
pub mod tesouro;
pub mod tiingo;

#[derive(Debug, PartialEq, Eq)]
pub struct ImportError(pub String);

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ImportError {}

/// Bank files are UTF-8 or, very often in Brazil, Windows-1252/Latin-1 (`CHARSET:1252`).
// shortcut: decodes non-UTF-8 as Latin-1, which differs from 1252 only in 0x80-0x9F
// (curly quotes, €); fine for statement text, switch to encoding_rs if it shows up.
pub fn decode(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}

/// Signed money as banks write it: "-1.234,56", "1234.56", "R$ -12,00", "(12.00)", "12,00-".
pub(crate) fn signed_amount(raw: &str) -> Option<Decimal> {
    let s = raw.trim().replace("R$", "").replace(' ', "");
    let (negative, digits) = if let Some(rest) = s.strip_prefix('-') {
        (true, rest.to_owned())
    } else if let Some(rest) = s.strip_suffix('-') {
        (true, rest.to_owned())
    } else if let Some(rest) = s.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
        (true, rest.to_owned())
    } else {
        (false, s.strip_prefix('+').unwrap_or(&s).to_owned())
    };
    let value = parse_amount(&digits)?;
    Some(if negative { -value } else { value })
}

/// "20261203", "20261203120000[-3:BRT]", "2026-12-03", "03/12/2026", "03-12-2026".
pub(crate) fn date(raw: &str) -> Option<NaiveDate> {
    let s = raw.trim();
    let compact = s.get(..8).filter(|d| d.chars().all(|c| c.is_ascii_digit()));
    if let Some(d) = compact {
        return NaiveDate::parse_from_str(d, "%Y%m%d").ok();
    }
    let head = s.get(..10).unwrap_or(s);
    ["%Y-%m-%d", "%d/%m/%Y", "%d-%m-%Y", "%Y/%m/%d"]
        .iter()
        .find_map(|f| NaiveDate::parse_from_str(head, f).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_in_every_bank_style() {
        for (raw, want) in [
            ("-212.45", Some("-212.45")),
            ("-1.234,56", Some("-1234.56")),
            ("R$ -12,00", Some("-12.00")),
            ("12,00-", Some("-12.00")),
            ("(99.90)", Some("-99.90")),
            ("+2482.26", Some("2482.26")),
            ("abc", None),
        ] {
            assert_eq!(
                signed_amount(raw).map(|d| d.to_string()),
                want.map(String::from),
                "{raw}"
            );
        }
    }

    #[test]
    fn dates_in_every_bank_style() {
        let want: NaiveDate = "2026-12-03".parse().unwrap();
        for raw in [
            "20261203",
            "20261203120000[-3:BRT]",
            "2026-12-03",
            "03/12/2026",
            "03-12-2026",
        ] {
            assert_eq!(date(raw), Some(want), "{raw}");
        }
        assert_eq!(date("31/02/2026"), None);
    }

    #[test]
    fn latin1_files_decode() {
        assert_eq!(decode(b"Sal\xe1rio"), "Salário");
        assert_eq!(decode("Salário".as_bytes()), "Salário");
    }
}
