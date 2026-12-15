//! A meeting point for two Jabuti devices that can't reach each other directly (the
//! phone away from home). The computer keeps a connection open here under a token both
//! devices got at pairing; the phone dials the same token and the relay joins the two
//! connections. What then flows is the sync's own Noise session, end to end between
//! the devices: the relay sees only ciphertext and has no key. Knowing a token lets
//! someone get in the way (a dial that fails), never read or change data.
//!
//! Wire: the client sends `JBRELAY1`, a role byte (`W` wait, `D` dial) and the 32-byte
//! token. A waiting client gets a ping byte every 25 s and answers it; then `GO`, after
//! which the connection is the other device's. A dialer gets `GO` or `NOBODY`.

use std::collections::HashMap;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const DEFAULT_PORT: u16 = 47_376;
pub type Token = [u8; 32];

const MAGIC: &[u8; 8] = b"JBRELAY1";
const WAIT: u8 = b'W';
const DIAL: u8 = b'D';
const PING: u8 = 0;
const GO: u8 = 1;
const NOBODY: u8 = 2;
const PING_EVERY: Duration = Duration::from_secs(25);
const ANSWER_WITHIN: Duration = Duration::from_secs(10);
/// A joined pair with nothing flowing this long is dropped.
const IDLE: Duration = Duration::from_secs(120);
/// shortcut: one global cap, no per-address limit; enough for a household's own relay,
/// add per-IP limits before offering a public one.
const MAX_CONNECTIONS: usize = 256;

fn connect(addr: &str) -> io::Result<TcpStream> {
    let mut last = io::Error::new(ErrorKind::NotFound, "the relay address resolves to nothing");
    for a in addr.to_socket_addrs()? {
        match TcpStream::connect_timeout(&a, Duration::from_secs(8)) {
            Ok(s) => return Ok(s),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn open(addr: &str, role: u8, token: &Token) -> io::Result<TcpStream> {
    let mut s = connect(addr)?;
    let mut head = MAGIC.to_vec();
    head.push(role);
    head.extend_from_slice(token);
    s.write_all(&head)?;
    Ok(s)
}

fn byte(s: &mut TcpStream) -> io::Result<u8> {
    let mut b = [0u8];
    s.read_exact(&mut b)?;
    Ok(b[0])
}

/// The computer's side: waits at the relay until a device dials `token`, then returns
/// the connection to it. Gives up (`Interrupted`) at a ping when `keep()` says so.
pub fn wait(addr: &str, token: &Token, keep: &dyn Fn() -> bool) -> io::Result<TcpStream> {
    let mut s = open(addr, WAIT, token)?;
    // A ping is due every 25 s; silence well past that means the relay is gone.
    s.set_read_timeout(Some(PING_EVERY * 2 + ANSWER_WITHIN))?;
    loop {
        match byte(&mut s)? {
            PING if keep() => s.write_all(&[PING])?,
            PING => return Err(io::Error::new(ErrorKind::Interrupted, "relay changed")),
            GO => {
                s.set_read_timeout(None)?;
                return Ok(s);
            }
            _ => return Err(io::Error::other("unexpected answer from the relay")),
        }
    }
}

/// The phone's side: the connection to the computer waiting under `token`.
pub fn dial(addr: &str, token: &Token) -> io::Result<TcpStream> {
    let mut s = open(addr, DIAL, token)?;
    // The waiting side may be in the middle of a ping.
    s.set_read_timeout(Some(ANSWER_WITHIN * 3))?;
    match byte(&mut s)? {
        GO => {
            s.set_read_timeout(None)?;
            Ok(s)
        }
        NOBODY => Err(io::Error::new(
            ErrorKind::NotFound,
            "the computer isn't connected to the relay (is Jabuti open on it?)",
        )),
        _ => Err(io::Error::other("unexpected answer from the relay")),
    }
}

/// Token -> (which wait, how to hand it a dialer).
type Waiting = Arc<Mutex<HashMap<Token, (u64, Sender<TcpStream>)>>>;

/// Runs the relay on `listener`, forever.
pub fn serve(listener: TcpListener) {
    let waiting = Waiting::default();
    let open = Arc::new(AtomicUsize::new(0));
    for (id, stream) in (1u64..).zip(listener.incoming()) {
        let Ok(stream) = stream else { continue };
        if open.load(Ordering::Relaxed) >= MAX_CONNECTIONS {
            continue; // dropped = closed
        }
        open.fetch_add(1, Ordering::Relaxed);
        let (waiting, open) = (waiting.clone(), open.clone());
        std::thread::spawn(move || {
            let _ = handle(stream, id, &waiting);
            open.fetch_sub(1, Ordering::Relaxed);
        });
    }
}

fn handle(mut s: TcpStream, id: u64, waiting: &Waiting) -> io::Result<()> {
    s.set_read_timeout(Some(ANSWER_WITHIN))?;
    let mut head = [0u8; 41];
    s.read_exact(&mut head)?;
    if &head[..8] != MAGIC {
        return Ok(());
    }
    let token: Token = head[9..].try_into().expect("32 bytes");
    match head[8] {
        WAIT => wait_for_dial(s, id, token, waiting),
        DIAL => {
            let to = lock(waiting).get(&token).map(|(_, tx)| tx.clone());
            match to {
                Some(tx) => match tx.send(s) {
                    Ok(()) => Ok(()),
                    Err(mpsc::SendError(mut s)) => s.write_all(&[NOBODY]),
                },
                None => s.write_all(&[NOBODY]),
            }
        }
        _ => Ok(()),
    }
}

fn lock(w: &Waiting) -> std::sync::MutexGuard<'_, HashMap<Token, (u64, Sender<TcpStream>)>> {
    w.lock().unwrap_or_else(|e| e.into_inner())
}

fn wait_for_dial(mut s: TcpStream, id: u64, token: Token, waiting: &Waiting) -> io::Result<()> {
    let (tx, rx) = mpsc::channel();
    // A newer wait under the same token replaces (and so ends) an older one.
    lock(waiting).insert(token, (id, tx));
    let joined = (|| loop {
        match rx.recv_timeout(PING_EVERY) {
            Ok(mut dialer) => {
                s.write_all(&[GO])?;
                dialer.write_all(&[GO])?;
                return Ok(Some(dialer));
            }
            Err(RecvTimeoutError::Timeout) => {
                s.write_all(&[PING])?;
                if byte(&mut s)? != PING {
                    return Err(io::Error::other("bad ping answer"));
                }
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(None),
        }
    })();
    {
        let mut w = lock(waiting);
        if w.get(&token).is_some_and(|(i, _)| *i == id) {
            w.remove(&token);
        }
    }
    if let Some(dialer) = joined? {
        pipe(s, dialer)?;
    }
    Ok(())
}

/// Copies both ways until either side closes or goes quiet.
fn pipe(a: TcpStream, b: TcpStream) -> io::Result<()> {
    for s in [&a, &b] {
        s.set_read_timeout(Some(IDLE))?;
    }
    let (mut a_in, mut b_out) = (a.try_clone()?, b.try_clone()?);
    let forward = std::thread::spawn(move || {
        let _ = io::copy(&mut a_in, &mut b_out);
        let _ = a_in.shutdown(Shutdown::Both);
        let _ = b_out.shutdown(Shutdown::Both);
    });
    let (mut b_in, mut a_out) = (b, a);
    let _ = io::copy(&mut b_in, &mut a_out);
    let _ = a_out.shutdown(Shutdown::Both);
    let _ = b_in.shutdown(Shutdown::Both);
    let _ = forward.join();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dial_reaches_the_computer_waiting_under_its_token_and_no_other() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        std::thread::spawn(move || serve(listener));

        // Nobody waits yet.
        let err = dial(&addr, &[1; 32]).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::NotFound);

        let a = addr.clone();
        let computer = std::thread::spawn(move || {
            let mut s = wait(&a, &[1; 32], &|| true).unwrap();
            let mut got = [0u8; 5];
            s.read_exact(&mut got).unwrap();
            s.write_all(b"world").unwrap();
            got
        });
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(
            dial(&addr, &[2; 32]).unwrap_err().kind(),
            ErrorKind::NotFound
        );
        let mut phone = dial(&addr, &[1; 32]).unwrap();
        phone.write_all(b"hello").unwrap();
        let mut back = [0u8; 5];
        phone.read_exact(&mut back).unwrap();
        assert_eq!(&back, b"world");
        assert_eq!(&computer.join().unwrap(), b"hello");
    }
}
