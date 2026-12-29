//! JSON-RPC over a WebSocket (RFC 6455) on Codex's private Unix socket.

use std::collections::HashMap;
use std::io::{BufReader, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use crate::handshake::random32;

const MAXIMUM_MESSAGE: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct RpcError {
    /// Set when the server answered and refused, so nothing was carried out.
    pub code: Option<i64>,
    pub message: String,
}

fn lost(message: &str) -> RpcError {
    RpcError { code: None, message: message.into() }
}

pub struct Rpc {
    writer: Mutex<UnixStream>,
    waiting: Mutex<HashMap<i64, Sender<Result<Value, RpcError>>>>,
    next: AtomicI64,
    closed: AtomicBool,
}

fn frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut frame = vec![0x80 | opcode];
    match payload.len() {
        length @ 0..126 => frame.push(0x80 | length as u8),
        length @ 126..=0xffff => {
            frame.push(0x80 | 126);
            frame.extend((length as u16).to_be_bytes());
        }
        length => {
            frame.push(0x80 | 127);
            frame.extend((length as u64).to_be_bytes());
        }
    }
    // Clients must mask.
    let mask = &random32()[..4];
    frame.extend(mask);
    frame.extend(payload.iter().zip(mask.iter().cycle()).map(|(byte, mask)| byte ^ mask));
    frame
}

/// `(final, opcode, payload)`.
fn read_frame(reader: &mut impl Read) -> Option<(bool, u8, Vec<u8>)> {
    let mut head = [0; 2];
    reader.read_exact(&mut head).ok()?;
    let mut length = u64::from(head[1] & 0x7f);
    if length >= 126 {
        let mut extended = [0; 8];
        let start = if length == 126 { 6 } else { 0 };
        reader.read_exact(&mut extended[start..]).ok()?;
        length = u64::from_be_bytes(extended);
    }
    // Servers never mask.
    if length > MAXIMUM_MESSAGE as u64 || head[1] & 0x80 != 0 {
        return None;
    }
    let mut payload = vec![0; length as usize];
    reader.read_exact(&mut payload).ok()?;
    Some((head[0] & 0x80 != 0, head[0] & 0x0f, payload))
}

impl Rpc {
    pub fn connect(socket: &str, on_message: impl Fn(Value) + Send + 'static) -> Result<Arc<Self>, String> {
        let unavailable = |_| "The provider connection is unavailable.".to_owned();
        let mut stream = UnixStream::connect(socket).map_err(unavailable)?;
        stream.set_read_timeout(Some(Duration::from_secs(10))).map_err(unavailable)?;
        stream.set_write_timeout(Some(Duration::from_secs(10))).map_err(unavailable)?;
        let key = STANDARD.encode(&random32()[..16]);
        write!(stream, "GET / HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: {key}\r\n\r\n").map_err(unavailable)?;
        let mut reader = BufReader::new(stream.try_clone().map_err(unavailable)?);
        let mut header = Vec::new();
        while !header.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            reader.read_exact(&mut byte).map_err(unavailable)?;
            header.push(byte[0]);
            if header.len() > 16 * 1024 {
                return Err("The provider returned an invalid response.".into());
            }
        }
        if !header.starts_with(b"HTTP/1.1 101") {
            return Err("The provider returned an invalid response.".into());
        }
        stream.set_read_timeout(None).map_err(unavailable)?;
        let rpc = Arc::new(Self {
            writer: Mutex::new(stream),
            waiting: Mutex::default(),
            next: AtomicI64::new(0),
            closed: AtomicBool::new(false),
        });
        let receiving = rpc.clone();
        std::thread::spawn(move || {
            receiving.receive(reader, on_message);
            receiving.close();
        });
        let ready = rpc.request("initialize", json!({
            "clientInfo": {"name": "flotilla_companion", "version": "1.0"},
            "capabilities": {"experimentalApi": true},
        }));
        ready.and_then(|_| rpc.send(&json!({"method": "initialized"}))).map_err(|error| {
            rpc.close();
            error.message
        })?;
        Ok(rpc)
    }

    fn receive(&self, mut reader: impl Read, on_message: impl Fn(Value)) {
        let mut message = Vec::new();
        while let Some((last, opcode, payload)) = read_frame(&mut reader) {
            match opcode {
                0 | 1 => message.extend(payload),
                9 => {
                    let _ = self.writer.lock().unwrap().write_all(&frame(10, &payload));
                    continue;
                }
                10 => continue,
                _ => return,
            }
            if message.len() > MAXIMUM_MESSAGE {
                return;
            }
            if !last {
                continue;
            }
            let Ok(mut object) = serde_json::from_slice::<Value>(&std::mem::take(&mut message)) else { continue };
            let waiting = object["id"].as_i64().filter(|_| object["method"].is_null());
            match waiting.and_then(|id| self.waiting.lock().unwrap().remove(&id)) {
                Some(reply) => {
                    let error = &object["error"];
                    let _ = reply.send(if error.is_object() {
                        let message = error["message"].as_str().unwrap_or("Provider request failed.").into();
                        Err(RpcError { code: Some(error["code"].as_i64().unwrap_or(0)), message })
                    } else {
                        Ok(object["result"].take())
                    });
                }
                None => on_message(object),
            }
        }
    }

    pub fn request(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let (reply, response) = mpsc::channel();
        self.waiting.lock().unwrap().insert(id, reply);
        let result = self.send(&json!({"id": id, "method": method, "params": params})).and_then(|()| {
            response.recv_timeout(Duration::from_secs(15)).unwrap_or_else(|_| Err(lost("The provider did not respond in time.")))
        });
        self.waiting.lock().unwrap().remove(&id);
        result
    }

    pub fn reply(&self, id: &Value, result: Value) -> Result<(), RpcError> {
        self.send(&json!({"id": id, "result": result}))
    }

    fn send(&self, message: &Value) -> Result<(), RpcError> {
        let unavailable = || lost("The provider connection is unavailable.");
        if self.is_closed() {
            return Err(unavailable());
        }
        let sent = self.writer.lock().unwrap().write_all(&frame(1, message.to_string().as_bytes()));
        sent.map_err(|_| {
            self.close();
            unavailable()
        })
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        let _ = self.writer.lock().unwrap().shutdown(Shutdown::Both);
        // Dropping the senders fails every open request.
        self.waiting.lock().unwrap().clear();
    }
}
