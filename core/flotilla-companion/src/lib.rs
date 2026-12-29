//! Lets a paired iPhone watch and control this machine's sessions.
//! See `docs/companion.md`; the wire format is defined by `Packages/CompanionKit`.

mod adapters;
mod addresses;
mod bridge;
mod handshake;
pub mod host;
mod images;
mod model;
mod snapshot;
mod speech;
mod storage;
mod transcript;
mod transport;

pub use storage::PairedDevice;

/// Must match `CompanionProtocol.version` in CompanionKit.
pub const PROTOCOL_VERSION: i64 = 6;

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// `Data` in `CompanionJSON`: standard base64.
pub(crate) mod data {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&STANDARD.encode(bytes))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        STANDARD.decode(String::deserialize(deserializer)?).map_err(D::Error::custom)
    }
}
