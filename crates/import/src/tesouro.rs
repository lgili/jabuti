//! The Tesouro Direto's public price and rate history (`PrecoTaxaTesouroDireto.csv`, from
//! Tesouro Transparente): only the real yield of the ~10-year Tesouro IPCA+ (NTN-B
//! Principal), the benchmark a real-estate fund's yield is compared with, and the prices of
//! the bonds a B3 statement shows held.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, NaiveDate};
use jabuti_core::AssetClass;
use jabuti_core::b3::Quote;
use rust_decimal::Decimal;

/// The file's "Tipo Titulo" and the maturity year a bond's name means ("Tesouro IPCA+ 2035",
/// "TESOURO SELIC 2029", "NTN-B Principal 2035"...), the way statements write it.
pub fn bond(name: &str) -> Option<(&'static str, i32)> {
    let n = name.to_uppercase();
    let has = |w: &str| n.contains(w);
    let year = n
        .split(|c: char| !c.is_ascii_digit())
        .filter(|w| w.len() == 4)
        .filter_map(|w| w.parse::<i32>().ok())
        .rfind(|y| (2000..2100).contains(y))?;
    let juros = has("JUROS") || has("SEMESTR");
    let kind = if has("RENDA+") || has("EDUCA+") {
        // shortcut: these are named after the year payments start, not the maturity the file
        // lists; they stay at cost until the names are mapped.
        return None;
    } else if has("SELIC") || has("LFT") {
        "Tesouro Selic"
    } else if has("IGPM") || has("NTN-C") {
        "Tesouro IGPM+ com Juros Semestrais"
    } else if has("NTN-B PRINC") || (has("IPCA") && !juros) {
        "Tesouro IPCA+"
    } else if has("NTN-B") || has("IPCA") {
        "Tesouro IPCA+ com Juros Semestrais"
    } else if has("NTN-F") || (has("PREFIXADO") && juros) {
        "Tesouro Prefixado com Juros Semestrais"
    } else if has("LTN") || has("PREFIXADO") {
        "Tesouro Prefixado"
    } else {
        return None;
    };
    Some((kind, year))
}

/// Prices of the bonds named in `names` (as in [`bond`]): the latest day's, and the ones on
/// `days` (the month-ends the history keeps). The price is "PU Venda Manha", what selling
/// back to the Treasury paid that morning, before tax.
pub fn bond_prices(
    csv_bytes: &[u8],
    names: &[String],
    days: &BTreeSet<NaiveDate>,
) -> (Vec<Quote>, Vec<Quote>) {
    let text = String::from_utf8_lossy(csv_bytes);
    let mut lines = text.lines();
    let Some(header) = lines.next() else {
        return (Vec::new(), Vec::new());
    };
    let header: Vec<&str> = header
        .trim_start_matches('\u{feff}')
        .split(';')
        .map(str::trim)
        .collect();
    let col = |name: &str| header.iter().position(|h| *h == name);
    let (Some(kind), Some(maturity), Some(base), Some(price)) = (
        col("Tipo Titulo"),
        col("Data Vencimento"),
        col("Data Base"),
        col("PU Venda Manha"),
    ) else {
        return (Vec::new(), Vec::new());
    };
    let wanted: BTreeMap<(&str, i32), Vec<&String>> =
        names.iter().fold(BTreeMap::new(), |mut m, n| {
            if let Some(b) = bond(n) {
                m.entry(b).or_insert_with(Vec::new).push(n);
            }
            m
        });
    let day = |s: &str| NaiveDate::parse_from_str(s.trim(), "%d/%m/%Y").ok();
    let mut latest: BTreeMap<&String, Quote> = BTreeMap::new();
    let mut history = Vec::new();
    for l in lines {
        let f: Vec<&str> = l.split(';').collect();
        let parsed = (|| {
            let names = wanted.get(&(f.get(kind)?.trim(), day(f.get(maturity)?)?.year()))?;
            let close: Decimal = f
                .get(price)?
                .trim()
                .replace('.', "")
                .replace(',', ".")
                .parse()
                .ok()?;
            Some((names, day(f.get(base)?)?, close))
        })();
        let Some((names, date, close)) = parsed.filter(|p| p.2 > Decimal::ZERO) else {
            continue;
        };
        for &n in names {
            let q = Quote {
                code: n.clone(),
                date,
                close,
                class: AssetClass::Treasury,
            };
            if days.contains(&date) {
                history.push(q.clone());
            }
            if latest.get(n).is_none_or(|l| l.date < date) {
                latest.insert(n, q);
            }
        }
    }
    (latest.into_values().collect(), history)
}

/// The latest day's buy rate of the Tesouro IPCA+ maturing closest to ten years out, as a
/// fraction (0.074 = 7.4% a year above inflation). `None` if the file has none.
pub fn ntnb_10y(csv_bytes: &[u8]) -> Option<(NaiveDate, f64)> {
    let text = String::from_utf8_lossy(csv_bytes);
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next()?.split(';').map(str::trim).collect();
    let col = |name: &str| header.iter().position(|h| *h == name);
    let (kind, maturity, base, rate) = (
        col("Tipo Titulo")?,
        col("Data Vencimento")?,
        col("Data Base")?,
        col("Taxa Compra Manha")?,
    );
    let day = |s: &str| NaiveDate::parse_from_str(s.trim(), "%d/%m/%Y").ok();
    let bonds: Vec<(NaiveDate, NaiveDate, f64)> = lines
        .filter_map(|l| {
            let f: Vec<&str> = l.split(';').collect();
            // "Tesouro IPCA+" alone: the zero-coupon bond, not "com Juros Semestrais".
            if f.get(kind)?.trim() != "Tesouro IPCA+" {
                return None;
            }
            let r: f64 = f.get(rate)?.trim().replace(',', ".").parse().ok()?;
            Some((day(f.get(base)?)?, day(f.get(maturity)?)?, r / 100.0))
        })
        .collect();
    let last = bonds.iter().map(|b| b.0).max()?;
    let target = last + chrono::Days::new(3652);
    bonds
        .iter()
        .filter(|b| b.0 == last && b.2 > 0.0)
        .min_by_key(|b| (b.1 - target).num_days().abs())
        .map(|b| (last, b.2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_ten_year_bond_on_the_latest_day() {
        let csv = "Tipo Titulo;Data Vencimento;Data Base;Taxa Compra Manha;Taxa Venda Manha\n\
            Tesouro IPCA+;15/05/2035;10/12/2026;7,40;7,52\n\
            Tesouro IPCA+;15/05/2029;11/12/2026;7,15;7,27\n\
            Tesouro IPCA+;15/05/2035;11/12/2026;7,46;7,58\n\
            Tesouro IPCA+;15/05/2045;11/12/2026;7,11;7,23\n\
            Tesouro IPCA+ com Juros Semestrais;15/08/2036;11/12/2026;7,30;7,42\n\
            Tesouro Selic;01/03/2027;11/12/2026;0,06;0,07\n";
        let (day, rate) = ntnb_10y(csv.as_bytes()).unwrap();
        assert_eq!(day, NaiveDate::from_ymd_opt(2026, 12, 11).unwrap());
        assert!((rate - 0.0746).abs() < 1e-12);
        assert_eq!(ntnb_10y(b"Tipo Titulo;Data Base\n"), None);
    }

    #[test]
    fn statement_names_find_their_bond_and_its_prices() {
        assert_eq!(bond("TESOURO IPCA+ 2035"), Some(("Tesouro IPCA+", 2035)));
        assert_eq!(
            bond("Tesouro IPCA+ com Juros Semestrais 2040"),
            Some(("Tesouro IPCA+ com Juros Semestrais", 2040))
        );
        assert_eq!(bond("TESOURO SELIC 2029"), Some(("Tesouro Selic", 2029)));
        assert_eq!(
            bond("Tesouro Prefixado 2027"),
            Some(("Tesouro Prefixado", 2027))
        );
        assert_eq!(bond("NTN-B Principal 2035"), Some(("Tesouro IPCA+", 2035)));
        assert_eq!(bond("Tesouro RendA+ Aposentadoria Extra 2049"), None);
        assert_eq!(bond("PETR4"), None);

        let csv = "Tipo Titulo;Data Vencimento;Data Base;Taxa Compra Manha;Taxa Venda Manha;PU Compra Manha;PU Venda Manha;PU Base Manha\n\
            Tesouro IPCA+;15/05/2035;30/11/2026;7,40;7,52;2400,10;2.380,55;2380,00\n\
            Tesouro IPCA+;15/05/2035;11/12/2026;7,46;7,58;2410,00;2.391,20;2391,00\n\
            Tesouro IPCA+ com Juros Semestrais;15/05/2035;11/12/2026;7,30;7,42;4300,00;4.280,00;4280,00\n\
            Tesouro Selic;01/03/2029;11/12/2026;0,06;0,07;17000,00;16.990,12;16990,00\n";
        let names = vec![
            "TESOURO IPCA+ 2035".to_string(),
            "TESOURO SELIC 2029".to_string(),
        ];
        let month_end = NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
        let (latest, history) = bond_prices(csv.as_bytes(), &names, &BTreeSet::from([month_end]));
        let close = |code: &str| {
            latest
                .iter()
                .find(|q| q.code == code)
                .map(|q| (q.date.day(), q.close.to_string()))
        };
        assert_eq!(close("TESOURO IPCA+ 2035"), Some((11, "2391.20".into())));
        assert_eq!(close("TESOURO SELIC 2029"), Some((11, "16990.12".into())));
        assert_eq!(latest.len(), 2);
        assert_eq!(history.len(), 1);
        assert_eq!(
            (history[0].date, history[0].close.to_string()),
            (month_end, "2380.55".into())
        );
        assert!(latest.iter().all(|q| q.class == AssetClass::Treasury));
    }

    /// `JABUTI_TESOURO_CSV=... cargo test -p jabuti-import real_tesouro -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_tesouro_file() {
        let path = std::env::var("JABUTI_TESOURO_CSV").expect("set JABUTI_TESOURO_CSV");
        println!("{:?}", ntnb_10y(&std::fs::read(path).unwrap()));
    }
}
