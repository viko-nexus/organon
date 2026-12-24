//! The desktop's stored session token, read as its host-service reads it: `loadToken` in the
//! desktop's auth-functions.ts, decrypted as `@organon/shared/auth-token-crypto` encrypts it.

use std::path::Path;
use std::sync::OnceLock;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};

const SALT_LENGTH: usize = 16;
const IV_LENGTH: usize = 12;
const AUTH_TAG_LENGTH: usize = 16;
const KEY_LENGTH: usize = 32;

/// What `loadToken` read from `auth-token.enc`.
#[derive(Debug, PartialEq)]
pub(super) enum Stored {
    /// A stored token, as `parseStoredAuth` accepts it.
    Token(String),
    /// No file: the host takes its boot `AUTH_TOKEN`.
    Missing,
    /// Anything else (not a file, unreadable, not decrypted, not parsed): the original moves it
    /// aside first, so it is the original's to answer.
    Original,
}

/// `getMachineId()`, read once per run as the original caches it.
pub(super) fn machine_id() -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(super::super::machine_id)
}

/// `inspectTokenStorage` and `parseStoredAuth` for one read of the token file.
pub(super) fn read(file: &Path, machine_id: fn() -> &'static str) -> Stored {
    match std::fs::symlink_metadata(file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Stored::Missing,
        Ok(meta) if meta.is_file() => {}
        _ => return Stored::Original,
    }
    let Ok(data) = std::fs::read(file) else {
        return Stored::Original;
    };
    let Some(plain) = decrypt(&data, machine_id()) else {
        return Stored::Original;
    };
    let Ok(serde_json::Value::Object(stored)) = serde_json::from_slice(&plain) else {
        return Stored::Original;
    };
    let token = stored.get("token").and_then(|v| v.as_str());
    let expires_at = stored.get("expiresAt").and_then(|v| v.as_str());
    match (token, expires_at) {
        // shortcut: `Date.parse` takes forms `parse_iso` does not; those go to the original.
        (Some(token), Some(at)) if !token.is_empty() && crate::js::parse_iso(at).is_some() => {
            Stored::Token(token.to_owned())
        }
        _ => Stored::Original,
    }
}

/// `decrypt`: salt (16), iv (12), auth tag (16), then the ciphertext, under an AES-256-GCM key
/// from `scryptSync(machineId, salt, 32)` with Node's defaults (N 16384, r 8, p 1).
fn decrypt(data: &[u8], machine_id: &str) -> Option<Vec<u8>> {
    if data.len() < SALT_LENGTH + IV_LENGTH + AUTH_TAG_LENGTH + 1 {
        return None;
    }
    let (salt, rest) = data.split_at(SALT_LENGTH);
    let (iv, rest) = rest.split_at(IV_LENGTH);
    let (tag, ciphertext) = rest.split_at(AUTH_TAG_LENGTH);
    let params = scrypt::Params::new(14, 8, 1).ok()?;
    let mut key = [0u8; KEY_LENGTH];
    scrypt::scrypt(machine_id.as_bytes(), salt, &params, &mut key).ok()?;
    let cipher = Aes256Gcm::new_from_slice(&key).ok()?;
    // The crate takes the tag after the ciphertext.
    let mut sealed = Vec::with_capacity(ciphertext.len() + tag.len());
    sealed.extend_from_slice(ciphertext);
    sealed.extend_from_slice(tag);
    let nonce = Nonce::try_from(iv).ok()?;
    cipher.decrypt(&nonce, sealed.as_slice()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made by the original's own `encrypt` (bun, `getMachineId` mocked to `fake_machine_id`) on
    /// `{"token":"fake-session-token-0001","expiresAt":"2027-01-01T00:00:00.000Z","organizationIds":["org-1"]}`.
    const FIXTURE: &str = "20c36a60c94ef5b367f0c4a9634004ba1cc32233addc07b2b0b7197e8744aba680864ed700e599ed920ff526ee37840d7a26334e017b2a4521feb34cc5a04ddee779a2030a73d636ebf0dafc56dca12611da248307b6c7cefb877a3b9d1b2df74eb6ac1a6ae311cd474248ead12c54f1006ab8bc0049aa186fbcf992dd80e259901a0bbc6607b7d0cc97339e2a3f62a8b409";
    fn fake_machine_id() -> &'static str {
        "FAKE-MACHINE-ID-0001"
    }

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .filter_map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
            .collect()
    }

    #[test]
    fn a_file_the_original_encrypted_decrypts_to_its_token() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("auth-token.enc");
        std::fs::write(&file, bytes(FIXTURE))?;
        assert_eq!(
            read(&file, fake_machine_id),
            Stored::Token("fake-session-token-0001".into())
        );
        // Another machine's key opens nothing.
        assert_eq!(read(&file, || "OTHER-MACHINE"), Stored::Original);
        Ok(())
    }

    #[test]
    fn a_missing_file_is_the_boot_token_and_a_bad_one_the_originals() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("auth-token.enc");
        assert_eq!(read(&file, fake_machine_id), Stored::Missing);

        let mut fixture = bytes(FIXTURE);
        let last = fixture.len() - 1;
        fixture[last] ^= 1;
        std::fs::write(&file, &fixture)?;
        assert_eq!(read(&file, fake_machine_id), Stored::Original);

        std::fs::write(&file, b"too short")?;
        assert_eq!(read(&file, fake_machine_id), Stored::Original);

        std::fs::remove_file(&file)?;
        std::fs::create_dir(&file)?;
        assert_eq!(read(&file, fake_machine_id), Stored::Original);
        Ok(())
    }
}
