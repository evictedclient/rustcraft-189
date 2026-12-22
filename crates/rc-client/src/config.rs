//! Client configuration and CLI value parsing helpers.

use rc_core::GameMode;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Parsed runtime configuration for the `rustcraft` client.
#[derive(Clone, Debug)]
pub struct ClientConfig {
    /// Player name sent at login (1..=16 characters).
    pub username: String,
    /// Remote server `host[:port]`. `None` starts a single-player world.
    pub server: Option<String>,
    /// Single-player world directory.
    pub world: PathBuf,
    /// Seed for a newly created single-player world. `None` picks a random seed.
    pub seed: Option<i64>,
    /// Explicit asset path: a client JAR, resource pack file/directory, or an
    /// official `.minecraft/assets` directory.
    pub assets: Option<PathBuf>,
    /// Initial window width in physical pixels.
    pub width: u32,
    /// Initial window height in physical pixels.
    pub height: u32,
    /// Requested view distance in chunks (2..=16).
    pub view_distance: i32,
    /// Single-player game mode.
    pub game_mode: GameMode,
    /// Run the headless end-to-end self-test instead of opening a window.
    pub self_test: bool,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            username: String::from("Player"),
            server: None,
            world: PathBuf::from("worlds/default"),
            seed: None,
            assets: None,
            width: 1280,
            height: 720,
            view_distance: 6,
            game_mode: GameMode::Creative,
            self_test: false,
        }
    }
}

impl ClientConfig {
    /// Clamp fields to values the protocol and UI can handle.
    pub fn sanitized(mut self) -> Self {
        let trimmed: String = self
            .username
            .trim()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
            .take(16)
            .collect();
        self.username = if trimmed.is_empty() {
            String::from("Player")
        } else {
            trimmed
        };
        self.width = self.width.clamp(320, 7680);
        self.height = self.height.clamp(240, 4320);
        self.view_distance = self.view_distance.clamp(2, 16);
        self
    }

    /// Seed used when a new single-player world is created.
    pub fn effective_seed(&self) -> i64 {
        self.seed.unwrap_or_else(random_seed)
    }
}

/// A seed that changes between runs (the world itself stores its seed).
pub fn random_seed() -> i64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0);
    nanos ^ (std::process::id() as i64).rotate_left(17)
}

/// Split `host[:port]` into host and port (`25565` when omitted).
pub fn parse_server_addr(input: &str) -> Result<(String, u16), String> {
    let text = input.trim();
    if text.is_empty() {
        return Err(String::from("server address is empty"));
    }
    if let Some((host, port)) = text.rsplit_once(':') {
        if host.is_empty() {
            return Err(format!("invalid server address: {text}"));
        }
        let port: u16 = port
            .parse()
            .map_err(|_| format!("invalid port in server address: {text}"))?;
        if port == 0 {
            return Err(String::from("port must be 1..65535"));
        }
        Ok((host.to_string(), port))
    } else {
        Ok((text.to_string(), 25565))
    }
}

/// Parse a game mode name for the command line.
pub fn parse_game_mode(input: &str) -> Result<GameMode, String> {
    match input.trim().to_ascii_lowercase().as_str() {
        "survival" | "s" | "0" => Ok(GameMode::Survival),
        "creative" | "c" | "1" => Ok(GameMode::Creative),
        "adventure" | "a" | "2" => Ok(GameMode::Adventure),
        "spectator" | "sp" | "3" => Ok(GameMode::Spectator),
        other => Err(format!(
            "unknown game mode '{other}' (expected survival, creative, adventure or spectator)"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_server_addresses() {
        assert_eq!(
            parse_server_addr("example.com").unwrap(),
            ("example.com".into(), 25565)
        );
        assert_eq!(
            parse_server_addr("127.0.0.1:25570").unwrap(),
            ("127.0.0.1".into(), 25570)
        );
        assert!(parse_server_addr("").is_err());
        assert!(parse_server_addr(":25565").is_err());
        assert!(parse_server_addr("host:notaport").is_err());
        assert!(parse_server_addr("host:0").is_err());
    }

    #[test]
    fn sanitizes_username_and_clamps_sizes() {
        let c = ClientConfig {
            username: String::from("  bad name!  "),
            width: 10,
            height: 99999,
            view_distance: 999,
            ..ClientConfig::default()
        }
        .sanitized();
        assert_eq!(c.username, "badname");
        assert_eq!(c.width, 320);
        assert_eq!(c.height, 4320);
        assert_eq!(c.view_distance, 16);

        let empty = ClientConfig {
            username: String::from("!!! "),
            ..ClientConfig::default()
        }
        .sanitized();
        assert_eq!(empty.username, "Player");
    }

    #[test]
    fn parses_game_modes_and_effective_seed() {
        assert_eq!(parse_game_mode("Creative").unwrap(), GameMode::Creative);
        assert_eq!(parse_game_mode("survival").unwrap(), GameMode::Survival);
        assert!(parse_game_mode("hardcore").is_err());
        let fixed = ClientConfig {
            seed: Some(42),
            ..ClientConfig::default()
        };
        assert_eq!(fixed.effective_seed(), 42);
    }
}
