//! The desktop's stored session token, read as its host-service reads it: `loadToken` in the
//! desktop's auth-functions.ts, decrypted as `@organon/shared/auth-token-crypto` encrypts it.

use std::path::Path;
use std::sync::OnceLock;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use zeroize::Zeroizing;

use super::Secret;

const SALT_LENGTH: usize = 16;
const IV_LENGTH: usize = 12;
const AUTH_TAG_LENGTH: usize = 16;
const KEY_LENGTH: usize = 32;

/// What `loadToken` read from `auth-token.enc`.
#[derive(Debug)]
pub(super) enum Stored {
    /// A stored token, as `parseStoredAuth` accepts it; `Debug` never shows it.
    Token(Secret),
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

/// `inspectTokenStorage`'s verdict.
enum Inspected {
    Missing,
    Valid(Secret),
    /// What `quarantineInvalidTokenStorage` moves aside, with its reason.
    Invalid(&'static str),
    /// `lstat` or `readFile` failed: `loadToken` gives no token, and the file stays.
    Failed,
    /// Only the original can tell: an `expiresAt` `parse_iso` refuses that `Date.parse` may take,
    /// or contents that did not decrypt with the fallback machine id this host may have read
    /// differently. Nothing is moved.
    Undecided,
}

/// The id `getMachineId()` uses when the platform UUID cannot be read.
const FALLBACK_MACHINE_ID: &str = "-organon-fallback";

/// `inspectTokenStorage` and `parseStoredAuth` for one read of the token file.
fn inspect(file: &Path, machine_id: fn() -> &'static str) -> Inspected {
    match std::fs::symlink_metadata(file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Inspected::Missing,
        Err(_) => return Inspected::Failed,
        Ok(meta) if meta.is_file() => {}
        Ok(meta) if meta.is_dir() => return Inspected::Invalid("path is a directory"),
        Ok(meta) if meta.is_symlink() => return Inspected::Invalid("path is a symbolic link"),
        Ok(_) => return Inspected::Invalid("path is a special file"),
    }
    let Ok(data) = std::fs::read(file) else {
        return Inspected::Failed;
    };
    const UNUSABLE: &str = "contents could not be decrypted or parsed";
    let id = machine_id();
    let Some(plain) = decrypt(&data, id) else {
        if id.ends_with(FALLBACK_MACHINE_ID) {
            return Inspected::Undecided;
        }
        return Inspected::Invalid(UNUSABLE);
    };
    let Ok(serde_json::Value::Object(stored)) = serde_json::from_slice(plain.as_slice()) else {
        return Inspected::Invalid(UNUSABLE);
    };
    let token = stored.get("token").and_then(|v| v.as_str());
    let expires_at = stored.get("expiresAt").and_then(|v| v.as_str());
    match (token, expires_at) {
        (Some(token), Some(at)) if !token.is_empty() && !at.is_empty() => {
            match crate::js::parse_iso(at) {
                Some(_) => Inspected::Valid(Secret(token.to_owned())),
                // shortcut: `Date.parse` takes forms `parse_iso` does not; those go to the original.
                None => Inspected::Undecided,
            }
        }
        _ => Inspected::Invalid(UNUSABLE),
    }
}

/// One read of the token file that leaves an unusable one to the original.
pub(super) fn read(file: &Path, machine_id: fn() -> &'static str) -> Stored {
    match inspect(file, machine_id) {
        Inspected::Missing => Stored::Missing,
        Inspected::Valid(token) => Stored::Token(token),
        Inspected::Invalid(_) | Inspected::Failed | Inspected::Undecided => Stored::Original,
    }
}

/// `loadToken` (`ORGANON_NEXT_AUTH_QUARANTINE=1`): an unusable file is renamed to
/// `<file>.corrupt-<ms>-<uuid>` and, as after any failure, there is no stored token, so the host
/// mints from its boot `AUTH_TOKEN`. What only the original can tell goes to it, unmoved.
// Like `loadToken`, this takes no auth lock: a `saveToken` that writes a new file between this
// read and the rename would have that new file moved aside. Node's host-service has the same race.
pub(super) fn load(file: &Path, machine_id: fn() -> &'static str) -> Stored {
    use std::os::unix::fs::PermissionsExt;
    match inspect(file, machine_id) {
        Inspected::Missing => Stored::Missing,
        Inspected::Valid(token) => {
            let mode = std::fs::Permissions::from_mode(0o600);
            if let Err(error) = std::fs::set_permissions(file, mode) {
                eprintln!("[auth] Failed to repair auth token permissions: {error}");
            }
            Stored::Token(token)
        }
        Inspected::Invalid(reason) => {
            if let Err(error) = quarantine(file, reason) {
                eprintln!("[auth] Failed to inspect auth token storage: {error}");
            }
            Stored::Missing
        }
        Inspected::Failed => {
            eprintln!("[auth] Failed to inspect auth token storage");
            Stored::Missing
        }
        Inspected::Undecided => Stored::Original,
    }
}

/// [`load`] where no original is left to ask (`ORGANON_NEXT_AUTH_UNDECIDED=1`, 7-8b): what only
/// it could tell counts as no stored token, as after a failed read. The file stays in place; the
/// host mints with its boot token, and the desktop's own read leads to sign-in (7-16).
pub(super) fn load_undecided_as_none(file: &Path, machine_id: fn() -> &'static str) -> Stored {
    match load(file, machine_id) {
        Stored::Original => Stored::Missing,
        stored => stored,
    }
}

/// `quarantineInvalidTokenStorage`.
fn quarantine(file: &Path, reason: &str) -> std::io::Result<()> {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let uuid = crate::js::random_uuid().ok_or_else(|| std::io::Error::other("no randomness"))?;
    let mut name = file.as_os_str().to_owned();
    name.push(format!(".corrupt-{ms}-{uuid}"));
    let quarantined = std::path::PathBuf::from(name);
    std::fs::rename(file, &quarantined)?;
    let shown = quarantined
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    eprintln!("[auth] Quarantined invalid auth token storage ({reason}) as {shown}");
    Ok(())
}

/// `decrypt`: salt (16), iv (12), auth tag (16), then the ciphertext, under an AES-256-GCM key
/// from `scryptSync(machineId, salt, 32)` with Node's defaults (N 16384, r 8, p 1).
fn decrypt(data: &[u8], machine_id: &str) -> Option<Zeroizing<Vec<u8>>> {
    if data.len() < SALT_LENGTH + IV_LENGTH + AUTH_TAG_LENGTH + 1 {
        return None;
    }
    let (salt, rest) = data.split_at(SALT_LENGTH);
    let (iv, rest) = rest.split_at(IV_LENGTH);
    let (tag, ciphertext) = rest.split_at(AUTH_TAG_LENGTH);
    let params = scrypt::Params::new(14, 8, 1).ok()?;
    let mut key = Zeroizing::new([0u8; KEY_LENGTH]);
    scrypt::scrypt(machine_id.as_bytes(), salt, &params, key.as_mut_slice()).ok()?;
    let cipher = Aes256Gcm::new_from_slice(key.as_slice()).ok()?;
    // The crate takes the tag after the ciphertext.
    let mut sealed = Vec::with_capacity(ciphertext.len() + tag.len());
    sealed.extend_from_slice(ciphertext);
    sealed.extend_from_slice(tag);
    let nonce = Nonce::try_from(iv).ok()?;
    cipher
        .decrypt(&nonce, sealed.as_slice())
        .ok()
        .map(Zeroizing::new)
}

/// Files made by the original's own `encrypt` (bun, `getMachineId` mocked to
/// `fixtures::fake_machine_id`) on fake tokens.
#[cfg(test)]
pub(super) mod fixtures {
    pub(in super::super) fn fake_machine_id() -> &'static str {
        "FAKE-MACHINE-ID-0001"
    }

    /// `{"token":"fake-session-token-0001","expiresAt":"2027-01-01T00:00:00.000Z","organizationIds":["org-1"]}`.
    pub(in super::super) const VALID: &str = "20c36a60c94ef5b367f0c4a9634004ba1cc32233addc07b2b0b7197e8744aba680864ed700e599ed920ff526ee37840d7a26334e017b2a4521feb34cc5a04ddee779a2030a73d636ebf0dafc56dca12611da248307b6c7cefb877a3b9d1b2df74eb6ac1a6ae311cd474248ead12c54f1006ab8bc0049aa186fbcf992dd80e259901a0bbc6607b7d0cc97339e2a3f62a8b409";
    // token -0002, expiresAt 2027: a re-login. -0003, expiresAt 2020. -0004, expiresAt "".
    // -0005, no expiresAt. -0006, expiresAt "not a date". An empty token, expiresAt 2027.
    pub(in super::super) const RELOGIN: &str = "7cc691bde56296611d656de140cc159938640604cd8a74e8f3b48800e2459657758a61f2810529ffd1d6199b96771ac4a5df79e049a17470a59dd44d3acf5d96b6af3234f6f7247188441b502579e3919514f75d3e4e6f246bd0ff3a9c72dd427e5b660dd0a9b69ab6408ee02edc3a581cf8bbe5cd6a";
    pub(in super::super) const EXPIRED: &str = "e76fa119e4456c8f583318b3272b241d0bfd3fbf650fa1b0a502251f2aa42f54cd473f6f349490bdc45e50291be636c114a329af14100fe8b587ce41fa237f486044aabb1b080c0574a947db88f0048e5fc2a2e6a32c955caa23878f9c99552a35a1c1d61a6f1ea1fb655544fa198caba873f70271a9";
    pub(in super::super) const EMPTY_EXPIRES_AT: &str = "046164f587a5ebca24ac76ddbd0197bc7c2ffdf7448cc80c20fc0ca4086813ff01bb5b8bd2b140d6b3af356954df24c5f7ce9844b6a3f3381d4c0f365e33d2ab56c0ff83fcc4d262c8b43eb739aa39dc0d751c51634ed2017edbad509cf5";
    pub(in super::super) const NO_EXPIRES_AT: &str = "7d3dcabd1ac867ce703e227c5dec36be6311a612e85095624b34bca94f4150e5b9b3c4e5ab86f09e9a51607db3df5021b2714efd0035c363393bd355dd5b7d4ba7b78c5f745a8cb34c1caf85860cbc";
    pub(in super::super) const BAD_EXPIRES_AT: &str = "d5d7dd492eb55b99ad04523b56a927756ac8c406f3569fa7d5796e45a4ffef9867073cc48cc07f3e9c907e2a327c9b992553dc4830cac163111bf45cf349df9a5c95bbf298383b9df09874031c0ee1de75d52dd5700e59940ad2dc8f7405e5e849b718e8b3b4e802";
    pub(in super::super) const EMPTY_TOKEN: &str = "acb7f23382032633e75f3b3081212c6561d95acf6bb4f4d0f6877c988e19c4c58b4d7c5db5d5d3aac757c37bae112781666cdaf139766edd3a5eda1e16af71722d5d844265f451ba954aacd9756b137f2fe10eb5b32191d214a8e5ab1e3994";

    pub(in super::super) fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .filter_map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;

    /// The token read, compared without ever printing it.
    fn token_is(stored: Stored, expected: &str) -> bool {
        matches!(stored, Stored::Token(Secret(token)) if token == expected)
    }

    fn is_original(stored: &Stored) -> bool {
        matches!(stored, Stored::Original)
    }

    /// The names in `dir` besides `auth-token.enc`, which `load` moved aside.
    fn moved_aside(dir: &Path) -> std::io::Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in std::fs::read_dir(dir)? {
            let name = entry?.file_name().to_string_lossy().into_owned();
            if let Some(rest) = name.strip_prefix("auth-token.enc.corrupt-") {
                let (ms, uuid) = rest.split_once('-').unwrap_or_default();
                assert!(
                    ms.len() >= 13 && ms.bytes().all(|b| b.is_ascii_digit()),
                    "{name}"
                );
                assert_eq!(uuid.len(), 36, "{name}");
                names.push(name);
            }
        }
        Ok(names)
    }

    /// `encrypt` (auth-token-crypto.ts) for test payloads: salt, iv, tag, then the ciphertext.
    fn encrypt(plain: &str, machine_id: &str) -> Vec<u8> {
        let (salt, iv) = ([7u8; SALT_LENGTH], [9u8; IV_LENGTH]);
        let params = scrypt::Params::new(14, 8, 1).unwrap();
        let mut key = [0u8; KEY_LENGTH];
        scrypt::scrypt(machine_id.as_bytes(), &salt, &params, &mut key).unwrap();
        let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
        let sealed = cipher
            .encrypt(&Nonce::try_from(&iv[..]).unwrap(), plain.as_bytes())
            .unwrap();
        let (ciphertext, tag) = sealed.split_at(sealed.len() - AUTH_TAG_LENGTH);
        [&salt[..], &iv[..], tag, ciphertext].concat()
    }

    #[test]
    fn load_leaves_what_only_the_original_can_tell_in_place() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("auth-token.enc");
        // The helper writes what `read` opens, so the cases below test the verdict, not it.
        std::fs::write(
            &file,
            encrypt(
                r#"{"token":"t","expiresAt":"2027-01-01T00:00:00.000Z"}"#,
                fake_machine_id(),
            ),
        )?;
        assert!(token_is(load(&file, fake_machine_id), "t"));
        // `Date.parse` takes an ISO form without an offset and RFC 2822; `parse_iso` does not.
        for at in [
            "2027-01-01T00:00:00",
            "Fri, 01 Jan 2027 00:00:00 GMT",
            "not a date",
        ] {
            let payload = serde_json::json!({ "token": "t", "expiresAt": at }).to_string();
            std::fs::write(&file, encrypt(&payload, fake_machine_id()))?;
            assert!(is_original(&load(&file, fake_machine_id)), "{at}");
            assert!(file.exists() && moved_aside(dir.path())?.is_empty(), "{at}");
        }
        // Not decrypted with the fallback id: this host may have read another id than Node.
        std::fs::write(&file, bytes(VALID))?;
        assert!(is_original(&load(&file, || "host-/home-organon-fallback")));
        assert!(file.exists() && moved_aside(dir.path())?.is_empty());
        // Where both agree it is unusable, it moves: an empty or missing `expiresAt`.
        for payload in [
            r#"{"token":"t","expiresAt":""}"#,
            r#"{"token":"t"}"#,
            r#"{"token":"","expiresAt":"2027-01-01T00:00:00.000Z"}"#,
            "[]",
        ] {
            std::fs::write(&file, encrypt(payload, fake_machine_id()))?;
            assert!(
                matches!(load(&file, fake_machine_id), Stored::Missing),
                "{payload}"
            );
            assert!(!file.exists(), "{payload}");
        }
        assert_eq!(moved_aside(dir.path())?.len(), 4);
        Ok(())
    }

    #[test]
    fn undecided_counts_as_no_token_and_stays_in_place() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("auth-token.enc");
        let payload = r#"{"token":"t","expiresAt":"2027-01-01T00:00:00"}"#;
        std::fs::write(&file, encrypt(payload, fake_machine_id()))?;
        assert!(matches!(
            load_undecided_as_none(&file, fake_machine_id),
            Stored::Missing
        ));
        std::fs::write(&file, bytes(VALID))?;
        assert!(matches!(
            load_undecided_as_none(&file, || "host-/home-organon-fallback"),
            Stored::Missing
        ));
        assert!(file.exists() && moved_aside(dir.path())?.is_empty());
        assert!(token_is(
            load_undecided_as_none(&file, fake_machine_id),
            "fake-session-token-0001"
        ));
        Ok(())
    }

    #[test]
    fn load_moves_an_unusable_file_aside_as_load_token_does() -> std::io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        // Not decrypted: renamed with its bytes, and no stored token.
        let (dir, file) = write(VALID)?;
        let mut corrupt = bytes(VALID);
        corrupt[0] ^= 1;
        std::fs::write(&file, &corrupt)?;
        assert!(matches!(load(&file, fake_machine_id), Stored::Missing));
        assert!(!file.exists());
        let aside = moved_aside(dir.path())?;
        assert_eq!(aside.len(), 1);
        assert_eq!(std::fs::read(dir.path().join(&aside[0]))?, corrupt);

        // A payload `parseStoredAuth` refuses, a folder, and a link (moved, its target kept).
        let (dir, file) = write(EMPTY_TOKEN)?;
        assert!(matches!(load(&file, fake_machine_id), Stored::Missing));
        std::fs::create_dir(&file)?;
        assert!(matches!(load(&file, fake_machine_id), Stored::Missing));
        let target = dir.path().join("elsewhere.enc");
        std::fs::write(&target, bytes(VALID))?;
        std::os::unix::fs::symlink(&target, &file)?;
        assert!(matches!(load(&file, fake_machine_id), Stored::Missing));
        assert_eq!(moved_aside(dir.path())?.len(), 3);
        assert_eq!(std::fs::read(&target)?, bytes(VALID));

        // A good file is read and its mode repaired; a missing one stays missing.
        let (dir, file) = write(VALID)?;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644))?;
        assert!(token_is(
            load(&file, fake_machine_id),
            "fake-session-token-0001"
        ));
        assert_eq!(
            std::fs::metadata(&file)?.permissions().mode() & 0o777,
            0o600
        );
        std::fs::remove_file(&file)?;
        assert!(matches!(load(&file, fake_machine_id), Stored::Missing));
        assert!(moved_aside(dir.path())?.is_empty());

        // A rename that fails leaves the file, and still no stored token.
        let (dir, file) = write(VALID)?;
        std::fs::write(&file, b"too short")?;
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o500))?;
        let loaded = load(&file, fake_machine_id);
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700))?;
        assert!(matches!(loaded, Stored::Missing));
        assert!(file.exists());
        Ok(())
    }

    fn write(hex: &str) -> std::io::Result<(tempfile::TempDir, std::path::PathBuf)> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("auth-token.enc");
        std::fs::write(&file, bytes(hex))?;
        Ok((dir, file))
    }

    #[test]
    fn a_file_the_original_encrypted_decrypts_to_its_token() -> std::io::Result<()> {
        let (_dir, file) = write(VALID)?;
        assert!(token_is(
            read(&file, fake_machine_id),
            "fake-session-token-0001"
        ));
        // Another machine's key opens nothing.
        assert!(is_original(&read(&file, || "OTHER-MACHINE")));
        // An expired token is still the one `loadToken` gives.
        let (_dir, file) = write(EXPIRED)?;
        assert!(token_is(
            read(&file, fake_machine_id),
            "fake-session-token-0003"
        ));
        Ok(())
    }

    #[test]
    fn a_payload_parse_stored_auth_refuses_is_the_originals() -> std::io::Result<()> {
        for hex in [EMPTY_EXPIRES_AT, NO_EXPIRES_AT, BAD_EXPIRES_AT, EMPTY_TOKEN] {
            let (_dir, file) = write(hex)?;
            assert!(is_original(&read(&file, fake_machine_id)), "{}", &hex[..8]);
        }
        Ok(())
    }

    #[test]
    fn a_missing_file_is_the_boot_token_and_a_bad_one_the_originals() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("auth-token.enc");
        assert!(matches!(read(&file, fake_machine_id), Stored::Missing));

        let mut fixture = bytes(VALID);
        let last = fixture.len() - 1;
        fixture[last] ^= 1;
        std::fs::write(&file, &fixture)?;
        assert!(is_original(&read(&file, fake_machine_id)));

        std::fs::write(&file, b"too short")?;
        assert!(is_original(&read(&file, fake_machine_id)));

        std::fs::remove_file(&file)?;
        std::fs::create_dir(&file)?;
        assert!(is_original(&read(&file, fake_machine_id)));

        // A link to a good file: `lstat` sees the link, not a file.
        std::fs::remove_dir(&file)?;
        let target = dir.path().join("elsewhere.enc");
        std::fs::write(&target, bytes(VALID))?;
        std::os::unix::fs::symlink(&target, &file)?;
        assert!(is_original(&read(&file, fake_machine_id)));
        Ok(())
    }
}
