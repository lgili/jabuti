//! Tauri shell: thin. All logic lives in the `jabuti-*` crates; this file only maps
//! commands to them and owns the database handle.

use std::collections::BTreeMap;
use std::sync::Mutex;

use jabuti_core::{Account, demo, net_worth};
use jabuti_storage::Store;
use rust_decimal::Decimal;
use serde::Serialize;
use tauri::{Manager, State};

struct Db(Mutex<Store>);

#[derive(Serialize)]
struct Dashboard {
    accounts: Vec<Account>,
    /// Currency -> total, as decimal strings (summed in Rust, never in JS).
    net_worth: BTreeMap<String, Decimal>,
}

fn db_err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[tauri::command]
fn dashboard(db: State<'_, Db>) -> Result<Dashboard, String> {
    let accounts =
        db.0.lock()
            .map_err(db_err)?
            .list_accounts()
            .map_err(db_err)?;
    Ok(Dashboard {
        net_worth: net_worth(&accounts),
        accounts,
    })
}

#[tauri::command]
fn load_demo_data(db: State<'_, Db>) -> Result<(), String> {
    let store = db.0.lock().map_err(db_err)?;
    if !store.list_accounts().map_err(db_err)?.is_empty() {
        return Err("demo data only loads into an empty database".into());
    }
    for a in demo::accounts() {
        store.upsert_account(&a).map_err(db_err)?;
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let store = Store::open(dir.join("jabuti.db"))?;
            app.manage(Db(Mutex::new(store)));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![dashboard, load_demo_data])
        .run(tauri::generate_context!())
        .expect("error while running Jabuti");
}
