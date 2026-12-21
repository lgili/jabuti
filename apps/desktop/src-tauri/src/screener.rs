//! The stock screener's inputs: the CVM's annual filings and B3's daily price files,
//! downloaded only when the user asks and kept as one JSON file beside the database.
//! A refresh first tries the copy the project site rebuilds every night from the same
//! files (~4 MB instead of ~55 MB), then falls back to downloading them itself.
//! Public market data: nothing of the user's goes out, and nothing here is synced.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use chrono::{Datelike, Local, NaiveDate};
use jabuti_core::screener::fii::{Fund, screen_fiis};
use jabuti_core::screener::{
    Company, PricePoint, Row, Snapshot, Watch, diversifiers, magic_agreement, screen, snapshot,
    watch,
};
use rust_decimal::prelude::ToPrimitive;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

use crate::b3::{download, fetch_day};
use crate::{Db, err};

const CVM: &str = "https://dados.cvm.gov.br/dados/CIA_ABERTA/DOC";
/// The Tesouro Direto's rate history (Tesouro Transparente), for the NTN-B's real yield.
pub(crate) const TESOURO: &str = "https://www.tesourotransparente.gov.br/ckan/dataset/\
    df56aa42-484a-4a59-8184-7676580c81e3/resource/796d2059-14e9-44e3-80c9-2d9e30b405c1/\
    download/PrecoTaxaTesouroDireto.csv";

#[derive(Serialize, Deserialize)]
struct Cache {
    fetched: NaiveDate,
    companies: Vec<Company>,
    /// Listed real-estate funds (FIIs); none in a file saved before they were added.
    #[serde(default)]
    funds: Vec<Fund>,
    /// The ~10-year NTN-B's real yield, what fund yields are compared with.
    #[serde(default)]
    real_rate: Option<f64>,
    /// Every row's place at the download before this one, to tell what fell since.
    #[serde(default)]
    before: BTreeMap<String, Snapshot>,
    /// Code -> closes on the sampled days, oldest first.
    prices: BTreeMap<String, Vec<PricePoint>>,
}

#[derive(Serialize)]
pub struct Screen {
    /// When the data was downloaded; `None` = never.
    fetched: Option<NaiveDate>,
    rows: Vec<Row>,
    /// How closely the Magic Formula's ranking follows the score's (-1 to 1).
    magic_agreement: Option<f64>,
    /// Tickers of stocks not held that would spread the portfolio, best first.
    ideas: Vec<String>,
    /// The real-estate funds (FIIs), scored against funds of the same kind.
    funds: Vec<Row>,
    /// The NTN-B real yield fund yields were compared with.
    real_rate: Option<f64>,
    fund_ideas: Vec<String>,
}

/// The last scoring, so the contribution card can ask again without redoing the 500
/// resamples. Keyed by the download date; a refresh replaces it.
/// Download date, stocks, funds.
type Scored = (NaiveDate, Vec<Row>, Vec<Row>);
static SCORED: Mutex<Option<Scored>> = Mutex::new(None);

/// The scored list from the saved data; `refresh` downloads it again first (about 30 MB).
#[tauri::command]
pub async fn screener<R: Runtime>(app: AppHandle<R>, refresh: bool) -> Result<Screen, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = app
            .path()
            .app_data_dir()
            .map_err(err)?
            .join("screener.json");
        let cache = if refresh {
            let today = Local::now().date_naive();
            let mut cache = match published(today) {
                Some(cache) => cache,
                None => fetch(today)?,
            };
            if let Some(old) = read(&path) {
                let (rows, funds) = scored(&old, false)?;
                cache.before = snapshot(&[rows, funds].concat());
            }
            let tmp = path.with_extension("json.tmp");
            std::fs::write(&tmp, serde_json::to_vec(&cache).map_err(err)?).map_err(err)?;
            std::fs::rename(&tmp, &path).map_err(err)?;
            Some(cache)
        } else {
            read(&path)
        };
        let Some(cache) = cache else {
            return Ok(Screen {
                fetched: None,
                rows: Vec::new(),
                magic_agreement: None,
                ideas: Vec::new(),
                funds: Vec::new(),
                fund_ideas: Vec::new(),
                real_rate: None,
            });
        };
        build(&cache, refresh, &held(&app)?)
    })
    .await
    .map_err(err)?
}

fn build(cache: &Cache, fresh: bool, held: &[(String, f64)]) -> Result<Screen, String> {
    let (rows, funds) = scored(cache, fresh)?;
    Ok(Screen {
        fetched: Some(cache.fetched),
        magic_agreement: magic_agreement(&rows),
        ideas: diversifiers(&rows, held, 4),
        fund_ideas: diversifiers(&funds, held, 4),
        real_rate: cache.real_rate,
        rows,
        funds,
    })
}

/// The screen from a saved download (`screener.json`) for `held`: the web demo's dump.
#[cfg(test)]
pub(crate) fn screen_file(path: &Path, held: &[(String, f64)]) -> Result<Screen, String> {
    build(&read(path).ok_or("unreadable screener file")?, false, held)
}

/// What changed for the stocks and funds the person holds since the download before.
#[tauri::command]
pub async fn screener_alerts<R: Runtime>(app: AppHandle<R>) -> Result<Vec<Watch>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = app
            .path()
            .app_data_dir()
            .map_err(err)?
            .join("screener.json");
        let Some(cache) = read(&path) else {
            return Ok(Vec::new());
        };
        let (rows, funds) = scored(&cache, false)?;
        let held: Vec<String> = held(&app)?.into_iter().map(|(c, _)| c).collect();
        Ok(watch(
            &[rows, funds].concat(),
            &cache.before,
            &held,
            cache.fetched,
        ))
    })
    .await
    .map_err(err)?
}

/// Stocks and funds, scored once per download (`fresh` scores again).
fn scored(cache: &Cache, fresh: bool) -> Result<(Vec<Row>, Vec<Row>), String> {
    let mut memo = SCORED.lock().map_err(err)?;
    if let Some((date, rows, funds)) = memo.as_ref()
        && *date == cache.fetched
        && !fresh
    {
        return Ok((rows.clone(), funds.clone()));
    }
    let rows = screen(&cache.companies, &cache.prices);
    let funds = screen_fiis(&cache.funds, &cache.prices, cache.real_rate);
    *memo = Some((cache.fetched, rows.clone(), funds.clone()));
    Ok((rows, funds))
}

/// (code, value) of every listed holding.
fn held<R: Runtime>(app: &AppHandle<R>) -> Result<Vec<(String, f64)>, String> {
    Ok(app
        .state::<Db>()
        .0
        .lock()
        .map_err(err)?
        .list_holdings()
        .map_err(err)?
        .into_iter()
        .filter_map(|h| Some((h.code?, h.value.to_f64()?)))
        .collect())
}

#[derive(Deserialize)]
struct IssuerFile {
    companies: Vec<IssuerCompany>,
    #[serde(default)]
    funds: Vec<IssuerFund>,
}
#[derive(Deserialize)]
struct IssuerCompany {
    cnpj: String,
    name: String,
    listings: Vec<IssuerListing>,
}
#[derive(Deserialize)]
struct IssuerListing {
    code: String,
}
#[derive(Deserialize)]
struct IssuerFund {
    cnpj: String,
    name: String,
    ticker: String,
}

type Issuers = BTreeMap<String, jabuti_core::irpf::Issuer>;
/// Kept while the file doesn't change: reading it means going through tens of MB.
static ISSUERS: Mutex<Option<(std::time::SystemTime, Issuers)>> = Mutex::new(None);

/// Ticker -> CNPJ and name, from the screener's last download; empty when there is none.
pub fn issuers<R: Runtime>(app: &AppHandle<R>) -> Issuers {
    let Ok(path) = app.path().app_data_dir().map(|d| d.join("screener.json")) else {
        return Issuers::new();
    };
    let Ok(modified) = std::fs::metadata(&path).and_then(|m| m.modified()) else {
        return Issuers::new();
    };
    let mut memo = ISSUERS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, map)) = memo.as_ref().filter(|(at, _)| *at == modified) {
        return map.clone();
    }
    let Some(file) = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<IssuerFile>(&b).ok())
    else {
        return Issuers::new();
    };
    let issuer = |cnpj: &str, name: &str| jabuti_core::irpf::Issuer {
        cnpj: cnpj.into(),
        name: name.into(),
    };
    let mut map = Issuers::new();
    for c in &file.companies {
        for l in &c.listings {
            map.insert(l.code.clone(), issuer(&c.cnpj, &c.name));
        }
    }
    for f in &file.funds {
        map.insert(f.ticker.clone(), issuer(&f.cnpj, &f.name));
    }
    *memo = Some((modified, map.clone()));
    map
}

/// The nightly copy on the project site, built by `.github/workflows/pages.yml`.
const PUBLISHED: &str = "https://lgili.github.io/jabuti/data/screener.json";

/// The site's copy when it is readable by this version and at most 3 days old.
fn published(today: NaiveDate) -> Option<Cache> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .http_status_as_error(false)
        .build()
        .into();
    let cache: Cache = serde_json::from_slice(&download(&agent, PUBLISHED).ok()??).ok()?;
    fresh(&cache, today).then_some(cache)
}

fn fresh(cache: &Cache, today: NaiveDate) -> bool {
    !cache.companies.is_empty()
        && !cache.prices.is_empty()
        && cache.fetched + chrono::Days::new(3) >= today
}

/// A missing or unreadable file (an older format, say) just means downloading again.
fn read(path: &Path) -> Option<Cache> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn fetch(today: NaiveDate) -> Result<Cache, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(300)))
        .http_status_as_error(false)
        .build()
        .into();
    let year = today.year();
    let cvm_zip = |kind: &str, y: i32| {
        let url = format!(
            "{CVM}/{kind}/DADOS/{}_cia_aberta_{y}.zip",
            kind.to_lowercase()
        );
        download(&agent, &url)
    };

    // The registration form is due by the end of May; before that, last year's is complete.
    let fca_year = if today.month() >= 6 { year } else { year - 1 };
    let fca = match cvm_zip("FCA", fca_year)? {
        Some(z) => z,
        None => cvm_zip("FCA", fca_year - 1)?.ok_or("The CVM has no registration file.")?,
    };
    let mut companies = jabuti_import::cvm::parse_fca(fca).map_err(err)?;

    // Annual statements are due by the end of March; until May, last year's file is still
    // filling up, so the year before fills the gaps.
    let years = if today.month() >= 5 {
        vec![year - 1]
    } else {
        vec![year - 1, year - 2]
    };
    let mut filings = BTreeMap::new();
    for y in years {
        let Some(zip) = cvm_zip("DFP", y)? else {
            continue;
        };
        for (cnpj, f) in jabuti_import::cvm::parse_dfp(zip).map_err(err)? {
            filings.entry(cnpj).or_insert(f);
        }
    }
    if filings.is_empty() {
        return Err("The CVM has no annual statements to read.".into());
    }
    for c in &mut companies {
        c.filing = filings.remove(&c.cnpj);
    }

    // Monthly FII reports: this year's and last year's, for twelve months of payouts.
    let mut fii_zips = Vec::new();
    for y in [year, year - 1] {
        let url = format!(
            "https://dados.cvm.gov.br/dados/FII/DOC/INF_MENSAL/DADOS/inf_mensal_fii_{y}.zip"
        );
        fii_zips.extend(download(&agent, &url)?);
    }
    let mut funds = jabuti_import::cvm::parse_fii(fii_zips).map_err(err)?;
    // Vacancy (quarterly reports) and the NTN-B rate refine the FII scores; without them
    // the funds are still scored, so a failed download doesn't stop the update.
    let mut quarterly = Vec::new();
    for y in [year, year - 1] {
        let url = format!(
            "https://dados.cvm.gov.br/dados/FII/DOC/INF_TRIMESTRAL/DADOS/inf_trimestral_fii_{y}.zip"
        );
        quarterly.extend(download(&agent, &url).ok().flatten());
    }
    let vacancy = jabuti_import::cvm::parse_fii_vacancy(quarterly).unwrap_or_default();
    for f in &mut funds {
        f.vacancy = vacancy.get(&f.cnpj).copied();
    }
    let real_rate = download(&agent, TESOURO)
        .ok()
        .flatten()
        .and_then(|csv| jabuti_import::tesouro::ntnb_10y(&csv))
        .map(|(_, rate)| rate);

    let wanted: BTreeSet<&str> = companies
        .iter()
        .flat_map(|c| c.listings.iter().map(|l| l.code.as_str()))
        .chain(funds.iter().map(|f| f.ticker.as_str()))
        .collect();
    // Today and the last day of each of the 12 months before it.
    let first = today.with_day(1).expect("day 1");
    let days: Vec<NaiveDate> = std::iter::once(today)
        .chain((0..12).map(|k| first - chrono::Months::new(k) - chrono::Days::new(1)))
        .collect();
    let files: Vec<Result<Vec<(String, PricePoint)>, String>> = std::thread::scope(|s| {
        let handles: Vec<_> = days
            .iter()
            .map(|&day| {
                let (agent, wanted) = (&agent, &wanted);
                s.spawn(move || {
                    let quotes = jabuti_import::cotahist::parse_zip_traded(&fetch_day(agent, day)?)
                        .map_err(err)?;
                    Ok(quotes
                        .into_iter()
                        .filter(|(q, _)| wanted.contains(q.code.as_str()))
                        .map(|(q, traded)| {
                            let point = PricePoint {
                                date: q.date,
                                close: q.close.to_f64().unwrap_or(f64::NAN),
                                traded: traded.to_f64().unwrap_or(0.0),
                            };
                            (q.code, point)
                        })
                        .collect())
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Err("price download failed".into()))
            })
            .collect()
    });
    let mut prices: BTreeMap<String, Vec<PricePoint>> = BTreeMap::new();
    let mut latest = None;
    for file in files {
        for (code, point) in file? {
            latest = latest.max(Some(point.date));
            prices.entry(code).or_default().push(point);
        }
    }
    for points in prices.values_mut() {
        points.sort_by_key(|p| p.date);
        points.dedup_by_key(|p| p.date);
    }
    // A code that didn't trade on the latest day has no current price.
    prices.retain(|_, p| p.last().map(|p| p.date) == latest);
    Ok(Cache {
        fetched: today,
        companies,
        funds,
        real_rate,
        before: BTreeMap::new(),
        prices,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_recent_full_published_copy_is_used() {
        let day = |d| NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        let mut cache: Cache = serde_json::from_str(
            r#"{"fetched":"2026-12-12","companies":[],"prices":{"PETR4":[]}}"#,
        )
        .unwrap();
        assert!(!fresh(&cache, day(12)), "no companies");
        cache.companies = serde_json::from_str(
            r#"[{"cnpj":"1","name":"A","sector":"x","listings":[],"filing":null}]"#,
        )
        .unwrap();
        assert!(fresh(&cache, day(15)));
        assert!(!fresh(&cache, day(16)), "four days old");
    }

    /// Downloads the real files (~55 MB) and prints the top of the list:
    /// `JABUTI_SCREENER_OUT=/tmp/x.json cargo test -p jabuti-desktop real_screener -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_screener() {
        let cache = fetch(Local::now().date_naive()).unwrap();
        if let Ok(out) = std::env::var("JABUTI_SCREENER_OUT") {
            std::fs::write(out, serde_json::to_vec(&cache).unwrap()).unwrap();
        }
        let rows = screen(&cache.companies, &cache.prices);
        let with_filing = cache
            .companies
            .iter()
            .filter(|c| c.filing.is_some())
            .count();
        println!(
            "{} companies, {with_filing} with filings, {} codes priced, {} rows",
            cache.companies.len(),
            cache.prices.len(),
            rows.len()
        );
        let conv = rows.iter().filter(|r| r.conviction).count();
        let magic = rows.iter().filter(|r| r.magic_rank.is_some()).count();
        let flagged = |k: &str| {
            rows.iter()
                .filter(|r| r.flags.iter().any(|f| f.key == k))
                .count()
        };
        println!(
            "conviction {conv}, magic ranked {magic}, agreement {:?}, manipulation {}, distress {}",
            magic_agreement(&rows),
            flagged("manipulation"),
            flagged("distress")
        );
        for r in rows.iter().take(15).chain(rows.iter().rev().take(5)) {
            println!(
                "{:>3} {:>4?} {} {:<7} {:>6.2} mcap {:>8.1}bi  {:<40} {:?}",
                r.rank,
                r.magic_rank,
                if r.conviction { "*" } else { " " },
                r.ticker,
                r.score,
                r.market_cap / 1e9,
                r.sector.chars().take(40).collect::<String>(),
                r.flags.iter().map(|f| f.key).collect::<Vec<_>>()
            );
        }
        let funds = screen_fiis(&cache.funds, &cache.prices, cache.real_rate);
        let kinds: BTreeMap<&str, usize> = funds.iter().fold(BTreeMap::new(), |mut m, r| {
            *m.entry(r.sector.as_str()).or_default() += 1;
            m
        });
        println!(
            "\n{} funds read, {} with vacancy, NTN-B {:?}, {} scored {kinds:?}, conviction {}",
            cache.funds.len(),
            cache.funds.iter().filter(|f| f.vacancy.is_some()).count(),
            cache.real_rate,
            funds.len(),
            funds.iter().filter(|r| r.conviction).count(),
        );
        for k in ["high_vacancy", "high_leverage", "dy_trap"] {
            let hit: Vec<&str> = funds
                .iter()
                .filter(|r| r.flags.iter().any(|f| f.key == k))
                .map(|r| r.ticker.as_str())
                .collect();
            println!("{k}: {hit:?}");
        }
        for r in funds.iter().take(10) {
            println!(
                "{:>3} {:8} {:6.2} {:14} {}",
                r.rank, r.ticker, r.score, r.sector, r.name
            );
        }
        for t in [
            "PETR4", "VALE3", "ITUB4", "WEGE3", "TAEE11", "MGLU3", "HGLG11", "KNCR11", "MXRF11",
            "XPML11", "HFOF11",
        ] {
            if let Some(r) = rows
                .iter()
                .chain(&funds)
                .find(|r| r.tickers.iter().any(|x| x == t))
            {
                let m: Vec<String> = r
                    .metrics
                    .iter()
                    .map(|m| {
                        format!(
                            "{}={}",
                            m.key,
                            m.value.map_or("-".into(), |v| format!("{v:.3}"))
                        )
                    })
                    .collect();
                println!(
                    "\n{t}: rank {} mcap {:.1}bi price {} | {}",
                    r.rank,
                    r.market_cap / 1e9,
                    r.price,
                    m.join(" ")
                );
            }
        }
    }
}
