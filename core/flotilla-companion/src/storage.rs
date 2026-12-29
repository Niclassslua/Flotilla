//! This machine's companion identity, its paired phones, and the current
//! pairing code. Files match the Mac's `CompanionHostStorage`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::handshake::{Authority, Reject, is_valid_pairing_proof, random32};
use crate::now_ms;

pub const PAIRING_LIFETIME_MS: i64 = 5 * 60 * 1000;
const MAXIMUM_FAILED_ATTEMPTS: u32 = 5;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairedDevice {
    pub id: String,
    pub name: String,
    #[serde(with = "crate::data")]
    pub public_key: Vec<u8>,
    /// Milliseconds since 1970, like every date on the wire.
    pub paired_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen: Option<i64>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HostRecord {
    #[serde(rename = "macID")]
    mac_id: String,
    #[serde(with = "crate::data")]
    private_key: Vec<u8>,
}

pub struct Storage {
    directory: PathBuf,
}

impl Storage {
    pub fn new(support: &Path) -> Self {
        Self { directory: support.join("Companion") }
    }

    pub fn load_or_create_host(&self) -> io::Result<(String, SigningKey)> {
        // Only a missing file makes a new identity: replacing one that merely
        // couldn't be read would unpair every phone.
        match fs::read(self.directory.join("host.json")) {
            Ok(bytes) => {
                let record: HostRecord = serde_json::from_slice(&bytes)?;
                let key = <[u8; 32]>::try_from(record.private_key)
                    .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "host.json holds an invalid key"))?;
                Ok((record.mac_id, SigningKey::from_bytes(&key)))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let key = random32();
                let mac_id = uuid::Uuid::new_v4().to_string().to_uppercase();
                self.write("host.json", &HostRecord { mac_id: mac_id.clone(), private_key: key.to_vec() })?;
                Ok((mac_id, SigningKey::from_bytes(&key)))
            }
            Err(error) => Err(error),
        }
    }

    pub fn load_devices(&self) -> Vec<PairedDevice> {
        self.read("devices.json")
    }
    pub fn save_devices(&self, devices: &[PairedDevice]) -> io::Result<()> {
        self.write("devices.json", &devices)
    }
    /// Removed phones, kept so one is told so instead of treated as a stranger.
    pub fn load_revoked(&self) -> HashSet<String> {
        self.read("revoked.json")
    }
    pub fn save_revoked(&self, ids: &HashSet<String>) -> io::Result<()> {
        self.write("revoked.json", ids)
    }

    /// Off until someone turns the link on.
    pub fn load_enabled(&self) -> bool {
        self.read("enabled.json")
    }
    pub fn save_enabled(&self, enabled: bool) -> io::Result<()> {
        self.write("enabled.json", &enabled)
    }

    fn read<T: DeserializeOwned + Default>(&self, name: &str) -> T {
        fs::read(self.directory.join(name))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn write(&self, name: &str, value: &impl Serialize) -> io::Result<()> {
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&self.directory)?;
        let temporary = self.directory.join(format!(".{name}.{}", uuid::Uuid::new_v4()));
        let result = (|| {
            let mut file = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temporary)?;
            file.write_all(&serde_json::to_vec(value)?)?;
            file.sync_all()?;
            fs::rename(&temporary, self.directory.join(name))
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}

struct Pairing {
    secret: [u8; 32],
    expires_at: i64,
    failed_attempts: u32,
}

/// Registered keys and the current pairing secret, consulted mid-handshake.
#[derive(Default)]
pub struct Auth {
    keys: Mutex<(HashMap<String, Vec<u8>>, HashSet<String>)>,
    pairing: Mutex<Option<Pairing>>,
}

impl Auth {
    pub fn set_devices(&self, devices: &[PairedDevice], revoked: &HashSet<String>) {
        let keys = devices.iter().map(|d| (d.id.clone(), d.public_key.clone())).collect();
        *self.keys.lock().unwrap() = (keys, revoked.clone());
    }
    pub fn begin_pairing(&self, secret: [u8; 32], expires_at: i64) {
        *self.pairing.lock().unwrap() = Some(Pairing { secret, expires_at, failed_attempts: 0 });
    }
    pub fn cancel_pairing(&self) {
        *self.pairing.lock().unwrap() = None;
    }
}

impl Authority for Auth {
    fn device_key(&self, device_id: &str) -> Result<Option<Vec<u8>>, Reject> {
        let keys = self.keys.lock().unwrap();
        match keys.0.get(device_id) {
            Some(key) => Ok(Some(key.clone())),
            None if keys.1.contains(device_id) => Err(Reject::Revoked),
            None => Ok(None),
        }
    }

    fn verify_pairing(&self, transcript: &[u8], proof: &[u8]) -> Result<(), Reject> {
        let mut slot = self.pairing.lock().unwrap();
        let pairing = slot.as_mut().ok_or(Reject::PairingInvalid)?;
        if now_ms() >= pairing.expires_at {
            *slot = None;
            return Err(Reject::PairingExpired);
        }
        if !is_valid_pairing_proof(proof, transcript, &pairing.secret) {
            pairing.failed_attempts += 1;
            if pairing.failed_attempts >= MAXIMUM_FAILED_ATTEMPTS {
                *slot = None;
            }
            return Err(Reject::PairingInvalid);
        }
        *slot = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hmac::{Hmac, Mac};
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_code_works_once_expires_and_burns_after_five_failures() {
        let proof = |secret: &[u8]| {
            let mut mac = <Hmac<sha2::Sha256> as Mac>::new_from_slice(secret).unwrap();
            mac.update(b"t");
            mac.finalize().into_bytes().to_vec()
        };
        let good = proof(&[7; 32]);
        let auth = Auth::default();
        auth.begin_pairing([7; 32], now_ms() + 60_000);
        assert_eq!(auth.verify_pairing(b"t", &good), Ok(()));
        assert_eq!(auth.verify_pairing(b"t", &good), Err(Reject::PairingInvalid));
        auth.begin_pairing([7; 32], now_ms() - 1);
        assert_eq!(auth.verify_pairing(b"t", &good), Err(Reject::PairingExpired));
        auth.begin_pairing([7; 32], now_ms() + 60_000);
        for _ in 0..5 {
            assert_eq!(auth.verify_pairing(b"t", b"no"), Err(Reject::PairingInvalid));
        }
        assert_eq!(auth.verify_pairing(b"t", &good), Err(Reject::PairingInvalid));
    }

    #[test]
    fn the_identity_survives_a_restart_and_a_damaged_one_is_not_replaced() {
        let support = std::env::temp_dir().join(format!("companion-{}", uuid::Uuid::new_v4()));
        let storage = Storage::new(&support);
        let (id, key) = storage.load_or_create_host().unwrap();
        let (again, same) = storage.load_or_create_host().unwrap();
        assert_eq!((id, key.to_bytes()), (again, same.to_bytes()));
        let file = support.join("Companion/host.json");
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        fs::write(&file, "{").unwrap();
        assert!(storage.load_or_create_host().is_err());
        assert_eq!(fs::read(&file).unwrap(), b"{");
        fs::remove_dir_all(support).unwrap();
    }
}
