//! `getHostId()` (shared/host-info.ts): the id this machine registers and routes under.

/// `HOST_CLIENT_ID` when the desktop passes it, else the HMAC of this machine's id.
pub fn host_id(host_client_id: Option<&str>) -> String {
    host_client_id
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| host_id_from_machine_id(&machine_id()))
}

/// `getRawMachineId` on macOS: the IOPlatformUUID, else `<hostname>-<home>-organon-fallback`.
pub fn machine_id() -> String {
    let output = std::process::Command::new("/usr/sbin/ioreg")
        .args(["-rd1", "-c", "IOPlatformExpertDevice"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    output
        .lines()
        .find_map(|line| {
            let (_, rest) = line.split_once("\"IOPlatformUUID\"")?;
            let value = rest.split('"').nth(1)?;
            (!value.is_empty()).then(|| value.to_owned())
        })
        .unwrap_or_else(|| {
            let host = std::process::Command::new("hostname")
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
                .unwrap_or_default();
            let home = std::env::var("HOME").unwrap_or_default();
            format!("{host}-{home}-organon-fallback")
        })
}

/// `hostIdFromMachineId`: HMAC-SHA256 under the app's salt, first 32 hex characters.
pub fn host_id_from_machine_id(machine_id: &str) -> String {
    use hmac::{Hmac, KeyInit, Mac};
    let Ok(mut mac) = Hmac::<sha2::Sha256>::new_from_slice(b"organon-desktop-device-id-v1") else {
        return String::new();
    };
    mac.update(machine_id.as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .take(16)
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_desktop() {
        // Value printed by Node: createHmac("sha256", salt).update("ABC").digest("hex").slice(0, 32)
        assert_eq!(
            host_id_from_machine_id("ABC"),
            "a6f3aa9842871747486ab35a3777a556"
        );
        assert_eq!(host_id(Some(" given ")), "given");
    }
}
