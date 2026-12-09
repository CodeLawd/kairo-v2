//! `remote.json`: whether remote control is on, its port, and the paired
//! clients. Clients are kept by token hash; a token is shown once, at pairing.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io;
use std::path::Path;

/// The operator's choices.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Prefs {
    pub enabled: bool,
    pub port: u16,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            enabled: false,
            port: crate::DEFAULT_PORT,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Client {
    pub id: String,
    pub name: String,
    pub ip: String,
    pub token_hash: String,
    /// Milliseconds since the epoch.
    pub paired_at: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct File {
    #[serde(flatten)]
    pub prefs: Prefs,
    #[serde(default)]
    pub clients: Vec<Client>,
}

pub(crate) fn load(path: &Path) -> File {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            tracing::warn!(%error, "[Remote] remote.json unreadable; starting empty");
            File::default()
        }),
        Err(_) => File::default(),
    }
}

/// Written whole, through a temporary file, so a crash never leaves half.
pub(crate) fn save(path: &Path, file: &File) -> io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(file)?)?;
    std::fs::rename(tmp, path)
}

pub fn load_prefs(path: &Path) -> Prefs {
    load(path).prefs
}

/// Changes the prefs; the clients are kept.
pub fn save_prefs(path: &Path, prefs: &Prefs) -> io::Result<()> {
    let mut file = load(path);
    file.prefs = prefs.clone();
    save(path, &file)
}

pub(crate) fn hash(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// 32 random bytes, base64url.
pub(crate) fn random_token(bytes: usize) -> Option<String> {
    let mut buf = vec![0u8; bytes];
    SystemRandom::new().fill(&mut buf).ok()?;
    Some(URL_SAFE_NO_PAD.encode(buf))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_are_saved_without_losing_clients() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("remote.json");
        assert_eq!(load_prefs(&path), Prefs::default());
        let mut file = File::default();
        file.clients.push(Client {
            id: "a".into(),
            name: "Booth".into(),
            ip: "10.0.0.2".into(),
            token_hash: hash("t"),
            paired_at: 1,
        });
        save(&path, &file).unwrap();
        save_prefs(
            &path,
            &Prefs {
                enabled: true,
                port: 9000,
            },
        )
        .unwrap();
        let back = load(&path);
        assert!(back.prefs.enabled);
        assert_eq!(back.prefs.port, 9000);
        assert_eq!(back.clients.len(), 1);
    }

    #[test]
    fn tokens_are_random_and_hashes_hide_them() {
        let a = random_token(32).unwrap();
        assert_ne!(a, random_token(32).unwrap());
        assert_eq!(a.len(), 43);
        assert!(!hash(&a).contains(&a));
    }
}
