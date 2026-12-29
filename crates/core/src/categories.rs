//! Categories, auto-categorization rules and spending totals.

use std::collections::BTreeMap;
use std::str::FromStr;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Transaction, stable_id};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CategoryKind {
    Expense,
    Income,
    /// Money moving between your own accounts (card bill, investing): not spending.
    Transfer,
}

impl CategoryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Expense => "expense",
            Self::Income => "income",
            Self::Transfer => "transfer",
        }
    }
}

impl FromStr for CategoryKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "expense" => Self::Expense,
            "income" => Self::Income,
            "transfer" => Self::Transfer,
            other => return Err(format!("unknown category kind: {other}")),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Category {
    pub id: Uuid,
    pub name: String,
    pub kind: CategoryKind,
}

/// "Description contains `pattern` as whole words" -> category. Case and accents are ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub id: Uuid,
    pub pattern: String,
    pub category_id: Uuid,
}

/// Lowercase, accents stripped, anything not a letter/digit becomes one space.
/// "IFD*IFOOD  Club" -> "ifd ifood club"; "Salário" -> "salario".
pub fn normalize(s: &str) -> String {
    let mapped: String = s
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect();
    mapped.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The `#tags` in a note, normalized and once each: "#Família #casa-nova" -> familia, casa-nova.
pub fn tags(note: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in note.split_whitespace() {
        let Some(rest) = word.strip_prefix('#') else {
            continue;
        };
        let tag = normalize(rest).replace(' ', "-");
        if !tag.is_empty() && !out.contains(&tag) {
            out.push(tag);
        }
    }
    out
}

/// The category of the longest rule whose pattern appears in `description` as whole words
/// (longest = most specific: "amazon prime" beats "amazon"). Ties go to the first rule.
pub fn categorize(description: &str, rules: &[Rule]) -> Option<Uuid> {
    let text = format!(" {} ", normalize(description));
    let mut best: Option<(usize, Uuid)> = None;
    for r in rules {
        let p = normalize(&r.pattern);
        if !p.is_empty()
            && text.contains(&format!(" {p} "))
            && best.is_none_or(|(len, _)| p.len() > len)
        {
            best = Some((p.len(), r.category_id));
        }
    }
    best.map(|(_, id)| id)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CategoryTotal {
    /// `None` = uncategorized.
    pub category_id: Option<Uuid>,
    pub currency: String,
    /// Positive = money spent (refunds already netted out).
    pub spent: Decimal,
}

/// Whether a transaction counts as spending: filed under an expense category, or unfiled
/// money out.
pub fn is_spending(t: &Transaction, kind: &BTreeMap<Uuid, CategoryKind>) -> bool {
    match t.category_id {
        Some(id) => kind.get(&id) == Some(&CategoryKind::Expense),
        None => t.amount.is_sign_negative(),
    }
}

/// Spending per category and currency, largest first. Income and transfers are left out;
/// uncategorized transactions count only when money went out.
pub fn spending_by_category(txs: &[Transaction], categories: &[Category]) -> Vec<CategoryTotal> {
    let kind: BTreeMap<Uuid, CategoryKind> = categories.iter().map(|c| (c.id, c.kind)).collect();
    let mut totals: BTreeMap<(Option<Uuid>, String), Decimal> = BTreeMap::new();
    for t in txs {
        if is_spending(t, &kind) {
            *totals
                .entry((t.category_id, t.currency.clone()))
                .or_default() -= t.amount;
        }
    }
    let mut out: Vec<CategoryTotal> = totals
        .into_iter()
        .filter(|(_, spent)| *spent > Decimal::ZERO)
        .map(|((category_id, currency), spent)| CategoryTotal {
            category_id,
            currency,
            spent,
        })
        .collect();
    out.sort_by(|a, b| a.currency.cmp(&b.currency).then(b.spent.cmp(&a.spent)));
    out
}

/// Starter categories and rules (tuned for Brazilian bank statements). Stable ids, so every
/// device seeds the same rows.
pub fn defaults() -> (Vec<Category>, Vec<Rule>) {
    use CategoryKind::*;
    #[rustfmt::skip]
    let table: &[(&str, &str, CategoryKind, &[&str])] = &[
        ("groceries", "Groceries", Expense, &["supermercado", "supermercados", "mercado", "carrefour", "pao de acucar", "assai", "atacadao", "hortifruti", "sams club", "sams", "giassi", "angeloni", "zaffari", "big"]),
        ("restaurants", "Restaurants & delivery", Expense, &["ifood", "rappi", "restaurante", "padaria", "lanchonete", "mcdonalds", "starbucks"]),
        ("transport", "Transport", Expense, &["uber", "99app", "didi", "posto", "shell", "ipiranga", "petrobras", "petrobrasprem", "estacionamento", "sem parar", "conectcar", "nutag", "veloe", "metro"]),
        ("housing", "Housing", Expense, &["aluguel", "condominio", "quintoandar"]),
        ("utilities", "Bills & utilities", Expense, &["enel", "sabesp", "copel", "cemig", "light", "comgas", "vivo", "claro", "tim"]),
        ("health", "Health", Expense, &["farmacia", "drogaria", "drogasil", "droga raia", "unimed", "amil", "hospital", "laboratorio", "wellhub", "gympass", "academia"]),
        ("education", "Education", Expense, &["escola", "faculdade", "curso", "udemy", "alura"]),
        ("shopping", "Shopping", Expense, &["mercadolivre", "mercado livre", "amazon", "shopee", "magalu", "aliexpress", "shein", "renner"]),
        ("leisure", "Leisure", Expense, &["cinema", "ingresso", "steam", "playstation", "sesc", "parque"]),
        ("subscriptions", "Subscriptions", Expense, &["netflix", "spotify", "disney", "youtube", "amazon prime", "icloud", "apple com bill", "applecombill", "google one", "github", "openai", "chatgpt", "anthropic", "claude", "digitalocean"]),
        ("travel", "Travel", Expense, &["airbnb", "booking", "latam", "azul", "gol", "hotel"]),
        ("fees", "Taxes & fees", Expense, &["iof", "tarifa", "juros", "anuidade", "iptu", "ipva", "darf"]),
        ("other_expense", "Other", Expense, &[]),
        ("salary", "Salary", Income, &["salario"]),
        ("investment_income", "Investment income", Income, &["rendimento", "rendimentos", "dividendos", "proventos", "jcp", "juros sobre capital"]),
        ("other_income", "Other income", Income, &[]),
        ("transfers", "Transfers", Transfer, &[]),
        ("card_payment", "Card payment", Transfer, &["fatura", "pagamento recebido"]),
        ("investments", "Investments", Transfer, &["aplicacao", "resgate", "cdb", "tesouro direto", "recebido de investimentos", "consorcio"]),
    ];
    let mut categories = Vec::new();
    let mut rules = Vec::new();
    for (slug, name, kind, patterns) in table {
        let id = stable_id(&format!("default:category:{slug}"));
        categories.push(Category {
            id,
            name: (*name).into(),
            kind: *kind,
        });
        rules.extend(patterns.iter().map(|p| Rule {
            id: stable_id(&format!("default:rule:{p}")),
            pattern: (*p).into(),
            category_id: id,
        }));
    }
    (categories, rules)
}

/// Words that say how money moved, not who got it: never the heart of a learned rule.
#[rustfmt::skip]
const NOISE: &[&str] = &[
    "pix", "ted", "doc", "transferencia", "transf", "enviada", "enviado", "recebida", "recebido",
    "pelo", "pela", "compra", "compras", "cartao", "debito", "credito", "pagamento", "pagto", "pag",
    "pg", "ifd", "mp", "ec", "ebn", "dl", "sq", "pp", "htm", "de", "da", "do", "das", "dos", "para",
    "com", "br", "www", "ltda", "sa", "me", "eireli", "epp", "parcela", "no", "na", "em", "e",
];

/// A rule pattern learned from one description: its first meaningful word, plus the next one
/// when it is meaningful too ("IFD*IFOOD CLUB" -> "ifood club"). Matches as a word sequence.
pub fn suggest_pattern(description: &str) -> Option<String> {
    let text = normalize(description);
    let words: Vec<&str> = text.split(' ').collect();
    let useful =
        |w: &str| w.len() >= 2 && !w.chars().any(|c| c.is_ascii_digit()) && !NOISE.contains(&w);
    let start = words.iter().position(|w| useful(w))?;
    let mut pattern = words[start].to_owned();
    if let Some(next) = words
        .get(start + 1)
        .filter(|w| useful(w) && **w != words[start])
    {
        pattern = format!("{pattern} {next}");
    }
    Some(pattern)
}

/// Former default rules that filed every PIX/TED as a transfer, hiding real payments (a PIX
/// to a mechanic is spending). The bank's own category decides those now.
pub const RETIRED_RULES: &[&str] = &["pix", "ted", "transferencia"];

/// Pluggy category code prefix -> default category slug, most specific first. Generic and
/// third-party transfers stay unmapped on purpose: a PIX to a person may be real spending.
#[rustfmt::skip]
const PLUGGY: &[(&str, &str)] = &[
    ("0101", "salary"), ("0306", "investment_income"), ("0505", "transfers"), ("0506", "transfers"),
    ("0510", "card_payment"), ("0701", "utilities"), ("0702", "education"), ("0703", "health"),
    ("0704", "leisure"), ("0901", "leisure"), ("1701", "housing"), ("1702", "utilities"),
    ("1704", "fees"), ("2003", "health"),
    ("01", "other_income"), ("02", "fees"), ("03", "investments"), ("04", "transfers"),
    ("06", "other_expense"), ("07", "other_expense"), ("08", "shopping"), ("09", "subscriptions"),
    ("10", "groceries"), ("11", "restaurants"), ("12", "travel"), ("13", "other_expense"),
    ("14", "leisure"), ("15", "fees"), ("16", "fees"), ("17", "housing"), ("18", "health"),
    ("19", "transport"), ("20", "other_expense"), ("21", "leisure"),
];

/// Default category slug for a Pluggy category code, if it maps to one.
pub fn from_pluggy(code: &str) -> Option<&'static str> {
    PLUGGY
        .iter()
        .find(|(prefix, _)| code.starts_with(prefix))
        .map(|&(_, slug)| slug)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_the_hashed_words_of_a_note_normalized_once_each() {
        assert_eq!(
            tags("presente da Ana #Família, #casa-nova #familia # #"),
            ["familia", "casa-nova"]
        );
        assert!(tags("sem tags aqui").is_empty());
    }

    fn named(categories: &[Category], name: &str) -> Uuid {
        categories.iter().find(|c| c.name == name).unwrap().id
    }

    #[test]
    fn learns_a_pattern_that_matches_its_own_description() {
        for (desc, want) in [
            ("IFD*IFOOD CLUB", "ifood club"),
            ("Uber Uber *Trip Help.U", "uber"),
            (
                "Transferencia enviada pelo Pix · para Maria da Silva",
                "maria",
            ),
            ("Supermercados Imperatriz 0123", "supermercados imperatriz"),
            ("PG *Loja 2 Irmaos", "loja"),
        ] {
            let p = suggest_pattern(desc).unwrap();
            assert_eq!(p, want, "{desc}");
            let rule = Rule {
                id: Uuid::nil(),
                pattern: p,
                category_id: Uuid::max(),
            };
            assert_eq!(categorize(desc, &[rule]), Some(Uuid::max()), "{desc}");
        }
        assert_eq!(suggest_pattern("PIX 123 · 45"), None);
    }

    #[test]
    fn pluggy_codes_map_most_specific_first() {
        assert_eq!(from_pluggy("01010000"), Some("salary"));
        assert_eq!(from_pluggy("01050000"), Some("other_income"));
        assert_eq!(from_pluggy("05100000"), Some("card_payment"));
        assert_eq!(from_pluggy("04020000"), Some("transfers")); // same-person PIX
        assert_eq!(from_pluggy("05090004"), None); // PIX to someone else: maybe spending
        assert_eq!(from_pluggy("200300000"), Some("health"));
        assert_eq!(from_pluggy("99999999"), None);
        let slugs: Vec<_> = defaults().0.iter().map(|c| c.name.clone()).collect();
        assert!(!slugs.is_empty());
        for (_, slug) in PLUGGY {
            let id = stable_id(&format!("default:category:{slug}"));
            assert!(
                defaults().0.iter().any(|c| c.id == id),
                "unknown slug {slug}"
            );
        }
    }

    #[test]
    fn default_rules_categorize_real_looking_descriptions() {
        let (cats, rules) = defaults();
        let cases = [
            ("IFD*IFOOD CLUB", Some("Restaurants & delivery")),
            ("UBER *TRIP HELP.UBER.COM", Some("Transport")),
            ("Salário ACME LTDA", Some("Salary")),
            ("Pagamento de fatura", Some("Card payment")),
            ("AMAZON PRIME CANAIS", Some("Subscriptions")), // longer rule wins over "amazon"
            ("Amazon Marketplace", Some("Shopping")),
            ("MERCADOLIVRE*LOJA", Some("Shopping")), // not "mercado" (groceries)
            ("Estimativa", None),                    // "tim" must be a whole word
            ("Loja do Zé", None),
            ("Transação de NuTag", Some("Transport")),
            ("Pagamento recebido", Some("Card payment")), // card side of a bill payment
            ("Supermercados Imperatr", Some("Groceries")),
        ];
        for (description, want) in cases {
            assert_eq!(
                categorize(description, &rules),
                want.map(|n| named(&cats, n)),
                "{description}"
            );
        }
    }

    #[test]
    fn defaults_have_unique_stable_ids() {
        let (cats, rules) = defaults();
        let (again, _) = defaults();
        assert_eq!(cats, again);
        let mut ids: Vec<_> = rules.iter().map(|r| r.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), rules.len(), "duplicate default pattern");
    }

    #[test]
    fn spending_skips_income_and_transfers_and_nets_refunds() {
        let (cats, _) = defaults();
        let tx = |cat: Option<&str>, amount: &str| Transaction {
            id: crate::new_id(),
            account_id: crate::new_id(),
            date: "2026-12-01".parse().unwrap(),
            description: String::new(),
            amount: amount.parse().unwrap(),
            currency: "BRL".into(),
            pending: false,
            category_id: cat.map(|n| named(&cats, n)),
            provider_category: None,
            counterpart: None,
            installment: None,
        };
        let txs = [
            tx(Some("Shopping"), "-200.00"),
            tx(Some("Shopping"), "50.00"), // refund
            tx(Some("Groceries"), "-300.10"),
            tx(Some("Salary"), "8000"),
            tx(Some("Card payment"), "-1500"),
            tx(None, "-10"),
            tx(None, "25"), // uncategorized inflow is not "negative spending"
        ];
        let got: Vec<_> = spending_by_category(&txs, &cats)
            .into_iter()
            .map(|t| (t.category_id, t.spent.to_string()))
            .collect();
        assert_eq!(
            got,
            vec![
                (Some(named(&cats, "Groceries")), "300.10".into()),
                (Some(named(&cats, "Shopping")), "150.00".into()),
                (None, "10".into()),
            ]
        );
    }
}
