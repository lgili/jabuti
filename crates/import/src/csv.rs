//! CSV statements. Columns are found by header name (Portuguese or English), the delimiter
//! is `;` or `,`, dates may be `dd/mm/yyyy`. A CSV carries no account, so the caller picks it.

use std::collections::HashMap;

use jabuti_core::categories::normalize;
use jabuti_core::{Account, Transaction, stable_id};

use crate::{ImportError, date, signed_amount};

const DATE: &[&str] = &[
    "data",
    "date",
    "data lancamento",
    "data de lancamento",
    "data da compra",
    "dt lancamento",
];
const DESCRIPTION: &[&str] = &[
    "descricao",
    "description",
    "historico",
    "title",
    "titulo",
    "lancamento",
    "estabelecimento",
    "memo",
];
const AMOUNT: &[&str] = &[
    "valor",
    "amount",
    "valor r",
    "valor rs",
    "quantia",
    "valor brl",
];

#[derive(Debug, PartialEq, Eq)]
pub struct Parsed {
    pub transactions: Vec<Transaction>,
    pub skipped: usize,
}

/// `positive_is_spending`: card exports (e.g. Nubank's) list purchases as positive numbers.
pub fn parse(
    text: &str,
    account: &Account,
    positive_is_spending: bool,
) -> Result<Parsed, ImportError> {
    let first_line = text.lines().next().unwrap_or_default();
    let delimiter = if first_line.matches(';').count() > first_line.matches(',').count() {
        b';'
    } else {
        b','
    };
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(text.as_bytes());
    let headers: Vec<String> = reader
        .headers()
        .map_err(|e| ImportError(format!("could not read the CSV header: {e}")))?
        .iter()
        .map(normalize)
        .collect();
    let find = |names: &[&str]| headers.iter().position(|h| names.contains(&h.as_str()));
    let (Some(di), Some(ti), Some(ai)) = (find(DATE), find(DESCRIPTION), find(AMOUNT)) else {
        return Err(ImportError(format!(
            "could not find date, description and amount columns (found: {})",
            headers.join(", ")
        )));
    };

    let mut seen: HashMap<String, usize> = HashMap::new();
    let (mut transactions, mut skipped) = (Vec::new(), 0);
    for row in reader.records() {
        let Ok(row) = row else {
            skipped += 1;
            continue;
        };
        let field = |i: usize| row.get(i).unwrap_or_default();
        let (Some(day), Some(mut amount)) = (date(field(di)), signed_amount(field(ai))) else {
            skipped += 1;
            continue;
        };
        if positive_is_spending {
            amount = -amount;
        }
        let description = field(ti).to_owned();
        // No ids in CSV: the row content is the key, a counter keeps exact repeats apart.
        let key = format!("{day}:{amount}:{description}");
        let n = seen.entry(key.clone()).or_default();
        *n += 1;
        transactions.push(Transaction {
            id: stable_id(&format!("csv:tx:{}:{key}:{n}", account.id)),
            account_id: account.id,
            date: day,
            description: if description.is_empty() {
                "(no description)".into()
            } else {
                description
            },
            amount,
            currency: account.currency.clone(),
            pending: false,
            category_id: None,
            provider_category: None,
            counterpart: None,
            installment: None,
        });
    }
    if transactions.is_empty() {
        return Err(ImportError(
            "no transactions could be read from this CSV".into(),
        ));
    }
    Ok(Parsed {
        transactions,
        skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account() -> Account {
        jabuti_core::demo::accounts().remove(0)
    }

    #[test]
    fn nubank_card_export_with_positive_purchases() {
        let text = "date,title,amount\n2026-12-04,MERCADOLIVRE*LOJA,159.20\n2026-12-06,Pagamento recebido,-1000.00\n";
        let p = parse(text, &account(), true).unwrap();
        let amounts: Vec<_> = p
            .transactions
            .iter()
            .map(|t| t.amount.to_string())
            .collect();
        assert_eq!(amounts, ["-159.20", "1000.00"]);
    }

    #[test]
    fn brazilian_bank_export_with_semicolons_and_quotes() {
        let text = "Data;Descrição;Valor\n03/12/2026;\"Pix enviado; Maria\";-150,00\n05/12/2026;Salário;8.500,00\nlixo;x;y\n";
        let account = account();
        let p = parse(text, &account, false).unwrap();
        assert_eq!(p.transactions[0].description, "Pix enviado; Maria");
        assert_eq!(p.transactions[1].amount.to_string(), "8500.00");
        assert_eq!(p.skipped, 1);
        assert_eq!(
            parse(text, &account, false).unwrap(),
            p,
            "re-import gives the same ids"
        );
    }

    #[test]
    fn unknown_columns_explain_themselves() {
        let err = parse("foo,bar\n1,2\n", &account(), false).unwrap_err();
        assert!(err.0.contains("found: foo, bar"), "{err}");
    }
}
