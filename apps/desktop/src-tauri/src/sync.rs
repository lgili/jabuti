//! Pairing and syncing with the iPhone over the local network (protocol in `jabuti-sync`).
//!
//! The Mac listens and shows a QR code; the phone scans it once, then syncs whenever it
//! opens on the same network. Keys live in the system keychain on both sides.
//! With a relay set (one the person runs, see docs/relay.md), the Mac also waits there,
//! so the phone syncs away from home too.

use std::collections::HashMap;
use std::net::{TcpListener, UdpSocket};
use std::sync::Mutex;
use std::time::Duration;

use jabuti_storage::{Store, SyncPeer};
use jabuti_sync::{DEFAULT_PORT, Hello, Invite, Keys, Relay, Report, Secret, Secrets, unhex};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use crate::{Db, KEYCHAIN_SERVICE, PluggyCredentials, err, keychain};

/// Settings key: the pairings this Mac accepts, `[{pair, device_id}]` (keys are in the keychain).
const PAIRS: &str = "sync_pairs";
/// Keychain entry on the phone holding the Mac's invite.
const MAC: &str = "sync:mac";
/// Settings key: the relay this Mac waits at, a `Relay` as JSON ("" = none). Its token
/// isn't a key (it only finds the Mac at the relay), so it needn't be in the keychain.
const RELAY: &str = "sync_relay";

#[derive(Default)]
pub struct Pairing {
    /// Shown as a QR code, not used yet.
    pending: Mutex<HashMap<String, [u8; 32]>>,
    port: Mutex<Option<u16>>,
    /// Waiting at the relay right now; the last error if not.
    relay: Mutex<(bool, Option<String>)>,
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

fn relay(store: &Store) -> Option<Relay> {
    serde_json::from_str(&store.setting(RELAY).ok()??).ok()
}

fn save_pairs(store: &Store, pairs: &[Pair]) -> Result<(), String> {
    store
        .set_setting(PAIRS, &serde_json::to_string(pairs).map_err(err)?)
        .map_err(err)
}

struct AppKeys<'a, R: Runtime>(&'a AppHandle<R>);

impl<R: Runtime> Keys for AppKeys<'_, R> {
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
struct AppSecrets<'a, R: Runtime>(&'a AppHandle<R>);

impl<R: Runtime> Secrets for AppSecrets<'_, R> {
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

/// The address phones reach a self-hosted server at (host and port). A container can't
/// tell its own, so the person says it; `None` when they didn't, and pairing says so.
pub struct SyncAddr(pub Option<(String, u16)>);

/// Starts listening for paired devices (once); returns the port.
pub fn listen<R: Runtime>(app: &AppHandle<R>) -> Result<u16, String> {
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
        for stream in listener.incoming().flatten() {
            let app = app.clone();
            std::thread::spawn(move || serve_one(&app, stream));
        }
    });
    *port = Some(p);
    Ok(p)
}

/// Serves one connection from a phone, on the network or through the relay.
fn serve_one<R: Runtime>(app: &AppHandle<R>, stream: std::net::TcpStream) {
    let db = app.state::<Db>();
    let relay = db.0.lock().ok().and_then(|s| relay(&s));
    match jabuti_sync::serve(
        stream,
        &db.0,
        // A server is known by its address: a container's own name is a random id.
        &match app.try_state::<SyncAddr>().and_then(|a| a.0.clone()) {
            Some((host, _)) => host,
            None => device_name(),
        },
        relay,
        &AppKeys(app),
        &AppSecrets(app),
    ) {
        Ok(peer) => {
            let _ = app.emit("synced", &peer.name);
        }
        Err(e) => eprintln!("sync connection: {e}"),
    }
}

/// Keeps this computer waiting at its relay while it has one and a paired phone; each
/// phone that dials in is served on its own thread while the next wait begins.
fn wait_at_relay<R: Runtime>(app: AppHandle<R>) {
    let set = |connected: bool, error: Option<String>| {
        if let Ok(mut s) = app.state::<Pairing>().relay.lock() {
            *s = (connected, error);
        }
    };
    let current = || {
        let store = app.state::<Db>();
        let store = store.0.lock().ok()?;
        if pairs(&store).is_empty() {
            return None;
        }
        relay(&store)
    };
    loop {
        let Some(r) = current() else {
            set(false, None);
            std::thread::sleep(Duration::from_secs(15));
            continue;
        };
        let Ok(token) = r.token_bytes() else {
            set(false, Some("bad relay token: set the relay again".into()));
            std::thread::sleep(Duration::from_secs(60));
            continue;
        };
        // A ping from the relay proves the wait is live; a changed setting ends it.
        let keep = || {
            set(true, None);
            current().as_ref() == Some(&r)
        };
        match jabuti_relay::wait(&r.addr, &token, &keep) {
            Ok(stream) => {
                let app = app.clone();
                std::thread::spawn(move || serve_one(&app, stream));
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => {
                set(false, Some(e.to_string()));
                std::thread::sleep(Duration::from_secs(30));
            }
        }
    }
}

/// Listens at startup when some device is already paired.
pub fn start<R: Runtime>(app: &AppHandle<R>) {
    let paired = app
        .state::<Db>()
        .0
        .lock()
        .map(|s| !pairs(&s).is_empty())
        .unwrap_or(false);
    if paired && let Err(e) = listen(app) {
        eprintln!("sync: cannot listen: {e}");
    }
    let app = app.clone();
    std::thread::spawn(move || wait_at_relay(app));
}

#[derive(Serialize)]
pub struct RelayView {
    /// `host:port`, or none set.
    addr: Option<String>,
    /// Waiting there now (it answers within half a minute of being set).
    connected: bool,
    error: Option<String>,
}

/// The relay this computer waits at, and whether it is reaching it.
#[tauri::command]
pub fn sync_relay<R: Runtime>(app: AppHandle<R>) -> Result<RelayView, String> {
    let addr = relay(&*app.state::<Db>().0.lock().map_err(err)?).map(|r| r.addr);
    let (connected, error) = app.state::<Pairing>().relay.lock().map_err(err)?.clone();
    Ok(RelayView {
        connected: connected && addr.is_some(),
        error: addr.as_ref().and(error),
        addr,
    })
}

/// Sets the relay (`host` or `host:port`; empty = none). Paired phones learn it at their
/// next sync at home; a phone paired from now on gets it in the QR code.
#[tauri::command]
pub fn set_sync_relay<R: Runtime>(app: AppHandle<R>, addr: String) -> Result<(), String> {
    let addr = normalize_relay(&addr)?;
    let store = app.state::<Db>();
    let store = store.0.lock().map_err(err)?;
    let value = match addr {
        None => String::new(),
        // The same token under a new address: one less thing that changes.
        Some(addr) => {
            let relay = match relay(&store) {
                Some(old) => Relay { addr, ..old },
                None => Relay::new(&addr).map_err(err)?,
            };
            serde_json::to_string(&relay).map_err(err)?
        }
    };
    store.set_setting(RELAY, &value).map_err(err)?;
    if let Ok(mut s) = app.state::<Pairing>().relay.lock() {
        *s = (false, None);
    }
    Ok(())
}

fn normalize_relay(addr: &str) -> Result<Option<String>, String> {
    let addr = addr.trim();
    if addr.is_empty() {
        return Ok(None);
    }
    let (host, port) = match addr.rsplit_once(':') {
        Some((h, p)) if !h.ends_with(':') => (
            h,
            p.parse::<u16>()
                .map_err(|_| "the port after ':' must be a number".to_string())?,
        ),
        _ => (addr, jabuti_relay::DEFAULT_PORT),
    };
    if host.is_empty() || host.contains(['/', ' ']) {
        return Err(
            "type the relay as a host name or IP, like relay.example.com or 203.0.113.7:47376"
                .into(),
        );
    }
    Ok(Some(format!("{host}:{port}")))
}

#[derive(Serialize)]
pub struct InviteView {
    /// The text inside the QR code (also pasteable).
    code: String,
    svg: String,
}

/// A new pairing code for a phone (the Mac's side).
#[tauri::command]
pub fn sync_invite<R: Runtime>(app: AppHandle<R>) -> Result<InviteView, String> {
    let mut invite = match app.try_state::<SyncAddr>() {
        Some(addr) => {
            let (host, port) = addr
                .0
                .clone()
                .ok_or("this server has no address for phones: set JABUTI_SYNC_HOST")?;
            listen(&app)?;
            Invite::new(&host, Some(host.clone()), Vec::new(), port)
        }
        None => {
            let port = listen(&app)?;
            let (name, host) = mac_names();
            Invite::new(&name, host, local_addr().into_iter().collect(), port)
        }
    }
    .map_err(err)?;
    invite.relay = relay(&*app.state::<Db>().0.lock().map_err(err)?);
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

/// Syncs with the Mac, keeping in `invite` the relay it now waits at.
fn run_sync<R: Runtime>(app: &AppHandle<R>, invite: &mut Invite) -> Result<Report, String> {
    let report = jabuti_sync::sync_with(
        invite,
        &app.state::<Db>().0,
        &device_name(),
        &AppSecrets(app),
    )
    .map_err(err)?;
    invite.relay = report.relay.clone();
    let _ = app.emit("synced", &report.peer);
    Ok(report)
}

/// Pairs this phone with the Mac whose code was scanned or pasted, syncing at once.
#[tauri::command]
pub async fn pair_with_mac<R: Runtime>(app: AppHandle<R>, code: String) -> Result<Report, String> {
    let mut invite: Invite = serde_json::from_str(code.trim())
        .map_err(|_| "this is not a Jabuti pairing code".to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let report = run_sync(&app, &mut invite)?;
        // Kept only once the Mac accepted it.
        entry(MAC)?
            .set_password(&serde_json::to_string(&invite).map_err(err)?)
            .map_err(err)?;
        Ok(report)
    })
    .await
    .map_err(err)?
}

/// The name of the computer or server this device dials to sync, when it has one.
#[tauri::command]
pub fn sync_server() -> Option<String> {
    let secret = entry(MAC).ok()?.get_password().ok()?;
    Some(serde_json::from_str::<Invite>(&secret).ok()?.name)
}

/// Syncs with the paired Mac; `None` when this device is not paired with one.
#[tauri::command]
pub async fn sync_with_mac<R: Runtime>(app: AppHandle<R>) -> Result<Option<Report>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Ok(secret) = entry(MAC)?.get_password() else {
            return Ok(None);
        };
        let mut invite: Invite = serde_json::from_str(&secret).map_err(err)?;
        let before = invite.relay.clone();
        let report = run_sync(&app, &mut invite)?;
        if invite.relay != before {
            entry(MAC)?
                .set_password(&serde_json::to_string(&invite).map_err(err)?)
                .map_err(err)?;
        }
        Ok(Some(report))
    })
    .await
    .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::normalize_relay;

    #[test]
    fn a_relay_address_gets_the_default_port_and_junk_is_refused() {
        let ok = |a: &str| normalize_relay(a).unwrap();
        assert_eq!(ok("  "), None);
        assert_eq!(
            ok("relay.example.com"),
            Some("relay.example.com:47376".into())
        );
        assert_eq!(ok("203.0.113.7:9000"), Some("203.0.113.7:9000".into()));
        assert!(normalize_relay("host:port").is_err());
        assert!(normalize_relay("https://x/").is_err());
    }
}
