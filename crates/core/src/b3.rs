//! B3 (the Brazilian exchange) statements: trades, corporate events and income turned
//! into positions at weighted average cost, realized sales and a tax-year summary.
//!
//! Rules (validated on real statements in quantfolio, where this was first written):
//! - Position = buys - sells + corporate events. Transfers between brokers and income
//!   never change the total quantity.
//! - Weighted average cost, the Brazilian rule (not FIFO): buys raise the average, sells
//!   realize a gain against it and leave it unchanged.
//! - A subscription *right* is not a share; it only becomes one when exercised, which the
//!   statement shows separately.
//! - Selling more than the history holds means the history is incomplete: flagged as
//!   `oversold`, never turned into an invented gain at zero cost.
//! - Buying and selling the same ticker on the same day at the same broker is a day trade:
//!   the matched shares are priced against that day's purchases and leave the average
//!   cost of the position alone. Only the excess on either side is an ordinary trade.
//! - Options (`PETRA330`) can be sold before they're bought (written): the position goes
//!   negative, and buying it back realizes the premium. One still open after its expiry
//!   expired worthless: the holder loses the premium, the writer keeps it. An exercise
//!   (`PETRA330E`) takes the options out with no gain: the premium belongs in the share's
//!   price, and the shares themselves aren't in the trade statement, so that is flagged
//!   for the person to adjust.

use std::collections::BTreeMap;
use std::str::FromStr;

use chrono::{Datelike, Weekday};
use rust_decimal::Decimal;
use rust_decimal::prelude::Signed;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::tax::{Losses, TaxMonth, monthly_tax, tax_group};
use crate::{AssetClass, NaiveDate, stable_id};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TradeKind {
    Buy,
    Sell,
    /// Stock dividend (tax-exempt for individuals).
    Dividend,
    /// Interest on equity (15% withheld at source).
    Jcp,
    /// Real-estate fund income (exempt, with conditions).
    FiiIncome,
    /// Refunds and income the statement doesn't classify.
    OtherIncome,
    /// Between brokers or settlement: the total quantity stays the same.
    Transfer,
    Bonus,
    Fraction,
    Split,
    ReverseSplit,
    Subscription,
    Other,
    /// Income tax a brokerage note says was withheld that day (`value`). Worked out from
    /// the notes, never stored as a trade.
    Withheld,
}

impl TradeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Buy => "buy",
            Self::Sell => "sell",
            Self::Dividend => "dividend",
            Self::Jcp => "jcp",
            Self::FiiIncome => "fii_income",
            Self::OtherIncome => "other_income",
            Self::Transfer => "transfer",
            Self::Bonus => "bonus",
            Self::Fraction => "fraction",
            Self::Split => "split",
            Self::ReverseSplit => "reverse_split",
            Self::Subscription => "subscription",
            Self::Other => "other",
            Self::Withheld => "withheld",
        }
    }

    pub fn is_income(self) -> bool {
        matches!(
            self,
            Self::Dividend | Self::Jcp | Self::FiiIncome | Self::OtherIncome
        )
    }

    /// Events that change how many shares someone holds.
    pub fn changes_quantity(self) -> bool {
        matches!(
            self,
            Self::Buy
                | Self::Sell
                | Self::Bonus
                | Self::Fraction
                | Self::Split
                | Self::ReverseSplit
        )
    }
}

impl FromStr for TradeKind {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "buy" => Self::Buy,
            "sell" => Self::Sell,
            "dividend" => Self::Dividend,
            "jcp" => Self::Jcp,
            "fii_income" => Self::FiiIncome,
            "other_income" => Self::OtherIncome,
            "transfer" => Self::Transfer,
            "bonus" => Self::Bonus,
            "fraction" => Self::Fraction,
            "split" => Self::Split,
            "reverse_split" => Self::ReverseSplit,
            "subscription" => Self::Subscription,
            "other" => Self::Other,
            "withheld" => Self::Withheld,
            _ => return Err(format!("unknown trade kind {s:?}")),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trade {
    pub id: Uuid,
    /// The investment account these positions belong to.
    pub account_id: Uuid,
    pub date: NaiveDate,
    pub kind: TradeKind,
    /// Normalized: no fractional "F", subscription receipts mapped to the fund.
    pub ticker: String,
    pub broker: String,
    /// As printed on the statement (never negative).
    pub quantity: Decimal,
    /// Change in quantity: 0 for income, transfers and subscription rights.
    pub signed_qty: Decimal,
    pub price: Option<Decimal>,
    pub value: Option<Decimal>,
}

/// Fractional market (`CURY3F` -> `CURY3`) and subscription receipts (`GARE12` -> `GARE11`).
pub fn normalize_ticker(raw: &str) -> String {
    let mut t = raw.trim().to_uppercase();
    let chars: Vec<char> = t.chars().collect();
    if chars.len() > 2 && chars[chars.len() - 1] == 'F' && chars[chars.len() - 2].is_ascii_digit() {
        t.pop();
    }
    let b = t.as_bytes();
    if b.len() == 6
        && b[..4].iter().all(u8::is_ascii_uppercase)
        && b[4] == b'1'
        && (b[5] == b'2' || b[5] == b'3')
    {
        t = format!("{}11", &t[..4]);
    }
    t
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Position {
    pub ticker: String,
    pub quantity: Decimal,
    /// Cost of the shares still held (quantity x average price).
    pub cost: Decimal,
    /// Gain (or loss, negative) realized by sales so far.
    pub realized: Decimal,
    /// Shares sold with no recorded purchase: the history is missing something.
    pub oversold: Decimal,
}

impl Position {
    pub fn average_price(&self) -> Option<Decimal> {
        (self.quantity > Decimal::ZERO).then(|| (self.cost / self.quantity).round_dp(6))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Sale {
    pub ticker: String,
    pub date: NaiveDate,
    pub quantity: Decimal,
    pub proceeds: Decimal,
    /// Average cost of the shares sold (the same day's purchase price for a day trade).
    pub cost: Decimal,
    pub day_trade: bool,
    /// Where it was sold: brokers withhold tax on each day's sales.
    pub broker: String,
    /// What the day's brokerage notes say was withheld (the day's total, the same on each
    /// of its sales). `None`: no note for the day, so the tax withheld is estimated.
    pub withheld: Option<Decimal>,
}

impl Sale {
    pub fn gain(&self) -> Decimal {
        self.proceeds - self.cost
    }
}

fn amount(t: &Trade, qty: Decimal) -> Decimal {
    match t.value {
        Some(v) => v.abs(),
        None => t.price.unwrap_or_default() * qty,
    }
}

/// Takes each day trade out of `trades`: per day, ticker and broker, the shares both
/// bought and sold. Returns its sales and the trades left over, where a partly matched
/// side keeps only its excess (at its own average price that day).
fn split_day_trades(trades: Vec<&Trade>) -> (Vec<Sale>, Vec<Trade>) {
    type Side = (Decimal, Decimal, Option<Trade>); // quantity, amount, first trade
    let mut days: BTreeMap<(NaiveDate, &str, &str), (Side, Side)> = BTreeMap::new();
    let mut rest = Vec::new();
    for t in trades {
        if !matches!(t.kind, TradeKind::Buy | TradeKind::Sell) {
            rest.push(t.clone());
            continue;
        }
        let (buys, sells) = days.entry((t.date, &t.ticker, &t.broker)).or_default();
        let side = if t.signed_qty > Decimal::ZERO {
            buys
        } else {
            sells
        };
        let qty = t.signed_qty.abs();
        side.0 += qty;
        side.1 += amount(t, qty);
        side.2.get_or_insert_with(|| t.clone());
    }
    let mut sales = Vec::new();
    for ((date, ticker, broker), (buys, sells)) in days {
        let matched = buys.0.min(sells.0);
        let (proceeds, cost) = if matched.is_zero() {
            (Decimal::ZERO, Decimal::ZERO)
        } else {
            (sells.1 * matched / sells.0, buys.1 * matched / buys.0)
        };
        if !matched.is_zero() {
            sales.push(Sale {
                ticker: ticker.to_owned(),
                date,
                quantity: matched,
                proceeds: proceeds.round_dp(2),
                cost: cost.round_dp(2),
                day_trade: true,
                broker: broker.to_owned(),
                withheld: None,
            });
        }
        for ((qty, amt, first), (used, sign)) in [(buys, (cost, 1)), (sells, (proceeds, -1))] {
            let (Some(mut t), left) = (first, qty - matched) else {
                continue;
            };
            if left.is_zero() {
                continue;
            }
            t.quantity = left;
            t.signed_qty = left * Decimal::from(sign);
            t.value = Some(amt - used);
            t.price = Some(((amt - used) / left).round_dp(6));
            rest.push(t);
        }
    }
    (sales, rest)
}

/// What an option's ticker says: `PETRA330` is a January call, `VALEM70W2` a put that
/// expires on January's 2nd Friday, `PETRA330E` the exercise of the first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OptionSeries {
    /// Expiry month: calls are lettered A-L, puts M-X.
    pub month: u32,
    /// Weekly series: which Friday of the month.
    pub week: Option<u8>,
    pub exercise: bool,
}

/// `None` for anything that isn't an option: shares, units, funds and BDRs have a digit
/// where an option has its series letter.
pub fn option_series(ticker: &str) -> Option<OptionSeries> {
    let b = ticker.as_bytes();
    let root = b.get(..4)?;
    let letter = *b.get(4)?;
    if !root
        .iter()
        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        || !(b'A'..=b'X').contains(&letter)
    {
        return None;
    }
    let mut rest = &b[5..];
    let exercise = rest.last() == Some(&b'E');
    if exercise {
        rest = &rest[..rest.len() - 1];
    }
    let week = match rest {
        [strike @ .., b'W', n @ b'1'..=b'5'] => {
            rest = strike;
            Some(n - b'0')
        }
        _ => None,
    };
    (!rest.is_empty() && rest.iter().all(u8::is_ascii_digit)).then_some(OptionSeries {
        month: u32::from((letter - b'A') % 12) + 1,
        week,
        exercise,
    })
}

/// When a series last traded on `last` expires: the 3rd Friday of its month (or its own
/// Friday, for a weekly one), in the first year that puts it on or after `last`.
/// shortcut: a series more than a year from expiry is taken for the nearest one, read the
/// statement's "Prazo/Vencimento" column if long-dated options turn up. (Before 2021 expiry
/// was the 3rd Monday: same month, which is all the monthly tax looks at.)
pub fn option_expiry(series: OptionSeries, last: NaiveDate) -> NaiveDate {
    let friday = |year| {
        let nth = |n| NaiveDate::from_weekday_of_month_opt(year, series.month, Weekday::Fri, n);
        nth(series.week.unwrap_or(3)).or(nth(4))
    };
    friday(last.year())
        .filter(|d| *d >= last)
        .or(friday(last.year() + 1))
        .unwrap_or(last)
}

/// A closing trade at zero for every option still open after its expiry (before `today`):
/// it expired worthless. Exercised options are out already. Add these to the trades
/// before working anything out; the storage does when it lists them.
pub fn option_expiries(trades: &[Trade], today: NaiveDate) -> Vec<Trade> {
    let mut sorted: Vec<&Trade> = trades
        .iter()
        .filter(|t| matches!(t.kind, TradeKind::Buy | TradeKind::Sell))
        .collect();
    sorted.sort_by_key(|t| t.date);
    // (account, series) -> (what's open, its last trade)
    let mut open: BTreeMap<(Uuid, &str), (Decimal, NaiveDate, OptionSeries)> = BTreeMap::new();
    for t in sorted {
        let Some(series) = option_series(&t.ticker) else {
            continue;
        };
        let ticker = t.ticker.strip_suffix('E').filter(|_| series.exercise);
        let (qty, last, _) = open
            .entry((t.account_id, ticker.unwrap_or(&t.ticker)))
            .or_insert((Decimal::ZERO, t.date, series));
        if series.exercise {
            *qty -= qty.signum() * t.quantity.min(qty.abs());
        } else {
            *qty += t.signed_qty;
            *last = t.date;
        }
    }
    open.into_iter()
        .filter(|(_, (qty, ..))| !qty.is_zero())
        .filter_map(|((account_id, ticker), (qty, last, series))| {
            let date = option_expiry(series, last);
            (date < today).then(|| Trade {
                id: stable_id(&format!("b3:expiry:{account_id}:{ticker}:{date}")),
                account_id,
                date,
                kind: if qty > Decimal::ZERO {
                    TradeKind::Sell
                } else {
                    TradeKind::Buy
                },
                ticker: ticker.to_owned(),
                broker: String::new(),
                quantity: qty.abs(),
                signed_qty: -qty,
                price: Some(Decimal::ZERO),
                value: Some(Decimal::ZERO),
            })
        })
        .collect()
}

/// One option trade against a position that may be short: its cost is signed like its
/// quantity, so `cost / quantity` is always the average premium.
fn trade_option(
    book: &mut BTreeMap<String, Position>,
    sales: &mut Vec<Sale>,
    t: &Trade,
    series: OptionSeries,
) {
    let ticker = t.ticker.strip_suffix('E').filter(|_| series.exercise);
    let p = position(book, ticker.unwrap_or(&t.ticker));
    let qty = t.signed_qty.abs();
    let against = series.exercise || p.quantity.signum() == -t.signed_qty.signum();
    let closing = if against {
        qty.min(p.quantity.abs())
    } else {
        Decimal::ZERO
    };
    if !closing.is_zero() || series.exercise {
        let side = p.quantity.signum();
        let premium = if closing.is_zero() {
            Decimal::ZERO
        } else {
            p.cost * closing / p.quantity
        };
        // An exercise realizes nothing here; it is listed so the month gets flagged.
        let traded = if series.exercise {
            premium
        } else {
            amount(t, qty) * closing / qty
        };
        let (proceeds, cost) = if side < Decimal::ZERO {
            (premium, traded)
        } else {
            (traded, premium)
        };
        p.realized += proceeds - cost;
        p.quantity -= side * closing;
        p.cost = if p.quantity.is_zero() {
            Decimal::ZERO
        } else {
            p.cost - side * premium
        };
        sales.push(Sale {
            ticker: t.ticker.clone(),
            date: t.date,
            quantity: closing,
            proceeds: proceeds.round_dp(2),
            cost: cost.round_dp(2),
            day_trade: false,
            broker: t.broker.clone(),
            withheld: None,
        });
    }
    let opening = qty - closing;
    if !series.exercise && !opening.is_zero() {
        let side = t.signed_qty.signum();
        p.quantity += side * opening;
        p.cost += side * amount(t, qty) * opening / qty;
    }
}

fn position<'a>(book: &'a mut BTreeMap<String, Position>, ticker: &str) -> &'a mut Position {
    book.entry(ticker.to_owned()).or_insert_with(|| Position {
        ticker: ticker.to_owned(),
        quantity: Decimal::ZERO,
        cost: Decimal::ZERO,
        realized: Decimal::ZERO,
        oversold: Decimal::ZERO,
    })
}

/// One brokerage note: what a trading day cost in fees and had withheld in income tax,
/// which B3's statements don't say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokerNote {
    pub account_id: Uuid,
    pub date: NaiveDate,
    pub fees: Decimal,
    pub withheld: Decimal,
    /// The note's net amount: tells two notes of one day apart.
    pub net: Decimal,
}

impl BrokerNote {
    pub fn id(&self) -> Uuid {
        stable_id(&format!(
            "b3:note:{}:{}:{}",
            self.account_id, self.date, self.net
        ))
    }
}

/// Folds brokerage notes into the trades of their day: the fees go into what a purchase
/// cost and come off what a sale brought, split by each trade's value, and the tax
/// withheld becomes one `Withheld` entry, which replaces the estimate for that day.
/// shortcut: a day's notes are spread over all of that day's trades, so a day traded at two
/// brokers needs both notes; match notes to brokers if that turns out to be common.
pub fn apply_notes(trades: &mut Vec<Trade>, notes: &[BrokerNote]) {
    let mut days: BTreeMap<(Uuid, NaiveDate), (Decimal, Decimal)> = BTreeMap::new();
    for n in notes {
        let day = days.entry((n.account_id, n.date)).or_default();
        day.0 += n.fees;
        day.1 += n.withheld;
    }
    for ((account_id, date), (fees, withheld)) in days {
        let traded = |t: &Trade| {
            t.account_id == account_id
                && t.date == date
                && matches!(t.kind, TradeKind::Buy | TradeKind::Sell)
        };
        let total: Decimal = trades
            .iter()
            .filter(|t| traded(t))
            .filter_map(|t| t.value)
            .map(|v| v.abs())
            .sum();
        if total.is_zero() {
            continue; // the statement with this day's trades isn't here yet
        }
        let mut left = fees;
        let mut biggest: Option<&mut Trade> = None;
        for t in trades.iter_mut().filter(|t| traded(t)) {
            let Some(value) = t.value.map(|v| v.abs()).filter(|v| !v.is_zero()) else {
                continue;
            };
            let share = (fees * value / total).round_dp(2);
            left -= share;
            t.value = Some(with_fee(t.kind, value, share));
            if biggest
                .as_ref()
                .is_none_or(|b| value > b.value.unwrap_or_default())
            {
                biggest = Some(t);
            }
        }
        // The cents rounding left over go to the day's largest trade.
        if let Some(t) = biggest
            && let Some(value) = t.value
        {
            t.value = Some(with_fee(t.kind, value, left));
        }
        trades.push(Trade {
            id: stable_id(&format!("b3:withheld:{account_id}:{date}")),
            account_id,
            date,
            kind: TradeKind::Withheld,
            ticker: String::new(),
            broker: String::new(),
            quantity: Decimal::ZERO,
            signed_qty: Decimal::ZERO,
            price: None,
            value: Some(withheld),
        });
    }
}

fn with_fee(kind: TradeKind, value: Decimal, fee: Decimal) -> Decimal {
    match kind {
        TradeKind::Buy => value + fee,
        _ => (value - fee).max(Decimal::ZERO),
    }
}

/// Every ticker's position (sold-out ones included, for their realized gain) and every
/// sale, day trades included. On the same day, acquisitions count before sales.
pub fn ledger(trades: &[Trade]) -> (Vec<Position>, Vec<Sale>) {
    let (day_trades, mut sorted) = split_day_trades(
        trades
            .iter()
            .filter(|t| !t.signed_qty.is_zero() && t.kind != TradeKind::Subscription)
            .collect(),
    );
    sorted.sort_by_key(|t| (t.date, t.signed_qty < Decimal::ZERO));
    let mut book: BTreeMap<String, Position> = BTreeMap::new();
    for s in &day_trades {
        position(&mut book, &s.ticker).realized += s.gain();
    }
    let mut sales = day_trades;
    for t in &sorted {
        if let (Some(series), TradeKind::Buy | TradeKind::Sell) = (option_series(&t.ticker), t.kind)
        {
            trade_option(&mut book, &mut sales, t, series);
            continue;
        }
        let p = position(&mut book, &t.ticker);
        if matches!(t.kind, TradeKind::Split | TradeKind::ReverseSplit) {
            p.quantity += t.signed_qty; // same total cost, so the average rescales
            continue;
        }
        if t.signed_qty > Decimal::ZERO {
            p.quantity += t.signed_qty;
            p.cost += amount(t, t.signed_qty);
            continue;
        }
        let sold = -t.signed_qty;
        let sellable = sold.min(p.quantity.max(Decimal::ZERO));
        p.oversold += sold - sellable;
        if sellable.is_zero() {
            continue;
        }
        let proceeds = amount(t, sold) * sellable / sold;
        let cost = p.cost * sellable / p.quantity;
        p.realized += proceeds - cost;
        p.quantity -= sellable;
        p.cost = if p.quantity.is_zero() {
            Decimal::ZERO
        } else {
            p.cost - cost
        };
        sales.push(Sale {
            ticker: t.ticker.clone(),
            date: t.date,
            quantity: sellable,
            proceeds: proceeds.round_dp(2),
            cost: cost.round_dp(2),
            day_trade: false,
            broker: t.broker.clone(),
            withheld: None,
        });
    }
    let mut withheld: BTreeMap<NaiveDate, Decimal> = BTreeMap::new();
    for t in trades.iter().filter(|t| t.kind == TradeKind::Withheld) {
        *withheld.entry(t.date).or_default() += t.value.unwrap_or_default();
    }
    for s in &mut sales {
        s.withheld = withheld.get(&s.date).copied();
    }
    sales.sort_by_key(|s| s.date);
    let positions = book
        .into_values()
        .map(|p| Position {
            cost: p.cost.round_dp(2),
            realized: p.realized.round_dp(2),
            ..p
        })
        .collect();
    (positions, sales)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct YearEndHolding {
    pub ticker: String,
    pub class: AssetClass,
    pub quantity: Decimal,
    /// What the tax return asks for: the cost, not the market value.
    pub cost: Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IncomeLine {
    pub ticker: String,
    pub kind: TradeKind,
    pub total: Decimal,
}

/// The numbers a Brazilian income tax return needs for one year, and each month's tax on
/// sales (see [`crate::tax`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TaxYear {
    pub year: i32,
    pub holdings: Vec<YearEndHolding>,
    pub income: Vec<IncomeLine>,
    /// Months of this year with sales.
    pub months: Vec<TaxMonth>,
    /// Losses carried in from earlier years.
    pub losses_before: Losses,
    /// Tax under R$ 10 carried in from earlier years.
    pub carried_before: Decimal,
}

pub fn tax_year(trades: &[Trade], year: i32, class_of: impl Fn(&str) -> AssetClass) -> TaxYear {
    let until: Vec<Trade> = trades
        .iter()
        .filter(|t| t.date.year() <= year)
        .cloned()
        .collect();
    let (positions, sales) = ledger(&until);
    let holdings = positions
        .into_iter()
        .filter(|p| p.quantity > Decimal::ZERO)
        .map(|p| YearEndHolding {
            class: class_of(&p.ticker),
            ticker: p.ticker,
            quantity: p.quantity,
            cost: p.cost,
        })
        .collect();

    let mut income: BTreeMap<(String, TradeKind), Decimal> = BTreeMap::new();
    for t in until
        .iter()
        .filter(|t| t.date.year() == year && t.kind.is_income())
    {
        if let Some(v) = t.value {
            *income.entry((t.ticker.clone(), t.kind)).or_default() += v;
        }
    }

    let (before, months): (Vec<TaxMonth>, Vec<TaxMonth>) =
        monthly_tax(&sales, |t| tax_group(t, class_of(t)))
            .into_iter()
            .partition(|m| m.year < year);
    let last = before.last();

    TaxYear {
        year,
        holdings,
        income: income
            .into_iter()
            .map(|((ticker, kind), total)| IncomeLine {
                ticker,
                kind,
                total,
            })
            .collect(),
        losses_before: last.map(|m| m.losses).unwrap_or_default(),
        carried_before: last.map_or(Decimal::ZERO, |m| m.carried),
        months,
    }
}

/// Income received per month (`(year, month)` -> total), oldest first.
pub fn monthly_income(trades: &[Trade]) -> Vec<((i32, u32), Decimal)> {
    let mut out: BTreeMap<(i32, u32), Decimal> = BTreeMap::new();
    for t in trades.iter().filter(|t| t.kind.is_income()) {
        if let Some(v) = t.value {
            *out.entry((t.date.year(), t.date.month())).or_default() += v;
        }
    }
    out.into_iter().collect()
}

/// Money into the portfolio (+, a purchase) or out of it (-, a sale's proceeds or income
/// paid), for return calculations. Corporate events move no money.
pub fn cash_flow(t: &Trade) -> Option<Decimal> {
    match t.kind {
        TradeKind::Buy => Some(amount(t, t.quantity)),
        TradeKind::Sell => Some(-amount(t, t.quantity)),
        k if k.is_income() => t.value.map(|v| -v.abs()),
        _ => None,
    }
}

/// Return between two valuations, net of the money put in or taken out (modified Dietz:
/// each flow weighs by how long it was invested). Income paid out counts as return.
/// `None` when nothing was invested during the period.
pub fn period_return(
    (start, v0): (NaiveDate, Decimal),
    (end, v1): (NaiveDate, Decimal),
    flows: &[(NaiveDate, Decimal)],
) -> Option<Decimal> {
    let days = Decimal::from((end - start).num_days());
    if days <= Decimal::ZERO {
        return None;
    }
    let net: Decimal = flows.iter().map(|(_, f)| *f).sum();
    let invested: Decimal = v0
        + flows
            .iter()
            .map(|(d, f)| *f * Decimal::from((end - *d).num_days()) / days)
            .sum::<Decimal>();
    (invested > Decimal::ZERO).then(|| ((v1 - v0 - net) / invested).round_dp(8))
}

/// A closing price from the exchange's daily file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quote {
    pub code: String,
    pub date: NaiveDate,
    pub close: Decimal,
    /// From the exchange's own classification (stock, real-estate fund, ETF...).
    pub class: AssetClass,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Decimal {
        s.parse().unwrap()
    }

    fn t(date: &str, kind: TradeKind, ticker: &str, qty: &str, value: Option<&str>) -> Trade {
        let q = d(qty);
        let signed = match kind {
            TradeKind::Sell | TradeKind::ReverseSplit => -q,
            k if k.changes_quantity() => q,
            _ => Decimal::ZERO,
        };
        Trade {
            id: crate::new_id(),
            account_id: Uuid::nil(),
            date: date.parse().unwrap(),
            kind,
            ticker: ticker.into(),
            broker: "X".into(),
            quantity: q,
            signed_qty: signed,
            price: None,
            value: value.map(d),
        }
    }

    #[test]
    fn returns_ignore_contributions_and_count_income() {
        let day = |s: &str| -> NaiveDate { s.parse().unwrap() };
        let (a, b) = (day("2025-01-31"), day("2025-03-02"));
        // Prices up 10%, nothing else.
        assert_eq!(
            period_return((a, d("100")), (b, d("110")), &[]),
            Some(d("0.1"))
        );
        // A purchase of 100 halfway through is not a gain: only the 10 above it is.
        let mid = day("2025-02-15");
        let r = period_return((a, d("100")), (b, d("210")), &[(mid, d("100"))]).unwrap();
        assert_eq!(r.round_dp(4), d("0.0667"));
        // Income paid out on the last day is return even though the value stayed flat.
        assert_eq!(
            period_return((a, d("100")), (b, d("100")), &[(b, d("-5"))]),
            Some(d("0.05"))
        );
        // Nothing invested yet.
        assert_eq!(
            period_return((a, Decimal::ZERO), (b, Decimal::ZERO), &[]),
            None
        );
        let buy = t("2025-02-15", TradeKind::Buy, "X", "10", Some("100"));
        let jcp = t("2025-02-16", TradeKind::Jcp, "X", "0", Some("4"));
        let split = t("2025-02-17", TradeKind::Split, "X", "10", None);
        assert_eq!(
            (cash_flow(&buy), cash_flow(&jcp), cash_flow(&split)),
            (Some(d("100")), Some(d("-4")), None)
        );
    }

    #[test]
    fn a_brokerage_note_puts_its_fees_in_the_cost_and_says_what_was_withheld() {
        let account = crate::new_id();
        let d = |m, day| NaiveDate::from_ymd_opt(2025, m, day).unwrap();
        let trade = |date, kind, ticker: &str, qty: i64, value: i64| Trade {
            id: crate::new_id(),
            account_id: account,
            date,
            kind,
            ticker: ticker.into(),
            broker: "XP".into(),
            quantity: Decimal::from(qty),
            signed_qty: Decimal::from(if kind == TradeKind::Sell { -qty } else { qty }),
            price: None,
            value: Some(Decimal::from(value)),
        };
        let note = |date, fees: &str, withheld: &str| BrokerNote {
            account_id: account,
            date,
            fees: fees.parse().unwrap(),
            withheld: withheld.parse().unwrap(),
            net: Decimal::ZERO,
        };
        let mut trades = vec![
            trade(d(1, 10), TradeKind::Buy, "BOVA11", 100, 10_000),
            trade(d(1, 10), TradeKind::Buy, "ITSA4", 500, 5_000),
            trade(d(3, 10), TradeKind::Sell, "BOVA11", 100, 40_000),
        ];
        let notes = [
            note(d(1, 10), "4.00", "0"),
            note(d(3, 10), "12.00", "2.00"),
            note(d(5, 5), "9.00", "0"), // no trades that day: waits for its statement
        ];
        apply_notes(&mut trades, &notes);
        let (positions, sales) = ledger(&trades);
        // 4.00 split 2:1 between the two purchases; 12.00 off what the sale brought.
        let itsa = positions.iter().find(|p| p.ticker == "ITSA4").unwrap();
        assert_eq!(itsa.cost, "5001.33".parse().unwrap());
        assert_eq!(sales.len(), 1);
        assert_eq!(
            (sales[0].cost, sales[0].proceeds, sales[0].withheld),
            (
                "10002.67".parse().unwrap(),
                "39988".parse().unwrap(),
                Some("2.00".parse().unwrap())
            )
        );
        assert!(positions.iter().all(|p| !p.ticker.is_empty()));
    }

    #[test]
    fn option_tickers_say_their_month_and_shares_are_not_options() {
        for ticker in [
            "PETR4", "BOVA11", "AAPL34", "M1TA34", "TAEE11", "PETRA", "PETRZ30",
        ] {
            assert_eq!(option_series(ticker), None, "{ticker}");
        }
        let series = |month, week, exercise| {
            Some(OptionSeries {
                month,
                week,
                exercise,
            })
        };
        assert_eq!(option_series("B3SAA135"), series(1, None, false));
        assert_eq!(option_series("VALEO70W2"), series(3, Some(2), false)); // a March put
        assert_eq!(option_series("PETRL330E"), series(12, None, true));
        let day = |s: &str| -> NaiveDate { s.parse().unwrap() };
        let expiry = |ticker, last| option_expiry(option_series(ticker).unwrap(), day(last));
        assert_eq!(expiry("PETRC330", "2025-02-10"), day("2025-03-21")); // 3rd Friday
        assert_eq!(expiry("VALEO70W2", "2025-03-03"), day("2025-03-14"));
        assert_eq!(expiry("PETRA330", "2025-12-10"), day("2026-01-16")); // next January
    }

    #[test]
    fn written_options_realize_the_premium_when_bought_back_or_expired() {
        use TradeKind::*;
        let trades = vec![
            t("2025-02-10", Sell, "PETRC330", "100", Some("200")), // written at 2.00
            t("2025-02-20", Buy, "PETRC330", "40", Some("20")),    // 40 bought back at 0.50
        ];
        let day = |s: &str| -> NaiveDate { s.parse().unwrap() };
        // Still March: the other 60 may yet be traded.
        assert!(option_expiries(&trades, day("2025-03-21")).is_empty());
        let (positions, sales) = ledger(&trades);
        assert_eq!(
            (positions[0].quantity, positions[0].cost),
            (d("-60"), d("-120"))
        );
        assert_eq!(positions[0].oversold, d("0"));
        assert_eq!(
            (sales[0].proceeds, sales[0].cost, sales[0].gain()),
            (d("80"), d("20"), d("60"))
        );

        let expired = option_expiries(&trades, day("2025-03-22"));
        assert_eq!(
            (expired.len(), expired[0].date, expired[0].signed_qty),
            (1, day("2025-03-21"), d("60"))
        );
        // The same trades give the same expiry, so listing them twice changes nothing.
        assert_eq!(
            expired[0].id,
            option_expiries(&trades, day("2025-06-01"))[0].id
        );
        let (positions, sales) = ledger(&[trades, expired].concat());
        assert_eq!(positions[0].quantity, d("0"));
        let kept = sales.last().unwrap();
        assert_eq!(
            (kept.date, kept.proceeds, kept.cost),
            (day("2025-03-21"), d("120"), d("0"))
        );
        assert_eq!(positions[0].realized, d("180"));
    }

    #[test]
    fn bought_options_expire_as_a_loss_and_an_exercise_realizes_nothing() {
        use TradeKind::*;
        let trades = vec![
            t("2025-03-03", Buy, "VALEO70", "100", Some("150")),
            t("2025-03-21", Sell, "VALEO70E", "30", Some("2100")), // 30 exercised at the strike
            // A day trade in another series, and a long turned short in one sale.
            t("2025-03-04", Buy, "PETRC330", "100", Some("100")),
            t("2025-03-04", Sell, "PETRC330", "100", Some("130")),
            t("2025-03-05", Buy, "ITUBC30", "10", Some("10")),
            t("2025-03-06", Sell, "ITUBC30", "30", Some("60")),
        ];
        let expired = option_expiries(&trades, "2025-04-01".parse().unwrap());
        let by_ticker = |ticker: &str| expired.iter().find(|e| e.ticker == ticker).unwrap();
        assert_eq!(expired.len(), 2);
        assert_eq!(by_ticker("VALEO70").signed_qty, d("-70")); // the exercised 30 are out
        assert_eq!(by_ticker("ITUBC30").signed_qty, d("20"));
        let (positions, sales) = ledger(&[trades, expired].concat());
        assert!(
            positions
                .iter()
                .all(|p| p.quantity.is_zero() && p.oversold.is_zero())
        );
        let gain = |ticker: &str, day_trade: bool| -> Decimal {
            sales
                .iter()
                .filter(|s| s.ticker == ticker && s.day_trade == day_trade)
                .map(Sale::gain)
                .sum()
        };
        assert_eq!(gain("VALEO70E", false), d("0"));
        assert_eq!(gain("VALEO70", false), d("-105")); // 70 x 1.50 gone
        assert_eq!(gain("PETRC330", true), d("30"));
        // 10 sold at 2.00 against 1.00, then 20 written at 2.00 that expired.
        assert_eq!(gain("ITUBC30", false), d("50"));
    }

    #[test]
    fn tickers_lose_fraction_and_receipt_suffixes() {
        assert_eq!(normalize_ticker(" cury3f "), "CURY3");
        assert_eq!(normalize_ticker("GARE12"), "GARE11");
        assert_eq!(normalize_ticker("GGRC13"), "GGRC11");
        assert_eq!(normalize_ticker("TAEE11"), "TAEE11");
        assert_eq!(normalize_ticker("PETR4"), "PETR4");
    }

    #[test]
    fn weighted_average_cost_and_realized_gain() {
        use TradeKind::*;
        let trades = [
            t("2025-01-10", Buy, "PETR4", "100", Some("3000")),
            t("2025-02-10", Buy, "PETR4", "100", Some("4000")), // average 35
            t("2025-03-10", Sell, "PETR4", "50", Some("2000")), // cost 1750, gain 250
            t("2025-04-10", Split, "PETR4", "150", None),       // 150 -> 300 shares
            t("2025-04-15", Dividend, "PETR4", "0", Some("90")),
        ];
        let (positions, sales) = ledger(&trades);
        let p = &positions[0];
        assert_eq!(
            (p.quantity, p.cost, p.realized),
            (d("300"), d("5250"), d("250"))
        );
        assert_eq!(p.average_price(), Some(d("17.5")));
        assert_eq!(sales.len(), 1);
        assert_eq!(sales[0].gain(), d("250"));
    }

    #[test]
    fn same_day_buy_counts_before_the_sale_and_overselling_is_flagged() {
        use TradeKind::*;
        let trades = [
            t("2025-05-02", Sell, "VALE3", "10", Some("700")),
            t("2025-05-02", Buy, "VALE3", "10", Some("600")),
            t("2025-06-01", Sell, "ITSA4", "5", Some("50")), // never bought
        ];
        let (positions, sales) = ledger(&trades);
        let vale = positions.iter().find(|p| p.ticker == "VALE3").unwrap();
        assert_eq!(vale.realized, d("100"));
        let itsa = positions.iter().find(|p| p.ticker == "ITSA4").unwrap();
        assert_eq!((itsa.oversold, itsa.realized), (d("5"), Decimal::ZERO));
        assert_eq!(sales.len(), 1);
    }

    #[test]
    fn day_trades_use_that_days_price_and_leave_the_average_alone() {
        use TradeKind::*;
        let mut other_broker = t("2025-07-01", Buy, "PETR4", "10", Some("150"));
        other_broker.broker = "Y".into();
        let trades = [
            t("2025-06-02", Buy, "PETR4", "100", Some("1000")), // average 10
            t("2025-07-01", Buy, "PETR4", "50", Some("600")),   // 12 each
            t("2025-07-01", Sell, "PETR4", "80", Some("1040")), // 13 each
            other_broker, // same day, other broker: an ordinary purchase
        ];
        let (positions, sales) = ledger(&trades);
        let day: Vec<_> = sales.iter().filter(|s| s.day_trade).collect();
        // 50 matched: 650 - 600.
        assert_eq!(
            (day.len(), day[0].quantity, day[0].gain()),
            (1, d("50"), d("50"))
        );
        // The other 30 sold against the average of 10, which the purchase at 15 raised
        // (110 shares, 1150): 30 x 13 = 390 - 313.64.
        let ordinary = sales.iter().find(|s| !s.day_trade).unwrap();
        assert_eq!((ordinary.quantity, ordinary.gain()), (d("30"), d("76.36")));
        let p = &positions[0];
        assert_eq!((p.quantity, p.cost), (d("80"), d("836.36")));
    }

    #[test]
    fn subscription_rights_and_transfers_are_not_shares() {
        use TradeKind::*;
        let mut right = t("2025-01-05", Subscription, "GARE11", "7", None);
        right.signed_qty = d("7"); // old data may carry a quantity; still ignored
        let trades = [
            t("2025-01-02", Buy, "GARE11", "10", Some("90")),
            right,
            t("2025-01-06", Transfer, "GARE11", "10", None),
        ];
        let (positions, _) = ledger(&trades);
        assert_eq!(positions[0].quantity, d("10"));
    }

    #[test]
    fn tax_year_splits_exempt_stock_months_from_fii_gains() {
        use TradeKind::*;
        let trades = [
            t("2024-06-01", Buy, "ITSA4", "1000", Some("10000")),
            t("2024-06-01", Buy, "HGLG11", "100", Some("16000")),
            t("2025-03-10", Sell, "ITSA4", "500", Some("6000")), // 6k sold: exempt
            t("2025-03-20", Sell, "HGLG11", "50", Some("8500")), // FII: never exempt
            t("2025-04-15", Jcp, "ITSA4", "0", Some("42.50")),
            t("2026-01-10", Buy, "ITSA4", "1", Some("12")), // next year: left out
        ];
        let class = |code: &str| {
            if code.ends_with("11") {
                AssetClass::Reit
            } else {
                AssetClass::Stock
            }
        };
        let y = tax_year(&trades, 2025, class);
        assert_eq!(
            y.holdings
                .iter()
                .map(|h| (h.ticker.as_str(), h.quantity, h.cost))
                .collect::<Vec<_>>(),
            [
                ("HGLG11", d("50"), d("8000")),
                ("ITSA4", d("500"), d("5000"))
            ]
        );
        assert_eq!(y.income[0].total, d("42.50"));
        let march = &y.months[0];
        assert_eq!(
            (march.month, march.exempt, march.exempt_gain, march.fii),
            (3, true, d("1000"), d("500"))
        );
        assert_eq!(march.tax, d("100")); // FII 500 x 20%
    }
}
