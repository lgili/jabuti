//! B3's official daily price file (COTAHIST, fixed-width text inside a zip). It lists
//! every instrument traded that day, so fetching it reveals nothing about what someone
//! owns. Layout: <https://www.b3.com.br/data/files/C8/F3/08/B4/297BE410F816C9E492D828A8/SeriesHistoricas_Layout.pdf>

use std::io::{Cursor, Read};

use chrono::NaiveDate;
use jabuti_core::AssetClass;
use jabuti_core::b3::Quote;
use rust_decimal::Decimal;

use crate::ImportError;

pub fn parse_zip(bytes: &[u8]) -> Result<Vec<Quote>, ImportError> {
    unzip(bytes).map(|t| parse(&t))
}

pub fn parse_zip_traded(bytes: &[u8]) -> Result<Vec<(Quote, Decimal)>, ImportError> {
    unzip(bytes).map(|t| parse_traded(&t))
}

fn unzip(bytes: &[u8]) -> Result<Vec<u8>, ImportError> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| ImportError(format!("not a COTAHIST zip: {e}")))?;
    let mut text = Vec::new();
    zip.by_index(0)
        .and_then(|mut f| f.read_to_end(&mut text).map_err(Into::into))
        .map_err(|e| ImportError(format!("could not unzip COTAHIST: {e}")))?;
    Ok(text)
}

/// Spot-market closes (fractional, options and futures left out).
pub fn parse(text: &[u8]) -> Vec<Quote> {
    parse_traded(text).into_iter().map(|(q, _)| q).collect()
}

/// Like `parse`, with the value traded that day (BRL).
pub fn parse_traded(text: &[u8]) -> Vec<(Quote, Decimal)> {
    text.split(|&b| b == b'\n')
        .filter(|l| l.len() >= 188 && l.starts_with(b"01") && &l[24..27] == b"010")
        .filter_map(|l| {
            let field = |a: usize, b: usize| std::str::from_utf8(&l[a..b]).ok().map(str::trim);
            let date = NaiveDate::parse_from_str(field(2, 10)?, "%Y%m%d").ok()?;
            let cents: i64 = field(108, 121)?.parse().ok()?;
            let traded: i64 = field(170, 188)?.parse().ok()?;
            let quote = Quote {
                code: field(12, 24)?.to_owned(),
                date,
                close: Decimal::new(cents, 2),
                class: match field(10, 12)? {
                    "12" => AssetClass::Reit,
                    "14" => AssetClass::Etf,
                    "02" | "05" | "06" | "07" | "08" | "10" => AssetClass::Stock,
                    _ => AssetClass::Other,
                },
            };
            Some((quote, Decimal::new(traded, 2)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Real lines from COTAHIST_D11122026 (public market data).
    const SAMPLE: &str = "00COTAHIST.2026BOVESPA 20261211\n\
012026121102PETR4       010PETROBRAS   PN  ED  N2   R$  000000000406200000000040640000000003957000000000399200000000039790000000003978000000000398056687000000000085894900000000342922449000000000000000\n\
012026121112HGLG11      010FII HGLG PAXCI           R$  000000001400600000000141300000000013930000000001400500000000139750000000013970000000001397510658000000000000104117000000001458240718000000000000\n\
012026121114BOVA11      010ISHARES BOVACI           R$  000000001640300000000164130000000016247000000001632500000000162670000000016267000000001628577068000000000003762168000000061420801712000000000000\n\
012026121196PETR4F      020PETROBRAS   PN  ED  N2   R$  000000000406200000000040640000000003957000000000399200000000039790000000003978000000000398056687000000000085894900000000342922449000000000000000\n";

    #[test]
    fn reads_spot_closes_and_classes() {
        let q = parse(SAMPLE.as_bytes());
        let got: Vec<_> = q
            .iter()
            .map(|q| (q.code.as_str(), q.close.to_string(), q.class))
            .collect();
        assert_eq!(
            got,
            [
                ("PETR4", "39.79".to_string(), AssetClass::Stock),
                ("HGLG11", "139.75".to_string(), AssetClass::Reit),
                ("BOVA11", "162.67".to_string(), AssetClass::Etf),
            ]
        );
        assert_eq!(q[0].date, NaiveDate::from_ymd_opt(2026, 12, 11).unwrap());
        let traded = parse_traded(SAMPLE.as_bytes());
        assert_eq!(traded[0].1.to_string(), "3429224490.00", "PETR4's VOLTOT");
    }
}
