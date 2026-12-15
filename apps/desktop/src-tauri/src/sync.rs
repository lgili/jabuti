//! Pairing and syncing with the iPhone over the local network (protocol in `jabuti-sync`).
//!
//! The Mac listens and shows a QR code; the phone scans it once, then syncs whenever it
//! opens on the same network. Keys live in the system keychain on both sides.

use std::collections::HashMap;
use std::net::{TcpListener, UdpSocket};
use std::sync::Mutex;

use jabuti_storage::{Store, SyncPeer};
use jabuti_sync::{DEFAULT_PORT, Hello, Invite, Keys, Report, Secret, Secrets, unhex};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{Db, KEYCHAIN_SERVICE, PluggyCredentials, err, keychain};

/// Settings key: the pairings this Mac accepts, `[{pair, device_id}]` (keys are in the keychain).
const PAIRS: &str = "sync_pairs";
/// Keychain entry on the phone holding the Mac's invite.
const MAC: &str = "sync:mac";

#[derive(Default)]
pub struct Pairing {
    /// Shown as a QR code, not used yet.
    pending: Mutex<HashMap<String, [u8; 32]>>,
    port: Mutex<Option<u16>>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Pair {
    pair: String,
    device_id: String,
}

fn entry(name: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYCHAIN_SERVICE, name).map_err(err)
}

fn pairs(store: &Store) -> Vec<Pair> {
    store
        .setting(PAIRS)
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}

fn save_pairs(store: &Store, pairs: &[Pair]) -> Result<(), String> {
    store
        .set_setting(PAIRS, &serde_json::to_string(pairs).map_err(err)?)
        .map_err(err)
}

struct AppKeys<'a>(&'a AppHandle);

impl Keys for AppKeys<'_> {
    fn key(&self, pair: &str) -> Option<[u8; 32]> {
        let pairing = self.0.state::<Pairing>();
        if let Some(key) = pairing.pending.lock().ok()?.get(pair) {
            return Some(*key);
        }
        let known = pairs(&*self.0.state::<Db>().0.lock().ok()?)
            .iter()
            .any(|p| p.pair == pair);
        let secret = known
            .then(|| entry(&format!("sync:{pair}")).ok()?.get_password().ok())
            .flatten()?;
        unhex(&secret).ok()
    }

    fn paired(&self, pair: &str, peer: &Hello) {
        let pairing = self.0.state::<Pairing>();
        let Some(key) = pairing
            .pending
            .lock()
            .ok()
            .and_then(|p| p.get(pair).copied())
        else {
            return; // already paired
        };
        let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
        // Out of the pending list only once the keychain has it, or the pairing is lost.
        if let Err(e) =
            entry(&format!("sync:{pair}")).and_then(|e| e.set_password(&hex).map_err(err))
        {
            eprintln!("sync: cannot keep the pairing key: {e}");
            return;
        }
        if let Ok(mut p) = pairing.pending.lock() {
            p.remove(pair);
        }
        if let Ok(store) = self.0.state::<Db>().0.lock() {
            let mut all = pairs(&store);
            all.retain(|p| p.device_id != peer.device_id);
            all.push(Pair {
                pair: pair.into(),
                device_id: peer.device_id.clone(),
            });
            let _ = save_pairs(&store, &all);
        }
        let _ = self.0.emit("sync-paired", &peer.name);
    }
}

/// Pluggy keys travel with the sync, so a second device needn't type them again.
struct AppSecrets<'a>(&'a AppHandle);

impl Secrets for AppSecrets<'_> {
    fn secrets(&self) -> Vec<Secret> {
        let Ok(connections) = self.0.state::<Db>().0.lock().map(|s| s.list_connections()) else {
            return Vec::new();
        };
        let mut owners: Vec<String> = connections
            .unwrap_or_default()
            .into_iter()
            .map(|c| c.owner)
            .collect();
        owners.sort();
        owners.dedup();
        owners
            .into_iter()
            .filter_map(|o| {
                let value = keychain(&o).ok()?.get_password().ok()?;
                Some((format!("pluggy:{o}"), value))
            })
            .collect()
    }

    fn keep(&self, secrets: Vec<Secret>) {
        for (name, value) in secrets {
            // Only Pluggy keys, well formed, and never over one this device has.
            let Some(owner) = name
                .strip_prefix("pluggy:")
                .filter(|o| !o.trim().is_empty())
            else {
                continue;
            };
            if serde_json::from_str::<PluggyCredentials>(&value).is_err() {
                continue;
            }
            let Ok(entry) = keychain(owner) else { continue };
            if entry.get_password().is_err()
                && let Err(e) = entry.set_password(&value)
            {
                eprintln!("sync: cannot keep the Pluggy keys for a person: {e}");
            }
        }
    }
}

/// This computer's display name and Bonjour host, for the phone.
fn mac_names() -> (String, Option<String>) {
    #[cfg(target_os = "macos")]
    {
        let get = |what: &str| {
            std::process::Command::new("scutil")
                .args(["--get", what])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| String::from_utf8(o.stdout).ok())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };
        let host = get("LocalHostName").map(|h| format!("{h}.local"));
        (get("ComputerName").unwrap_or_else(|| "Mac".into()), host)
    }
    #[cfg(not(target_os = "macos"))]
    {
        // Windows sets COMPUTERNAME; Linux exposes the host name under /proc.
        let name = std::env::var("COMPUTERNAME")
            .ok()
            .or_else(|| std::fs::read_to_string("/proc/sys/kernel/hostname").ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Jabuti".into());
        (name, None)
    }
}

fn device_name() -> String {
    if cfg!(target_os = "ios") {
        "iPhone".into()
    } else if cfg!(target_os = "android") {
        "Android".into()
    } else {
        mac_names().0
    }
}

/// The address other devices on this network reach us at (no packet is sent).
fn local_addr() -> Option<String> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then(|| ip.to_string())
}

/// Starts listening for paired devices (once); returns the port.
pub fn listen(app: &AppHandle) -> Result<u16, String> {
    let pairing = app.state::<Pairing>();
    let mut port = pairing.port.lock().map_err(err)?;
    if let Some(p) = *port {
        return Ok(p);
    }
    let listener = TcpListener::bind(("0.0.0.0", DEFAULT_PORT))
        .or_else(|_| TcpListener::bind(("0.0.0.0", 0)))
        .map_err(err)?;
    let p = listener.local_addr().map_err(err)?.port();
    let app = app.clone();
    std::thread::spawn(move || {
        let name = device_name();
        for stream in listener.incoming().flatten() {
            let (app, name) = (app.clone(), name.clone());
            std::thread::spawn(move || {
                let db = app.state::<Db>();
                match jabuti_sync::serve(stream, &db.0, &name, &AppKeys(&app), &AppSecrets(&app)) {
                    Ok(peer) => {
                        let _ = app.emit("synced", &peer.name);
                    }
                    Err(e) => eprintln!("sync connection: {e}"),
                }
            });
        }
    });
    *port = Some(p);
    Ok(p)
}

/// Listens at startup when some device is already paired.
pub fn start(app: &AppHandle) {
    let paired = app
        .state::<Db>()
        .0
        .lock()
        .map(|s| !pairs(&s).is_empty())
        .unwrap_or(false);
    if paired && let Err(e) = listen(app) {
        eprintln!("sync: cannot listen: {e}");
    }
}

#[derive(Serialize)]
pub struct InviteView {
    /// The text inside the QR code (also pasteable).
    code: String,
    svg: String,
}

/// A new pairing code for a phone (the Mac's side).
#[tauri::command]
pub fn sync_invite(app: AppHandle) -> Result<InviteView, String> {
    let port = listen(&app)?;
    let (name, host) = mac_names();
    let invite = Invite::new(&name, host, local_addr().into_iter().collect(), port).map_err(err)?;
    app.state::<Pairing>()
        .pending
        .lock()
        .map_err(err)?
        .insert(invite.pair.clone(), invite.key_bytes().map_err(err)?);
    let code = serde_json::to_string(&invite).map_err(err)?;
    let svg = qrcode::QrCode::new(code.as_bytes())
        .map_err(err)?
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(240, 240)
        .dark_color(qrcode::render::svg::Color("#000000"))
        .light_color(qrcode::render::svg::Color("#ffffff"))
        .build();
    Ok(InviteView { code, svg })
}

/// Devices this one syncs with: phones on the Mac, the Mac on a phone.
#[tauri::command]
pub fn sync_devices(db: State<'_, Db>) -> Result<Vec<SyncPeer>, String> {
    db.0.lock().map_err(err)?.sync_peers().map_err(err)
}

/// Stops syncing with a device and forgets its key.
#[tauri::command]
pub fn unpair_device(db: State<'_, Db>, device_id: String) -> Result<(), String> {
    let store = db.0.lock().map_err(err)?;
    let (gone, kept): (Vec<Pair>, Vec<Pair>) = pairs(&store)
        .into_iter()
        .partition(|p| p.device_id == device_id);
    for p in &gone {
        let _ = entry(&format!("sync:{}", p.pair)).and_then(|e| e.delete_credential().map_err(err));
    }
    if gone.is_empty() {
        // A phone forgetting its Mac.
        let _ = entry(MAC).and_then(|e| e.delete_credential().map_err(err));
    }
    save_pairs(&store, &kept)?;
    store.forget_sync_peer(&device_id).map_err(err)
}

fn run_sync(app: &AppHandle, invite: &Invite) -> Result<Report, String> {
    let report = jabuti_sync::sync_with(
        invite,
        &app.state::<Db>().0,
        &device_name(),
        &AppSecrets(app),
    )
    .map_err(err)?;
    let _ = app.emit("synced", &report.peer);
    Ok(report)
}

/// Pairs this phone with the Mac whose code was scanned or pasted, syncing at once.
#[tauri::command]
pub async fn pair_with_mac(app: AppHandle, code: String) -> Result<Report, String> {
    let invite: Invite = serde_json::from_str(code.trim())
        .map_err(|_| "this is not a Jabuti pairing code".to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let report = run_sync(&app, &invite)?;
        // Kept only once the Mac accepted it.
        entry(MAC)?
            .set_password(&serde_json::to_string(&invite).map_err(err)?)
            .map_err(err)?;
        Ok(report)
    })
    .await
    .map_err(err)?
}

/// Syncs with the paired Mac; `None` when this device is not paired with one.
#[tauri::command]
pub async fn sync_with_mac(app: AppHandle) -> Result<Option<Report>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Ok(secret) = entry(MAC)?.get_password() else {
            return Ok(None);
        };
        let invite: Invite = serde_json::from_str(&secret).map_err(err)?;
        run_sync(&app, &invite).map(Some)
    })
    .await
    .map_err(err)?
}
