//! Dictation through Handy's local transcription socket on this computer.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use crate::model::{SpeechStart, list, object, text};

const MAXIMUM_MESSAGE: usize = 64 * 1024;
pub const MAXIMUM_AUDIO_CHUNK: usize = 3_200;

fn socket_path() -> PathBuf {
    if let Some(path) = std::env::var_os("FLOTILLA_HANDY_SOCKET") {
        return path.into();
    }
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let data = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local/share"))
    };
    data.join("Handy/transcription-v1.sock")
}

fn failed(request: Option<&str>, code: &str, message: &str, retryable: bool) -> Value {
    json!({"failed": object(json!({"requestID": request, "code": code, "message": message, "retryable": retryable}))})
}

struct Handy(UnixStream);

impl Handy {
    fn connect() -> Option<Self> {
        let stream = UnixStream::connect(socket_path()).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(60))).ok()?;
        stream.set_write_timeout(Some(Duration::from_secs(10))).ok()?;
        let mut handy = Self(stream);
        let hello = handy.exchange(json!({"type": "hello", "version": "1.0.0"}), &["hello"])?;
        (hello["type"] == "hello").then_some(handy)
    }

    fn exchange(&mut self, message: Value, until: &[&str]) -> Option<Value> {
        let payload = message.to_string().into_bytes();
        if payload.len() > MAXIMUM_MESSAGE {
            return None;
        }
        self.0.write_all(&[&(payload.len() as u32).to_be_bytes()[..], &payload].concat()).ok()?;
        loop {
            let mut length = [0; 4];
            self.0.read_exact(&mut length).ok()?;
            let length = u32::from_be_bytes(length) as usize;
            if length == 0 || length > MAXIMUM_MESSAGE {
                return None;
            }
            let mut reply = vec![0; length];
            self.0.read_exact(&mut reply).ok()?;
            let reply: Value = serde_json::from_slice(&reply).ok()?;
            let kind = reply["type"].as_str()?;
            if until.contains(&kind) || kind == "error" || kind == "failed" {
                return Some(reply);
            }
        }
    }
}

/// `(status, models)`, or `None` when Handy isn't reachable.
pub fn capabilities() -> Option<(String, Vec<String>)> {
    let reply = Handy::connect()?.exchange(json!({"type": "capabilities"}), &["capabilities"])?;
    let models = list(&reply["models"]).iter().filter_map(|model| model["id"].as_str().map(Into::into)).collect();
    Some((reply["status"].as_str().unwrap_or("unavailable").into(), models))
}

/// One phone's dictation. Every method returns a `CompanionSpeechEvent`.
#[derive(Default)]
pub struct Speech(Option<Handy>);

impl Speech {
    pub fn capabilities(&self) -> Value {
        match capabilities() {
            Some((status, models)) => json!({"capabilities": {"status": status, "models": models}}),
            None => failed(None, "unavailable", "Handy is unavailable on this computer.", true),
        }
    }

    pub fn start(&mut self, start: &SpeechStart) -> Value {
        // Handy can have restarted since the last dictation.
        self.0 = Handy::connect();
        let message = json!({
            "type": "start", "requestID": start.request, "mode": start.mode,
            "audioFormat": "pcm_s16le_16000_mono", "languageHints": start.language_hints,
            "verbatimTerms": start.verbatim_terms, "spokenCorrections": start.spoken_corrections,
        });
        self.run(&start.request, message, &["started"], "Handy could not start transcription.")
    }

    pub fn audio(&mut self, request: &str, sequence: i64, pcm: &[u8]) -> Value {
        if pcm.len() > MAXIMUM_AUDIO_CHUNK {
            return failed(Some(request), "invalidAudio", "Audio chunk is too large.", false);
        }
        let message = json!({"type": "audio", "requestID": request, "sequence": sequence, "pcm": STANDARD.encode(pcm)});
        self.run(request, message, &["audioAck", "slowDown"], "Handy disconnected.")
    }

    pub fn finish(&mut self, request: &str) -> Value {
        let message = json!({"type": "finish", "requestID": request});
        let event = self.run(request, message, &["final", "cancelled"], "Transcription did not finish.");
        self.0 = None;
        event
    }

    pub fn cancel(&mut self, request: &str) -> Value {
        if let Some(mut handy) = self.0.take() {
            handy.exchange(json!({"type": "cancel", "requestID": request}), &["cancelled", "ack"]);
        }
        json!({"cancelled": {"requestID": request}})
    }

    fn run(&mut self, request: &str, message: Value, until: &[&str], failure: &str) -> Value {
        let Some(reply) = self.0.as_mut().and_then(|handy| handy.exchange(message, until)) else {
            self.0 = None;
            return failed(Some(request), "unavailable", failure, true);
        };
        event(&reply, request)
    }
}

fn event(reply: &Value, request: &str) -> Value {
    match reply["type"].as_str().unwrap_or("") {
        "started" => json!({"started": {"requestID": request, "modelID": text(&reply["modelID"])}}),
        kind @ ("audioAck" | "slowDown") => {
            json!({kind: {"requestID": request, "nextSequence": reply["nextSequence"].as_i64().unwrap_or(0)}})
        }
        "final" => {
            json!({"final": {"requestID": request, "revision": reply["revision"].as_u64().unwrap_or(0), "text": text(&reply["text"])}})
        }
        "cancelled" => json!({"cancelled": {"requestID": request}}),
        _ => {
            let error = &reply["error"];
            failed(
                Some(request),
                error["code"].as_str().unwrap_or("engineFailed"),
                error["message"].as_str().unwrap_or("Handy could not transcribe."),
                error["retryable"].as_bool().unwrap_or(false),
            )
        }
    }
}
