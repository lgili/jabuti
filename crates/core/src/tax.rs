//! Monthly tax on B3 sales (renda variável), as a Brazilian individual works it out before
//! paying the DARF (code 6015). Rules applied:
//! - Ordinary trades of stocks, ETFs and BDRs: 15% on the month's net gain.
//! - Stocks only: when the month's ordinary stock sales total up to R$ 20,000, their gain
//!   is exempt. A loss in such a month still counts and is carried forward.
//! - Day trades (any of those): 20%. Real-estate funds (FII), ordinary or day trade: 20%,
//!   never exempt.
//! - Losses are carried forward with no time limit, each kind against its own: ordinary
//!   against ordinary, day trade against day trade, FII against FII.
//! - Options: 15% on ordinary trades, never exempt and outside the R$ 20,000 count; 20% on
//!   day trades. Their results share the ordinary and day-trade loss buckets.
//! - Tax the broker withholds ("dedo-duro") comes off what is due: 0.005% of each day's
//!   ordinary sales at a broker, when that is over R$ 1, and 1% of each day's day-trade
//!   gain. What a month doesn't use carries to the next ones of the same year; what is
//!   left in December goes in the yearly return. B3 statements don't show it, so this is
//!   an estimate: the brokerage notes have the real amounts.
//! - A DARF under R$ 10 is not paid: it carries over and is added to the next one.
//! - Due on the last business day of the month after the sale.
//!
//! Left out (the person files these themselves): exercised options (flagged), the
//! withholding on option premiums, futures, forwards, gold, and sales of anything else
//! (fixed income and Treasury are taxed at source).

use std::collections::BTreeMap;

use chrono::{Datelike, Days, Months, NaiveDate, Weekday};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::Serialize;

use crate::AssetClass;
use crate::b3::{Sale, option_series};

pub const DARF_CODE: &str = "6015";
const EXEMPTION: Decimal = Decimal::from_parts(20_000, 0, 0, false, 0);
const MIN_DARF: Decimal = Decimal::from_parts(10, 0, 0, false, 0);
const ORDINARY_RATE: Decimal = Decimal::from_parts(15, 0, 0, false, 2);
const HIGHER_RATE: Decimal = Decimal::from_parts(20, 0, 0, false, 2);
/// Withheld by the broker: 0.005% of ordinary sales, 1% of day-trade gains.
const WITHHELD_SALES: Decimal = Decimal::from_parts(5, 0, 0, false, 5);
const WITHHELD_DAY_TRADE: Decimal = Decimal::from_parts(1, 0, 0, false, 2);
/// At or under R$ 1 the 0.005% isn't withheld.
const MIN_WITHHELD: Decimal = Decimal::ONE;

/// Which rules a ticker's sales follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaxGroup {
    /// Shares and units: ordinary trades can be exempt.
    Stock,
    /// ETFs and BDRs: like stocks, never exempt.
    OtherEquity,
    Fii,
    /// Calls and puts: like ETFs, and no withholding worked out on their premiums.
    Option,
    /// Not taxed through the monthly DARF, or a ticker the exchange data doesn't know.
    Unknown,
}

/// BDR tickers end in 31-35 or 39 (`AAPL34`); the exchange's market code doesn't say so.
pub fn tax_group(ticker: &str, class: AssetClass) -> TaxGroup {
    let b = ticker.as_bytes();
    let bdr = b.len() == 6
        && b[..4].iter().all(u8::is_ascii_uppercase)
        && b[4] == b'3'
        && matches!(b[5], b'1'..=b'5' | b'9');
    match class {
        _ if option_series(ticker).is_some_and(|s| s.exercise) => TaxGroup::Unknown,
        _ if option_series(ticker).is_some() => TaxGroup::Option,
        _ if bdr => TaxGroup::OtherEquity,
        AssetClass::Stock => TaxGroup::Stock,
        AssetClass::Etf => TaxGroup::OtherEquity,
        AssetClass::Reit => TaxGroup::Fii,
        _ => TaxGroup::Unknown,
    }
}

/// Losses still to be offset against future gains (positive amounts).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Losses {
    pub ordinary: Decimal,
    pub day_trade: Decimal,
    pub fii: Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Darf {
    pub amount: Decimal,
    pub due: NaiveDate,
}

/// What the stock exemption still leaves this month.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Room {
    /// Ordinary stock sales so far this month.
    pub sold: Decimal,
    pub limit: Decimal,
    /// What can still be sold with the month staying exempt.
    pub left: Decimal,
}

/// How much more in ordinary stock sales fits under the R$ 20,000 exemption in `today`'s month.
pub fn exemption_room(months: &[TaxMonth], today: NaiveDate) -> Room {
    let sold = months
        .iter()
        .find(|m| (m.year, m.month) == (today.year(), today.month()))
        .map(|m| m.stock_sales)
        .unwrap_or_default();
    Room {
        sold,
        limit: EXEMPTION,
        left: (EXEMPTION - sold).max(Decimal::ZERO),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TaxMonth {
    pub year: i32,
    pub month: u32,
    /// Ordinary stock sales, what the R$ 20,000 exemption looks at.
    pub stock_sales: Decimal,
    pub exempt: bool,
    /// Stock gain left untaxed by the exemption (declared as exempt income).
    pub exempt_gain: Decimal,
    /// Net results before offsetting losses (negative = loss).
    pub ordinary: Decimal,
    pub day_trade: Decimal,
    pub fii: Decimal,
    /// Losses left after this month.
    pub losses: Losses,
    /// Tax on this month's gains.
    pub tax: Decimal,
    /// What the brokers withheld this month (an estimate from the sales).
    pub withheld: Decimal,
    /// Withheld tax taken off this month's tax (this month's and earlier ones').
    pub deducted: Decimal,
    /// Withheld tax still to deduct in the coming months of this year.
    pub credit: Decimal,
    /// What to pay this month, earlier small amounts included; none when under R$ 10.
    pub darf: Option<Darf>,
    /// Tax under R$ 10, carried to the next DARF.
    pub carried: Decimal,
    /// Tickers sold this month that these rules don't cover.
    pub unknown: Vec<String>,
}

/// One row per month with sales, oldest first; losses and small amounts carry across.
pub fn monthly_tax(sales: &[Sale], group_of: impl Fn(&str) -> TaxGroup) -> Vec<TaxMonth> {
    let mut sorted: Vec<&Sale> = sales.iter().collect();
    sorted.sort_by_key(|s| s.date);
    let mut out: Vec<TaxMonth> = Vec::new();
    let mut losses = Losses::default();
    let mut carried = Decimal::ZERO;
    let mut credit = Decimal::ZERO;
    let cents = |d: Decimal| d.round_dp_with_strategy(2, RoundingStrategy::ToZero);
    let mut i = 0;
    while i < sorted.len() {
        let (year, month) = (sorted[i].date.year(), sorted[i].date.month());
        let [mut stock_sales, mut stock, mut other, mut day, mut fii] = [Decimal::ZERO; 5];
        let mut unknown: Vec<String> = Vec::new();
        // (day, broker) -> (ordinary sales, day-trade result): what each note withholds on.
        let mut notes: BTreeMap<(NaiveDate, &str), (Decimal, Decimal)> = BTreeMap::new();
        // Days with a brokerage note: what it says was withheld, in place of the estimate.
        let mut noted: BTreeMap<NaiveDate, Decimal> = BTreeMap::new();
        while i < sorted.len() && (sorted[i].date.year(), sorted[i].date.month()) == (year, month) {
            let s = sorted[i];
            i += 1;
            let group = group_of(&s.ticker);
            if let Some(w) = s.withheld {
                noted.insert(s.date, w);
            }
            let note = notes.entry((s.date, &s.broker)).or_default();
            match group {
                TaxGroup::Unknown => {}
                _ if s.day_trade => note.1 += s.gain(),
                TaxGroup::Option => {}
                _ => note.0 += s.proceeds,
            }
            match group {
                TaxGroup::Unknown => {
                    if !unknown.contains(&s.ticker) {
                        unknown.push(s.ticker.clone());
                    }
                }
                TaxGroup::Fii => fii += s.gain(),
                _ if s.day_trade => day += s.gain(),
                TaxGroup::Stock => {
                    stock_sales += s.proceeds;
                    stock += s.gain();
                }
                TaxGroup::OtherEquity | TaxGroup::Option => other += s.gain(),
            }
        }
        let exempt = stock_sales > Decimal::ZERO && stock_sales <= EXEMPTION;
        let exempt_gain = if exempt {
            stock.max(Decimal::ZERO)
        } else {
            Decimal::ZERO
        };
        let ordinary = other + stock - exempt_gain;
        let taxable = |result: Decimal, loss: &mut Decimal| {
            if result <= Decimal::ZERO {
                *loss -= result;
                return Decimal::ZERO;
            }
            let used = result.min(*loss);
            *loss -= used;
            result - used
        };
        let tax = (taxable(ordinary, &mut losses.ordinary) * ORDINARY_RATE
            + taxable(day, &mut losses.day_trade) * HIGHER_RATE
            + taxable(fii, &mut losses.fii) * HIGHER_RATE)
            .round_dp(2);
        let withheld: Decimal = notes
            .iter()
            .filter(|((date, _), _)| !noted.contains_key(date))
            .map(|(_, &(sales, day))| {
                let on_sales = cents(sales * WITHHELD_SALES);
                let on_sales = if on_sales > MIN_WITHHELD {
                    on_sales
                } else {
                    Decimal::ZERO
                };
                on_sales + cents(day.max(Decimal::ZERO) * WITHHELD_DAY_TRADE)
            })
            .chain(noted.values().copied())
            .sum();
        if out.last().is_some_and(|m| m.year != year) {
            credit = Decimal::ZERO; // last year's leftover went into the yearly return
        }
        credit += withheld;
        let deducted = tax.min(credit);
        credit -= deducted;
        let owed = carried + tax - deducted;
        let (darf, left) = if owed >= MIN_DARF {
            (
                Some(Darf {
                    amount: owed,
                    due: due_date(year, month),
                }),
                Decimal::ZERO,
            )
        } else {
            (None, owed)
        };
        carried = left;
        out.push(TaxMonth {
            year,
            month,
            stock_sales,
            exempt,
            exempt_gain,
            ordinary,
            day_trade: day,
            fii,
            losses,
            tax,
            withheld,
            deducted,
            credit,
            darf,
            carried,
            unknown,
        });
    }
    out
}

/// Last business day of the month after `month`. Bank holidays included (Carnival too), so
/// when in doubt the date is earlier, never late.
pub fn due_date(year: i32, month: u32) -> NaiveDate {
    let first = NaiveDate::from_ymd_opt(year, month, 1).expect("valid month");
    let mut day = first + Months::new(2) - Days::new(1);
    while !business_day(day) {
        day = day - Days::new(1);
    }
    day
}

fn business_day(d: NaiveDate) -> bool {
    if matches!(d.weekday(), Weekday::Sat | Weekday::Sun) {
        return false;
    }
    const FIXED: [(u32, u32); 9] = [
        (1, 1),
        (4, 21),
        (5, 1),
        (9, 7),
        (10, 12),
        (11, 2),
        (11, 15),
        (11, 20),
        (12, 25),
    ];
    if FIXED.contains(&(d.month(), d.day())) {
        return false;
    }
    let easter = easter(d.year());
    // Carnival Monday and Tuesday, Good Friday, Corpus Christi.
    ![-48i64, -47, -2, 60]
        .iter()
        .any(|&off| easter + chrono::Duration::days(off) == d)
}

/// Gregorian Easter Sunday (the anonymous algorithm).
fn easter(y: i32) -> NaiveDate {
    let (a, b, c) = (y % 19, y / 100, y % 100);
    let (d, e) = (b / 4, b % 4);
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let (i, k) = (c / 4, c % 4);
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = (h + l - 7 * m + 114) % 31 + 1;
    NaiveDate::from_ymd_opt(y, month as u32, day as u32).expect("valid Easter")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Decimal {
        s.parse().unwrap()
    }

    fn sale(date: &str, ticker: &str, proceeds: &str, cost: &str, day_trade: bool) -> Sale {
        Sale {
            ticker: ticker.into(),
            date: date.parse().unwrap(),
            quantity: d("1"),
            proceeds: d(proceeds),
            cost: d(cost),
            day_trade,
            broker: "XP".into(),
            withheld: None,
        }
    }

    fn group(t: &str) -> TaxGroup {
        let class = match t {
            "BOVA11" => AssetClass::Etf,
            "HGLG11" => AssetClass::Reit,
            "TESOURO" => AssetClass::Treasury,
            _ => AssetClass::Stock,
        };
        tax_group(t, class)
    }

    fn row(months: &[TaxMonth], y: i32, m: u32) -> &TaxMonth {
        months.iter().find(|r| (r.year, r.month) == (y, m)).unwrap()
    }

    #[test]
    fn the_exemption_leaves_room_for_what_the_month_has_not_sold() {
        let months = monthly_tax(
            &[
                sale("2025-02-10", "PETR4", "19000", "11000", false), // another month
                sale("2025-03-05", "ITSA4", "6000", "5000", false),
                sale("2025-03-06", "BOVA11", "9000", "8000", false), // an ETF: outside the count
                sale("2025-03-07", "VALE3", "1500", "1000", true),   // a day trade: outside too
            ],
            group,
        );
        let room = |day: &str| exemption_room(&months, day.parse().unwrap());
        assert_eq!(
            (room("2025-03-20").sold, room("2025-03-20").left),
            (d("6000"), d("14000"))
        );
        // A month with no sales has the whole limit; one past it has nothing left.
        assert_eq!(room("2025-04-01").left, d("20000"));
        let over = monthly_tax(
            &[sale("2025-03-05", "ITSA4", "26000", "5000", false)],
            group,
        );
        assert_eq!(
            exemption_room(&over, "2025-03-31".parse().unwrap()).left,
            d("0")
        );
    }

    #[test]
    fn exempt_months_skip_gains_but_keep_losses() {
        let months = monthly_tax(
            &[
                sale("2025-01-10", "ITSA4", "15000", "12000", false), // exempt gain
                sale("2025-02-10", "PETR4", "10000", "11000", false), // exempt month, loss
                sale("2025-03-10", "VALE3", "25000", "20000", false), // taxable
            ],
            group,
        );
        let jan = row(&months, 2025, 1);
        assert_eq!(
            (jan.exempt, jan.exempt_gain, jan.tax),
            (true, d("3000"), d("0"))
        );
        let feb = row(&months, 2025, 2);
        assert_eq!((feb.exempt, feb.losses.ordinary), (true, d("1000")));
        let mar = row(&months, 2025, 3);
        // 5000 gain - 1000 carried loss = 4000 x 15%
        assert_eq!(
            (mar.exempt, mar.tax, mar.losses.ordinary),
            (false, d("600"), d("0"))
        );
        // The broker withheld 0.005% of the R$ 25,000 sold that day: it comes off the DARF.
        assert_eq!((mar.withheld, mar.deducted), (d("1.25"), d("1.25")));
        let darf = mar.darf.as_ref().unwrap();
        assert_eq!(
            (darf.amount, darf.due),
            (d("598.75"), "2025-04-30".parse().unwrap())
        );
    }

    #[test]
    fn each_kind_of_loss_offsets_only_its_own_gains() {
        let months = monthly_tax(
            &[
                sale("2025-05-05", "PETR4", "1000", "3000", true), // day trade loss 2000
                sale("2025-05-06", "HGLG11", "9000", "10000", false), // FII loss 1000
                sale("2025-06-05", "BOVA11", "5000", "4000", false), // ETF: never exempt
                sale("2025-06-06", "HGLG11", "3000", "2500", false), // FII gain 500
                sale("2025-06-07", "VALE3", "3000", "1000", true), // day trade gain 2000
            ],
            group,
        );
        let may = row(&months, 2025, 5);
        assert_eq!(
            may.losses,
            Losses {
                ordinary: d("0"),
                day_trade: d("2000"),
                fii: d("1000")
            }
        );
        let jun = row(&months, 2025, 6);
        // ETF 1000 x 15%; FII 500 absorbed by its 1000 loss; day trade 2000 absorbed.
        assert_eq!(jun.tax, d("150"));
        assert_eq!((jun.losses.fii, jun.losses.day_trade), (d("500"), d("0")));
        assert!(!jun.exempt);
    }

    #[test]
    fn withheld_tax_waits_for_tax_to_come_off_until_the_year_ends() {
        let months = monthly_tax(
            &[
                // Exempt month, yet R$ 18,000 + R$ 10,000 at one broker that day: 1.40 withheld.
                sale("2025-01-10", "ITSA4", "18000", "17000", false),
                sale("2025-01-10", "ITSA4", "10000", "9500", false),
                // Under R$ 20,000 in a day: 0.75 isn't withheld. Day trade: 1% of the gain.
                sale("2025-02-10", "BOVA11", "15000", "14000", false),
                sale("2025-02-11", "PETR4", "9000", "8000", true),
                sale("2025-02-12", "PETR4", "500", "900", true), // another day's loss: nothing
                // A new year starts with no credit.
                sale("2025-12-10", "ITSA4", "30000", "31000", false),
                sale("2026-01-10", "BOVA11", "1000", "900", false),
            ],
            group,
        );
        let jan = row(&months, 2025, 1);
        assert!(!jan.exempt); // 28,000 sold
        // 1500 x 15% = 225, less the 1.40 withheld.
        assert_eq!(
            (jan.tax, jan.withheld, jan.credit),
            (d("225"), d("1.40"), d("0"))
        );
        assert_eq!(jan.darf.as_ref().unwrap().amount, d("223.60"));
        let feb = row(&months, 2025, 2);
        // ETF 1000 x 15% + day trades (1000 - 400) x 20% = 270; withheld 1% of 1000.
        assert_eq!(
            (feb.tax, feb.withheld, feb.deducted),
            (d("270"), d("10.00"), d("10.00"))
        );
        let dec = row(&months, 2025, 12);
        assert_eq!(
            (dec.tax, dec.withheld, dec.credit),
            (d("0"), d("1.50"), d("1.50"))
        );
        let next = row(&months, 2026, 1);
        assert_eq!((next.deducted, next.credit), (d("0"), d("0")));
    }

    #[test]
    fn a_brokerage_note_replaces_the_estimate_of_what_was_withheld() {
        // 40,000 sold: the estimate would be 2.00; the day's notes say 3.50.
        let mut sales = vec![
            sale("2025-03-10", "BOVA11", "30000", "20000", false),
            sale("2025-03-10", "BOVA11", "10000", "9000", false),
            sale("2025-03-12", "BOVA11", "30000", "29000", false), // no note: estimated, 1.50
        ];
        assert_eq!(monthly_tax(&sales, group)[0].withheld, d("3.50"));
        sales[0].withheld = Some(d("3.50"));
        sales[1].withheld = Some(d("3.50"));
        let months = monthly_tax(&sales, group);
        assert_eq!(months[0].withheld, d("5.00"));
        assert_eq!(months[0].darf.as_ref().unwrap().amount, d("1795.00")); // 12,000 x 15% - 5
    }

    #[test]
    fn options_pay_like_etfs_and_stay_out_of_the_exemption() {
        assert_eq!(tax_group("PETRA330", AssetClass::Other), TaxGroup::Option);
        assert_eq!(tax_group("PETRA330E", AssetClass::Other), TaxGroup::Unknown);
        let months = monthly_tax(
            &[
                sale("2025-03-10", "ITSA4", "5000", "4000", false), // exempt: 5,000 of stock
                sale("2025-03-11", "PETRC330", "30000", "29000", false),
                sale("2025-03-12", "VALEO70", "400", "100", true),
                sale("2025-03-21", "PETRC330E", "0", "0", false),
            ],
            group,
        );
        let mar = row(&months, 2025, 3);
        assert_eq!((mar.exempt, mar.stock_sales), (true, d("5000")));
        // 1000 x 15% + 300 x 20%; only the day trade has withholding worked out (1%).
        assert_eq!((mar.tax, mar.withheld), (d("210"), d("3.00")));
        assert_eq!(mar.unknown, ["PETRC330E"]);
    }

    #[test]
    fn small_tax_waits_for_ten_reais() {
        let months = monthly_tax(
            &[
                sale("2025-07-10", "BOVA11", "1050", "1000", false), // 7.50
                sale("2025-08-10", "BOVA11", "1040", "1000", false), // 6.00
                sale("2025-09-10", "TESOURO", "1100", "1000", false), // not covered
            ],
            group,
        );
        let jul = row(&months, 2025, 7);
        assert_eq!((jul.darf.clone(), jul.carried), (None, d("7.50")));
        let aug = row(&months, 2025, 8);
        assert_eq!(aug.darf.as_ref().unwrap().amount, d("13.50"));
        assert_eq!(aug.carried, d("0"));
        assert_eq!(row(&months, 2025, 9).unknown, ["TESOURO"]);
    }

    #[test]
    fn bdrs_are_never_exempt_and_day_trade_sales_skip_the_limit() {
        assert_eq!(
            tax_group("AAPL34", AssetClass::Stock),
            TaxGroup::OtherEquity
        );
        assert_eq!(tax_group("TAEE11", AssetClass::Stock), TaxGroup::Stock);
        let months = monthly_tax(
            &[
                sale("2025-10-01", "ITSA4", "5000", "4000", false),
                // A big day trade doesn't push ordinary stock sales past R$ 20,000.
                sale("2025-10-02", "PETR4", "50000", "49000", true),
            ],
            group,
        );
        let oct = row(&months, 2025, 10);
        assert_eq!(
            (oct.exempt, oct.stock_sales, oct.tax),
            (true, d("5000"), d("200"))
        );
    }

    #[test]
    fn due_dates_skip_weekends_and_holidays() {
        // March 2024: the 29th was Good Friday.
        assert_eq!(due_date(2024, 2), "2024-03-28".parse().unwrap());
        // February 2028 ends on Carnival Monday and Tuesday.
        assert_eq!(due_date(2028, 1), "2028-02-25".parse().unwrap());
        // November 2025 ends on a Sunday.
        assert_eq!(due_date(2025, 10), "2025-11-28".parse().unwrap());
        assert_eq!(easter(2025), "2025-04-20".parse().unwrap());
    }
}
