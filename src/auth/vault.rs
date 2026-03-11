//! Encrypted credential storage.
//!
//! Tokens are encrypted with AES-256-GCM before writing to disk. The
//! encryption key is derived from a machine-specific seed: a SHA-256 hash
//! of (hostname + username + a fixed salt). This means credentials are tied
//! to the machine — copying the encrypted files to another machine won't work
//! without re-authenticating.
//!
//! Each provider's tokens are stored in a separate file under
//! `~/.maven-runtime/credentials/` (e.g., `google.enc`, `microsoft.enc`).
//! The file format is: 12-byte nonce || ciphertext || 16-byte auth tag.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use sha2::{Digest, Sha256};
use std::path::Path;

use super::{Provider, TokenSet};

const SALT: &[u8] = b"maven-runtime-vault-v1";

/// Derive an AES-256 key from machine identity (hostname + username).
/// This ties the encrypted credentials to the current machine.
fn derive_key() -> [u8; 32] {
    let hostname = std::process::Command::new("hostname")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|_| "unknown-host".into());

    let username = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "unknown-user".into());

    let mut hasher = Sha256::new();
    hasher.update(SALT);
    hasher.update(hostname.as_bytes());
    hasher.update(username.as_bytes());
    hasher.finalize().into()
}

/// Save tokens encrypted to disk.
pub fn save_tokens(base: &Path, provider: Provider, tokens: &TokenSet) {
    let dir = base.join("credentials");
    let _ = std::fs::create_dir_all(&dir);

    let json = match serde_json::to_string(tokens) {
        Ok(j) => j,
        Err(e) => {
            tracing::debug!(error = %e, "Failed to serialize tokens");
            return;
        }
    };

    let key = derive_key();
    let cipher = Aes256Gcm::new_from_slice(&key).expect("valid key length");

    // Generate random 12-byte nonce
    let mut nonce_bytes = [0u8; 12];
    getrandom::fill(&mut nonce_bytes).expect("random bytes for nonce");
    let nonce = Nonce::from_slice(&nonce_bytes);

    let ciphertext = match cipher.encrypt(nonce, json.as_bytes()) {
        Ok(ct) => ct,
        Err(e) => {
            tracing::debug!(error = %e, "Failed to encrypt tokens");
            return;
        }
    };

    // File format: nonce (12 bytes) || ciphertext+tag
    let mut data = Vec::with_capacity(12 + ciphertext.len());
    data.extend_from_slice(&nonce_bytes);
    data.extend_from_slice(&ciphertext);

    let path = dir.join(format!("{}.enc", provider.as_str()));
    if let Err(e) = std::fs::write(&path, &data) {
        tracing::debug!(error = %e, "Failed to write encrypted tokens");
    }
}

/// Load and decrypt tokens from disk. Returns None if the file doesn't exist
/// or decryption fails (e.g., wrong machine).
pub fn load_tokens(base: &Path, provider: Provider) -> Option<TokenSet> {
    let path = base
        .join("credentials")
        .join(format!("{}.enc", provider.as_str()));
    let data = std::fs::read(&path).ok()?;

    if data.len() < 12 {
        tracing::debug!("Credential file too short");
        return None;
    }

    let (nonce_bytes, ciphertext) = data.split_at(12);
    let key = derive_key();
    let cipher = Aes256Gcm::new_from_slice(&key).expect("valid key length");
    let nonce = Nonce::from_slice(nonce_bytes);

    let plaintext = cipher.decrypt(nonce, ciphertext).ok()?;
    let json = String::from_utf8(plaintext).ok()?;
    serde_json::from_str(&json).ok()
}

/// List providers that have valid (decryptable) stored tokens.
/// Doesn't check expiry — just whether credentials exist and can be read.
#[allow(dead_code)]
pub fn list_valid_providers(base: &Path) -> Vec<Provider> {
    let mut providers = Vec::new();
    for provider in [Provider::Google, Provider::Microsoft] {
        if load_tokens(base, provider).is_some() {
            providers.push(provider);
        }
    }
    providers
}
