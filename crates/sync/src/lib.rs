//! Device sync over the local network, with no server in between.
//!
//! Pairing: the Mac shows a QR code with its address and a fresh 32-byte key. Every
//! connection opens with the pairing id in the clear (which key to use), then a Noise
//! `NNpsk0` handshake: only a device holding the key gets through, and each session has
//! its own keys. After that the two swap the secrets one has and the other lacks (bank
//! aggregator keys), then the phone pulls the Mac's changes and pushes its own, a page at
//! a time, until neither side has anything new.
//!
//! Away from home the phone can't reach the Mac, so both may meet at a relay
//! (`jabuti-relay`) the person runs: the Mac waits there, the phone dials it, and the
//! same Noise session runs through it end to end. The relay sees only ciphertext.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Mutex;
use std::time::Duration;

use jabuti_storage::{Batch, Store, SyncPeer, schema_version};
use serde::{Deserialize, Serialize};

const NOISE: &str = "Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s";
const PROLOGUE: &[u8] = b"jabuti-sync-1";
/// Noise messages are at most 64 KiB, including the 16-byte tag.
const CHUNK: usize = 65_535 - 16;
/// No single message may exceed this (a page of changes is far smaller).
const MAX_MESSAGE: usize = 64 * 1024 * 1024;
const PAGE: usize = 2_000;
pub const DEFAULT_PORT: u16 = 47_375;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    /// The handshake failed: wrong or revoked key.
    NotPaired,
    /// The other device runs a different version of the app.
    Version {
        ours: usize,
        theirs: usize,
    },
    Protocol(String),
    Storage(jabuti_storage::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "network: {e}"),
            Error::NotPaired => write!(f, "this device is not paired (pair it again)"),
            Error::Version { .. } => write!(f, "update Jabuti on both devices to the same version"),
            Error::Protocol(e) => write!(f, "sync: {e}"),
            Error::Storage(e) => write!(f, "storage: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<jabuti_storage::Error> for Error {
    fn from(e: jabuti_storage::Error) -> Self {
        Error::Storage(e)
    }
}

impl From<snow::Error> for Error {
    fn from(_: snow::Error) -> Self {
        Error::NotPaired
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Protocol(e.to_string())
    }
}

/// What the QR code carries. Holding it is being paired: show it only to your phone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invite {
    /// The Mac's name, to show on the phone.
    pub name: String,
    /// Bonjour host name (`Mac.local`), tried before the addresses.
    pub host: Option<String>,
    pub addrs: Vec<String>,
    pub port: u16,
    /// Says which key the connection uses; not secret.
    pub pair: String,
    /// The shared key, hex.
    pub key: String,
    /// Where to meet when the addresses above don't answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<Relay>,
}

/// A relay the Mac waits at, and the token it waits under (hex, 32 bytes). The token
/// only lets a device find the Mac there; the pairing key still guards the data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relay {
    /// `host:port`.
    pub addr: String,
    pub token: String,
}

impl Relay {
    /// A fresh token for `addr`.
    pub fn new(addr: &str) -> Result<Self> {
        Ok(Self {
            addr: addr.into(),
            token: hex(&random::<32>()?),
        })
    }

    pub fn token_bytes(&self) -> Result<jabuti_relay::Token> {
        unhex(&self.token)
    }
}

impl Invite {
    /// A new pairing for `name` reachable at `host`/`addrs`.
    pub fn new(name: &str, host: Option<String>, addrs: Vec<String>, port: u16) -> Result<Self> {
        Ok(Self {
            name: name.into(),
            host,
            addrs,
            port,
            pair: hex(&random::<8>()?),
            key: hex(&random::<32>()?),
            relay: None,
        })
    }

    pub fn key_bytes(&self) -> Result<[u8; 32]> {
        unhex(&self.key)
    }
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).map_err(|e| Error::Protocol(e.to_string()))?;
    Ok(b)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn unhex<const N: usize>(s: &str) -> Result<[u8; N]> {
    let bytes: Vec<u8> = (0..s.len())
        .step_by(2)
        .map(|i| s.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()))
        .collect::<Option<_>>()
        .ok_or_else(|| Error::Protocol("bad key".into()))?;
    bytes
        .try_into()
        .map_err(|_| Error::Protocol("bad key".into()))
}

/// Who is on the other end, sent first by both sides.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub device_id: String,
    pub name: String,
    pub schema: usize,
    /// Swaps secrets; false from versions before it did (they'd reject the message).
    #[serde(default)]
    pub secrets: bool,
    /// The Mac's relay, so a paired phone learns it (or that it's gone) at each sync.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<Relay>,
}

/// A secret both devices should hold, sent only inside the encrypted channel: the
/// keychain entry name and its value.
pub type Secret = (String, String);

/// The secrets this device can share and keeps.
pub trait Secrets {
    fn secrets(&self) -> Vec<Secret>;
    /// Stores those this device lacks; one it already holds stays as it is.
    fn keep(&self, secrets: Vec<Secret>);
}

/// No secrets to share or keep.
impl Secrets for () {
    fn secrets(&self) -> Vec<Secret> {
        Vec::new()
    }
    fn keep(&self, _: Vec<Secret>) {}
}

#[derive(Debug, Serialize, Deserialize)]
enum Request {
    Hello(Hello),
    /// The server's changes after this `seq` of its log.
    Pull {
        after: i64,
    },
    Push(Batch),
    /// The client's secrets; the answer carries the server's.
    Secrets(Vec<Secret>),
    Bye,
}

#[derive(Debug, Serialize, Deserialize)]
enum Response {
    Hello(Hello),
    Batch(Batch),
    Applied(usize),
    Secrets(Vec<Secret>),
}

/// An encrypted, framed channel.
struct Channel {
    stream: TcpStream,
    noise: snow::TransportState,
}

fn write_frame(stream: &mut TcpStream, data: &[u8]) -> Result<()> {
    stream.write_all(&(data.len() as u32).to_be_bytes())?;
    stream.write_all(data)?;
    Ok(())
}

fn read_frame(stream: &mut TcpStream, max: usize) -> Result<Vec<u8>> {
    let mut len = [0u8; 4];
    stream.read_exact(&mut len)?;
    let len = u32::from_be_bytes(len) as usize;
    if len > max {
        return Err(Error::Protocol("message too large".into()));
    }
    let mut buf = vec![0u8; len];
    stream.read_exact(&mut buf)?;
    Ok(buf)
}

impl Channel {
    fn send<T: Serialize>(&mut self, msg: &T) -> Result<()> {
        let plain = serde_json::to_vec(msg)?;
        // Total length first, then the message in encrypted chunks.
        let mut header = [0u8; 64];
        let n = self
            .noise
            .write_message(&(plain.len() as u64).to_be_bytes(), &mut header)?;
        write_frame(&mut self.stream, &header[..n])?;
        let mut out = vec![0u8; CHUNK + 16];
        for chunk in plain.chunks(CHUNK) {
            let n = self.noise.write_message(chunk, &mut out)?;
            write_frame(&mut self.stream, &out[..n])?;
        }
        Ok(())
    }

    fn recv<T: for<'de> Deserialize<'de>>(&mut self) -> Result<T> {
        let mut buf = vec![0u8; CHUNK + 16];
        let frame = read_frame(&mut self.stream, 64)?;
        let n = self.noise.read_message(&frame, &mut buf)?;
        let total = u64::from_be_bytes(
            buf[..n]
                .try_into()
                .map_err(|_| Error::Protocol("bad header".into()))?,
        ) as usize;
        if total > MAX_MESSAGE {
            return Err(Error::Protocol("message too large".into()));
        }
        let mut plain = Vec::with_capacity(total);
        while plain.len() < total {
            let frame = read_frame(&mut self.stream, CHUNK + 16)?;
            let n = self.noise.read_message(&frame, &mut buf)?;
            plain.extend_from_slice(&buf[..n]);
        }
        Ok(serde_json::from_slice(&plain)?)
    }
}

fn builder(key: &[u8; 32]) -> Result<snow::Builder<'_>> {
    let params: snow::params::NoiseParams = NOISE.parse()?;
    Ok(snow::Builder::new(params).psk(0, key)?.prologue(PROLOGUE)?)
}

fn hello(store: &Mutex<Store>, name: &str, relay: Option<Relay>) -> Result<Hello> {
    let store = store
        .lock()
        .map_err(|_| Error::Protocol("storage lock".into()))?;
    Ok(Hello {
        device_id: store.device_id()?,
        name: name.into(),
        schema: schema_version(),
        secrets: true,
        relay,
    })
}

fn check(theirs: &Hello) -> Result<()> {
    if theirs.schema != schema_version() {
        return Err(Error::Version {
            ours: schema_version(),
            theirs: theirs.schema,
        });
    }
    Ok(())
}

fn lock(store: &Mutex<Store>) -> Result<std::sync::MutexGuard<'_, Store>> {
    store
        .lock()
        .map_err(|_| Error::Protocol("storage lock".into()))
}

/// The keys this device accepts, by pairing id.
pub trait Keys {
    fn key(&self, pair: &str) -> Option<[u8; 32]>;
    /// Called once the device on `pair` proved it holds the key and said who it is.
    fn paired(&self, pair: &str, peer: &Hello);
}

/// Serves one connection from a paired device (the Mac's side), arrived directly or
/// through `relay`, which the phone is told about. Returns who synced.
pub fn serve(
    mut stream: TcpStream,
    store: &Mutex<Store>,
    name: &str,
    relay: Option<Relay>,
    keys: &dyn Keys,
    secrets: &dyn Secrets,
) -> Result<Hello> {
    stream.set_read_timeout(Some(Duration::from_secs(60)))?;
    let pair = String::from_utf8(read_frame(&mut stream, 64)?).map_err(|_| Error::NotPaired)?;
    let key = keys.key(&pair).ok_or(Error::NotPaired)?;
    let mut hs = builder(&key)?.build_responder()?;
    let mut buf = vec![0u8; 1024];
    let msg = read_frame(&mut stream, 1024)?;
    hs.read_message(&msg, &mut buf)?;
    let n = hs.write_message(&[], &mut buf)?;
    write_frame(&mut stream, &buf[..n])?;
    let mut ch = Channel {
        stream,
        noise: hs.into_transport_mode()?,
    };

    let Request::Hello(peer) = ch.recv()? else {
        return Err(Error::Protocol("expected hello".into()));
    };
    ch.send(&Response::Hello(hello(store, name, relay)?))?;
    check(&peer)?;
    keys.paired(&pair, &peer);
    loop {
        match ch.recv()? {
            Request::Pull { after } => {
                let batch = lock(store)?.sync_changes(after, &peer.device_id, PAGE)?;
                ch.send(&Response::Batch(batch))?;
            }
            Request::Push(batch) => {
                let n = lock(store)?.sync_apply(&batch, &peer.device_id)?;
                ch.send(&Response::Applied(n))?;
            }
            Request::Secrets(theirs) => {
                secrets.keep(theirs);
                ch.send(&Response::Secrets(secrets.secrets()))?;
            }
            Request::Bye => break,
            Request::Hello(_) => return Err(Error::Protocol("hello twice".into())),
        }
    }
    let s = lock(store)?;
    let known = s
        .sync_peers()?
        .into_iter()
        .find(|p| p.device_id == peer.device_id);
    s.save_sync_peer(&SyncPeer {
        device_id: peer.device_id.clone(),
        name: peer.name.clone(),
        pulled: known.as_ref().map_or(0, |p| p.pulled),
        pushed: known.as_ref().map_or(0, |p| p.pushed),
        last_sync: Some(now_ms()),
    })?;
    Ok(peer)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// What one sync moved.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    pub peer: String,
    pub received: usize,
    pub sent: usize,
    /// The relay the Mac now waits at (`None`: it waits at none), to keep with the invite.
    #[serde(skip)]
    pub relay: Option<Relay>,
}

fn connect(invite: &Invite) -> Result<TcpStream> {
    let mut last = None;
    let hosts = invite.host.iter().chain(&invite.addrs);
    for host in hosts {
        let addrs: Vec<SocketAddr> = match (host.as_str(), invite.port).to_socket_addrs() {
            Ok(a) => a.collect(),
            Err(e) => {
                last = Some(e);
                continue;
            }
        };
        for addr in addrs {
            match TcpStream::connect_timeout(&addr, Duration::from_secs(4)) {
                Ok(s) => return Ok(s),
                Err(e) => last = Some(e),
            }
        }
    }
    if let Some(relay) = &invite.relay {
        // Not at home: the relay's answer says more than the addresses' timeouts.
        return Ok(jabuti_relay::dial(&relay.addr, &relay.token_bytes()?)?);
    }
    Err(Error::Io(
        last.unwrap_or_else(|| std::io::Error::other("no address")),
    ))
}

/// Syncs this device with the one that issued `invite` (the phone's side): pulls its
/// changes, then pushes ours, and remembers how far both got.
pub fn sync_with(
    invite: &Invite,
    store: &Mutex<Store>,
    name: &str,
    secrets: &dyn Secrets,
) -> Result<Report> {
    let mut stream = connect(invite)?;
    stream.set_read_timeout(Some(Duration::from_secs(60)))?;
    write_frame(&mut stream, invite.pair.as_bytes())?;
    let key = invite.key_bytes()?;
    let mut hs = builder(&key)?.build_initiator()?;
    let mut buf = vec![0u8; 1024];
    let n = hs.write_message(&[], &mut buf)?;
    write_frame(&mut stream, &buf[..n])?;
    let msg = read_frame(&mut stream, 1024).map_err(|_| Error::NotPaired)?;
    hs.read_message(&msg, &mut buf)?;
    let mut ch = Channel {
        stream,
        noise: hs.into_transport_mode()?,
    };

    ch.send(&Request::Hello(hello(store, name, None)?))?;
    let Response::Hello(peer) = ch.recv()? else {
        return Err(Error::Protocol("expected hello".into()));
    };
    check(&peer)?;
    if peer.secrets {
        ch.send(&Request::Secrets(secrets.secrets()))?;
        let Response::Secrets(theirs) = ch.recv()? else {
            return Err(Error::Protocol("expected secrets".into()));
        };
        secrets.keep(theirs);
    }
    let mut state = lock(store)?
        .sync_peers()?
        .into_iter()
        .find(|p| p.device_id == peer.device_id)
        .unwrap_or(SyncPeer {
            device_id: peer.device_id.clone(),
            name: peer.name.clone(),
            pulled: 0,
            pushed: 0,
            last_sync: None,
        });
    let mut report = Report {
        peer: peer.name.clone(),
        relay: peer.relay.clone(),
        ..Report::default()
    };

    loop {
        ch.send(&Request::Pull {
            after: state.pulled,
        })?;
        let Response::Batch(batch) = ch.recv()? else {
            return Err(Error::Protocol("expected changes".into()));
        };
        if batch.up_to <= state.pulled {
            break;
        }
        let mut s = lock(store)?;
        report.received += s.sync_apply(&batch, &peer.device_id)?;
        state.pulled = batch.up_to;
        s.save_sync_peer(&state)?; // an interrupted sync resumes here
    }
    loop {
        let batch = lock(store)?.sync_changes(state.pushed, &peer.device_id, PAGE)?;
        if batch.up_to <= state.pushed {
            break;
        }
        let up_to = batch.up_to;
        let count = batch.changes.len();
        ch.send(&Request::Push(batch))?;
        let Response::Applied(_) = ch.recv()? else {
            return Err(Error::Protocol("expected applied".into()));
        };
        report.sent += count;
        state.pushed = up_to;
        lock(store)?.save_sync_peer(&state)?;
    }
    ch.send(&Request::Bye)?;
    state.name = peer.name;
    state.last_sync = Some(now_ms());
    lock(store)?.save_sync_peer(&state)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::Arc;

    struct OneKey(String, [u8; 32], Mutex<Option<Hello>>);

    impl Keys for OneKey {
        fn key(&self, pair: &str) -> Option<[u8; 32]> {
            (pair == self.0).then_some(self.1)
        }
        fn paired(&self, _: &str, peer: &Hello) {
            *self.2.lock().unwrap() = Some(peer.clone());
        }
    }

    /// A keychain in memory.
    #[derive(Default)]
    struct Vault(Mutex<Vec<Secret>>);

    impl Secrets for Vault {
        fn secrets(&self) -> Vec<Secret> {
            self.0.lock().unwrap().clone()
        }
        fn keep(&self, secrets: Vec<Secret>) {
            let mut mine = self.0.lock().unwrap();
            for (name, value) in secrets {
                if !mine.iter().any(|(n, _)| *n == name) {
                    mine.push((name, value));
                }
            }
        }
    }

    #[test]
    fn a_paired_phone_syncs_both_ways_and_a_stranger_does_not() {
        let mac = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
        let phone = Mutex::new(Store::open_in_memory().unwrap());
        let account = jabuti_core_account();
        mac.lock().unwrap().upsert_account(&account).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let invite = Invite::new("Mac", None, vec!["127.0.0.1".into()], port).unwrap();
        let keys = Arc::new(OneKey(
            invite.pair.clone(),
            invite.key_bytes().unwrap(),
            Mutex::new(None),
        ));
        // The Mac has Ana's bank keys and a key of its own for Luiz; the phone, Luiz's.
        let mac_vault = Arc::new(Vault::default());
        mac_vault.keep(vec![
            ("pluggy:Ana".into(), "a".into()),
            ("pluggy:Luiz".into(), "mac".into()),
        ]);
        let phone_vault = Vault::default();
        phone_vault.keep(vec![
            ("pluggy:Luiz".into(), "phone".into()),
            ("pluggy:Bia".into(), "b".into()),
        ]);
        let (m, k, v) = (mac.clone(), keys.clone(), mac_vault.clone());
        let server = std::thread::spawn(move || {
            for stream in listener.incoming().take(3) {
                let _ = serve(stream.unwrap(), &m, "Mac", None, &*k, &*v);
            }
        });

        let report = sync_with(&invite, &phone, "iPhone", &phone_vault).unwrap();
        let sorted = |v: &Vault| {
            let mut s = v.secrets();
            s.sort();
            s
        };
        // Each side gains what it lacked; a key either already had stays.
        let both = |luiz: &str| {
            vec![
                ("pluggy:Ana".to_string(), "a".to_string()),
                ("pluggy:Bia".into(), "b".into()),
                ("pluggy:Luiz".into(), luiz.into()),
            ]
        };
        assert_eq!(sorted(&phone_vault), both("phone"));
        assert_eq!(sorted(&mac_vault), both("mac"));
        assert!(report.received > 0);
        assert_eq!(
            phone.lock().unwrap().list_accounts().unwrap()[0].id,
            account.id
        );
        assert_eq!(keys.2.lock().unwrap().as_ref().unwrap().name, "iPhone");

        // An edit on the phone reaches the Mac; a second sync moves nothing.
        phone
            .lock()
            .unwrap()
            .set_account_prefs(account.id, Some("Conta da casa"), false)
            .unwrap();
        phone
            .lock()
            .unwrap()
            .set_closing_day(account.id, Some(5))
            .unwrap();
        let report = sync_with(&invite, &phone, "iPhone", &()).unwrap();
        assert_eq!((report.received, report.sent), (0, 1));
        assert_eq!(
            mac.lock().unwrap().closing_day(account.id).unwrap(),
            Some(5)
        );
        let names: Vec<String> = mac
            .lock()
            .unwrap()
            .list_accounts()
            .unwrap()
            .into_iter()
            .map(|a| a.name)
            .collect();
        assert_eq!(names, ["Conta da casa"]);

        let mut stranger = invite.clone();
        stranger.key = hex(&[7u8; 32]);
        assert!(matches!(
            sync_with(&stranger, &phone, "iPhone", &phone_vault),
            Err(Error::NotPaired)
        ));
        server.join().unwrap();
    }

    /// One place listening for `peer`, serving `store` for as long as the test runs.
    fn listening(store: &Arc<Mutex<Store>>, name: &'static str) -> Invite {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let invite = Invite::new(name, None, vec!["127.0.0.1".into()], port).unwrap();
        let keys = OneKey(
            invite.pair.clone(),
            invite.key_bytes().unwrap(),
            Mutex::new(None),
        );
        let store = store.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let _ = serve(stream.unwrap(), &store, name, None, &keys, &());
            }
        });
        invite
    }

    #[test]
    fn a_computer_between_a_phone_and_a_server_passes_changes_along() {
        let server = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
        let computer = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
        let phone = Mutex::new(Store::open_in_memory().unwrap());
        let account = jabuti_core_account();
        phone.lock().unwrap().upsert_account(&account).unwrap();
        // The phone dials the computer; the computer dials the server.
        let to_computer = listening(&computer, "Mac");
        let to_server = listening(&server, "server");

        sync_with(&to_computer, &phone, "iPhone", &()).unwrap();
        sync_with(&to_server, &computer, "Mac", &()).unwrap();
        assert_eq!(server.lock().unwrap().list_accounts().unwrap().len(), 1);

        // And back: an edit on the server reaches the phone through the computer.
        server
            .lock()
            .unwrap()
            .set_closing_day(account.id, Some(7))
            .unwrap();
        sync_with(&to_server, &computer, "Mac", &()).unwrap();
        let report = sync_with(&to_computer, &phone, "iPhone", &()).unwrap();
        assert_eq!(report.received, 1);
        assert_eq!(
            phone.lock().unwrap().closing_day(account.id).unwrap(),
            Some(7)
        );
        // Nothing echoes: a second round moves nothing either way.
        let again = sync_with(&to_server, &computer, "Mac", &()).unwrap();
        assert_eq!((again.received, again.sent), (0, 0));
    }

    #[test]
    fn away_from_home_the_phone_syncs_through_the_relay() {
        let relay = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay_addr = relay.local_addr().unwrap().to_string();
        std::thread::spawn(move || jabuti_relay::serve(relay));

        let mac = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
        mac.lock()
            .unwrap()
            .upsert_account(&jabuti_core_account())
            .unwrap();
        let phone = Mutex::new(Store::open_in_memory().unwrap());
        // The Mac's own address is unreachable (port 9 on localhost refuses at once).
        let mut invite = Invite::new("Mac", None, vec!["127.0.0.1".into()], 9).unwrap();
        let r = Relay::new(&relay_addr).unwrap();
        invite.relay = Some(r.clone());
        let keys = OneKey(
            invite.pair.clone(),
            invite.key_bytes().unwrap(),
            Mutex::new(None),
        );
        let m = mac.clone();
        let mac_side = std::thread::spawn(move || {
            let stream = jabuti_relay::wait(&r.addr, &r.token_bytes().unwrap(), &|| true).unwrap();
            serve(stream, &m, "Mac", Some(r), &keys, &()).unwrap()
        });
        std::thread::sleep(Duration::from_millis(200));
        let report = sync_with(&invite, &phone, "iPhone", &()).unwrap();
        assert!(report.received > 0);
        assert_eq!(
            report.relay, invite.relay,
            "the phone hears where the Mac waits"
        );
        assert_eq!(mac_side.join().unwrap().name, "iPhone");
        assert_eq!(phone.lock().unwrap().list_accounts().unwrap().len(), 1);
    }

    fn jabuti_core_account() -> jabuti_core::Account {
        jabuti_core::Account {
            id: "0193b6f0-0000-7000-8000-000000000001".parse().unwrap(),
            name: "Conta corrente".into(),
            institution: "Banco".into(),
            kind: jabuti_core::AccountKind::Checking,
            currency: "BRL".into(),
            balance: "100.00".parse().unwrap(),
            credit_limit: None,
        }
    }
}
