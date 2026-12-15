//! The tax return's own fields for what was bought at B3: one "Bens e Direitos" entry per
//! asset (group, code, CNPJ, a description to paste, the cost on 31 Dec of the year before and
//! of the year) and the income lines with their codes. Codes follow the IRPF 2026 program;
//! the screen asks the person to check them in the program of their year.

use std::collections::BTreeMap;

use chrono::Datelike;
use rust_decimal::Decimal;
use serde::Serialize;

use crate::AssetClass;
use crate::b3::{Trade, TradeKind, tax_year};
use crate::tax::{TaxGroup, tax_group};

/// Who issued a ticker, from the CVM's files (the screener's download).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issuer {
    /// Digits only.
    pub cnpj: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AssetEntry {
    pub ticker: String,
    pub class: AssetClass,
    /// `None` when the guides disagree (ETFs' code, BDRs): the person checks the program.
    pub group: Option<&'static str>,
    pub code: Option<&'static str>,
    /// Formatted "00.000.000/0000-00".
    pub cnpj: Option<String>,
    /// Ready to paste into "Discriminação".
    pub description: String,
    /// Cost on 31 Dec of the year before, and of the year.
    pub before: Decimal,
    pub after: Decimal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IncomeSection {
    /// "Rendimentos Isentos e Não Tributáveis".
    Exempt,
    /// "Rendimentos Sujeitos à Tributação Exclusiva/Definitiva".
    Exclusive,
    /// Income the statement doesn't classify.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IncomeEntry {
    pub ticker: String,
    pub kind: TradeKind,
    pub section: IncomeSection,
    pub code: Option<&'static str>,
    pub cnpj: Option<String>,
    /// The paying source's name.
    pub payer: Option<String>,
    pub total: Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Sheet {
    pub year: i32,
    pub assets: Vec<AssetEntry>,
    pub income: Vec<IncomeEntry>,
}

pub fn format_cnpj(digits: &str) -> String {
    let d: String = digits.chars().filter(char::is_ascii_digit).collect();
    if d.len() != 14 {
        return d;
    }
    format!(
        "{}.{}.{}/{}-{}",
        &d[..2],
        &d[2..5],
        &d[5..8],
        &d[8..12],
        &d[12..]
    )
}

/// "1.234,56": the return is filled in Portuguese.
fn brl(d: Decimal) -> String {
    let s = format!("{:.2}", d.round_dp(2));
    let (int, frac) = s.split_once('.').unwrap_or((&s, "00"));
    let (sign, int) = int.strip_prefix('-').map_or(("", int), |i| ("-", i));
    let mut grouped = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(c);
    }
    format!("{sign}{grouped},{frac}")
}

/// Whole quantities without decimals ("100"), fractions with a comma ("0,5").
fn quantity(q: Decimal) -> String {
    let n = q.normalize();
    if n.fract().is_zero() {
        brl(n).trim_end_matches(",00").to_string()
    } else {
        n.to_string().replace('.', ",")
    }
}

fn group_code(ticker: &str, class: AssetClass) -> (Option<&'static str>, Option<&'static str>) {
    match (tax_group(ticker, class), class) {
        (TaxGroup::Stock, _) => (Some("03"), Some("01")),
        (TaxGroup::Fii, _) => (Some("07"), Some("03")),
        // Guides give 06 or 09 for ETFs since the 2024 rules; BDRs vary too.
        (TaxGroup::OtherEquity, AssetClass::Etf) => (Some("07"), None),
        // "Títulos públicos e privados sujeitos à tributação (Tesouro Direto...)".
        (_, AssetClass::Treasury) => (Some("04"), Some("02")),
        _ => (None, None),
    }
}

pub fn sheet(
    trades: &[Trade],
    year: i32,
    class_of: impl Fn(&str) -> AssetClass,
    issuer_of: impl Fn(&str) -> Option<Issuer>,
) -> Sheet {
    let before = tax_year(trades, year - 1, &class_of).holdings;
    let now = tax_year(trades, year, &class_of);
    // The broker each ticker was last traded at, for the description.
    let mut broker: BTreeMap<&str, &str> = BTreeMap::new();
    for t in trades.iter().filter(|t| t.date.year() <= year) {
        if !t.broker.is_empty() {
            broker.insert(&t.ticker, &t.broker);
        }
    }

    let mut tickers: Vec<(String, AssetClass)> = before
        .iter()
        .chain(&now.holdings)
        .map(|h| (h.ticker.clone(), h.class))
        .collect();
    tickers.sort();
    tickers.dedup_by(|a, b| a.0 == b.0);

    let assets = tickers
        .into_iter()
        .map(|(ticker, class)| {
            let cost = |hs: &[crate::b3::YearEndHolding]| {
                hs.iter()
                    .find(|h| h.ticker == ticker)
                    .map(|h| (h.quantity, h.cost))
            };
            let (qty, after) = cost(&now.holdings).unwrap_or_default();
            let before = cost(&before).map_or(Decimal::ZERO, |(_, c)| c);
            let issuer = issuer_of(&ticker);
            let (group, code) = group_code(&ticker, class);
            let (unit, one) = match class {
                AssetClass::Stock => ("ações", "ação"),
                AssetClass::Treasury => ("títulos", "título"),
                _ => ("cotas", "cota"),
            };
            let mut description = if qty.is_zero() {
                format!("{ticker}: posição vendida em {year}.")
            } else {
                format!(
                    "{} {unit} {ticker}. Custo médio de R$ {} por {}.",
                    quantity(qty),
                    brl(after / qty),
                    one,
                )
            };
            if let Some(i) = &issuer {
                description = format!("{} - {description}", i.name.trim());
            }
            if let Some(b) = broker.get(ticker.as_str()) {
                description.push_str(&format!(" Custódia: {b}."));
            }
            AssetEntry {
                cnpj: issuer.map(|i| format_cnpj(&i.cnpj)),
                ticker,
                class,
                group,
                code,
                description,
                before,
                after,
            }
        })
        .collect();

    let income = now
        .income
        .into_iter()
        .map(|l| {
            let (section, code) = match l.kind {
                TradeKind::Dividend => (IncomeSection::Exempt, Some("09")),
                TradeKind::FiiIncome => (IncomeSection::Exempt, Some("26")),
                TradeKind::Jcp => (IncomeSection::Exclusive, Some("10")),
                _ => (IncomeSection::Unknown, None),
            };
            let issuer = issuer_of(&l.ticker);
            IncomeEntry {
                cnpj: issuer.as_ref().map(|i| format_cnpj(&i.cnpj)),
                payer: issuer.map(|i| i.name),
                ticker: l.ticker,
                kind: l.kind,
                section,
                code,
                total: l.total,
            }
        })
        .collect();

    Sheet {
        year,
        assets,
        income,
    }
}

/// The sheet as a CSV for a spreadsheet in Portuguese (`;` and decimal commas).
pub fn sheet_csv(s: &Sheet) -> String {
    let field = |v: &str| format!("\"{}\"", v.replace('"', "\"\""));
    let mut out = format!(
        "Ficha;Grupo;Código;Ativo;CNPJ;Discriminação / fonte pagadora;31/12/{};31/12/{}\n",
        s.year - 1,
        s.year
    );
    for a in &s.assets {
        out += &[
            field("Bens e Direitos"),
            field(a.group.unwrap_or("conferir")),
            field(a.code.unwrap_or("conferir")),
            field(&a.ticker),
            field(a.cnpj.as_deref().unwrap_or("")),
            field(&a.description),
            brl(a.before),
            brl(a.after),
        ]
        .join(";");
        out.push('\n');
    }
    for i in &s.income {
        let section = match i.section {
            IncomeSection::Exempt => "Rendimentos Isentos e Não Tributáveis",
            IncomeSection::Exclusive => "Rendimentos Sujeitos à Tributação Exclusiva",
            IncomeSection::Unknown => "Rendimentos (conferir a ficha)",
        };
        out += &[
            field(section),
            String::new(),
            field(i.code.unwrap_or("conferir")),
            field(&i.ticker),
            field(i.cnpj.as_deref().unwrap_or("")),
            field(i.payer.as_deref().unwrap_or("")),
            String::new(),
            brl(i.total),
        ]
        .join(";");
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NaiveDate;
    use uuid::Uuid;

    fn trade(date: &str, kind: TradeKind, ticker: &str, qty: &str, value: &str) -> Trade {
        let q: Decimal = qty.parse().unwrap();
        Trade {
            id: crate::new_id(),
            account_id: Uuid::from_u128(1),
            date: date.parse::<NaiveDate>().unwrap(),
            kind,
            ticker: ticker.into(),
            broker: "XP INVESTIMENTOS CCTVM S/A".into(),
            quantity: q,
            signed_qty: match kind {
                TradeKind::Buy => q,
                TradeKind::Sell => -q,
                _ => Decimal::ZERO,
            },
            price: None,
            value: Some(value.parse().unwrap()),
        }
    }

    #[test]
    fn each_asset_gets_its_fields_and_both_years_cost() {
        let trades = [
            trade("2025-03-10", TradeKind::Buy, "PETR4", "100", "3050.00"),
            trade("2026-02-10", TradeKind::Buy, "PETR4", "50", "1900.00"),
            trade("2026-04-01", TradeKind::Buy, "MXRF11", "1000", "10000.00"),
            trade("2025-05-01", TradeKind::Buy, "BOVA11", "10", "1200.00"),
            trade("2026-06-01", TradeKind::Sell, "BOVA11", "10", "1300.00"),
            trade(
                "2026-03-02",
                TradeKind::Buy,
                "TESOURO SELIC 2029",
                "0.5",
                "8500.00",
            ),
            trade("2026-08-15", TradeKind::Dividend, "PETR4", "150", "120.50"),
            trade("2026-08-20", TradeKind::Jcp, "PETR4", "150", "40.00"),
            trade(
                "2026-09-15",
                TradeKind::FiiIncome,
                "MXRF11",
                "1000",
                "95.00",
            ),
        ];
        let class = |t: &str| match t {
            "TESOURO SELIC 2029" => AssetClass::Treasury,
            "PETR4" => AssetClass::Stock,
            "MXRF11" => AssetClass::Reit,
            _ => AssetClass::Etf,
        };
        let issuer = |t: &str| {
            (t == "PETR4").then(|| Issuer {
                cnpj: "33000167000101".into(),
                name: "PETROLEO BRASILEIRO S.A. PETROBRAS".into(),
            })
        };
        let s = sheet(&trades, 2026, class, issuer);
        let by = |t: &str| s.assets.iter().find(|a| a.ticker == t).unwrap();

        let petr = by("PETR4");
        assert_eq!((petr.group, petr.code), (Some("03"), Some("01")));
        assert_eq!(petr.cnpj.as_deref(), Some("33.000.167/0001-01"));
        assert_eq!(
            (petr.before, petr.after),
            ("3050.00".parse().unwrap(), "4950.00".parse().unwrap())
        );
        assert_eq!(
            petr.description,
            "PETROLEO BRASILEIRO S.A. PETROBRAS - 150 ações PETR4. Custo médio de R$ 33,00 por ação. \
             Custódia: XP INVESTIMENTOS CCTVM S/A."
        );
        let mxrf = by("MXRF11");
        assert_eq!(
            (mxrf.group, mxrf.code, mxrf.before),
            (Some("07"), Some("03"), Decimal::ZERO)
        );
        assert!(
            mxrf.description
                .starts_with("1.000 cotas MXRF11. Custo médio de R$ 10,00")
        );
        // Sold during the year: still declared, at zero.
        let bova = by("BOVA11");
        assert_eq!(
            (bova.group, bova.code, bova.after),
            (Some("07"), None, Decimal::ZERO)
        );
        assert!(
            bova.description
                .starts_with("BOVA11: posição vendida em 2026.")
        );

        let selic = by("TESOURO SELIC 2029");
        assert_eq!((selic.group, selic.code), (Some("04"), Some("02")));
        assert!(selic.description.starts_with(
            "0,5 títulos TESOURO SELIC 2029. Custo médio de R$ 17.000,00 por título."
        ));

        let codes: Vec<(&str, IncomeSection, Option<&str>)> = s
            .income
            .iter()
            .map(|i| (i.ticker.as_str(), i.section, i.code))
            .collect();
        assert!(codes.contains(&("PETR4", IncomeSection::Exempt, Some("09"))));
        assert!(codes.contains(&("PETR4", IncomeSection::Exclusive, Some("10"))));
        assert!(codes.contains(&("MXRF11", IncomeSection::Exempt, Some("26"))));

        let csv = sheet_csv(&s);
        assert!(csv.starts_with(
            "Ficha;Grupo;Código;Ativo;CNPJ;Discriminação / fonte pagadora;31/12/2025;31/12/2026\n"
        ));
        assert!(csv.contains(";3.050,00;4.950,00\n"));
        assert!(csv.contains("\"conferir\""));
    }

    #[test]
    fn money_and_quantities_read_the_brazilian_way() {
        assert_eq!(brl("1234567.891".parse().unwrap()), "1.234.567,89");
        assert_eq!(brl("-0.5".parse().unwrap()), "-0,50");
        assert_eq!(quantity("1000".parse().unwrap()), "1.000");
        assert_eq!(quantity("0.50".parse().unwrap()), "0,5");
        assert_eq!(format_cnpj("123"), "123");
    }
}
