//! End-of-day prices of assets listed in the United States, from Tiingo's documented API
//! (`GET /tiingo/daily/{ticker}/prices`), asked with the person's own free key.

use std::collections::BTreeSet;

use chrono::{Days, NaiveDate};
use jabuti_core::AssetClass;
use jabuti_core::b3::Quote;
use rust_decimal::Decimal;
use serde::Deserialize;

use crate::ImportError;

#[derive(Deserialize)]
struct Row {
    date: String,
    close: serde_json::Number,
}

/// The latest close and, for each of `days` (the month-ends the history keeps), the close
/// on that day or within the week before it. Closes are as traded, not adjusted: a split
/// is a row of the person's own trades.
// shortcut: everything is classed as a stock (the prices say nothing about ETFs), map the
// class from Tiingo's metadata if the allocation by class matters abroad.
pub fn prices(
    json: &str,
    code: &str,
    days: &BTreeSet<NaiveDate>,
) -> Result<(Option<Quote>, Vec<Quote>), ImportError> {
    let rows: Vec<Row> = serde_json::from_str(json).map_err(|_| {
        // An error comes as {"detail": "..."}.
        let detail = serde_json::from_str::<serde_json::Value>(json)
            .ok()
            .and_then(|v| v.get("detail")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unexpected answer".into());
        ImportError(format!("Tiingo, {code}: {detail}"))
    })?;
    let mut closes: Vec<(NaiveDate, Decimal)> = rows
        .iter()
        .filter_map(|r| {
            let date = r.date.get(..10)?.parse().ok()?;
            Some((date, r.close.to_string().parse().ok()?))
        })
        .collect();
    closes.sort_by_key(|c| c.0);
    let quote = |date, close| Quote {
        code: code.to_owned(),
        date,
        close,
        class: AssetClass::Stock,
    };
    let history = days
        .iter()
        .filter_map(|&day| {
            let (date, close) = closes[..closes.partition_point(|c| c.0 <= day)].last()?;
            (*date + Days::new(7) >= day).then(|| quote(day, *close))
        })
        .collect();
    Ok((closes.last().map(|&(d, c)| quote(d, c)), history))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closes_become_the_latest_quote_and_the_month_ends_kept() {
        let json = r#"[
            {"date": "2024-04-26T00:00:00.000Z", "close": 169.3, "adjClose": 168.0},
            {"date": "2024-04-29T00:00:00.000Z", "close": 173.5, "adjClose": 172.1},
            {"date": "2024-05-02T00:00:00.000Z", "close": 172.8, "adjClose": 172.3}
        ]"#;
        let day = |s: &str| s.parse::<NaiveDate>().unwrap();
        // April's month-end is a day the exchange was closed; March has no price near it.
        let days = BTreeSet::from([day("2024-03-28"), day("2024-04-30")]);
        let (latest, history) = prices(json, "AAPL", &days).unwrap();
        let latest = latest.unwrap();
        assert_eq!(
            (latest.date, latest.close),
            (day("2024-05-02"), "172.8".parse().unwrap())
        );
        assert_eq!(history.len(), 1);
        assert_eq!(
            (history[0].date, history[0].close),
            (day("2024-04-30"), "173.5".parse().unwrap())
        );

        let e = prices(r#"{"detail": "Invalid token."}"#, "AAPL", &days).unwrap_err();
        assert_eq!(e.0, "Tiingo, AAPL: Invalid token.");
        assert_eq!(prices("[]", "AAPL", &days).unwrap(), (None, Vec::new()));
    }
}
