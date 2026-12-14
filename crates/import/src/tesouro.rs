//! The Tesouro Direto's public price and rate history (`PrecoTaxaTesouroDireto.csv`, from
//! Tesouro Transparente): only the real yield of the ~10-year Tesouro IPCA+ (NTN-B
//! Principal) is read, the benchmark a real-estate fund's yield is compared with.

use chrono::NaiveDate;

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

    /// `JABUTI_TESOURO_CSV=... cargo test -p jabuti-import real_tesouro -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_tesouro_file() {
        let path = std::env::var("JABUTI_TESOURO_CSV").expect("set JABUTI_TESOURO_CSV");
        println!("{:?}", ntnb_10y(&std::fs::read(path).unwrap()));
    }
}
