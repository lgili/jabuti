//! Reads a real .xlsx (made-up data) the way B3 exports it, dates as text and as Excel dates.

use jabuti_core::b3::TradeKind;
use jabuti_import::b3::{Format, looks_like_xlsx, parse};
use uuid::Uuid;

#[test]
fn reads_an_events_spreadsheet() {
    let bytes = include_bytes!("fixtures/b3-movimentacao.xlsx");
    assert!(looks_like_xlsx(bytes));
    let out = parse(bytes, Uuid::nil()).unwrap();
    assert_eq!(out.format, Format::Events);
    let got: Vec<_> = out
        .trades
        .iter()
        .map(|t| {
            (
                t.date.to_string(),
                t.kind,
                t.ticker.as_str(),
                t.signed_qty.to_string(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ("2025-03-10".into(), TradeKind::Buy, "BOVA11", "10".into()),
            (
                "2025-04-15".into(),
                TradeKind::FiiIncome,
                "HGLG11",
                "0".into()
            ),
            ("2025-04-20".into(), TradeKind::Sell, "BOVA11", "-4".into()),
        ]
    );
    assert_eq!(out.trades[2].value.unwrap().to_string(), "520.00");
}
