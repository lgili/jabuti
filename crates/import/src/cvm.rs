//! The CVM's open data on listed companies (dados.cvm.gov.br): annual statements (DFP) and
//! the registration form (FCA) that ties each ticker to its company and sector. Public
//! files, so fetching them reveals nothing about what someone owns. CSVs are `;`-separated
//! Latin-1; the CNPJ links them all.
//!
//! Accounts are matched by description as well as code, as in Quantfólio: banks lay out
//! their statements differently, and a missing number beats a wrong one.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};

use chrono::NaiveDate;
use jabuti_core::categories::normalize;
use jabuti_core::screener::fii::{Fund, FundMonth};
use jabuti_core::screener::{Company, Filing, Financials, Listing, ShareKind};

use crate::ImportError;

type Zip = zip::ZipArchive<Cursor<Vec<u8>>>;

fn open(bytes: Vec<u8>) -> Result<Zip, ImportError> {
    zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| ImportError(format!("not a CVM zip: {e}")))
}

fn names(zip: &Zip) -> Vec<String> {
    zip.file_names()
        .filter_map(|n| n.ok().map(|n| n.into_owned()))
        .collect()
}

/// Rows of the file whose name ends with `suffix` (e.g. "_DRE_con_2025.csv"); none if absent.
fn rows(zip: &mut Zip, suffix: &str) -> Result<Vec<BTreeMap<String, String>>, ImportError> {
    let Some(name) = names(zip).into_iter().find(|n| n.ends_with(suffix)) else {
        return Ok(Vec::new());
    };
    let mut bytes = Vec::new();
    zip.by_name(&name)
        .and_then(|mut f| f.read_to_end(&mut bytes).map_err(Into::into))
        .map_err(|e| ImportError(format!("could not unzip {name}: {e}")))?;
    read_csv(&bytes)
}

fn read_csv(bytes: &[u8]) -> Result<Vec<BTreeMap<String, String>>, ImportError> {
    let latin1 = |b: &[u8]| b.iter().map(|&c| c as char).collect::<String>();
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(b';')
        .flexible(true)
        .from_reader(bytes);
    let header: Vec<String> = reader
        .byte_headers()
        .map_err(|e| ImportError(format!("bad CVM header: {e}")))?
        .iter()
        .map(latin1)
        .collect();
    let mut out = Vec::new();
    for record in reader.byte_records() {
        let record = record.map_err(|e| ImportError(format!("bad CVM row: {e}")))?;
        out.push(
            header
                .iter()
                .cloned()
                .zip(record.iter().map(|f| latin1(f).trim().to_owned()))
                .collect(),
        );
    }
    Ok(out)
}

/// The year in a zip's main file name, e.g. "dfp_cia_aberta_2025.csv" -> "2025".
fn year(zip: &Zip, prefix: &str) -> Result<String, ImportError> {
    names(zip)
        .into_iter()
        .find_map(|n| {
            let y = n.strip_prefix(prefix)?.strip_suffix(".csv")?;
            (y.len() == 4 && y.chars().all(|c| c.is_ascii_digit())).then(|| y.to_owned())
        })
        .ok_or_else(|| ImportError(format!("no {prefix}YYYY.csv in the zip")))
}

fn digits(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
}

fn date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok()
}

fn number(s: &str) -> Option<f64> {
    s.parse().ok()
}

/// One account line of a statement, already scaled to BRL.
struct Line {
    code: String,
    ds: String,
    value: f64,
}

/// Lines per company for the version kept, split by year: `[current, prior]`.
#[derive(Default)]
struct Statements {
    lines: [Vec<Line>; 2],
    period_end: Option<NaiveDate>,
}

/// The value of the shortest code among lines that match (the roll-up, not its parts).
fn pick(lines: &[Line], ok: impl Fn(&Line) -> bool) -> Option<f64> {
    lines
        .iter()
        .filter(|l| ok(l))
        .min_by_key(|l| (l.code.len(), l.code.clone()))
        .map(|l| l.value)
}

/// Sum of matching lines, leaving out those whose parent also matched (no double count).
fn sum_top(lines: &[Line], ok: impl Fn(&Line) -> bool) -> Option<f64> {
    let hits: Vec<&Line> = lines.iter().filter(|l| ok(l)).collect();
    let top: Vec<&&Line> = hits
        .iter()
        .filter(|l| {
            !hits
                .iter()
                .any(|p| p.code != l.code && l.code.starts_with(&format!("{}.", p.code)))
        })
        .collect();
    (!top.is_empty()).then(|| top.iter().map(|l| l.value).sum())
}

fn financials(dre: &[Line], bpa: &[Line], bpp: &[Line], dfc: &[Line]) -> Financials {
    let code = |c: &'static str| move |l: &Line| l.code == c;
    let debt_line = |c: &'static str| {
        move |l: &Line| l.code == c && (l.ds.contains("emprest") || l.ds.contains("financ"))
    };
    let total_debt = [debt_line("2.01.04"), debt_line("2.02.01")]
        .into_iter()
        .filter_map(|f| pick(bpp, f))
        .reduce(|a, b| a + b);
    Financials {
        revenue: pick(dre, |l| {
            l.code == "3.01" && l.ds.contains("receita de venda")
        }),
        gross_profit: pick(dre, |l| l.code == "3.03" && l.ds == "resultado bruto"),
        ebit: pick(dre, |l| {
            l.code == "3.05" && l.ds.contains("antes do resultado financeiro")
        }),
        net_income: pick(dre, code("3.11")),
        total_assets: pick(bpa, code("1")),
        current_assets: pick(bpa, |l| l.ds == "ativo circulante"),
        cash: pick(bpa, |l| l.ds == "caixa e equivalentes de caixa"),
        book_equity: pick(bpp, |l| l.ds.contains("patrimonio liquido")),
        current_liabilities: pick(bpp, |l| l.ds == "passivo circulante"),
        retained_earnings: pick(bpp, |l| l.ds.contains("reservas de lucro")),
        total_debt,
        long_term_debt: pick(bpp, debt_line("2.02.01")),
        cfo: pick(dfc, code("6.01")),
        capex: sum_top(dfc, |l| {
            let fixed = l.ds.contains("imobiliz") || l.ds.contains("intang");
            let buying = ["aquisi", "adic", "compra"]
                .iter()
                .any(|w| l.ds.contains(w));
            // WEG and others name the line just "Imobilizado" / "Intangível".
            let bare = l.ds == "imobilizado" || l.ds == "intangivel";
            l.code.starts_with("6.02.") && fixed && (buying || bare)
        })
        .map(f64::abs),
        dep_amort: sum_top(dfc, |l| {
            l.code.starts_with("6.01.")
                && (l.ds.contains("deprecia") || l.ds.starts_with("amortizac"))
        }),
        dividends_paid: sum_top(dfc, |l| {
            l.code.starts_with("6.03.")
                && (l.ds.contains("dividendo")
                    || l.ds.contains("juros sobre o capital")
                    || l.ds.contains("juros sobre capital"))
        })
        .map(f64::abs),
        shares: None,
        receivables: pick(bpa, |l| {
            l.code == "1.01.03" && l.ds.starts_with("contas a receber")
        }),
        ppe: pick(bpa, |l| l.code == "1.02.03" && l.ds == "imobilizado"),
        sga: [
            pick(dre, |l| {
                l.code == "3.04.01" && l.ds == "despesas com vendas"
            }),
            pick(dre, |l| {
                l.code == "3.04.02" && l.ds == "despesas gerais e administrativas"
            }),
        ]
        .into_iter()
        .flatten()
        .map(f64::abs)
        .reduce(|a, b| a + b),
        interest_expense: pick(dre, |l| {
            l.code == "3.06.02" && l.ds == "despesas financeiras"
        })
        .map(f64::abs),
        buybacks: sum_top(dfc, |l| {
            l.code.starts_with("6.03.")
                && l.value < 0.0
                && (l.ds.contains("tesouraria") || l.ds.contains("recompra"))
        })
        .map(f64::abs),
    }
}

/// Every company's latest annual filing in one year's DFP zip, by CNPJ digits.
/// Consolidated statements when the company has them, otherwise its individual ones.
pub fn parse_dfp(bytes: Vec<u8>) -> Result<BTreeMap<String, Filing>, ImportError> {
    let mut zip = open(bytes)?;
    // The newest version of each company's document, and when the CVM received it.
    let mut kept: BTreeMap<String, (String, u32, NaiveDate)> = BTreeMap::new();
    let year = year(&zip, "dfp_cia_aberta_")?;
    for r in rows(&mut zip, &format!("dfp_cia_aberta_{year}.csv"))? {
        let (Some(received), Ok(version)) = (date(&r["DT_RECEB"]), r["VERSAO"].parse::<u32>())
        else {
            continue;
        };
        let cnpj = digits(&r["CNPJ_CIA"]);
        if kept.get(&cnpj).is_none_or(|k| version > k.1) {
            kept.insert(cnpj, (r["DT_REFER"].clone(), version, received));
        }
    }

    // statement -> consolidated? -> cnpj -> lines
    let mut by: BTreeMap<(&str, bool), BTreeMap<String, Statements>> = BTreeMap::new();
    for (statement, files) in [
        ("DRE", ["DRE"].as_slice()),
        ("BPA", &["BPA"]),
        ("BPP", &["BPP"]),
        ("DFC", &["DFC_MI", "DFC_MD"]),
    ] {
        for consolidated in [true, false] {
            for file in files {
                let kind = if consolidated { "con" } else { "ind" };
                for r in rows(&mut zip, &format!("_{file}_{kind}_{year}.csv"))? {
                    let cnpj = digits(&r["CNPJ_CIA"]);
                    let Some((refer, version, _)) = kept.get(&cnpj) else {
                        continue;
                    };
                    if &r["DT_REFER"] != refer || r["VERSAO"].parse::<u32>().ok() != Some(*version)
                    {
                        continue;
                    }
                    let slot = match r["ORDEM_EXERC"].as_str() {
                        "ÚLTIMO" => 0,
                        "PENÚLTIMO" => 1,
                        _ => continue,
                    };
                    let scale = if r["ESCALA_MOEDA"] == "MIL" {
                        1000.0
                    } else {
                        1.0
                    };
                    let Some(value) = number(&r["VL_CONTA"]) else {
                        continue;
                    };
                    let s = by
                        .entry((statement, consolidated))
                        .or_default()
                        .entry(cnpj)
                        .or_default();
                    if slot == 0 && s.period_end.is_none() {
                        s.period_end = date(&r["DT_FIM_EXERC"]);
                    }
                    s.lines[slot].push(Line {
                        code: r["CD_CONTA"].clone(),
                        ds: normalize(&r["DS_CONTA"]),
                        value: value * scale,
                    });
                }
            }
        }
    }

    let mut shares: BTreeMap<String, (f64, f64)> = BTreeMap::new();
    for r in rows(&mut zip, &format!("_composicao_capital_{year}.csv"))? {
        let n = |k: &str| r.get(k).and_then(|v| number(v)).unwrap_or(0.0);
        shares.insert(
            digits(&r["CNPJ_CIA"]),
            (
                n("QT_ACAO_ORDIN_CAP_INTEGR") - n("QT_ACAO_ORDIN_TESOURO"),
                n("QT_ACAO_PREF_CAP_INTEGR") - n("QT_ACAO_PREF_TESOURO"),
            ),
        );
    }

    let mut out = BTreeMap::new();
    for (cnpj, (_, _, received)) in kept {
        // Consolidated if the company published a consolidated income statement.
        let consolidated = by
            .get(&("DRE", true))
            .is_some_and(|m| m.get(&cnpj).is_some_and(|s| !s.lines[0].is_empty()));
        let st: Vec<Option<&Statements>> = ["DRE", "BPA", "BPP", "DFC"]
            .iter()
            .map(|k| by.get(&(*k, consolidated)).and_then(|m| m.get(&cnpj)))
            .collect();
        let Some(period_end) = st[0].and_then(|s| s.period_end) else {
            continue;
        };
        let lines = |i: usize, slot: usize| st[i].map_or(&[][..], |s| &s.lines[slot][..]);
        let year_of = |slot| {
            financials(
                lines(0, slot),
                lines(1, slot),
                lines(2, slot),
                lines(3, slot),
            )
        };
        let (on, pn) = shares.get(&cnpj).copied().unwrap_or_default();
        let mut current = year_of(0);
        current.shares = Some(on + pn).filter(|s| *s > 0.0);
        let prior = year_of(1);
        out.insert(
            cnpj,
            Filing {
                period_end,
                received,
                current,
                prior,
                shares_on: on,
                shares_pn: pn,
            },
        );
    }
    Ok(out)
}

/// Listed companies from one year's FCA zip: name, sector and the codes traded on B3.
pub fn parse_fca(bytes: Vec<u8>) -> Result<Vec<Company>, ImportError> {
    let mut zip = open(bytes)?;
    let year = year(&zip, "fca_cia_aberta_")?;
    let mut companies: BTreeMap<String, Company> = BTreeMap::new();
    for r in rows(&mut zip, &format!("_geral_{year}.csv"))? {
        if !r.get("Situacao_Registro_CVM").is_some_and(|s| s == "Ativo") {
            continue;
        }
        let cnpj = digits(&r["CNPJ_Companhia"]);
        companies.insert(
            cnpj.clone(),
            Company {
                cnpj,
                name: r["Nome_Empresarial"].clone(),
                sector: r.get("Setor_Atividade").cloned().unwrap_or_default(),
                listings: Vec::new(),
                filing: None,
            },
        );
    }
    let mut seen = BTreeSet::new();
    for r in rows(&mut zip, &format!("_valor_mobiliario_{year}.csv"))? {
        if !r["Valor_Mobiliario"].starts_with("Ações") && r["Valor_Mobiliario"] != "Units" {
            continue;
        }
        let code = r["Codigo_Negociacao"].to_uppercase();
        if r["Mercado"] != "Bolsa" || !r["Data_Fim_Negociacao"].is_empty() {
            continue;
        }
        // B3's suffix says the class; the FCA's own field is sometimes wrong (MGLU3 as PN).
        let kind = match code.get(4..) {
            Some("3") => ShareKind::On,
            Some("4" | "5" | "6" | "7" | "8") => ShareKind::Pn,
            Some("11") => ShareKind::Unit,
            _ => continue,
        };
        let cnpj = digits(&r["CNPJ_Companhia"]);
        if let Some(c) = companies.get_mut(&cnpj)
            && seen.insert(code.clone())
        {
            c.listings.push(Listing { code, kind });
        }
    }
    Ok(companies
        .into_values()
        .filter(|c| !c.listings.is_empty())
        .collect())
}

/// Listed funds from the CVM's monthly FII reports (`inf_mensal_fii_YYYY.zip`, one per
/// year; pass several for more history). The ticker comes from the ISIN: BRHGLGCTF004 is
/// HGLG11. A fund is listed when its latest report says it trades on the exchange.
pub fn parse_fii(zips: Vec<Vec<u8>>) -> Result<Vec<Fund>, ImportError> {
    type Key = (String, NaiveDate);
    // The newest version of each fund's month, per file.
    fn newest(rows: Vec<BTreeMap<String, String>>) -> BTreeMap<Key, BTreeMap<String, String>> {
        let mut out: BTreeMap<Key, BTreeMap<String, String>> = BTreeMap::new();
        for r in rows {
            let (Some(cnpj), Some(month)) = (
                r.get("CNPJ_Fundo_Classe").map(|c| digits(c)),
                r.get("Data_Referencia").and_then(|d| date(d)),
            ) else {
                continue;
            };
            let version = |r: &BTreeMap<String, String>| {
                r.get("Versao")
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(0)
            };
            let key = (cnpj, month);
            if out.get(&key).is_none_or(|o| version(&r) >= version(o)) {
                out.insert(key, r);
            }
        }
        out
    }
    let mut general = BTreeMap::new();
    let mut complement = BTreeMap::new();
    let mut balance = BTreeMap::new();
    for bytes in zips {
        let mut zip = open(bytes)?;
        let year = year(&zip, "inf_mensal_fii_geral_")?;
        general.extend(newest(rows(&mut zip, &format!("_geral_{year}.csv"))?));
        complement.extend(newest(rows(&mut zip, &format!("_complemento_{year}.csv"))?));
        balance.extend(newest(rows(
            &mut zip,
            &format!("_ativo_passivo_{year}.csv"),
        )?));
    }
    let empty = BTreeMap::new();
    let mut funds: BTreeMap<String, Fund> = BTreeMap::new();
    for ((cnpj, month), g) in &general {
        let c = complement.get(&(cnpj.clone(), *month)).unwrap_or(&empty);
        let b = balance.get(&(cnpj.clone(), *month)).unwrap_or(&empty);
        let num = |r: &BTreeMap<String, String>, k: &str| r.get(k).and_then(|v| number(v));
        let sum = |keys: &[&str]| keys.iter().filter_map(|k| num(b, k)).sum::<f64>();
        let ticker = g
            .get("Codigo_ISIN")
            .filter(|i| i.starts_with("BR") && i.get(6..9) == Some("CTF"))
            .and_then(|i| i.get(2..6))
            .filter(|t| t.chars().all(|c| c.is_ascii_alphabetic()))
            .map(|t| format!("{}11", t.to_uppercase()));
        let fund = funds.entry(cnpj.clone()).or_insert_with(|| Fund {
            cnpj: cnpj.clone(),
            name: String::new(),
            ticker: String::new(),
            months: Vec::new(),
            vacancy: None,
        });
        // Months come in date order: the latest report decides the name and listing.
        fund.name = g.get("Nome_Fundo_Classe").cloned().unwrap_or_default();
        fund.ticker = match (
            g.get("Mercado_Negociacao_Bolsa").map(String::as_str),
            ticker,
        ) {
            (Some("S"), Some(t)) => t,
            _ => String::new(),
        };
        fund.months.push(FundMonth {
            month: *month,
            received: g
                .get("Data_Entrega")
                .and_then(|d| date(d))
                .unwrap_or(*month),
            nav_per_share: num(c, "Valor_Patrimonial_Cotas"),
            shares: num(c, "Cotas_Emitidas").or_else(|| num(g, "Quantidade_Cotas_Emitidas")),
            holders: num(c, "Total_Numero_Cotistas"),
            assets: num(c, "Valor_Ativo"),
            liabilities: num(b, "Total_Passivo"),
            payable: num(b, "Rendimentos_Distribuir"),
            dividend_yield: num(c, "Percentual_Dividend_Yield_Mes"),
            nav_return: num(c, "Percentual_Rentabilidade_Patrimonial_Mes"),
            admin_fee: num(c, "Percentual_Despesas_Taxa_Administracao"),
            buildings: sum(&[
                "Direitos_Bens_Imoveis",
                "Acoes_Sociedades_Atividades_FII",
                "Cotas_Sociedades_Atividades_FII",
            ]),
            paper: sum(&[
                "CRI",
                "CRI_CRA",
                "LCI",
                "LCI_LCA",
                "LIG",
                "Letras_Hipotecarias",
                "Debentures",
                "Notas_Promissorias",
                "Certificados_Deposito_Valores_Mobiliarios",
                "Cedulas_Debentures",
            ]),
            funds: sum(&["FII"]),
        });
    }
    // Agribusiness funds (Fiagros) file the same report but aren't real-estate funds.
    let fiagro = |f: &Fund| {
        let name = f.name.to_uppercase();
        name.contains("FIAGRO") || name.contains("CADEIAS PROD")
    };
    Ok(funds
        .into_values()
        .filter(|f| !f.ticker.is_empty() && !fiagro(f))
        .collect())
}

/// Each fund's vacancy from the CVM's quarterly FII reports (`inf_trimestral_fii_YYYY.zip`):
/// the empty share of its finished buildings for rent, weighted by area, in its latest
/// quarter. CNPJ (digits) -> fraction (0.12 = 12%).
pub fn parse_fii_vacancy(zips: Vec<Vec<u8>>) -> Result<BTreeMap<String, f64>, ImportError> {
    /// Quarter, version, and each building's (area, vacancy).
    type Filing = (NaiveDate, u32, Vec<(f64, f64)>);
    // CNPJ -> its newest filing seen.
    let mut latest: BTreeMap<String, Filing> = BTreeMap::new();
    for bytes in zips {
        let mut zip = open(bytes)?;
        let year = year(&zip, "inf_trimestral_fii_geral_")?;
        // The full name: "_imovel_" alone also matches the sold-buildings file.
        for r in rows(&mut zip, &format!("inf_trimestral_fii_imovel_{year}.csv"))? {
            if !r
                .get("Classe")
                .is_some_and(|c| c.starts_with("Imóveis para renda acabados"))
            {
                continue;
            }
            let (Some(cnpj), Some(quarter)) = (
                r.get("CNPJ_Fundo_Classe").map(|c| digits(c)),
                r.get("Data_Referencia").and_then(|d| date(d)),
            ) else {
                continue;
            };
            let version = r.get("Versao").and_then(|v| v.parse().ok()).unwrap_or(0);
            let Some(vacancy) = r
                .get("Percentual_Vacancia")
                .and_then(|v| number(v))
                .filter(|v| (0.0..=1.0).contains(v))
            else {
                continue;
            };
            let area = r
                .get("Area")
                .and_then(|a| number(a))
                .unwrap_or(0.0)
                .max(0.0);
            let entry = latest.entry(cnpj).or_insert((quarter, version, Vec::new()));
            if (quarter, version) > (entry.0, entry.1) {
                *entry = (quarter, version, Vec::new());
            }
            if (quarter, version) == (entry.0, entry.1) {
                entry.2.push((area, vacancy));
            }
        }
    }
    Ok(latest
        .into_iter()
        .map(|(cnpj, (_, _, buildings))| {
            let area: f64 = buildings.iter().map(|(a, _)| a).sum();
            let vacancy = if area > 0.0 {
                buildings.iter().map(|(a, v)| a * v).sum::<f64>() / area
            } else {
                buildings.iter().map(|(_, v)| v).sum::<f64>() / buildings.len() as f64
            };
            (cnpj, vacancy)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip(files: &[(&str, &str)]) -> Vec<u8> {
        use std::io::Write;
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in files {
            w.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            // The CVM writes Latin-1.
            let latin1: Vec<u8> = text.chars().map(|c| c as u32 as u8).collect();
            w.write_all(&latin1).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    const HEAD: &str = "CNPJ_CIA;DT_REFER;VERSAO;DENOM_CIA;CD_CVM;GRUPO_DFP;MOEDA;ESCALA_MOEDA;ORDEM_EXERC;DT_INI_EXERC;DT_FIM_EXERC;CD_CONTA;DS_CONTA;VL_CONTA;ST_CONTA_FIXA\n";

    fn lines(rows: &[(&str, &str, &str, &str)]) -> String {
        let mut s = HEAD.to_owned();
        for (version, order, code, rest) in rows {
            s += &format!(
                "11.111.111/0001-11;2025-12-31;{version};ACME S.A.;000001;DF;REAL;MIL;{order};2025-01-01;2025-12-31;{code};{rest};S\n"
            );
        }
        s
    }

    #[test]
    fn reads_a_dfp_keeping_the_newest_version_in_brl() {
        let dre = lines(&[
            (
                "2",
                "ÚLTIMO",
                "3.01",
                "Receita de Venda de Bens e/ou Serviços;1000.0",
            ),
            (
                "2",
                "PENÚLTIMO",
                "3.01",
                "Receita de Venda de Bens e/ou Serviços;800.0",
            ),
            (
                "2",
                "ÚLTIMO",
                "3.05",
                "Resultado Antes do Resultado Financeiro e dos Tributos;200.0",
            ),
            (
                "2",
                "ÚLTIMO",
                "3.11",
                "Lucro/Prejuízo Consolidado do Período;120.0",
            ),
            ("2", "ÚLTIMO", "3.04.01", "Despesas com Vendas;-70.0"),
            (
                "2",
                "ÚLTIMO",
                "3.04.02",
                "Despesas Gerais e Administrativas;-30.0",
            ),
            ("2", "ÚLTIMO", "3.06.02", "Despesas Financeiras;-45.0"),
            // A superseded version must not leak in.
            (
                "1",
                "ÚLTIMO",
                "3.01",
                "Receita de Venda de Bens e/ou Serviços;5.0",
            ),
        ]);
        let bpp = lines(&[
            (
                "2",
                "ÚLTIMO",
                "2.01.04",
                "Empréstimos e Financiamentos;50.0",
            ),
            (
                "2",
                "ÚLTIMO",
                "2.02.01",
                "Empréstimos e Financiamentos;150.0",
            ),
            (
                "2",
                "ÚLTIMO",
                "2.03",
                "Patrimônio Líquido Consolidado;600.0",
            ),
        ]);
        let dfc = lines(&[
            (
                "2",
                "ÚLTIMO",
                "6.01",
                "Caixa Líquido Atividades Operacionais;180.0",
            ),
            (
                "2",
                "ÚLTIMO",
                "6.01.01.02",
                "Depreciação e amortização;30.0",
            ),
            ("2", "ÚLTIMO", "6.02.01", "Imobilizado;-40.0"),
            ("2", "ÚLTIMO", "6.02.02", "Aquisição de intangível;-10.0"),
            ("2", "ÚLTIMO", "6.03.05", "Dividendos pagos;-25.0"),
            ("2", "ÚLTIMO", "6.03.06", "Recompra de ações;-12.0"),
            (
                "2",
                "ÚLTIMO",
                "6.03.07",
                "Alienação de ações em tesouraria;4.0",
            ),
        ]);
        let bytes = zip(&[
            (
                "dfp_cia_aberta_2025.csv",
                "CNPJ_CIA;DT_REFER;VERSAO;DENOM_CIA;CD_CVM;CATEG_DOC;ID_DOC;DT_RECEB;LINK_DOC\n11.111.111/0001-11;2025-12-31;1;ACME S.A.;000001;DFP;1;2026-03-01;x\n11.111.111/0001-11;2025-12-31;2;ACME S.A.;000001;DFP;2;2026-04-10;x\n",
            ),
            ("dfp_cia_aberta_DRE_con_2025.csv", &dre),
            ("dfp_cia_aberta_BPP_con_2025.csv", &bpp),
            ("dfp_cia_aberta_DFC_MI_con_2025.csv", &dfc),
            (
                "dfp_cia_aberta_composicao_capital_2025.csv",
                "CNPJ_CIA;DT_REFER;VERSAO;DENOM_CIA;QT_ACAO_ORDIN_CAP_INTEGR;QT_ACAO_PREF_CAP_INTEGR;QT_ACAO_TOTAL_CAP_INTEGR;QT_ACAO_ORDIN_TESOURO;QT_ACAO_PREF_TESOURO;QT_ACAO_TOTAL_TESOURO\n11.111.111/0001-11;2025-12-31;2;ACME S.A.;1000;500;1500;10;0;10\n",
            ),
        ]);
        let filings = parse_dfp(bytes).unwrap();
        let f = &filings["11111111000111"];
        assert_eq!(f.received, NaiveDate::from_ymd_opt(2026, 4, 10).unwrap());
        assert_eq!(f.period_end, NaiveDate::from_ymd_opt(2025, 12, 31).unwrap());
        let c = &f.current;
        assert_eq!(c.revenue, Some(1_000_000.0), "MIL = thousands");
        assert_eq!(f.prior.revenue, Some(800_000.0));
        assert_eq!(c.ebit, Some(200_000.0));
        assert_eq!(c.net_income, Some(120_000.0));
        assert_eq!(c.total_debt, Some(200_000.0));
        assert_eq!(c.long_term_debt, Some(150_000.0));
        assert_eq!(c.book_equity, Some(600_000.0));
        assert_eq!(c.capex, Some(50_000.0));
        assert_eq!(c.dep_amort, Some(30_000.0));
        assert_eq!(c.dividends_paid, Some(25_000.0));
        assert_eq!(c.sga, Some(100_000.0));
        assert_eq!(c.interest_expense, Some(45_000.0));
        assert_eq!(
            c.buybacks,
            Some(12_000.0),
            "selling treasury shares isn't a buyback"
        );
        assert_eq!(
            (f.shares_on, f.shares_pn),
            (990.0, 500.0),
            "treasury shares left out"
        );
    }

    #[test]
    fn reads_listed_codes_by_their_b3_suffix() {
        let geral = "CNPJ_Companhia;Nome_Empresarial;Situacao_Registro_CVM;Setor_Atividade\n\
            11.111.111/0001-11;ACME S.A.;Ativo;Energia Elétrica\n\
            22.222.222/0001-22;GONE S.A.;Cancelado;Bancos\n";
        let vm = "CNPJ_Companhia;Valor_Mobiliario;Codigo_Negociacao;Mercado;Data_Fim_Negociacao\n\
            11.111.111/0001-11;Ações Ordinárias;ACME3;Bolsa;\n\
            11.111.111/0001-11;Ações Preferenciais;ACME3;Bolsa;\n\
            11.111.111/0001-11;Ações Preferenciais;ACME4;Bolsa;\n\
            11.111.111/0001-11;Units;ACME11;Bolsa;\n\
            11.111.111/0001-11;Ações Preferenciais;ACME5;Bolsa;2020-01-01\n\
            11.111.111/0001-11;Debêntures;;Balcão Organizado;\n\
            22.222.222/0001-22;Ações Ordinárias;GONE3;Bolsa;\n";
        let companies = parse_fca(zip(&[
            ("fca_cia_aberta_2026.csv", "x\n"),
            ("fca_cia_aberta_geral_2026.csv", geral),
            ("fca_cia_aberta_valor_mobiliario_2026.csv", vm),
        ]))
        .unwrap();
        assert_eq!(companies.len(), 1, "cancelled registrations are left out");
        let c = &companies[0];
        assert_eq!(
            (c.name.as_str(), c.sector.as_str()),
            ("ACME S.A.", "Energia Elétrica")
        );
        let got: Vec<_> = c
            .listings
            .iter()
            .map(|l| (l.code.as_str(), l.kind))
            .collect();
        assert_eq!(
            got,
            [
                ("ACME3", ShareKind::On),
                ("ACME4", ShareKind::Pn),
                ("ACME11", ShareKind::Unit)
            ]
        );
    }

    #[test]
    fn reads_listed_funds_from_the_monthly_reports() {
        let general = "Tipo_Fundo_Classe;CNPJ_Fundo_Classe;Data_Referencia;Versao;Data_Entrega;Nome_Fundo_Classe;Codigo_ISIN;Quantidade_Cotas_Emitidas;Mercado_Negociacao_Bolsa\n\
            Classe;11.222.333/0001-44;2026-09-01;1;2026-10-10;LOG FII;BRLOGGCTF004;1000;S\n\
            Classe;11.222.333/0001-44;2026-10-01;1;2026-11-10;LOG FII;BRLOGGCTF004;1000;S\n\
            Classe;11.222.333/0001-44;2026-10-01;2;2026-11-20;LOG FII LOGÍSTICA;BRLOGGCTF004;1000;S\n\
            Classe;55.666.777/0001-88;2026-10-01;1;2026-11-10;PRIVADO FII;BRPRIVCTF001;10;N\n\
            Classe;99.888.777/0001-66;2026-10-01;1;2026-11-10;AGRO CRÉDITO FIAGRO;BRAGROCTF001;10;S\n";
        let complement = "CNPJ_Fundo_Classe;Data_Referencia;Versao;Total_Numero_Cotistas;Valor_Ativo;Cotas_Emitidas;Valor_Patrimonial_Cotas;Percentual_Despesas_Taxa_Administracao;Percentual_Rentabilidade_Patrimonial_Mes;Percentual_Dividend_Yield_Mes\n\
            11.222.333/0001-44;2026-10-01;2;5000;200000;1000;150.5;0.0008;0.001;7.5E-03\n";
        let balance = "CNPJ_Fundo_Classe;Data_Referencia;Versao;Direitos_Bens_Imoveis;Acoes_Sociedades_Atividades_FII;CRI;LCI;FII;Rendimentos_Distribuir;Total_Passivo\n\
            11.222.333/0001-44;2026-10-01;2;150000;10000;5000;;2000;1150;30000\n";
        let z = zip(&[
            ("inf_mensal_fii_geral_2026.csv", general),
            ("inf_mensal_fii_complemento_2026.csv", complement),
            ("inf_mensal_fii_ativo_passivo_2026.csv", balance),
        ]);
        let funds = parse_fii(vec![z]).unwrap();
        assert_eq!(
            funds.len(),
            1,
            "the unlisted fund and the Fiagro are left out"
        );
        let f = &funds[0];
        assert_eq!(f.ticker, "LOGG11");
        assert_eq!(f.cnpj, "11222333000144");
        assert_eq!(f.name, "LOG FII LOGÍSTICA");
        assert_eq!(f.months.len(), 2);
        let m = &f.months[1];
        assert_eq!(m.received, NaiveDate::from_ymd_opt(2026, 11, 20).unwrap());
        assert_eq!(m.nav_per_share, Some(150.5));
        assert_eq!(m.payable, Some(1150.0));
        assert_eq!(m.dividend_yield, Some(0.0075));
        assert_eq!(m.holders, Some(5000.0));
        assert_eq!(m.liabilities, Some(30000.0));
        assert_eq!((m.buildings, m.paper, m.funds), (160000.0, 5000.0, 2000.0));
        // September has no complement or balance rows: shares fall back to the general file.
        assert_eq!(f.months[0].shares, Some(1000.0));
        assert_eq!(f.months[0].nav_per_share, None);
    }

    #[test]
    fn vacancy_is_weighted_by_area_in_the_latest_quarter() {
        let head = "CNPJ_Fundo_Classe;Data_Referencia;Versao;Classe;Nome_Imovel;Area;Percentual_Vacancia\n";
        let text = format!(
            "{head}\
            11.222.333/0001-44;2026-06-30;1;Imóveis para renda acabados;Galpão A;1000;0.5\n\
            11.222.333/0001-44;2026-09-30;1;Imóveis para renda acabados;Galpão A;1000;0.4\n\
            11.222.333/0001-44;2026-09-30;2;Imóveis para renda acabados;Galpão A;1000;0.3\n\
            11.222.333/0001-44;2026-09-30;2;Imóveis para renda acabados;Galpão B;3000;0.1\n\
            11.222.333/0001-44;2026-09-30;2;Imóveis para venda acabados;Loja;500;1\n\
            55.666.777/0001-88;2026-09-30;1;Imóveis para renda acabados;Prédio;;0.2\n"
        );
        let z = zip(&[
            ("inf_trimestral_fii_geral_2026.csv", "CNPJ_Fundo_Classe\n"),
            ("inf_trimestral_fii_alienacao_imovel_2026.csv", head),
            ("inf_trimestral_fii_imovel_2026.csv", &text),
        ]);
        let v = parse_fii_vacancy(vec![z]).unwrap();
        // Version 2 of September: (1000 x 0.3 + 3000 x 0.1) / 4000; the shop for sale is out.
        assert!((v["11222333000144"] - 0.15).abs() < 1e-9);
        assert!(
            (v["55666777000188"] - 0.2).abs() < 1e-9,
            "no area: plain average"
        );
    }

    /// The real monthly FII reports: `JABUTI_FII_DIR` holds inf_mensal_fii_YYYY.zip files.
    /// `cargo test -p jabuti-import real_fii -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_fii_files() {
        let dir = std::env::var("JABUTI_FII_DIR").expect("set JABUTI_FII_DIR");
        let zips: Vec<Vec<u8>> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "zip"))
            .map(|p| std::fs::read(p).unwrap())
            .collect();
        let funds = parse_fii(zips).unwrap();
        println!("{} listed funds", funds.len());
        for t in ["HGLG11", "KNCR11", "MXRF11", "HFOF11"] {
            let f = funds.iter().find(|f| f.ticker == t).unwrap();
            let m = f.months.last().unwrap();
            println!(
                "{t} {} months, last {} kind {} nav {:?} payable {:?} holders {:?}",
                f.months.len(),
                m.month,
                jabuti_core::screener::fii::kind(m),
                m.nav_per_share,
                m.payable,
                m.holders
            );
        }
    }

    /// Checks the parsers on the real public files: `JABUTI_CVM_DIR` must hold
    /// dfp_2025.zip and fca_2026.zip. `cargo test -p jabuti-import real_cvm -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_cvm_files() {
        let dir = std::env::var("JABUTI_CVM_DIR").expect("JABUTI_CVM_DIR");
        let read = |f: &str| std::fs::read(format!("{dir}/{f}")).unwrap();
        let filings = parse_dfp(read("dfp_2025.zip")).unwrap();
        let companies = parse_fca(read("fca_2026.zip")).unwrap();
        println!(
            "{} filings, {} listed companies",
            filings.len(),
            companies.len()
        );
        for c in companies.iter().filter(|c| {
            ["PETR4", "ITUB4", "WEGE3", "VALE3", "TAEE11", "MGLU3"]
                .iter()
                .any(|t| c.listings.iter().any(|l| l.code == *t))
        }) {
            println!("\n{} [{}] {:?}", c.name, c.sector, c.listings);
            println!("{:#?}", filings.get(&c.cnpj));
        }
        let missing = |f: fn(&Financials) -> Option<f64>| {
            companies
                .iter()
                .filter_map(|c| filings.get(&c.cnpj))
                .filter(|x| f(&x.current).is_none())
                .count()
        };
        println!(
            "missing among listed: revenue {} ebit {} equity {} debt {} capex {} d&a {} divs {}",
            missing(|f| f.revenue),
            missing(|f| f.ebit),
            missing(|f| f.book_equity),
            missing(|f| f.total_debt),
            missing(|f| f.capex),
            missing(|f| f.dep_amort),
            missing(|f| f.dividends_paid)
        );
    }
}
