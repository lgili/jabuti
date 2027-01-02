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
    /// A trades table of one's own: date, type, ticker, quantity, price.
    Own,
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

/// Every row into one portfolio kept in reais; rows in another currency are left out.
pub fn parse(bytes: &[u8], account_id: Uuid) -> Result<B3Import, ImportError> {
    parse_with(bytes, &|currency| currency.is_none().then_some(account_id))
}

/// `account_of` says which portfolio a row's currency goes to (`None` is reais, the only
/// one B3's own statements have); a row it answers `None` for is skipped.
pub fn parse_with(
    bytes: &[u8],
    account_of: &dyn Fn(Option<&str>) -> Option<Uuid>,
) -> Result<B3Import, ImportError> {
    if !looks_like_xlsx(bytes) {
        return parse_rows_with(&csv_rows(&crate::decode(bytes)), account_of);
    }
    let mut book = calamine::open_workbook_auto_from_rs(Cursor::new(bytes))
        .map_err(|e| ImportError(format!("could not read the spreadsheet: {e}")))?;
    let range = book
        .worksheet_range_at(0)
        .ok_or_else(|| ImportError("the spreadsheet has no sheets".into()))?
        .map_err(|e| ImportError(format!("could not read the spreadsheet: {e}")))?;
    let rows: Vec<Vec<Cell>> = range.rows().map(|r| r.iter().map(cell).collect()).collect();
    parse_rows_with(&rows, account_of)
}

/// A CSV as a table of text cells; the delimiter is the one the first line uses most.
fn csv_rows(text: &str) -> Vec<Vec<Cell>> {
    let first = text.lines().next().unwrap_or_default();
    let delimiter = b";\t,"
        .iter()
        .copied()
        .max_by_key(|d| first.matches(*d as char).count())
        .unwrap_or(b',');
    csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(text.as_bytes())
        .records()
        .flatten()
        .map(|r| r.iter().map(|f| Cell::Text(f.to_owned())).collect())
        .collect()
}

/// The columns of a trades table of one's own, by the names people give them.
const OWN_DATE: &[&str] = &["date", "data", "trade date", "data do negocio"];
const OWN_TYPE: &[&str] = &["type", "tipo", "side", "action", "operation", "operacao"];
const OWN_TICKER: &[&str] = &["ticker", "symbol", "asset", "ativo", "codigo", "papel"];
const OWN_QUANTITY: &[&str] = &["quantity", "qty", "shares", "units", "quantidade", "qtd"];
const OWN_PRICE: &[&str] = &["price", "unit price", "preco", "preco unitario"];
const OWN_TOTAL: &[&str] = &["total", "amount", "value", "valor", "valor total"];
const OWN_BROKER: &[&str] = &["broker", "corretora"];
const OWN_CURRENCY: &[&str] = &["currency", "moeda"];

fn own_col(header: &[String], names: &[&str]) -> Option<usize> {
    header.iter().position(|h| names.contains(&h.as_str()))
}

fn is_own(header: &[String]) -> bool {
    [OWN_DATE, OWN_TICKER, OWN_QUANTITY]
        .iter()
        .all(|n| own_col(header, n).is_some())
        && (own_col(header, OWN_PRICE).is_some() || own_col(header, OWN_TOTAL).is_some())
}

/// Which of `.` and `,` is the decimal mark in a table of one's own: a number with both
/// says it (the last one), else one whose only mark is not followed by three digits or
/// follows a lone zero. With no such number, the comma, as B3 writes.
// shortcut: a file whose every number looks like "1.500" is read the Brazilian way (1500),
// ask the person if a US file of three-decimal numbers turns up.
fn decimal_mark<'a>(numbers: impl Iterator<Item = &'a str>) -> char {
    let mut guess = None;
    for s in numbers {
        match (s.rfind('.'), s.rfind(',')) {
            (Some(dot), Some(comma)) => return if dot > comma { '.' } else { ',' },
            (Some(i), None) | (None, Some(i)) => {
                let mark = s.as_bytes()[i] as char;
                let whole = s[..i].trim_start_matches('-');
                if s.matches(mark).count() == 1
                    && (s.len() - i - 1 != 3 || whole.is_empty() || whole == "0")
                {
                    guess.get_or_insert(mark);
                }
            }
            (None, None) => {}
        }
    }
    guess.unwrap_or(',')
}

fn number_with(c: &Cell, mark: char) -> Option<Decimal> {
    let Cell::Text(s) = c else {
        return number(c);
    };
    let plain: String = s
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '-' || *c == mark)
        .map(|c| if c == mark { '.' } else { c })
        .collect();
    plain.parse().ok()
}

/// The currency a row names: `Some(None)` for reais, `None` when it can't be read.
fn own_currency(label: &str) -> Option<Option<String>> {
    match label.trim().to_uppercase().as_str() {
        "" | "BRL" | "R$" => Some(None),
        "USD" | "US$" | "U$" | "$" => Some(Some("USD".into())),
        c if c.len() == 3 && c.chars().all(|c| c.is_ascii_uppercase()) => Some(Some(c.into())),
        _ => None,
    }
}

fn own_kind(label: &str) -> Option<TradeKind> {
    match fold(label).as_str() {
        "buy" | "b" | "purchase" | "c" => Some(TradeKind::Buy),
        "sell" | "s" | "sale" | "v" => Some(TradeKind::Sell),
        "dividend" | "div" => Some(TradeKind::Dividend),
        "split" => Some(TradeKind::Split),
        l => Some(event_kind(l)).filter(|k| *k != TradeKind::Other),
    }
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
        Cell::Text(s) => NaiveDate::parse_from_str(s.trim(), "%d/%m/%Y")
            .or_else(|_| NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d"))
            .ok(),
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
    /// `None` is reais.
    currency: Option<String>,
}

pub fn parse_rows(rows: &[Vec<Cell>], account_id: Uuid) -> Result<B3Import, ImportError> {
    parse_rows_with(rows, &|currency| currency.is_none().then_some(account_id))
}

pub fn parse_rows_with(
    rows: &[Vec<Cell>],
    account_of: &dyn Fn(Option<&str>) -> Option<Uuid>,
) -> Result<B3Import, ImportError> {
    let (header_at, header) = rows
        .iter()
        .enumerate()
        .take(10)
        .find_map(|(i, r)| {
            let h: Vec<String> = r.iter().map(|c| fold(&text(c))).collect();
            (h.iter().any(|c| c.contains("instituicao")) || is_own(&h)).then_some((i, h))
        })
        .ok_or_else(|| {
            ImportError(
                "this is not a B3 statement, nor a trades table with date, ticker, quantity and price columns"
                    .into(),
            )
        })?;
    let col = |name: &str| header.iter().position(|h| h == name);
    let has = |names: &[&str]| names.iter().all(|n| col(n).is_some());
    let get = |r: &[Cell], name: &str| {
        col(name)
            .and_then(|i| r.get(i))
            .cloned()
            .unwrap_or(Cell::Empty)
    };

    let format = if is_own(&header) {
        Format::Own
    } else if has(&["tipo de movimentacao", "codigo de negociacao", "preco"]) {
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

    let own = |r: &[Cell], names: &[&str]| {
        own_col(&header, names)
            .and_then(|i| r.get(i))
            .cloned()
            .unwrap_or(Cell::Empty)
    };
    let mark = decimal_mark(rows[header_at + 1..].iter().flat_map(|r| {
        [OWN_QUANTITY, OWN_PRICE, OWN_TOTAL]
            .into_iter()
            .filter_map(|n| match own_col(&header, n).and_then(|i| r.get(i)) {
                Some(Cell::Text(s)) => Some(s.as_str()),
                _ => None,
            })
    }));

    let mut parsed = Vec::new();
    for r in &rows[header_at + 1..] {
        match format {
            Format::Own => {
                let q = number_with(&own(r, OWN_QUANTITY), mark).unwrap_or_default();
                let label = text(&own(r, OWN_TYPE));
                // With no type column, a negative quantity is a sale.
                let kind = if own_col(&header, OWN_TYPE).is_none() {
                    Some(if q < Decimal::ZERO {
                        TradeKind::Sell
                    } else {
                        TradeKind::Buy
                    })
                } else {
                    own_kind(&label)
                };
                let q = q.abs();
                let price = number_with(&own(r, OWN_PRICE), mark).map(|p| p.abs());
                let total = number_with(&own(r, OWN_TOTAL), mark)
                    .map(|v| v.abs())
                    // Income with no quantity: the one number given is the amount.
                    .or(price.map(|p| if q.is_zero() { p } else { (p * q).round_dp(2) }));
                let currency = own_currency(&text(&own(r, OWN_CURRENCY)));
                // Left out (counted as skipped): a row whose type or currency can't be
                // read, a trade or a split of nothing, and income with no amount.
                let read = currency.is_some()
                    && match kind {
                        Some(TradeKind::Buy | TradeKind::Sell) => {
                            q > Decimal::ZERO && total.is_some()
                        }
                        Some(k) if k.changes_quantity() => q > Decimal::ZERO,
                        Some(_) => total.is_some(),
                        None => false,
                    };
                let kind = kind.unwrap_or(TradeKind::Other);
                parsed.push(Row {
                    date: date(&own(r, OWN_DATE)).filter(|_| read),
                    kind,
                    ticker: text(&own(r, OWN_TICKER)),
                    broker: broker(&own(r, OWN_BROKER)),
                    quantity: q,
                    signed_qty: match kind {
                        TradeKind::Buy => q,
                        TradeKind::Sell => -q,
                        k if k.changes_quantity() => q,
                        _ => Decimal::ZERO,
                    },
                    price: if q > Decimal::ZERO {
                        price.or(total.map(|v| v / q))
                    } else {
                        None
                    },
                    value: total,
                    currency: currency.flatten(),
                });
            }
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
                    currency: None,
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
                        currency: None,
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
                    currency: None,
                });
            }
        }
    }

    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut trades = Vec::new();
    let mut skipped = 0;
    for row in parsed {
        let ticker = normalize_ticker(&row.ticker);
        let (Some(date), Some(account_id)) = (
            row.date.filter(|_| !ticker.is_empty()),
            account_of(row.currency.as_deref()),
        ) else {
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
    fn a_trades_table_of_ones_own_is_read_from_csv() {
        let id = Uuid::nil();
        // English headers, ISO dates, decimal point, a dividend and a row in dollars.
        let csv = "date,type,ticker,quantity,price,currency\n\
                   2024-03-10,buy,petr4,100,35.50,\n\
                   2024-04-02,Sell,PETR4,40,38.125,BRL\n\
                   2024-05-15,dividend,PETR4,,90.00,\n\
                   2024-05-20,buy,AAPL,3,190.00,USD\n\
                   2024-05-21,gift,PETR4,1,1.00,\n";
        let out = parse(csv.as_bytes(), id).unwrap();
        assert_eq!(
            (out.format, out.trades.len(), out.skipped),
            (Format::Own, 3, 2)
        );
        let (buy, sell, div) = (&out.trades[0], &out.trades[1], &out.trades[2]);
        assert_eq!((buy.kind, buy.ticker.as_str()), (TradeKind::Buy, "PETR4"));
        assert_eq!(buy.date, NaiveDate::from_ymd_opt(2024, 3, 10).unwrap());
        assert_eq!(buy.value, Some("3550.00".parse().unwrap()));
        assert_eq!(sell.signed_qty, "-40".parse().unwrap());
        assert_eq!(sell.value, Some("1525.00".parse().unwrap()));
        assert_eq!(
            (div.kind, div.signed_qty),
            (TradeKind::Dividend, Decimal::ZERO)
        );
        assert_eq!(div.value, Some("90.00".parse().unwrap()));
        // The same file again gives the same ids.
        let again = parse(csv.as_bytes(), id).unwrap();
        assert_eq!(out.trades[0].id, again.trades[0].id);

        // Portuguese headers, semicolons, decimal comma, no type: a negative quantity sells.
        let csv = "Data;Ativo;Quantidade;Preço;Total;Corretora\n\
                   10/03/2024;ITSA4;1.000;9,85;9.850,00;Clear\n\
                   11/03/2024;ITSA4;-0,5;10,00;5,00;Clear\n";
        let out = parse(csv.as_bytes(), id).unwrap();
        assert_eq!(out.trades.len(), 2);
        assert_eq!(out.trades[0].quantity, "1000".parse().unwrap());
        assert_eq!(out.trades[0].value, Some("9850.00".parse().unwrap()));
        assert_eq!(out.trades[0].broker, "CLEAR");
        assert_eq!(
            (out.trades[1].kind, out.trades[1].quantity),
            (TradeKind::Sell, "0.5".parse().unwrap())
        );

        assert!(parse(b"name,age\nAna,30\n", id).is_err());
    }

    #[test]
    fn a_row_in_another_currency_goes_to_that_currencys_portfolio() {
        let (home, abroad) = (Uuid::nil(), Uuid::from_u128(1));
        let csv = "date,type,ticker,quantity,price,currency\n\
                   2024-03-10,buy,PETR4,100,35.50,\n\
                   2024-05-20,buy,AAPL,3,190.00,US$\n\
                   2024-06-10,split,NVDA,9,,USD\n\
                   2024-06-11,buy,SAP,1,180.00,EUR\n\
                   2024-06-12,buy,X,1,1.00,dollars\n";
        let out = parse_with(csv.as_bytes(), &|c| match c {
            None => Some(home),
            Some("USD") => Some(abroad),
            Some(_) => None,
        })
        .unwrap();
        let got: Vec<(&str, Uuid)> = out
            .trades
            .iter()
            .map(|t| (t.ticker.as_str(), t.account_id))
            .collect();
        assert_eq!(got, [("PETR4", home), ("AAPL", abroad), ("NVDA", abroad)]);
        assert_eq!(out.skipped, 2);
        assert_eq!(out.trades[2].signed_qty, "9".parse().unwrap());
    }

    #[test]
    fn the_decimal_mark_is_told_by_the_numbers() {
        assert_eq!(decimal_mark(["1,234.56"].into_iter()), '.');
        assert_eq!(decimal_mark(["1.234,56"].into_iter()), ',');
        assert_eq!(decimal_mark(["100", "35.5"].into_iter()), '.');
        assert_eq!(decimal_mark(["1.000", "0.125"].into_iter()), '.');
        assert_eq!(decimal_mark(["1.000", "9,85"].into_iter()), ',');
        assert_eq!(decimal_mark(["1.500", "100"].into_iter()), ',');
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
