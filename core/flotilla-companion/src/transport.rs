//! Framing, the listener, and one encrypted connection per phone.

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::handshake::{ClientHello, Opener, Reject, SEAL_OVERHEAD, Sealer, ServerHello};

pub const DEFAULT_PORT: u16 = 48620;
const MAXIMUM_FRAME: usize = 8 * 1024 * 1024;
const MAXIMUM_PLAINTEXT: usize = MAXIMUM_FRAME - SEAL_OVERHEAD;
const MAXIMUM_QUEUED: usize = 16 * 1024 * 1024;
/// A hello is a few hundred bytes; strangers get no more memory than this.
const MAXIMUM_HELLO: usize = 64 * 1024;
const MAXIMUM_HANDSHAKES: usize = 32;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const MINIMUM_COMPRESSION: usize = 16 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Incoming {
    ClientHello {
        #[serde(rename = "_0")]
        hello: ClientHello,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum Outgoing<'a> {
    ServerHello {
        #[serde(rename = "_0")]
        hello: &'a ServerHello,
    },
    ServerReject {
        #[serde(rename = "_0")]
        reject: RejectBody,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RejectBody {
    reason: Reject,
    supported_version: i64,
}

fn read_frame(stream: &mut impl Read, maximum: usize) -> io::Result<Vec<u8>> {
    let mut length = [0; 4];
    stream.read_exact(&mut length)?;
    let length = u32::from_be_bytes(length) as usize;
    if length > maximum {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "frame too large"));
    }
    let mut frame = Vec::new();
    // Grows with what actually arrives, not with what the length claims.
    if stream.take(length as u64).read_to_end(&mut frame)? < length {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(frame)
}

fn write_frame(stream: &mut impl Write, frame: &[u8]) -> io::Result<()> {
    stream.write_all(&[&(frame.len() as u32).to_be_bytes()[..], frame].concat())
}

/// Bounds the whole handshake, not each read, so a peer can't trickle bytes.
struct Deadline<'a>(&'a TcpStream, Instant);

impl Read for Deadline<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = self.1.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.0.set_read_timeout(Some(left))?;
        self.0.read(buffer)
    }
}

fn encode_payload(json: Vec<u8>) -> Option<Vec<u8>> {
    if json.len() > MAXIMUM_PLAINTEXT - 5 {
        return None;
    }
    if json.len() >= MINIMUM_COMPRESSION {
        let mut envelope = vec![1];
        envelope.extend((json.len() as u32).to_be_bytes());
        if lzfse_rust::encode_bytes(&json, &mut envelope).is_ok() && envelope.len() * 10 < json.len() * 9 {
            return Some(envelope);
        }
    }
    Some([&[0], &json[..]].concat())
}

fn decode_payload(mut plaintext: Vec<u8>) -> Option<Vec<u8>> {
    match *plaintext.first()? {
        0 => Some(plaintext.split_off(1)),
        1 => {
            let (length, body) = plaintext[1..].split_first_chunk::<4>()?;
            let length = u32::from_be_bytes(*length) as usize;
            if length == 0 || length > MAXIMUM_PLAINTEXT - 5 {
                return None;
            }
            let mut decoded = Vec::new();
            let mut decoder = lzfse_rust::LzfseRingDecoder::default();
            // One byte more than declared, so a longer stream is noticed but never expanded.
            decoder.reader(body).take(length as u64 + 1).read_to_end(&mut decoded).ok()?;
            (decoded.len() == length).then_some(decoded)
        }
        _ => None,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SendError {
    /// Bigger than one frame may be; the connection is unaffected.
    TooLarge,
    /// The phone isn't keeping up, or is gone.
    Closed,
}

/// The sending half of a connected phone.
pub struct Link {
    sealer: Mutex<(Sealer, Sender<Vec<u8>>)>,
    stream: TcpStream,
    queued: Arc<AtomicUsize>,
}

impl Link {
    pub fn send(&self, message: &Value) -> Result<(), SendError> {
        let json = serde_json::to_vec(message).map_err(|_| SendError::TooLarge)?;
        let plaintext = encode_payload(json).ok_or(SendError::TooLarge)?;
        let size = plaintext.len();
        // Sealed and queued under one lock, so counters match the wire order.
        let mut guard = self.sealer.lock().unwrap();
        if self.queued.load(Ordering::Acquire) + size > MAXIMUM_QUEUED {
            self.close();
            return Err(SendError::Closed);
        }
        let frame = guard.0.seal(&plaintext);
        self.queued.fetch_add(frame.len(), Ordering::AcqRel);
        guard.1.send(frame).map_err(|_| SendError::Closed)
    }

    pub fn close(&self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

/// The receiving half; `next` blocks and returns `None` once the link is over.
pub struct Inbox {
    stream: TcpStream,
    opener: Opener,
}

impl Inbox {
    pub fn next(&mut self) -> Option<Vec<u8>> {
        decode_payload(self.opener.open(&read_frame(&mut self.stream, MAXIMUM_FRAME).ok()?)?)
    }
}

pub type Respond = dyn Fn(&ClientHello) -> Result<(ServerHello, Sealer, Opener), Reject> + Send + Sync;
pub type OnPeer = dyn Fn(ClientHello, Arc<Link>, Inbox) + Send + Sync;

/// Accepts phones until dropped.
pub struct Server {
    pub port: u16,
    stop: Arc<AtomicBool>,
    listener: Option<thread::JoinHandle<()>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // The port must be free when the link is turned back on: paired phones
        // remember it.
        let _ = self.listener.take().map(thread::JoinHandle::join);
    }
}

fn bind(port: u16) -> io::Result<TcpListener> {
    // `[::]` also accepts IPv4, except where IPv6 is switched off.
    TcpListener::bind(("::", port)).or_else(|error| {
        if error.kind() == io::ErrorKind::AddrInUse { Err(error) } else { TcpListener::bind(("0.0.0.0", port)) }
    })
}

impl Server {
    /// Listens on `port`, or on any free port if it is taken.
    pub fn start(port: u16, respond: Arc<Respond>, on_peer: Arc<OnPeer>) -> io::Result<Self> {
        let listener = bind(port).or_else(|_| bind(0))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let handshakes = Arc::new(AtomicUsize::new(0));
        let listener = thread::Builder::new().name("companion-listener".into()).spawn(move || {
            while !stopped.load(Ordering::Acquire) {
                let Ok((stream, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(50));
                    continue;
                };
                if handshakes.load(Ordering::Acquire) >= MAXIMUM_HANDSHAKES {
                    continue;
                }
                handshakes.fetch_add(1, Ordering::AcqRel);
                let (respond, on_peer, handshakes) = (respond.clone(), on_peer.clone(), handshakes.clone());
                thread::spawn(move || {
                    let accepted = accept(stream, &*respond);
                    handshakes.fetch_sub(1, Ordering::AcqRel);
                    if let Ok((hello, link, inbox)) = accepted {
                        on_peer(hello, link, inbox);
                    }
                });
            }
        })?;
        Ok(Self { port, stop, listener: Some(listener) })
    }
}

fn accept(stream: TcpStream, respond: &Respond) -> io::Result<(ClientHello, Arc<Link>, Inbox)> {
    stream.set_nonblocking(false)?;
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;
    socket2::SockRef::from(&stream)
        .set_tcp_keepalive(&socket2::TcpKeepalive::new().with_time(Duration::from_secs(15)))?;
    let first = read_frame(&mut Deadline(&stream, Instant::now() + HANDSHAKE_TIMEOUT), MAXIMUM_HELLO)?;
    let mut writer = stream.try_clone()?;
    let Incoming::ClientHello { hello } = serde_json::from_slice(&first)?;
    let (reply, sealer, opener) = match respond(&hello) {
        Ok(accepted) => accepted,
        Err(reason) => {
            let reject = RejectBody { reason, supported_version: crate::PROTOCOL_VERSION };
            write_frame(&mut writer, &serde_json::to_vec(&Outgoing::ServerReject { reject })?)?;
            // Give the reject a moment to arrive before closing.
            thread::sleep(Duration::from_millis(200));
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    };
    write_frame(&mut writer, &serde_json::to_vec(&Outgoing::ServerHello { hello: &reply })?)?;
    stream.set_read_timeout(None)?;

    let (sender, frames) = mpsc::channel::<Vec<u8>>();
    let queued = Arc::new(AtomicUsize::new(0));
    let outstanding = queued.clone();
    thread::Builder::new().name("companion-writer".into()).spawn(move || {
        for frame in frames {
            if write_frame(&mut writer, &frame).is_err() {
                break;
            }
            outstanding.fetch_sub(frame.len(), Ordering::AcqRel);
        }
        let _ = writer.shutdown(Shutdown::Both);
    })?;
    let link = Link { sealer: Mutex::new((sealer, sender)), stream: stream.try_clone()?, queued };
    Ok((hello, Arc::new(link), Inbox { stream, opener }))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub struct Phone {
        stream: TcpStream,
        channel: (Sealer, Opener),
    }

    impl Phone {
        pub fn connect(port: u16, hello: ClientHello, open: impl FnOnce(&ServerHello) -> (Sealer, Opener)) -> Option<Self> {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            write_frame(&mut stream, &serde_json::to_vec(&Incoming::ClientHello { hello }).unwrap()).unwrap();
            let reply: Value = serde_json::from_slice(&read_frame(&mut stream, MAXIMUM_FRAME).unwrap()).unwrap();
            let reply = serde_json::from_value(reply["serverHello"]["_0"].clone()).ok()?;
            Some(Self { stream, channel: open(&reply) })
        }

        pub fn send(&mut self, message: Value) {
            let payload = encode_payload(message.to_string().into_bytes()).unwrap();
            write_frame(&mut self.stream, &self.channel.0.seal(&payload)).unwrap();
        }

        fn receive(&mut self) -> Option<Value> {
            let frame = read_frame(&mut self.stream, MAXIMUM_FRAME).ok()?;
            serde_json::from_slice(&decode_payload(self.channel.1.open(&frame).unwrap()).unwrap()).ok()
        }

        /// The next message of this kind, skipping others.
        pub fn next(&mut self, kind: &str) -> Value {
            loop {
                let mut message = self.receive().unwrap_or_else(|| panic!("no {kind}"));
                if message[kind].is_object() {
                    return message[kind].take();
                }
            }
        }

        pub fn is_closed(&mut self) -> bool {
            while self.receive().is_some() {}
            true
        }
    }

    #[test]
    fn payloads_round_trip_and_reject_a_false_length() {
        let large = b"flotilla ".repeat(10_000);
        for json in [b"{}".to_vec(), large.clone()] {
            assert_eq!(decode_payload(encode_payload(json.clone()).unwrap()).unwrap(), json);
        }
        let mut lying = encode_payload(large).unwrap();
        assert_eq!(lying[0], 1);
        lying[4] ^= 1;
        assert_eq!(decode_payload(lying), None);
        assert_eq!(decode_payload(vec![1, 0xff, 0xff, 0xff, 0xff, 0]), None);
        assert_eq!(encode_payload(vec![b' '; MAXIMUM_PLAINTEXT]), None);
        assert!(read_frame(&mut &[0xff; 8][..], MAXIMUM_FRAME).is_err());
    }
}
