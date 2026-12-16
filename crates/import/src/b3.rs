//! B3 investor-area exports (Excel): "Negociação" (one row per trade), "Negociação -
//! Resumo" (aggregated per period) and "Movimentação" (events and income). The format is
//! detected from the header row.
//!
//! Ids come from the row content plus its occurrence among identical rows in the same
//! file: importing a file twice, or two overlapping files, never counts a trade twice,
//! while two identical trades on the same day stay two.

use std::collections::HashMap;
use std::io::Cursor;

use calamine::{Data, Reader};
use chrono::{Duration, NaiveDate};
use jabuti_core::b3::{Trade, TradeKind, normalize_ticker};
use jabuti_core::stable_id;
use rust_decimal::Decimal;
use uuid::Uuid;

use crate::ImportError;

#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    Text(String),
    Number(f64),
    Date(NaiveDate),
    Empty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Trades,
    Summary,
    Events,
}

#[derive(Debug)]
pub struct B3Import {
    pub format: Format,
    pub trades: Vec<Trade>,
    /// Rows without a date or ticker.
    pub skipped: usize,
}

/// Excel files are zip archives.
pub fn looks_like_xlsx(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
}

pub fn parse(bytes: &[u8], account_id: Uuid) -> Result<B3Import, ImportError> {
    let mut book = calamine::open_workbook_auto_from_rs(Cursor::new(bytes))
        .map_err(|e| ImportError(format!("could not read the spreadsheet: {e}")))?;
    let range = book
        .worksheet_range_at(0)
        .ok_or_else(|| ImportError("the spreadsheet has no sheets".into()))?
        .map_err(|e| ImportError(format!("could not read the spreadsheet: {e}")))?;
    let rows: Vec<Vec<Cell>> = range.rows().map(|r| r.iter().map(cell).collect()).collect();
    parse_rows(&rows, account_id)
}

fn cell(d: &Data) -> Cell {
    match d {
        Data::Int(i) => Cell::Number(*i as f64),
        Data::Float(f) => Cell::Number(*f),
        Data::String(s) | Data::DateTimeIso(s) => Cell::Text(s.clone()),
        Data::DateTime(dt) => NaiveDate::from_ymd_opt(1899, 12, 30)
            .and_then(|epoch| epoch.checked_add_signed(Duration::days(dt.as_f64() as i64)))
            .map_or(Cell::Empty, Cell::Date),
        _ => Cell::Empty,
    }
}

/// Lowercase without accents, for matching headers and labels the way B3 spells them
/// this year.
fn fold(s: &str) -> String {
    s.trim()
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

fn text(c: &Cell) -> String {
    match c {
        Cell::Text(s) => s.trim().to_owned(),
        Cell::Number(f) => f.to_string(),
        Cell::Date(d) => d.format("%d/%m/%Y").to_string(),
        Cell::Empty => String::new(),
    }
}

/// Numbers as B3 writes them: real numbers, or text in pt-BR ("1.234,56", "1.500", "-").
fn number(c: &Cell) -> Option<Decimal> {
    let s = match c {
        Cell::Number(f) if f.is_finite() => return f.to_string().parse().ok(),
        Cell::Text(s) => s.replace("R$", "").replace(char::is_whitespace, ""),
        _ => return None,
    };
    let (neg, digits) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.as_str()),
    };
    if digits.is_empty()
        || !digits
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == ',')
    {
        return None;
    }
    let plain = if digits.contains(',') {
        digits.replace('.', "").replace(',', ".")
    } else if digits.split('.').skip(1).all(|g| g.len() == 3) {
        digits.replace('.', "") // "1.500" is fifteen hundred
    } else {
        digits.to_owned()
    };
    let v: Decimal = plain.parse().ok()?;
    Some(if neg { -v } else { v })
}

fn date(c: &Cell) -> Option<NaiveDate> {
    match c {
        Cell::Date(d) => Some(*d),
        Cell::Text(s) => NaiveDate::parse_from_str(s.trim(), "%d/%m/%Y").ok(),
        _ => None,
    }
}

fn broker(c: &Cell) -> String {
    text(c)
        .to_uppercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn event_kind(label: &str) -> TradeKind {
    match fold(label).as_str() {
        "compra" => TradeKind::Buy,
        "venda" => TradeKind::Sell,
        "bonificacao em ativos" => TradeKind::Bonus,
        "fracao em ativos" | "leilao de fracao" => TradeKind::Fraction,
        "desdobramento" | "desdobro" => TradeKind::Split,
        "grupamento" => TradeKind::ReverseSplit,
        "direito de subscricao" => TradeKind::Subscription,
        "dividendo" => TradeKind::Dividend,
        "rendimento" => TradeKind::FiiIncome,
        "juros sobre capital proprio" | "juros" => TradeKind::Jcp,
        "reembolso" => TradeKind::OtherIncome,
        l if l.starts_with("transferencia") => TradeKind::Transfer,
        _ => TradeKind::Other,
    }
}

struct Row {
    date: Option<NaiveDate>,
    kind: TradeKind,
    ticker: String,
    broker: String,
    quantity: Decimal,
    signed_qty: Decimal,
    price: Option<Decimal>,
    value: Option<Decimal>,
}

pub fn parse_rows(rows: &[Vec<Cell>], account_id: Uuid) -> Result<B3Import, ImportError> {
    let (header_at, header) = rows
        .iter()
        .enumerate()
        .take(10)
        .find_map(|(i, r)| {
            let h: Vec<String> = r.iter().map(|c| fold(&text(c))).collect();
            h.iter()
                .any(|c| c.contains("instituicao"))
                .then_some((i, h))
        })
        .ok_or_else(|| {
            ImportError("this is not a B3 statement (no \"Instituição\" column)".into())
        })?;
    let col = |name: &str| header.iter().position(|h| h == name);
    let has = |names: &[&str]| names.iter().all(|n| col(n).is_some());
    let get = |r: &[Cell], name: &str| {
        col(name)
            .and_then(|i| r.get(i))
            .cloned()
            .unwrap_or(Cell::Empty)
    };

    let format = if has(&["tipo de movimentacao", "codigo de negociacao", "preco"]) {
        Format::Trades
    } else if has(&["quantidade (compra)", "quantidade (venda)"]) {
        Format::Summary
    } else if has(&["entrada/saida", "movimentacao", "produto"]) {
        Format::Events
    } else {
        return Err(ImportError(
            "unknown B3 statement; export \"Negociação\" or \"Movimentação\" from the B3 investor area".into(),
        ));
    };

    let mut parsed = Vec::new();
    for r in &rows[header_at + 1..] {
        match format {
            Format::Trades => {
                let buy = fold(&text(&get(r, "tipo de movimentacao"))) == "compra";
                let q = number(&get(r, "quantidade")).unwrap_or_default();
                let mut ticker = text(&get(r, "codigo de negociacao"));
                // An exercise is told from a trade of the option by the "E" after its code.
                if fold(&text(&get(r, "mercado"))).contains("exercicio") && !ticker.ends_with('E') {
                    ticker.push('E');
                }
                parsed.push(Row {
                    date: date(&get(r, "data do negocio")),
                    kind: if buy { TradeKind::Buy } else { TradeKind::Sell },
                    ticker,
                    broker: broker(&get(r, "instituicao")),
                    quantity: q,
                    signed_qty: if buy { q } else { -q },
                    price: number(&get(r, "preco")),
                    value: number(&get(r, "valor")),
                });
            }
            Format::Summary => {
                let date = date(&get(r, "periodo (inicial)"));
                let ticker = text(&get(r, "codigo de negociacao"));
                let broker = broker(&get(r, "instituicao"));
                for (kind, q, p) in [
                    (
                        TradeKind::Buy,
                        "quantidade (compra)",
                        "preco medio (compra)",
                    ),
                    (TradeKind::Sell, "quantidade (venda)", "preco medio (venda)"),
                ] {
                    let q = number(&get(r, q)).unwrap_or_default();
                    if q <= Decimal::ZERO {
                        continue;
                    }
                    let price = number(&get(r, p));
                    parsed.push(Row {
                        date,
                        kind,
                        ticker: ticker.clone(),
                        broker: broker.clone(),
                        quantity: q,
                        signed_qty: if kind == TradeKind::Buy { q } else { -q },
                        price,
                        value: price.map(|p| p * q),
                    });
                }
            }
            Format::Events => {
                let kind = event_kind(&text(&get(r, "movimentacao")));
                let direction = fold(&text(&get(r, "entrada/saida")));
                let credit = direction.starts_with("cred") || direction.starts_with("entrada");
                let q = number(&get(r, "quantidade")).unwrap_or_default();
                let product = text(&get(r, "produto"));
                parsed.push(Row {
                    date: date(&get(r, "data")),
                    kind,
                    ticker: product.split(" - ").next().unwrap_or_default().to_owned(),
                    broker: broker(&get(r, "instituicao")),
                    quantity: q,
                    signed_qty: match (kind.changes_quantity(), credit) {
                        (false, _) => Decimal::ZERO,
                        (true, true) => q,
                        (true, false) => -q,
                    },
                    price: number(&get(r, "preco unitario")),
                    value: number(&get(r, "valor da operacao")),
                });
            }
        }
    }

    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut trades = Vec::new();
    let mut skipped = 0;
    for row in parsed {
        let ticker = normalize_ticker(&row.ticker);
        let Some(date) = row.date.filter(|_| !ticker.is_empty()) else {
            skipped += 1;
            continue;
        };
        let key = format!(
            "{date}|{}|{ticker}|{}|{}|{}",
            row.broker,
            row.kind.as_str(),
            row.quantity.normalize(),
            row.value
                .map(|v| v.normalize().to_string())
                .unwrap_or_default(),
        );
        let occurrence = seen.entry(key.clone()).or_default();
        let id = stable_id(&format!("b3:trade:{account_id}:{key}|{occurrence}"));
        *occurrence += 1;
        trades.push(Trade {
            id,
            account_id,
            date,
            kind: row.kind,
            ticker,
            broker: row.broker,
            quantity: row.quantity,
            signed_qty: row.signed_qty,
            price: row.price,
            value: row.value,
        });
    }
    Ok(B3Import {
        format,
        trades,
        skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &str) -> Cell {
        Cell::Text(v.into())
    }

    fn trades_sheet() -> Vec<Vec<Cell>> {
        let header = [
            "Data do Negócio",
            "Tipo de Movimentação",
            "Mercado",
            "Prazo/Vencimento",
            "Instituição",
            "Código de Negociação",
            "Quantidade",
            "Preço",
            "Valor",
        ];
        let row = |date: &str, kind: &str, code: &str, q: f64, p: f64| {
            vec![
                s(date),
                s(kind),
                s("Mercado à Vista"),
                s("-"),
                s("XP  INVESTIMENTOS CCTVM S/A"),
                s(code),
                Cell::Number(q),
                Cell::Number(p),
                Cell::Number(q * p),
            ]
        };
        vec![
            header.iter().map(|h| s(h)).collect(),
            row("10/03/2025", "Compra", "PETR4", 100.0, 35.5),
            row("10/03/2025", "Compra", "PETR4", 100.0, 35.5), // same trade twice that day
            row("11/03/2025", "Venda", "CURY3F", 7.0, 20.0),
        ]
    }

    #[test]
    fn trades_keep_identical_rows_and_reimport_is_stable() {
        let id = Uuid::nil();
        let a = parse_rows(&trades_sheet(), id).unwrap();
        assert_eq!(a.format, Format::Trades);
        assert_eq!(a.trades.len(), 3);
        assert_ne!(a.trades[0].id, a.trades[1].id);
        assert_eq!(a.trades[2].ticker, "CURY3");
        assert_eq!(a.trades[2].signed_qty, Decimal::from(-7));
        assert_eq!(a.trades[0].broker, "XP INVESTIMENTOS CCTVM S/A");
        let b = parse_rows(&trades_sheet(), id).unwrap();
        let ids = |x: &B3Import| x.trades.iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids(&a), ids(&b));
    }

    #[test]
    fn an_exercised_option_gets_its_e_whichever_way_the_code_comes() {
        let mut sheet = trades_sheet();
        for code in ["PETRC330", "PETRC330E"] {
            let mut row = sheet[1].clone();
            row[2] = s("Exercício de Opção de Compra");
            row[5] = s(code);
            sheet.push(row);
        }
        let mut option = sheet[1].clone();
        option[2] = s("Opção de Compra");
        option[5] = s("PETRC330");
        sheet.push(option);
        let trades = parse_rows(&sheet, Uuid::nil()).unwrap().trades;
        let tickers: Vec<&str> = trades[3..].iter().map(|t| t.ticker.as_str()).collect();
        assert_eq!(tickers, ["PETRC330E", "PETRC330E", "PETRC330"]);
    }

    #[test]
    fn events_classify_income_and_corporate_actions() {
        let header = [
            "Entrada/Saída",
            "Data",
            "Movimentação",
            "Produto",
            "Instituição",
            "Quantidade",
            "Preço unitário",
            "Valor da Operação",
        ];
        let rows = vec![
            header.iter().map(|h| s(h)).collect(),
            vec![
                s("Credito"),
                s("15/04/2025"),
                s("Juros Sobre Capital Próprio"),
                s("ITSA4 - ITAUSA S.A."),
                s("XP"),
                s("1.500"),
                s("0,03"),
                s("42,50"),
            ],
            vec![
                s("Crédito"),
                s("16/04/2025"),
                s("Rendimento"),
                s("HGLG11 - CSHG LOGISTICA"),
                s("XP"),
                s("50"),
                s("1,10"),
                s("55,00"),
            ],
            vec![
                s("Credito"),
                s("17/04/2025"),
                s("Desdobro"),
                s("ITSA4 - ITAUSA S.A."),
                s("XP"),
                s("150"),
                s("-"),
                s("-"),
            ],
            vec![
                s("Debito"),
                s("18/04/2025"),
                s("Transferência - Liquidação"),
                s("PETR4 - PETROBRAS"),
                s("XP"),
                s("10"),
                s("35,00"),
                s("350,00"),
            ],
            vec![
                s("Credito"),
                s("19/04/2025"),
                s("Direito de Subscrição"),
                s("GARE12 - GUARDIAN"),
                s("XP"),
                s("7"),
                s("-"),
                s("-"),
            ],
            vec![
                s("Credito"),
                s(""),
                s("Dividendo"),
                s("PETR4"),
                s("XP"),
                s("1"),
                s("-"),
                s("1,00"),
            ],
        ];
        let out = parse_rows(&rows, Uuid::nil()).unwrap();
        assert_eq!(out.format, Format::Events);
        assert_eq!(out.skipped, 1);
        let kinds: Vec<_> = out
            .trades
            .iter()
            .map(|t| (t.kind, t.ticker.as_str(), t.signed_qty.to_string()))
            .collect();
        assert_eq!(
            kinds,
            [
                (TradeKind::Jcp, "ITSA4", "0".into()),
                (TradeKind::FiiIncome, "HGLG11", "0".into()),
                (TradeKind::Split, "ITSA4", "150".into()),
                (TradeKind::Transfer, "PETR4", "0".into()),
                (TradeKind::Subscription, "GARE11", "0".into()),
            ]
        );
        assert_eq!(out.trades[0].quantity, Decimal::from(1500));
        assert_eq!(out.trades[0].value, Some("42.50".parse().unwrap()));
    }

    #[test]
    fn summary_becomes_a_buy_and_a_sell() {
        let header = [
            "Código de Negociação",
            "Período (Inicial)",
            "Período (Final)",
            "Instituição",
            "Quantidade (Compra)",
            "Quantidade (Venda)",
            "Quantidade (Líquida)",
            "Preço Médio (Compra)",
            "Preço Médio (Venda)",
        ];
        let rows = vec![
            header.iter().map(|h| s(h)).collect(),
            vec![
                s("BOVA11"),
                s("01/01/2025"),
                s("31/12/2025"),
                s("XP"),
                Cell::Number(10.0),
                Cell::Number(4.0),
                Cell::Number(6.0),
                Cell::Number(120.0),
                Cell::Number(130.0),
            ],
        ];
        let out = parse_rows(&rows, Uuid::nil()).unwrap();
        assert_eq!(out.trades.len(), 2);
        assert_eq!(out.trades[1].value, Some(Decimal::from(520)));
    }

    #[test]
    fn rejects_other_spreadsheets() {
        let rows = vec![vec![s("Data"), s("Descrição"), s("Valor")]];
        assert!(parse_rows(&rows, Uuid::nil()).is_err());
    }
}
