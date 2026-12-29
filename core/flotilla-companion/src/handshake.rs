//! Twin of CompanionKit's `Handshake` and `SecureChannel`, server side.

use chacha20poly1305::aead::{Aead, OsRng, rand_core::RngCore};
use chacha20poly1305::{ChaCha20Poly1305, KeyInit};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};

use crate::PROTOCOL_VERSION;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Pair,
    Resume,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientHello {
    pub version: i64,
    pub mode: Mode,
    #[serde(rename = "macID")]
    pub mac_id: String,
    #[serde(rename = "deviceID")]
    pub device_id: String,
    pub device_name: String,
    #[serde(with = "crate::data")]
    pub device_key: Vec<u8>,
    #[serde(with = "crate::data")]
    pub ephemeral_key: Vec<u8>,
    #[serde(with = "crate::data")]
    pub nonce: Vec<u8>,
    #[serde(with = "crate::data")]
    pub proof: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerHello {
    pub version: i64,
    pub mac_name: String,
    #[serde(with = "crate::data")]
    pub ephemeral_key: Vec<u8>,
    #[serde(with = "crate::data")]
    pub nonce: Vec<u8>,
    #[serde(with = "crate::data")]
    pub signature: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Reject {
    PairingExpired,
    PairingInvalid,
    UnknownDevice,
    Revoked,
    VersionUnsupported,
    WrongMac,
    Malformed,
}

pub fn random32() -> [u8; 32] {
    let mut bytes = [0; 32];
    OsRng.fill_bytes(&mut bytes);
    bytes
}

fn client_transcript(hello: &ClientHello) -> [u8; 32] {
    let mode = match hello.mode {
        Mode::Pair => "pair",
        Mode::Resume => "resume",
    };
    let mut hash = Sha256::new_with_prefix("flotilla-companion-v3");
    for field in [
        hello.mac_id.as_bytes(),
        hello.device_id.as_bytes(),
        hello.device_name.as_bytes(),
        mode.as_bytes(),
        &hello.device_key,
        &hello.ephemeral_key,
        &hello.nonce,
    ] {
        hash.update((field.len() as u32).to_be_bytes());
        hash.update(field);
    }
    hash.finalize().into()
}

/// Constant-time check of a pairing proof against a secret.
pub fn is_valid_pairing_proof(proof: &[u8], transcript: &[u8], secret: &[u8]) -> bool {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(secret).expect("HMAC takes any key length");
    mac.update(transcript);
    mac.verify_slice(proof).is_ok()
}

/// What this machine knows about devices and pairing, consulted mid-handshake.
pub trait Authority {
    fn device_key(&self, device_id: &str) -> Result<Option<Vec<u8>>, Reject>;
    /// Validates a proof against the current pairing secret and consumes it.
    fn verify_pairing(&self, transcript: &[u8], proof: &[u8]) -> Result<(), Reject>;
}

/// Checks a hello and returns the reply plus the encrypted channel.
pub fn respond(
    hello: &ClientHello,
    mac_id: &str,
    mac_name: &str,
    identity: &SigningKey,
    authority: &dyn Authority,
) -> Result<(ServerHello, Sealer, Opener), Reject> {
    if hello.version != PROTOCOL_VERSION {
        return Err(Reject::VersionUnsupported);
    }
    if hello.mac_id != mac_id {
        return Err(Reject::WrongMac);
    }
    let key = |bytes: &[u8]| <[u8; 32]>::try_from(bytes).map_err(|_| Reject::Malformed);
    let device_key = key(&hello.device_key)?;
    let client_ephemeral = key(&hello.ephemeral_key)?;
    key(&hello.nonce)?;

    let transcript = client_transcript(hello);
    match hello.mode {
        Mode::Pair => authority.verify_pairing(&transcript, &hello.proof)?,
        Mode::Resume => {
            let registered = authority.device_key(&hello.device_id)?.ok_or(Reject::UnknownDevice)?;
            let verified = registered == device_key
                && VerifyingKey::from_bytes(&device_key)
                    .ok()
                    .zip(Signature::from_slice(&hello.proof).ok())
                    .is_some_and(|(key, proof)| key.verify_strict(&transcript, &proof).is_ok());
            if !verified {
                return Err(Reject::UnknownDevice);
            }
        }
    }

    let ephemeral = StaticSecret::from(random32());
    let ephemeral_key = PublicKey::from(&ephemeral);
    let nonce = random32();
    let server_transcript: [u8; 32] = Sha256::new()
        .chain_update(transcript)
        .chain_update(ephemeral_key.as_bytes())
        .chain_update(nonce)
        .finalize()
        .into();
    let shared = ephemeral.diffie_hellman(&PublicKey::from(client_ephemeral));
    if !shared.was_contributory() {
        return Err(Reject::Malformed);
    }
    let (sealer, opener) = channel(shared.as_bytes(), &server_transcript);
    let reply = ServerHello {
        version: PROTOCOL_VERSION,
        mac_name: mac_name.into(),
        ephemeral_key: ephemeral_key.as_bytes().to_vec(),
        nonce: nonce.to_vec(),
        signature: identity.sign(&server_transcript).to_bytes().to_vec(),
    };
    Ok((reply, sealer, opener))
}

fn channel(shared: &[u8], salt: &[u8]) -> (Sealer, Opener) {
    let hkdf = Hkdf::<Sha256>::new(Some(salt), shared);
    let cipher = |info: &str| {
        let mut key = [0; 32];
        hkdf.expand(info.as_bytes(), &mut key).expect("32 bytes is a valid HKDF length");
        ChaCha20Poly1305::new(&key.into())
    };
    (Sealer { cipher: cipher("s2c"), counter: 0 }, Opener { cipher: cipher("c2s"), counter: 0 })
}

fn nonce(counter: u64) -> [u8; 12] {
    let mut nonce = [0; 12];
    nonce[4..].copy_from_slice(&counter.to_be_bytes());
    nonce
}

/// Bytes a sealed frame adds: the counter and the authentication tag.
pub const SEAL_OVERHEAD: usize = 24;

pub struct Sealer {
    cipher: ChaCha20Poly1305,
    counter: u64,
}

impl Sealer {
    pub fn seal(&mut self, plaintext: &[u8]) -> Vec<u8> {
        let sealed = self
            .cipher
            .encrypt(&nonce(self.counter).into(), plaintext)
            .expect("frames are far below the ChaCha20 limit");
        let mut frame = self.counter.to_be_bytes().to_vec();
        frame.extend(sealed);
        self.counter += 1;
        frame
    }
}

pub struct Opener {
    cipher: ChaCha20Poly1305,
    counter: u64,
}

impl Opener {
    /// `None` for a replayed, dropped, reordered or forged frame.
    pub fn open(&mut self, frame: &[u8]) -> Option<Vec<u8>> {
        let (counter, body) = frame.split_first_chunk::<8>()?;
        if u64::from_be_bytes(*counter) != self.counter {
            return None;
        }
        let plaintext = self.cipher.decrypt(&nonce(self.counter).into(), body).ok()?;
        self.counter += 1;
        Some(plaintext)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    struct Fixed(Option<Vec<u8>>);
    impl Authority for Fixed {
        fn device_key(&self, _: &str) -> Result<Option<Vec<u8>>, Reject> {
            Ok(self.0.clone())
        }
        fn verify_pairing(&self, transcript: &[u8], proof: &[u8]) -> Result<(), Reject> {
            is_valid_pairing_proof(proof, transcript, b"secret").then_some(()).ok_or(Reject::PairingInvalid)
        }
    }

    fn hello(device: &SigningKey) -> ClientHello {
        let mut hello = ClientHello {
            version: PROTOCOL_VERSION,
            mode: Mode::Resume,
            mac_id: "M".into(),
            device_id: "D".into(),
            device_name: "Phone".into(),
            device_key: device.verifying_key().to_bytes().to_vec(),
            ephemeral_key: PublicKey::from(&StaticSecret::from(random32())).as_bytes().to_vec(),
            nonce: random32().to_vec(),
            proof: vec![],
        };
        hello.proof = device.sign(&client_transcript(&hello)).to_bytes().to_vec();
        hello
    }

    pub fn pairing_proof(transcript: &[u8], secret: &[u8]) -> Vec<u8> {
        let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(secret).unwrap();
        mac.update(transcript);
        mac.finalize().into_bytes().to_vec()
    }

    /// The phone's half: a hello, and the channel once the host has replied.
    pub fn dial(mac_id: &str, device: &SigningKey, secret: Option<&[u8]>) -> (ClientHello, impl FnOnce(&ServerHello) -> (Sealer, Opener)) {
        let ephemeral = StaticSecret::from(random32());
        let mut hello = hello(device);
        hello.mac_id = mac_id.into();
        hello.ephemeral_key = PublicKey::from(&ephemeral).as_bytes().to_vec();
        hello.mode = if secret.is_some() { Mode::Pair } else { Mode::Resume };
        let transcript = client_transcript(&hello);
        hello.proof = match secret {
            Some(secret) => pairing_proof(&transcript, secret),
            None => device.sign(&transcript).to_bytes().to_vec(),
        };
        let open = move |reply: &ServerHello| {
            let salt: [u8; 32] = Sha256::new().chain_update(transcript).chain_update(&reply.ephemeral_key).chain_update(&reply.nonce).finalize().into();
            let theirs = PublicKey::from(<[u8; 32]>::try_from(&reply.ephemeral_key[..]).unwrap());
            let (host, phone) = channel(ephemeral.diffie_hellman(&theirs).as_bytes(), &salt);
            (Sealer { cipher: phone.cipher, counter: 0 }, Opener { cipher: host.cipher, counter: 0 })
        };
        (hello, open)
    }

    #[test]
    fn only_the_registered_key_resumes_and_every_field_is_bound() {
        let mac = SigningKey::from_bytes(&random32());
        let device = SigningKey::from_bytes(&random32());
        let known = Fixed(Some(device.verifying_key().to_bytes().to_vec()));
        let check = |hello: &ClientHello, known: &Fixed| respond(hello, "M", "Mac", &mac, known).err();
        let good = hello(&device);
        assert_eq!(check(&good, &known), None);
        assert_eq!(check(&good, &Fixed(None)), Some(Reject::UnknownDevice));
        assert_eq!(check(&hello(&SigningKey::from_bytes(&random32())), &known), Some(Reject::UnknownDevice));
        assert_eq!(check(&ClientHello { device_name: "Other".into(), ..good.clone() }, &known), Some(Reject::UnknownDevice));
        assert_eq!(check(&ClientHello { version: 5, ..good.clone() }, &known), Some(Reject::VersionUnsupported));
        assert_eq!(check(&ClientHello { mac_id: "X".into(), ..good.clone() }, &known), Some(Reject::WrongMac));
        assert_eq!(check(&ClientHello { nonce: vec![1], ..good.clone() }, &known), Some(Reject::Malformed));
        // A resume signature is not a pairing proof.
        assert_eq!(check(&ClientHello { mode: Mode::Pair, ..good }, &known), Some(Reject::PairingInvalid));
        let mut weak = hello(&device);
        weak.ephemeral_key = vec![0; 32];
        weak.proof = device.sign(&client_transcript(&weak)).to_bytes().to_vec();
        assert_eq!(check(&weak, &known), Some(Reject::Malformed));
    }

    #[test]
    fn a_replayed_or_altered_frame_is_refused() {
        let (mut sealer, _) = channel(&[1; 32], &[2; 32]);
        let mut opener = Opener { cipher: sealer.cipher.clone(), counter: 0 };
        let first = sealer.seal(b"one");
        assert_eq!(opener.open(&first).as_deref(), Some(&b"one"[..]));
        assert_eq!(opener.open(&first), None);
        let mut second = sealer.seal(b"two");
        *second.last_mut().unwrap() ^= 1;
        assert_eq!(opener.open(&second), None);
    }
}
