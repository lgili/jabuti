//! Brokerage notes ("nota de corretagem") in the SINACOR layout most Brazilian brokers
//! print: per note, the trading day, the fees and the income tax withheld, which B3's
//! statements leave out. Only the financial summary is read; the trades themselves still
//! come from the statements.
//!
//! PDFs give text in whatever order the broker's software drew it, so a number is looked
//! for right after its label and, failing that, right before it. Every note then has to
//! add up (operations less fees is the net amount): one that doesn't is refused, not guessed.

use chrono::NaiveDate;
use rust_decimal::Decimal;

use crate::ImportError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// The trading day ("data pregão").
    pub date: NaiveDate,
    /// Settlement, registration, exchange, brokerage, taxes on the brokerage and the like.
    pub fees: Decimal,
    /// Income tax withheld on the day's sales and day trades (IRRF).
    pub withheld: Decimal,
    /// "Líquido para": negative when the day cost money. Tells two notes of a day apart.
    pub net: Decimal,
}

pub fn looks_like_pdf(bytes: &[u8]) -> bool {
    bytes.starts_with(b"%PDF")
}

pub fn parse_pdf(bytes: &[u8]) -> Result<Vec<Note>, ImportError> {
    parse_text(&pdf_text(bytes)?)
}

fn pdf_text(bytes: &[u8]) -> Result<String, ImportError> {
    let options = lopdf::LoadOptions::with_password("");
    let doc = lopdf::Document::load_mem_with_options(bytes, options).map_err(|e| {
        ImportError(format!(
            "could not open the PDF (if it asks for a password, save a copy without one): {e}"
        ))
    })?;
    let pages: Vec<u32> = doc.get_pages().into_keys().collect();
    // A font the reader can't decode loses its text, not the whole file.
    let text = doc
        .extract_text_chunks(&pages)
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n");
    // shortcut: text inside a form (as Órama's notes draw it) isn't reached, nor a scan's.
    // Upgrade by walking the page's form XObjects if such notes turn up.
    if text.trim().is_empty() {
        return Err(ImportError(
            "this PDF has no text this version can read (a scan, or a layout not supported yet)"
                .into(),
        ));
    }
    Ok(text)
}

/// The lines of the financial summary that are fees.
const FEES: [&str; 11] = [
    "taxa de liquidacao",
    "taxa de registro",
    "taxa de termo/opcoes",
    "taxa a.n.a",
    "emolumentos",
    "taxa operacional",
    "corretagem",
    "taxa de custodia",
    "execucao",
    "impostos",
    "outros",
];

/// Where a line's number is drawn: after its label (the usual) or before it.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    After,
    Before,
}

const NET: &str = "liquido para";
const CENT: Decimal = Decimal::from_parts(2, 0, 0, false, 2); // 0.02: rounding in the note's own sums

pub fn parse_text(text: &str) -> Result<Vec<Note>, ImportError> {
    let text = fold(text);
    let mut notes = Vec::new();
    let mut rest = text.as_str();
    // A note ends at its "Líquido para"; pages before the last one only say "continua".
    while let Some(at) = find_label(rest, NET) {
        let after = &rest[at + NET.len()..];
        let (settles, tail) = date_at(after).map_or((None, after), |(d, n)| (Some(d), &after[n..]));
        let found = money_after(tail)
            .map(|(m, used)| (m, at + NET.len() + (after.len() - tail.len()) + used))
            .or_else(|| {
                // Drawn before the label; its "C"/"D" then comes before the label or after it.
                money_before(&rest[..at])
                    .map(|(m, mark)| (m, mark.or_else(|| mark_after(tail))))
                    .map(|m| (m, at + NET.len() + (after.len() - tail.len())))
            });
        let Some((net, end)) = found else {
            rest = after;
            continue;
        };
        // What follows, up to the next note's net amount: where Inter draws the summary.
        let next = find_label(&rest[end..], NET).map_or(rest.len(), |i| end + i);
        notes.push(note(&rest[..end], &rest[end..next], net, settles)?);
        rest = &rest[end..];
    }
    if notes.is_empty() {
        return Err(ImportError(
            "this is not a brokerage note in the usual layout (no \"Líquido para\")".into(),
        ));
    }
    Ok(notes)
}

fn note(
    chunk: &str,
    following: &str,
    net: Signed,
    settles: Option<NaiveDate>,
) -> Result<Note, ImportError> {
    let dates = dates(chunk);
    let date = match settles {
        Some(s) => dates.iter().copied().filter(|d| *d < s).max(),
        None => dates.last().copied(),
    }
    .ok_or_else(|| ImportError("a note has no trading date".into()))?;
    let unreadable = |what: &str| {
        ImportError(format!(
            "the note of {} is in a layout this version doesn't read ({what}); nothing was imported",
            date.format("%d/%m/%Y")
        ))
    };
    if settles.is_some_and(|s| (s - date).num_days() > 10) {
        return Err(unreadable("its dates don't match"));
    }
    // Numbers after their labels, as almost every broker draws them; before, failing that;
    // or in blocks after the net amount.
    let read = |side| read(chunk, net, side).map_err(unreadable);
    let (fees, withheld) = read(Side::After)
        .or_else(|e| read(Side::Before).map_err(|_| e))
        .or_else(|e| read_blocks(following, net).map_err(|_| e))?;
    Ok(Note {
        date,
        fees,
        withheld,
        net: net.1.unwrap_or(Decimal::ONE) * net.0,
    })
}

/// A note's fees and tax withheld, when they add up to its net amount.
fn read(chunk: &str, net: Signed, side: Side) -> Result<(Decimal, Decimal), &'static str> {
    let operations =
        value(chunk, "valor liquido das operacoes", side).ok_or("no value of the operations")?;
    let mut fees = Decimal::ZERO;
    let mut brokerage = false;
    for label in FEES {
        // "Taxa operacional" and "corretagem" are two names for the same charge.
        if label == "corretagem" && brokerage {
            continue;
        }
        if let Some(v) = value(chunk, label, side) {
            brokerage |= label == "taxa operacional";
            fees += v.0.abs();
        }
    }
    let ordinary = withheld(chunk, "s/ operacoes", SALES_RATE, side)?;
    let day_trade = withheld(chunk, "day trade", DAY_TRADE_RATE, side)?;

    adds_up(
        operations,
        net,
        fees,
        &[ordinary, day_trade, ordinary + day_trade],
    )
    .then_some((fees, collected(ordinary) + collected(day_trade)))
    .ok_or("its fees don't add up to the net amount")
}

/// Whether what left the account besides the operations is the fees, with or without one of
/// `taxes` (brokers differ on whether tax withheld comes off the note or off the account later).
fn adds_up(operations: Signed, net: Signed, fees: Decimal, taxes: &[Decimal]) -> bool {
    let gap = match (operations.1, net.1) {
        (Some(o), Some(n)) => o * operations.0 - n * net.0,
        _ => (operations.0 - net.0).abs(),
    };
    std::iter::once(&Decimal::ZERO)
        .chain(taxes)
        .any(|tax| (gap - fees - tax).abs() <= CENT)
}

/// Inter's layout, drawn after the net amount: each block's labels, then their "C"/"D", then
/// their amounts (glued together or not, in an order of their own), and a total per block.
/// The totals say what the amounts are: the clearing block's is the operations and its two
/// fees, and the costs' is every cost but the tax withheld, the fifth of that block's six.
// shortcut: tax withheld on a day trade isn't read here (no such note seen yet): one would
// be refused, its costs not adding up to their total. Upgrade when one turns up.
fn read_blocks(text: &str, net: Signed) -> Result<(Decimal, Decimal), &'static str> {
    const LAYOUT: &str = "no value of the operations";
    fn past<'a>(rest: &'a str, label: &str) -> Option<&'a str> {
        rest.find(label).map(|i| &rest[i + label.len()..])
    }
    let marks = |rest: &str| {
        let mut end = rest
            .find(|c: char| !matches!(c, 'c' | 'd' | ' '))
            .unwrap_or(rest.len());
        // Letters right before a word are its beginning ("d corretagem"), not marks.
        if rest[end..].starts_with(char::is_alphabetic) {
            end = rest[..end].rfind(' ').map_or(0, |i| i + 1);
        }
        let found: Vec<Decimal> = rest[..end]
            .chars()
            .filter_map(|c| match c {
                'c' => Some(Decimal::ONE),
                'd' => Some(Decimal::NEGATIVE_ONE),
                _ => None,
            })
            .collect();
        (found, end)
    };
    let amounts = |rest: &str, n: usize| {
        let mut at = 0;
        let mut out = Vec::new();
        for _ in 0..n {
            at += rest[at..].len() - rest[at..].trim_start().len();
            let (amount, len) = glued_money(&rest[at..])?;
            out.push(amount);
            at += len;
        }
        Some((out, at))
    };
    // "Total 1.234,56 D", past the block's marks.
    let total = |rest: &str| -> Option<(Signed, usize)> {
        let at = rest.find("total")? + "total".len();
        let (amount, len) = amounts(&rest[at..], 1)?;
        let (mark, used) = marks(&rest[at + len..]);
        Some(((amount[0], mark.first().copied()), at + len + used))
    };
    let signed = |x: Signed| x.1.map(|sign| sign * x.0);

    let rest = past(text, "valor liquido das operacoes")
        .and_then(|rest| past(rest, "taxa de registro"))
        .ok_or(LAYOUT)?;
    let (clearing_marks, used) = marks(rest);
    let (clearing_total, used2) = total(&rest[used..]).ok_or(LAYOUT)?;
    let rest = &rest[used + used2..];
    let (clearing, used) = amounts(rest, 3).ok_or(LAYOUT)?;
    let operations: Signed = (clearing[0], clearing_marks.first().copied());
    let rest = past(&rest[used..], "emolumentos").ok_or(LAYOUT)?;
    let (exchange_total, used) = total(rest).ok_or(LAYOUT)?;
    let rest = past(&rest[used..], "corretagem / despesas").ok_or(LAYOUT)?;
    let (costs_total, used) = total(rest).ok_or(LAYOUT)?;
    let rest = past(&rest[used..], "outras").ok_or(LAYOUT)?;
    let (base, used) = amounts(rest, 1).ok_or(LAYOUT)?;
    let rest = past(&rest[used..], "i.r.r.f")
        .and_then(|rest| past(rest, "clearing"))
        .ok_or(LAYOUT)?;
    let (costs, _) = amounts(rest, 6).ok_or(LAYOUT)?;
    let tax = costs[4];

    let off = |a: Decimal, b: Decimal| (a - b).abs() > CENT;
    let clearing_adds_up = match (signed(operations), signed(clearing_total)) {
        (Some(o), Some(t)) => !off(o - clearing[1] - clearing[2], t),
        _ => false,
    };
    if !clearing_adds_up || off(costs.iter().sum::<Decimal>() - tax, costs_total.0) {
        return Err("its fees don't add up to their totals");
    }
    if !tax.is_zero() && off(tax, base[0] * SALES_RATE) {
        return Err("the tax withheld doesn't match its base");
    }
    let fees = clearing[1] + clearing[2] + exchange_total.0 + costs_total.0;
    adds_up(operations, net, fees, &[tax])
        .then_some((fees, collected(tax)))
        .ok_or("its fees don't add up to the net amount")
}

/// Tax of R$ 1 or less is printed on the note but, by law, not collected.
fn collected(tax: Decimal) -> Decimal {
    if tax > Decimal::ONE {
        tax
    } else {
        Decimal::ZERO
    }
}

/// What brokers withhold: 0.005% of a day's sales, 1% of a day trade's gain.
const SALES_RATE: Decimal = Decimal::from_parts(5, 0, 0, false, 5);
const DAY_TRADE_RATE: Decimal = Decimal::from_parts(1, 0, 0, false, 2);

/// An amount and, when the note marks it, its sign: 1 for credit ("C"), -1 for debit ("D").
type Signed = (Decimal, Option<Decimal>);

/// The tax withheld on a line like "I.R.R.F. s/ operações, base R$ 12.000,00 0,60" or
/// "IRRF Day Trade: Base R$ 150,00 Projeção R$ 1,50": the amount after the base, which has
/// to be `rate` of it (or nothing: small amounts aren't collected).
fn withheld(chunk: &str, kind: &str, rate: Decimal, side: Side) -> Result<Decimal, &'static str> {
    // The label repeats: one per kind, and on every page of a note that runs over several
    // (only the last has the amounts). Take the first one of this kind that has its amount.
    let mut lines = ["i.r.r.f", "irrf"]
        .iter()
        .flat_map(|label| {
            chunk.match_indices(label).filter_map(|(at, _)| {
                let rest = chunk[at + label.len()..].trim_start_matches(['.', ' ']);
                rest.strip_prefix(kind).map(|line| (at, line))
            })
        })
        .peekable();
    if lines.peek().is_none() {
        return Ok(Decimal::ZERO); // this note doesn't print the line: nothing withheld
    }
    let (base, amount) = lines
        .find_map(|(at, line)| {
            let base = line
                .find("base")
                .filter(|at| *at < 16)
                .and_then(|at| money_after(&line[at + 4..]).map(|(m, used)| (m.0, at + 4 + used)));
            let amount = match (side, base) {
                (Side::Before, _) => money_before(&chunk[..at]).map(|m| m.0),
                (Side::After, Some((_, end))) => {
                    let rest = line[end..].trim_start();
                    money_after(rest.strip_prefix("projecao").unwrap_or(rest)).map(|(m, _)| m.0)
                }
                (Side::After, None) => money_after(line).map(|(m, _)| m.0),
            };
            amount.map(|amount| (base, amount))
        })
        .ok_or("the tax withheld has no amount")?;
    match base {
        Some((base, _)) if !amount.is_zero() && (amount - base * rate).abs() > CENT => {
            Err("the tax withheld doesn't match its base")
        }
        _ => Ok(amount),
    }
}

/// The number that goes with `label`, on the side this note draws its numbers.
fn value(chunk: &str, label: &str, side: Side) -> Option<Signed> {
    let mut from = 0;
    while let Some(i) = find_label(&chunk[from..], label) {
        let at = from + i;
        let found = match side {
            Side::After => money_after(&chunk[at + label.len()..]).map(|(m, _)| m),
            Side::Before => money_before(&chunk[..at])
                .map(|(m, mark)| (m, mark.or_else(|| mark_after(&chunk[at + label.len()..])))),
        };
        if found.is_some() {
            return found;
        }
        from = at + label.len();
    }
    None
}

/// `label` as a whole word.
fn find_label(s: &str, label: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(i) = s[from..].find(label) {
        let at = from + i;
        // A number may be glued to the label ("0,25Emolumentos"); a letter makes it a word.
        if !s[..at].ends_with(|c: char| c.is_alphabetic()) {
            return Some(at);
        }
        from = at + label.len();
    }
    None
}

/// An amount at the start of `s`, past punctuation and "R$" but not past another word; with
/// how much of `s` it took.
fn money_after(s: &str) -> Option<(Signed, usize)> {
    let start = s.find(|c: char| c.is_ascii_digit())?;
    let gap = &s[..start];
    if gap.len() > 16
        || gap
            .replace("r$", "")
            .contains(|c: char| c.is_alphanumeric())
    {
        return None;
    }
    let (amount, len) = money(&s[start..])?;
    let end = start + len;
    Some(((amount, sign(&s[end..])), end))
}

/// The amount `s` ends with, glued or not to what comes before it (and its "C"/"D", if one
/// follows it).
fn money_before(s: &str) -> Option<Signed> {
    let s = s.trim_end();
    let (body, mark) = match s.rsplit_once(' ') {
        Some((body, m)) if m == "c" || m == "d" => (body.trim_end(), sign(m)),
        _ => (s, None),
    };
    let digits = |c: char| c.is_ascii_digit() || c == '.' || c == ',';
    let word = &body[body.trim_end_matches(digits).len()..];
    let (amount, len) = money(word)?;
    (len == word.len()).then_some((amount, mark))
}

/// The "C"/"D" right after a label whose amount was drawn before it ("0,25Emolumentos D"),
/// which the next line's amount may be glued to.
fn mark_after(s: &str) -> Option<Decimal> {
    let s = s.trim_start_matches(['.', ':', ' ']);
    let mark = s.chars().next()?;
    if s[mark.len_utf8()..].starts_with(|c: char| c.is_alphabetic()) {
        return None;
    }
    sign(&s[..mark.len_utf8()])
}

fn sign(s: &str) -> Option<Decimal> {
    let s = s.trim_start();
    let mark = s.chars().next()?;
    if s[mark.len_utf8()..].starts_with(|c: char| c.is_alphanumeric()) {
        return None;
    }
    match mark {
        'c' => Some(Decimal::ONE),
        'd' => Some(Decimal::NEGATIVE_ONE),
        _ => None,
    }
}

/// "1.234,56" at the start of `s`, and its length.
fn money(s: &str) -> Option<(Decimal, usize)> {
    let whole = s
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(s.len());
    let cents = s[whole..].strip_prefix(',')?;
    if whole == 0 || cents.len() < 2 || !cents.as_bytes()[..2].iter().all(u8::is_ascii_digit) {
        return None;
    }
    if cents[2..].starts_with(|c: char| c.is_ascii_digit()) {
        return None; // a quantity or a price with more decimals, not money
    }
    let digits = format!("{}.{}", s[..whole].replace('.', ""), &cents[..2]);
    Some((digits.parse().ok()?, whole + 3))
}

/// "1.234,56" at the start of `s` where another amount may be glued right after it
/// ("1.234,560,31"), and its length.
fn glued_money(s: &str) -> Option<(Decimal, usize)> {
    let whole = s
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(s.len());
    let cents = s[whole..].strip_prefix(',')?.get(..2)?;
    if whole == 0 || !cents.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let digits = format!("{}.{cents}", s[..whole].replace('.', ""));
    Some((digits.parse().ok()?, whole + 3))
}

/// "05/03/2024" at the start of `s` (past spaces), and how much of `s` it took.
fn date_at(s: &str) -> Option<(NaiveDate, usize)> {
    let start = s.len() - s.trim_start().len();
    let word = s.get(start..start + 10)?;
    let date = NaiveDate::parse_from_str(word, "%d/%m/%Y").ok()?;
    Some((date, start + 10))
}

fn dates(s: &str) -> Vec<NaiveDate> {
    s.split(|c: char| !c.is_ascii_digit() && c != '/')
        .filter(|w| w.len() == 10)
        .filter_map(|w| NaiveDate::parse_from_str(w, "%d/%m/%Y").ok())
        .collect()
}

/// Lowercase, no accents, single spaces: labels match however the PDF broke its lines.
fn fold(s: &str) -> String {
    let plain: String = s
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' | 'ü' => 'u',
            'ç' => 'c',
            c if c.is_whitespace() => ' ',
            c => c,
        })
        .collect();
    plain
        .split(' ')
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn dec(s: &str) -> Decimal {
        s.parse().unwrap()
    }

    /// A day of sales: 12.000,00 sold, 3,30 + 0,60 of fees, and 0,60 of tax printed but too
    /// small to be collected.
    const SALE: &str = "\
NOTA DE CORRETAGEM
Nr. nota Folha Data pregão
123456 1 05/03/2024
CORRETORA EXEMPLO S.A.
1-BOVESPA V VISTA BOVA11 CI 100 120,00 12.000,00 C
Resumo dos Negócios Resumo Financeiro
Debêntures 0,00 Clearing
Vendas à vista 12.000,00 Valor líquido das operações 12.000,00 C
Compras à vista 0,00 Taxa de liquidação 3,00 D
Opções - compras 0,00 Taxa de Registro 0,00 D
Opções - vendas 0,00 Total CBLC 11.997,00 C
Operações à termo 0,00 Bolsa
Valor das oper. c/ títulos públ. (v. nom.) 0,00 Taxa de termo/opções 0,00 D
Valor das operações 12.000,00 Taxa A.N.A. 0,00 D
Emolumentos 0,30 D
Total Bovespa / Soma 0,30 D
Custos Operacionais
Taxa Operacional 0,50 D
Execução 0,00
Taxa de Custódia 0,00
Impostos 0,10
I.R.R.F. s/ operações, base R$12.000,00 0,60
Outros 0,00 D
Total Custos / Despesas 0,60 D
Líquido para 07/03/2024 11.996,10 C
";

    #[test]
    fn a_note_gives_its_day_fees_and_tax_withheld() {
        let notes = parse_text(SALE).unwrap();
        assert_eq!(
            notes,
            [Note {
                date: d(2024, 3, 5),
                fees: dec("3.90"),
                withheld: dec("0"),
                net: dec("11996.10"),
            }]
        );
    }

    #[test]
    fn a_purchase_and_a_day_trade_follow_one_another_in_one_file() {
        let buy = "\
Data pregão 10/04/2024
Valor líquido das operações 5.000,00 D
Taxa de liquidação 1,25 D
Emolumentos 0,15 D
Corretagem 4,90 D
ISS 0,00
Líquido para 12/04/2024 5.006,30 D
";
        // The day trade's 1% comes off this note, on top of the fees.
        let day_trade = "\
Data pregão 11/04/2024
CONTINUA...
Líquido para
Data pregão 11/04/2024
Valor líquido das operações 150,00 C
Taxa de liquidação 0,40 D
Emolumentos 0,10 D
IRRF Day Trade: Base R$ 150,00 Projeção R$ 1,50
Líquido para 12/04/2024 148,00 C
";
        // Sales big enough for the 0.005% to be collected, here taken off the note itself.
        let big = "\
Data pregão 15/04/2024
Valor líquido das operações 40.000,00 C
Taxa de liquidação 10,00 D
I.R.R.F. s/ operações, base R$ 40.000,00 2,00
Líquido para 17/04/2024 39.988,00 C
";
        let notes = parse_text(&format!("{buy}{day_trade}{big}")).unwrap();
        assert_eq!(notes.len(), 3);
        assert_eq!(
            (notes[2].date, notes[2].fees, notes[2].withheld),
            (d(2024, 4, 15), dec("10.00"), dec("2.00"))
        );
        assert_eq!(
            (
                notes[0].date,
                notes[0].fees,
                notes[0].withheld,
                notes[0].net
            ),
            (d(2024, 4, 10), dec("6.30"), dec("0"), dec("-5006.30"))
        );
        assert_eq!(
            (
                notes[1].date,
                notes[1].fees,
                notes[1].withheld,
                notes[1].net
            ),
            (d(2024, 4, 11), dec("0.50"), dec("1.50"), dec("148.00"))
        );
    }

    #[test]
    fn numbers_drawn_before_their_labels_or_on_their_own_lines_still_read() {
        let before = "\
05/03/2024 Data pregão
12.000,00 C Valor líquido das operações
3,00 D Taxa de liquidação
0,30 D Emolumentos
0,60 I.R.R.F. s/ operações, base R$12.000,00
11.996,70 C Líquido para 07/03/2024
06/03/2024 Data pregão
1.000,00 D Valor líquido das operações
0,25 D Taxa de liquidação
1.000,25 D Líquido para 08/03/2024
";
        let notes = parse_text(before).unwrap();
        // The second note's day isn't taken for the first one's settlement date.
        assert_eq!((notes[1].date, notes[1].fees), (d(2024, 3, 6), dec("0.25")));
        assert_eq!(notes[0].withheld, dec("0"));
        let n = &parse_text(before).unwrap()[0];
        assert_eq!(
            (n.date, n.fees, n.net),
            (d(2024, 3, 5), dec("3.30"), dec("11996.70"))
        );

        let cells = "Data pregão\n05/03/2024\nValor líquido das operações\n12.000,00\nC\n\
Taxa de liquidação\n3,00\nD\nEmolumentos\n0,30\nD\nLíquido para 07/03/2024\n11.996,70\nC\n";
        let n = &parse_text(cells).unwrap()[0];
        assert_eq!(
            (n.date, n.fees, n.net),
            (d(2024, 3, 5), dec("3.30"), dec("11996.70"))
        );
    }

    #[test]
    fn amounts_glued_before_their_labels_with_the_mark_after_still_read() {
        // As XP, Rico and Clear draw it: "<amount><label> <C/D>", one after the other. A
        // note over several pages repeats the labels, without amounts, on all but the last.
        let earlier_page = "Resumo Financeiro Clearing Valor líquido das operaçõesTaxa de \
liquidaçãoTaxa de Registro Total CBLCBolsa Taxa de termo/opçõesTaxa A.N.A.Emolumentos Total \
Bovespa / Soma Custos Operacionais Taxa OperacionalExecuçãoTaxa de CustódiaImpostosI.R.R.F. \
s/ operações, base R$ 0,00 Outros Total Custos / Despesas D CONTINUA... Corretagem / \
DespesasLíquido para Observação: as operações a termo não são computadas. ";
        let last_page = "Data pregão 05/01/2027 L - Precatório 12.003,00 Total CBLC \
D12.000,00Valor líquido das operações D3,00Taxa de liquidação D0,00Taxa de Registro D0,60 \
Total Bovespa / Soma D0,00Taxa de termo/opções D0,00Taxa A.N.A. D0,60Emolumentos D 4,90 \
Total Custos / Despesas D 4,90Taxa Operacional D0,00Execução 0,00Taxa de Custódia \
0,00Impostos 0,00I.R.R.F. s/ operações, base R$0,00 0,00Outros C12.008,50 Líquido para \
07/01/2027 D Resumo Financeiro ClearingBolsaCustos Operacionais";
        for text in [last_page.to_string(), format!("{earlier_page}{last_page}")] {
            let notes = parse_text(&text).unwrap();
            assert_eq!(notes.len(), 1);
            assert_eq!(
                (
                    notes[0].date,
                    notes[0].fees,
                    notes[0].net,
                    notes[0].withheld
                ),
                (d(2027, 1, 5), dec("8.50"), dec("-12008.50"), dec("0"))
            );
        }
        // A sale: tax withheld read before its label, checked against its base.
        let sale = last_page
            .replace(
                "0,00I.R.R.F. s/ operações, base R$0,00",
                "0,60I.R.R.F. s/ operações, base R$12.000,00",
            )
            .replace(
                "D12.000,00Valor líquido das operações D",
                "D12.000,00Valor líquido das operações C",
            )
            .replace(
                "C12.008,50 Líquido para 07/01/2027 D",
                "C11.991,50 Líquido para 07/01/2027 C",
            );
        let n = &parse_text(&sale).unwrap()[0];
        assert_eq!((n.fees, n.net), (dec("8.50"), dec("11991.50")));
        assert!(parse_text(&sale.replace("11.991,50", "11.900,00")).is_err());
    }

    #[test]
    fn a_summary_in_blocks_after_the_net_amount_still_reads() {
        // As Inter draws it: the net amount first, then each block's labels, marks and
        // amounts (in reverse order), glued together on a one-page note.
        let sale = "\
Nr. nota12345678Folha1Data pregão05/01/2027
Líquido para
07/01/202739.988,00C
Resumo dos Negócios
Resumo Financeiro
D/C
Clearing
Valor líquido das operaçõesTaxa de liquidaçãoTaxa de RegistroCDD
Total39.990,00C
40.000,0010,000,00
Bolsa
Taxa de opções/futuroTaxa A.N.A.EmolumentosDDD2,000,000,00
Total2,00D
Corretagem / Despesas
DDDD
Total0,00D
Outras40.000,00I.R.R.F. s/ operações,ImpostosExecução casaExecuçãoClearing0,000,000,000,002,000,00D
Observação: as operações a futuro não são computadas no líquido da fatura
";
        let n = &parse_text(sale).unwrap()[0];
        // The tax withheld is on the note but not in its net amount.
        assert_eq!(
            (n.date, n.fees, n.withheld, n.net),
            (d(2027, 1, 5), dec("12.00"), dec("2.00"), dec("39988.00"))
        );
        // A block that doesn't add up to its total, or a tax that isn't its base's, is refused.
        assert!(parse_text(&sale.replace("Total39.990,00C", "Total39.000,00C")).is_err());
        assert!(parse_text(&sale.replace("002,000,00D", "003,000,00D")).is_err());

        // Over two pages each piece comes on its own; a purchase, with a brokerage fee.
        let purchase = "\
Data pregão 05/01/2027 Líquido para 07/01/2027 1.005,56 D Resumo dos Negócios Resumo \
Financeiro D/C Clearing Valor líquido das operações Taxa de liquidação Taxa de Registro D D D \
Total 1.000,25 D 1.000,00 0,25 0,00 Bolsa Taxa de opções/futuro Taxa A.N.A. Emolumentos D D D \
0,31 0,00 0,00 Total 0,31 D Corretagem / Despesas D D D D Total 5,00 D Outras 0,00 I.R.R.F. \
s/ operações, Impostos Execução casa Execução Clearing 4,50 0,00 0,00 0,50 0,00 0,00 D";
        let n = &parse_text(purchase).unwrap()[0];
        assert_eq!(
            (n.fees, n.withheld, n.net),
            (dec("5.56"), dec("0"), dec("-1005.56"))
        );
    }

    #[test]
    fn a_note_that_does_not_add_up_is_refused() {
        // All the labels, then all the numbers: nothing says which is which.
        let columns = "\
Data pregão 05/03/2024
Valor líquido das operações
Taxa de liquidação
Emolumentos
12.000,00 C
3,00 D
0,30 D
Líquido para 07/03/2024 11.996,70 C
";
        let e = parse_text(columns).unwrap_err().0;
        assert!(
            e.contains("05/03/2024") && e.contains("nothing was imported"),
            "{e}"
        );
        // A fee this version doesn't know: the sum falls short, so the note is refused.
        let unknown = SALE.replace("Taxa de liquidação 3,00", "Taxa nova 3,00");
        assert!(parse_text(&unknown).unwrap_err().0.contains("add up"));
        // Tax withheld that isn't 0.005% of its base was read off the wrong place.
        let wrong = SALE.replace("base R$12.000,00 0,60", "base R$12.000,00 6,00");
        assert!(parse_text(&wrong).unwrap_err().0.contains("match its base"));
        assert!(
            parse_text("Extrato mensal")
                .unwrap_err()
                .0
                .contains("not a brokerage note")
        );
    }

    #[test]
    fn a_pdf_is_read_through_its_text() {
        use lopdf::content::{Content, Operation};
        use lopdf::{Document, Object, Stream, dictionary};

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Courier",
        });
        let resources = doc.add_object(dictionary! { "Font" => dictionary! { "F1" => font } });
        let mut operations = vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), 9.into()]),
            Operation::new("TL", vec![11.into()]),
            Operation::new("Td", vec![40.into(), 800.into()]),
        ];
        // Plain ASCII: the test is about getting text out of a PDF, not about accents.
        for line in fold(SALE.replace('\n', " | ").as_str()).split(" | ") {
            operations.push(Operation::new("Tj", vec![Object::string_literal(line)]));
            operations.push(Operation::new("T*", vec![]));
        }
        operations.push(Operation::new("ET", vec![]));
        let content = Content { operations }.encode().unwrap();
        let content = doc.add_object(Stream::new(dictionary! {}, content));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages_id, "Contents" => content,
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
                "Resources" => resources, "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            }),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog);
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();

        assert!(looks_like_pdf(&bytes));
        let notes = parse_pdf(&bytes).unwrap();
        assert_eq!((notes[0].date, notes[0].fees), (d(2024, 3, 5), dec("3.90")));
        assert!(parse_pdf(b"%PDF-1.5 not really").is_err());
    }

    /// How a real note draws its summary, to tune the reader without anyone's numbers: only
    /// the summary's own lines are printed, every digit as 0, and other text as `<text>`.
    /// `JABUTI_NOTE_PDF=/path/nota.pdf cargo test -p jabuti-import real_note -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_note() {
        let path = std::env::var("JABUTI_NOTE_PDF").expect("set JABUTI_NOTE_PDF");
        let mask = |s: &str| s.replace(|c: char| c.is_ascii_digit(), "0");
        let text = match pdf_text(&std::fs::read(path).unwrap()) {
            Ok(text) => text,
            Err(e) => return println!("{}", e.0),
        };
        match parse_text(&text) {
            Ok(notes) => println!("read {} note(s)", notes.len()),
            Err(e) => println!("refused: {}", mask(&e.0)),
        }
        let lines: Vec<String> = text.lines().map(fold).collect();
        let more = [
            NET,
            "valor liquido das operacoes",
            "irrf",
            "i.r.r.f",
            "data pregao",
            "total",
        ];
        let is_label = |l: &str| FEES.iter().chain(&more).any(|k| l.contains(k));
        for (i, line) in lines.iter().enumerate() {
            if is_label(line) {
                println!("{i}: {}", mask(line));
            } else if (i > 0 && is_label(&lines[i - 1]))
                || lines.get(i + 1).is_some_and(|l| is_label(l))
            {
                // Next to a label: the number that goes with it, or somebody's name.
                let number = !line.contains(|c: char| c.is_alphabetic() && !"cd".contains(c));
                println!("{i}: {}", if number { mask(line) } else { "<text>".into() });
            }
        }
    }
}
