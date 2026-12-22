//! Server-list status structures and legacy ping encoding.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const DEFAULT_VERSION_NAME: &str = "1.8.9";
pub const PROTOCOL_VERSION: i32 = 47;

/// JSON body carried by a Status Response (clientbound 0x00).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ServerStatus {
    pub version: VersionInfo,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub players: Option<PlayersInfo>,
    /// Chat component: either a JSON string or an object with `text`/`extra`.
    pub description: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favicon: Option<String>,
}

impl Default for ServerStatus {
    fn default() -> Self {
        Self {
            version: VersionInfo::default(),
            players: Some(PlayersInfo::default()),
            description: Value::String(String::from("A RustCraft 1.8.9 server")),
            favicon: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct VersionInfo {
    pub name: String,
    pub protocol: i32,
}

impl Default for VersionInfo {
    fn default() -> Self {
        Self {
            name: DEFAULT_VERSION_NAME.to_string(),
            protocol: PROTOCOL_VERSION,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct PlayersInfo {
    pub max: i64,
    pub online: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample: Option<Vec<PlayerSample>>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlayerSample {
    pub name: String,
    pub id: String,
}

/// Encode the pre-1.7 legacy server list ping response (0xFF + UTF-16BE).
///
/// Only the bare `§1` payload is produced; legacy clients send 0xFE 0x01.
pub fn encode_legacy_ping_response(motd: &str, online: i32, max: i32) -> Vec<u8> {
    let text = format!(
        "§1\0{}\0{}\0{}\0{}\0{}",
        PROTOCOL_VERSION, DEFAULT_VERSION_NAME, motd, online, max
    );
    let mut out = Vec::with_capacity(3 + text.chars().count() * 2);
    out.push(0xff);
    out.extend_from_slice(&(text.chars().count() as u16).to_be_bytes());
    for unit in text.encode_utf16() {
        out.extend_from_slice(&unit.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_json_roundtrip() {
        let status = ServerStatus::default();
        let json = serde_json::to_string(&status).unwrap();
        let back: ServerStatus = serde_json::from_str(&json).unwrap();
        assert_eq!(status, back);
        assert_eq!(back.version.protocol, 47);
    }

    #[test]
    fn legacy_ping_response_header() {
        let bytes = encode_legacy_ping_response("hi", 1, 20);
        assert_eq!(bytes[0], 0xff);
        let chars = u16::from_be_bytes([bytes[1], bytes[2]]) as usize;
        let expected = "§1\x0047\x001.8.9\x00hi\x001\x0020";
        assert_eq!(chars, expected.chars().count());
        let decoded: Vec<u16> = bytes[3..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        assert_eq!(String::from_utf16(&decoded).unwrap(), expected);
        assert_eq!(bytes.len(), 3 + chars * 2);
    }
}
