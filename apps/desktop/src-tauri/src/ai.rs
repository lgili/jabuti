//! The in-app assistant: the user's own Claude API key, or a local Ollama, answering
//! questions about their money. It reads data only through the MCP tools, so the same
//! privacy gate (Settings → Your data) decides what it can see.
//!
//! Ollama speaks the same Messages API, so one client serves both.

use std::path::Path;
use std::time::Duration;

use chrono::{Local, NaiveDate};
use jabuti_core::budgets::parse_amount;
use jabuti_core::categories::{CategoryKind, normalize};
use jabuti_mcp::Access;
use jabuti_storage::Store;
use serde::Serialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, Runtime, State};

use crate::{Db, Keychain, err};

const PROVIDER_KEY: &str = "ai_provider";
const MODEL_KEY: &str = "ai_model";
/// Keychain entry for the Claude API key (never in SQLite).
const KEY_ENTRY: &str = "ai:anthropic";
/// Model calls per question; each one may run several tools.
const MAX_STEPS: usize = 8;
/// Ollama's address unless the person sets another (Ollama on another machine).
const OLLAMA: &str = "http://localhost:11434";
const OLLAMA_URL_KEY: &str = "ai_ollama_url";

/// The only Ollama addresses allowed, when managed: the server mode's, set by whoever runs
/// it, so an address one person types can't make the server call its own network. Not
/// managed in the apps, where any address goes.
pub struct OllamaAllowed(pub Vec<String>);

/// `http(s)://host[:port][/path]`, without a trailing slash.
fn ollama_address(input: &str) -> Result<String, String> {
    let url = input.trim().trim_end_matches('/');
    let rest = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
        .unwrap_or("");
    let bad = |c: char| c.is_whitespace() || c.is_control() || "@?#\\".contains(c);
    if rest.is_empty() || rest.starts_with('/') || url.len() > 200 || url.chars().any(bad) {
        return Err("That doesn't look like an Ollama address, e.g. http://localhost:11434".into());
    }
    Ok(url.to_owned())
}

fn ollama_url<R: Runtime>(app: &AppHandle<R>) -> Result<String, String> {
    let saved = app
        .state::<Db>()
        .0
        .lock()
        .map_err(err)?
        .setting(OLLAMA_URL_KEY)
        .map_err(err)?;
    match app.try_state::<OllamaAllowed>() {
        Some(allowed) => saved
            .filter(|u| allowed.0.contains(u))
            .or_else(|| allowed.0.first().cloned())
            .ok_or_else(|| "This server has no Ollama. Use a Claude API key instead.".into()),
        None => Ok(saved.unwrap_or_else(|| OLLAMA.into())),
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Provider {
    Anthropic,
    Ollama,
}

impl Provider {
    fn parse(s: Option<&str>) -> Self {
        if s == Some("ollama") {
            Self::Ollama
        } else {
            Self::Anthropic
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::Ollama => "ollama",
        }
    }

    fn default_model(self) -> &'static str {
        match self {
            Self::Anthropic => "claude-opus-5-5",
            Self::Ollama => "qwen3",
        }
    }
}

#[derive(Serialize)]
pub struct AiChat {
    provider: &'static str,
    model: String,
    has_key: bool,
    access: &'static str,
    ollama_url: String,
}

fn key_entry(service: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(service, KEY_ENTRY).map_err(err)
}

fn api_key(service: &str) -> Result<Option<String>, String> {
    match key_entry(service)?.get_password() {
        Ok(k) => Ok(Some(k)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(err(e)),
    }
}

/// Provider, model and gate as stored; the model falls back to the provider's default.
fn stored(db: &Db) -> Result<(Provider, String, Access), String> {
    let store = db.0.lock().map_err(err)?;
    let provider = Provider::parse(store.setting(PROVIDER_KEY).map_err(err)?.as_deref());
    let model = store
        .setting(MODEL_KEY)
        .map_err(err)?
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| provider.default_model().to_owned());
    let access = Access::parse(
        store
            .setting(jabuti_mcp::ACCESS_KEY)
            .map_err(err)?
            .as_deref(),
    );
    Ok((provider, model, access))
}

#[tauri::command]
pub fn ai_chat<R: Runtime>(
    app: AppHandle<R>,
    db: State<'_, Db>,
    vault: State<'_, Keychain>,
) -> Result<AiChat, String> {
    let (provider, model, access) = stored(&db)?;
    Ok(AiChat {
        provider: provider.as_str(),
        model,
        // No keychain (e.g. Linux without a secret service) still lets Ollama users in.
        has_key: api_key(&vault.0).ok().flatten().is_some(),
        access: access.as_str(),
        ollama_url: ollama_url(&app).unwrap_or_default(),
    })
}

/// `key`: `None` keeps the stored one, `""` removes it. `ollama_url`: `None` keeps it.
#[tauri::command]
pub fn set_ai_chat<R: Runtime>(
    app: AppHandle<R>,
    db: State<'_, Db>,
    vault: State<'_, Keychain>,
    provider: String,
    model: String,
    key: Option<String>,
    ollama_url: Option<String>,
) -> Result<(), String> {
    let model = model.trim();
    if model.len() > 100 || model.chars().any(char::is_control) {
        return Err("That model name doesn't look right.".into());
    }
    if let (Some(_), Some(allowed)) = (&ollama_url, app.try_state::<OllamaAllowed>())
        && allowed.0.is_empty()
    {
        return Err("This server has no Ollama. Use a Claude API key instead.".into());
    }
    let ollama_url = ollama_url.as_deref().map(ollama_address).transpose()?;
    if let (Some(url), Some(allowed)) = (&ollama_url, app.try_state::<OllamaAllowed>())
        && !allowed.0.contains(url)
    {
        return Err("This server only reaches the Ollama addresses its administrator set.".into());
    }
    {
        let store = db.0.lock().map_err(err)?;
        if let Some(url) = &ollama_url {
            store.set_setting(OLLAMA_URL_KEY, url).map_err(err)?;
        }
        store
            .set_setting(PROVIDER_KEY, Provider::parse(Some(&provider)).as_str())
            .map_err(err)?;
        store.set_setting(MODEL_KEY, model).map_err(err)?;
    }
    match key.as_deref().map(str::trim) {
        None => Ok(()),
        Some("") => match key_entry(&vault.0)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(err(e)),
        },
        Some(k) => key_entry(&vault.0)?.set_password(k).map_err(err),
    }
}

/// Sends the conversation (Messages API shape) and returns it with the assistant's turn
/// appended, tool calls and results included. The app keeps the conversation in memory.
#[tauri::command]
pub async fn ai_ask<R: Runtime>(
    app: AppHandle<R>,
    messages: Vec<Value>,
) -> Result<Vec<Value>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let db_path = app.path().app_data_dir().map_err(err)?.join("jabuti.db");
        let (provider, model, access) = stored(&app.state::<Db>())?;
        if access == Access::Off {
            return Err("Turn on AI access first, in Settings → Your data.".into());
        }
        let key = match provider {
            Provider::Anthropic => {
                Some(api_key(&app.state::<Keychain>().0)?.ok_or("Add your Claude API key first.")?)
            }
            Provider::Ollama => None,
        };
        let ollama = match provider {
            Provider::Ollama => ollama_url(&app)?,
            Provider::Anthropic => String::new(),
        };
        let client = Client {
            agent: ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(180)))
                .http_status_as_error(false)
                // An answer can't send the request on to another address.
                .max_redirects(0)
                .build()
                .into(),
            provider,
            model,
            key,
            ollama,
        };
        let system = system(access, Local::now().date_naive());
        converse(&db_path, messages, |m| client.send(&system, m))
    })
    .await
    .map_err(err)?
}

fn system(access: Access, today: NaiveDate) -> String {
    let level = match access {
        Access::Details => "everything: balances, totals, transactions and subscriptions",
        _ => {
            "summaries only: balances, totals per category, money flow, investments, returns and tax on sales; no transaction text"
        }
    };
    format!(
        "You are the assistant inside Jabuti, a personal finance app. Answer the user's questions \
         about their money with the tools. You can't change anything yourself: to suggest a monthly \
         budget or a categorization rule, call propose_budget or propose_rule, and the user sees it \
         with an Apply button. Propose only what they asked for or clearly agreed to. \
         Today is {today}. The user lets you read {level}. Amounts are in each account's currency \
         (usually BRL). Reply in the user's language, briefly, in plain text without Markdown. \
         Never invent numbers: if the tools can't answer, say so. You are not a licensed financial \
         advisor: explain the data, but don't recommend specific investments."
    )
}

/// The MCP tools in the Messages API's shape, plus the in-app-only proposals.
fn api_tools() -> Vec<Value> {
    let category = json!({"type": "string", "description": "Category name as the tools show it, e.g. Groceries"});
    jabuti_mcp::tools()
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| {
            json!({"name": t["name"], "description": t["description"], "input_schema": t["inputSchema"]})
        })
        .chain([
            json!({
                "name": "propose_budget",
                "description": "Suggest a monthly spending limit for an expense category. Nothing changes until the user taps Apply.",
                "input_schema": {"type": "object", "required": ["category", "amount"], "properties": {
                    "category": category,
                    "amount": {"type": "string", "description": "Monthly limit, e.g. 800 or 1200.50"},
                    "currency": {"type": "string", "description": "3-letter code; defaults to BRL"},
                }},
            }),
            json!({
                "name": "propose_rule",
                "description": "Suggest a rule: transactions whose description contains `pattern` (whole words, case and accents ignored) get `category`, from now on and for uncategorized ones. Nothing changes until the user taps Apply.",
                "input_schema": {"type": "object", "required": ["pattern", "category"], "properties": {
                    "pattern": {"type": "string", "description": "Words to match, e.g. \"uber trip\""},
                    "category": category,
                }},
            }),
        ])
        .collect()
}

/// Checks a proposal and fills in what the app needs to apply it; changes nothing.
fn propose(db: &Path, name: &str, input: &Value) -> Result<Value, String> {
    let store = Store::open_read_only(db).map_err(err)?;
    let wanted = input["category"].as_str().unwrap_or("").trim();
    let categories = store.list_categories().map_err(err)?;
    let Some(category) = categories
        .iter()
        .find(|c| c.name.eq_ignore_ascii_case(wanted))
    else {
        let names: Vec<&str> = categories.iter().map(|c| c.name.as_str()).collect();
        return Err(format!(
            "No category named {wanted:?}. Categories: {}",
            names.join(", ")
        ));
    };
    let note = "Shown to the user with Apply and Dismiss buttons. Nothing has changed yet.";
    match name {
        "propose_budget" => {
            if category.kind != CategoryKind::Expense {
                return Err(format!("{} is not an expense category.", category.name));
            }
            let amount = input["amount"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| input["amount"].as_f64().map(|n| n.to_string()))
                .and_then(|a| parse_amount(&a))
                .filter(|a| a.is_sign_positive() && !a.is_zero())
                .ok_or("amount must be a positive number")?;
            let currency = input["currency"]
                .as_str()
                .unwrap_or("BRL")
                .trim()
                .to_uppercase();
            if currency.len() != 3 || !currency.chars().all(|c| c.is_ascii_alphabetic()) {
                return Err("currency must be a 3-letter code like BRL".into());
            }
            let previous = store
                .list_budgets()
                .map_err(err)?
                .into_iter()
                .find(|b| b.category_id == category.id && b.currency == currency)
                .map(|b| b.amount);
            Ok(json!({"note": note, "proposal": {
                "kind": "budget", "category_id": category.id, "category": category.name,
                "currency": currency, "amount": amount, "previous": previous,
            }}))
        }
        _ => {
            let pattern = input["pattern"].as_str().unwrap_or("").trim();
            if normalize(pattern).is_empty() || pattern.chars().count() > 60 {
                return Err("pattern must be a few words from the description".into());
            }
            Ok(json!({"note": note, "proposal": {
                "kind": "rule", "category_id": category.id, "category": category.name, "pattern": pattern,
            }}))
        }
    }
}

/// Models that take server-side fallbacks when a safety check declines a request.
fn takes_fallbacks(model: &str) -> bool {
    [
        "claude-opus-5-5",
        "claude-opus-5",
        "claude-sonnet-5-5",
        "claude-fable-5-1",
        "claude-fable-5-2",
    ]
    .contains(&model)
}

struct Client {
    agent: ureq::Agent,
    provider: Provider,
    model: String,
    key: Option<String>,
    /// Ollama's address, when that's the provider.
    ollama: String,
}

impl Client {
    fn send(&self, system: &str, messages: &[Value]) -> Result<Value, String> {
        let mut body = json!({
            "model": self.model,
            "max_tokens": 16000,
            "system": system,
            "tools": api_tools(),
            "messages": messages,
        });
        let mut req = match self.provider {
            Provider::Anthropic => self
                .agent
                .post("https://api.anthropic.com/v1/messages")
                .header("anthropic-version", "2026-10-21"),
            Provider::Ollama => self
                .agent
                .post(format!("{}/v1/messages", self.ollama))
                .header("anthropic-version", "2023-06-01"),
        };
        if let Some(key) = &self.key {
            req = req.header("x-api-key", key);
        }
        if self.provider == Provider::Anthropic && takes_fallbacks(&self.model) {
            body["fallbacks"] = json!("default");
            req = req.header("anthropic-beta", "server-side-fallback-2026-07-01");
        }
        let mut res = req.send_json(&body).map_err(|e| match e {
            ureq::Error::Timeout(_) => "The assistant took too long to answer.".to_owned(),
            _ if self.provider == Provider::Ollama => {
                "Can't reach Ollama at that address. Is it running?".to_owned()
            }
            e => format!("Can't reach the assistant: {e}"),
        })?;
        let status = res.status().as_u16();
        let reply: Value = res
            .body_mut()
            .read_json()
            .map_err(|_| format!("The assistant sent an unreadable reply (HTTP {status})."))?;
        match status {
            200 => Ok(reply),
            401 => Err("The API key was refused. Check it in the assistant's settings.".into()),
            429 => Err("Too many requests for now. Wait a minute and try again.".into()),
            _ => Err(format!(
                "The assistant failed (HTTP {status}): {}",
                reply["error"]["message"].as_str().unwrap_or("no details")
            )),
        }
    }
}

/// The tool loop: ask, run the tools the model asks for, hand back the results, repeat.
fn converse(
    db: &Path,
    mut messages: Vec<Value>,
    mut send: impl FnMut(&[Value]) -> Result<Value, String>,
) -> Result<Vec<Value>, String> {
    for _ in 0..MAX_STEPS {
        let reply = send(&messages)?;
        if reply["stop_reason"] == "refusal" {
            return Err("The assistant declined to answer that.".into());
        }
        let content = reply["content"].clone();
        messages.push(json!({"role": "assistant", "content": content}));
        let results: Vec<Value> = content
            .as_array()
            .into_iter()
            .flatten()
            .filter(|b| b["type"] == "tool_use")
            .map(|b| {
                let name = b["name"].as_str().unwrap_or("");
                let run = if name.starts_with("propose_") {
                    propose(db, name, &b["input"])
                } else {
                    jabuti_mcp::call(db, name, &b["input"])
                };
                let (text, is_error) =
                    match run {
                        Ok(v) => (v.to_string(), false),
                        Err(e) => (e, true),
                    };
                json!({"type": "tool_result", "tool_use_id": b["id"], "content": text, "is_error": is_error})
            })
            .collect();
        if reply["stop_reason"] != "tool_use" || results.is_empty() {
            return Ok(messages);
        }
        messages.push(json!({"role": "user", "content": results}));
    }
    Err("The assistant needed too many steps. Try a narrower question.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ollama_address_is_just_scheme_host_and_port() {
        for (typed, saved) in [
            ("http://localhost:11434", "http://localhost:11434"),
            (" http://192.168.0.10:11434/ ", "http://192.168.0.10:11434"),
            (
                "https://ollama.example.com/api",
                "https://ollama.example.com/api",
            ),
        ] {
            assert_eq!(ollama_address(typed).unwrap(), saved);
        }
        for bad in [
            "",
            "localhost:11434",
            "ftp://x",
            "http://",
            "http:///x",
            "http://a@b",
            "http://a b",
            "http://x/?q",
        ] {
            assert!(ollama_address(bad).is_err(), "{bad}");
        }
    }
    use jabuti_storage::Store;

    #[test]
    fn tool_calls_run_behind_the_gate_and_come_back_as_results() {
        let dir = std::env::temp_dir().join(format!("jabuti-ai-{}", jabuti_core::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("j.db");
        Store::open(&db)
            .unwrap()
            .set_setting(jabuti_mcp::ACCESS_KEY, "summaries")
            .unwrap();

        let mut calls = 0;
        let out = converse(
            &db,
            vec![json!({"role": "user", "content": "How am I doing?"})],
            |msgs| {
                calls += 1;
                Ok(if calls == 1 {
                    json!({"stop_reason": "tool_use", "content": [
                        {"type": "text", "text": "Let me look."},
                        {"type": "tool_use", "id": "a", "name": "overview", "input": {}},
                        {"type": "tool_use", "id": "b", "name": "transactions", "input": {}},
                    ]})
                } else {
                    assert_eq!(msgs.len(), 3, "question, tool calls, tool results");
                    json!({"stop_reason": "end_turn", "content": [{"type": "text", "text": "Fine."}]})
                })
            },
        )
        .unwrap();

        assert_eq!(out.len(), 4);
        let results = out[2]["content"].as_array().unwrap();
        assert_eq!(results.len(), 2, "both results in one message");
        assert_eq!(results[0]["tool_use_id"], "a");
        assert_eq!(results[0]["is_error"], false);
        assert_eq!(results[1]["is_error"], true, "transactions need 'details'");
        assert_eq!(out[3]["content"][0]["text"], "Fine.");

        let refused = converse(&db, vec![], |_| {
            Ok(json!({"stop_reason": "refusal", "content": []}))
        });
        assert!(refused.is_err());
    }

    #[test]
    fn investment_tools_read_the_demo_portfolio() {
        let dir = std::env::temp_dir().join(format!("jabuti-ai-{}", jabuti_core::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("j.db");
        let mut store = Store::open(&db).unwrap();
        crate::b3::load_demo(&mut store, Local::now().date_naive()).unwrap();
        store
            .set_setting(jabuti_mcp::ACCESS_KEY, "summaries")
            .unwrap();

        let inv = jabuti_mcp::call(&db, "investments", &json!({})).unwrap();
        assert!(inv["holdings"].as_array().unwrap().len() > 3);
        assert!(
            inv["by_class"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["class"] == "reit")
        );
        assert!(!inv["income_by_month"].as_array().unwrap().is_empty());

        let ret = jabuti_mcp::call(&db, "investment_returns", &json!({})).unwrap();
        let windows = ret["windows"].as_array().expect("demo has history");
        assert!(
            windows
                .iter()
                .any(|w| w["key"] == "all" && w["cdi"].is_string())
        );
        let points = ret["points"].as_array().unwrap();
        assert!(points.len() < 40, "month-ends only, got {}", points.len());

        let tax = jabuti_mcp::call(&db, "investment_tax", &json!({"year": 2025})).unwrap();
        assert_eq!(tax["year"], 2025);
        assert_eq!(tax["people"].as_array().unwrap().len(), 1);
        assert!(jabuti_mcp::call(&db, "investment_tax", &json!({"year": 99})).is_err());
    }

    #[test]
    fn proposals_are_checked_and_change_nothing() {
        let dir = std::env::temp_dir().join(format!("jabuti-ai-{}", jabuti_core::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("j.db");
        let store = Store::open(&db).unwrap();
        let rules = store.list_rules().unwrap().len();
        drop(store);

        let ok = propose(
            &db,
            "propose_budget",
            &json!({"category": "groceries", "amount": "1.200,50"}),
        )
        .unwrap();
        assert_eq!(ok["proposal"]["category"], "Groceries");
        assert_eq!(ok["proposal"]["amount"], "1200.50");
        assert_eq!(ok["proposal"]["currency"], "BRL");
        assert!(ok["proposal"]["previous"].is_null());
        assert!(
            propose(
                &db,
                "propose_budget",
                &json!({"category": "Groceries", "amount": "-5"})
            )
            .is_err()
        );
        assert!(
            propose(
                &db,
                "propose_budget",
                &json!({"category": "Salary", "amount": "5"})
            )
            .is_err()
        );
        let missing = propose(
            &db,
            "propose_budget",
            &json!({"category": "Mercado", "amount": "5"}),
        );
        assert!(
            missing.unwrap_err().contains("Groceries"),
            "lists the real names"
        );

        let rule = propose(
            &db,
            "propose_rule",
            &json!({"pattern": " uber ", "category": "Transport"}),
        )
        .unwrap();
        assert_eq!(rule["proposal"]["pattern"], "uber");
        assert!(
            propose(
                &db,
                "propose_rule",
                &json!({"pattern": "  ", "category": "Transport"})
            )
            .is_err()
        );
        assert_eq!(Store::open(&db).unwrap().list_rules().unwrap().len(), rules);
    }

    #[test]
    fn the_api_gets_every_mcp_tool_with_its_schema() {
        let tools = api_tools();
        assert_eq!(tools.len(), 10);
        assert!(tools.iter().all(|t| t["input_schema"]["type"] == "object"));
    }
}
