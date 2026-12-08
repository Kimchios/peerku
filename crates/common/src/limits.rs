//! Server-enforced limits, loaded from `config/limits.toml`.

use std::sync::OnceLock;

use serde::Deserialize;

const DEFAULT_LIMITS: &str = include_str!("../../../config/limits.toml");

#[derive(Debug, Clone, Deserialize)]
pub struct Limits {
    pub usernames: Usernames,
    pub messages: Messages,
    pub mailbox: Mailbox,
    pub keys: Keys,
    pub devices: Devices,
    pub sessions: Sessions,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Usernames {
    pub min_length: usize,
    pub max_length: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Messages {
    pub max_envelope_bytes: usize,
    pub max_envelopes_per_message: usize,
    pub max_frame_bytes: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Mailbox {
    pub ttl_days: u32,
    pub fetch_page_size: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Keys {
    pub one_time_prekeys_per_device: u32,
    pub min_one_time_prekeys_before_refill: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Devices {
    pub max_per_account: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Sessions {
    pub ttl_hours: u32,
    pub auth_challenge_ttl_seconds: u32,
}

impl Limits {
    /// Process-wide limits. Reads `PEERKU_LIMITS_FILE` if set, otherwise the
    /// copy of `config/limits.toml` embedded at build time.
    pub fn get() -> &'static Limits {
        static LIMITS: OnceLock<Limits> = OnceLock::new();
        LIMITS.get_or_init(|| {
            let text = match std::env::var("PEERKU_LIMITS_FILE") {
                Ok(path) => std::fs::read_to_string(&path)
                    .unwrap_or_else(|e| panic!("cannot read PEERKU_LIMITS_FILE={path}: {e}")),
                Err(_) => DEFAULT_LIMITS.to_owned(),
            };
            toml::from_str(&text).expect("limits.toml is malformed")
        })
    }

    /// `[a-z0-9_]` only, length within the configured bounds.
    pub fn is_valid_username(&self, name: &str) -> bool {
        let len = name.len();
        len >= self.usernames.min_length
            && len <= self.usernames.max_length
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_limits_parse() {
        let l = Limits::get();
        assert_eq!(l.messages.max_envelope_bytes, 65536);
        assert!(l.messages.max_frame_bytes > l.messages.max_envelope_bytes);
    }

    #[test]
    fn username_rules() {
        let l = Limits::get();
        assert!(l.is_valid_username("alex_01"));
        assert!(!l.is_valid_username("ab"));
        assert!(!l.is_valid_username("Alex"));
        assert!(!l.is_valid_username("has space"));
        assert!(!l.is_valid_username(&"a".repeat(33)));
    }
}
