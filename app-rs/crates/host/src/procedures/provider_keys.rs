//! `providers.saveKey` and `providers.deleteKey`: a custom provider's API key, kept in the login
//! keychain and never in host.db (phase 19 step 7, D-96). The item is named after the agent
//! config it belongs to; the claude wrapper reads it at launch with `security
//! find-generic-password`. Only this host answers these; host-service declares them for the
//! typed client.

use std::process::Stdio;
use std::time::Duration;

use serde_json::json;
use tokio::io::AsyncWriteExt;

use super::Answer;
use crate::trpc::{Call, Output, procedure_error};

/// A configuration that names its Keychain item here instead of holding the key.
pub(crate) const KEY_ENV: &str = "ORGANON_PROVIDER_KEY";
/// The keychain service every provider key is saved under; the account is the config id.
pub(super) const SERVICE: &str = "Organon provider";
const TIMEOUT: Duration = Duration::from_secs(10);
/// `security delete-generic-password`'s exit code when there is no such item.
const NOT_FOUND: i32 = 44;

/// An agent config id: host-service makes them with `randomUUID()`.
fn is_account(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// The characters API keys use. Nothing `security -i` would read as a separator or a quote,
/// so the key can be written on its command line without quoting.
fn is_key(key: &str) -> bool {
    (1..=1024).contains(&key.len())
        && !key.starts_with('-')
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._~+/=:-".contains(&b))
}

fn string(call: &Call, key: &str) -> Option<String> {
    super::input::object(call)?
        .get(key)?
        .as_str()
        .map(str::to_owned)
}

/// `security -i` reads its command from stdin, so the key never shows in a process list.
fn add_command(account: &str, key: &str) -> String {
    format!("add-generic-password -U -s \"{SERVICE}\" -a {account} -w {key}\n")
}

/// `/usr/bin/security`, by absolute path so nothing on `PATH` stands in for it. Tests and dev E2E
/// set `ORGANON_SECURITY_BIN` to a fake so they never reach the real Keychain; only a debug build
/// reads it, so a release build never runs anything else with the owner's keys.
pub(crate) fn security_bin(get: impl Fn(&str) -> Option<String>) -> String {
    get("ORGANON_SECURITY_BIN")
        .filter(|v| cfg!(debug_assertions) && !v.is_empty())
        .unwrap_or_else(|| "/usr/bin/security".into())
}

fn host_security_bin() -> String {
    security_bin(|k| std::env::var(k).ok())
}

async fn security(bin: &str, args: &[&str], stdin: Option<String>) -> Option<std::process::Output> {
    let mut command = tokio::process::Command::new(bin);
    command
        .args(args)
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command.spawn().ok()?;
    if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
        pipe.write_all(text.as_bytes()).await.ok()?;
        drop(pipe);
    }
    tokio::time::timeout(TIMEOUT, child.wait_with_output())
        .await
        .ok()?
        .ok()
}

/// The key saved for `account`, for this host's own calls to the provider.
pub(crate) async fn read(account: &str) -> Option<String> {
    read_with(&host_security_bin(), account).await
}

async fn read_with(bin: &str, account: &str) -> Option<String> {
    if !is_account(account) {
        return None;
    }
    let args = ["find-generic-password", "-s", SERVICE, "-a", account, "-w"];
    let out = security(bin, &args, None).await?;
    let key = String::from_utf8(out.stdout).ok()?;
    let key = key.trim();
    (out.status.success() && !key.is_empty()).then(|| key.to_owned())
}

fn failed(call: &Call, message: &str) -> Answer {
    let (shape, meta) = procedure_error("INTERNAL_SERVER_ERROR", message, &call.path);
    Answer::Error(shape, meta)
}

fn ok() -> Answer {
    Answer::Value(Output::json(json!({ "ok": true })))
}

pub async fn save(call: Call) -> Answer {
    save_with(&host_security_bin(), call).await
}

async fn save_with(bin: &str, call: Call) -> Answer {
    let (Some(account), Some(key)) = (string(&call, "configId"), string(&call, "key")) else {
        return Answer::Original;
    };
    // Input zod refuses is the original's to refuse, in its words.
    if !is_account(&account) || !is_key(&key) {
        return Answer::Original;
    }
    match security(bin, &["-i"], Some(add_command(&account, &key))).await {
        Some(out) if out.status.success() && out.stderr.is_empty() => ok(),
        _ => failed(&call, "Could not save the key in the Keychain."),
    }
}

pub async fn delete(call: Call) -> Answer {
    delete_with(&host_security_bin(), call).await
}

async fn delete_with(bin: &str, call: Call) -> Answer {
    let Some(account) = string(&call, "configId").filter(|id| is_account(id)) else {
        return Answer::Original;
    };
    let args = ["delete-generic-password", "-s", SERVICE, "-a", &account];
    match security(bin, &args, None).await {
        Some(out) if out.status.success() || out.status.code() == Some(NOT_FOUND) => ok(),
        _ => failed(&call, "Could not remove the key from the Keychain."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_api_keys_and_refuses_what_would_break_the_command() {
        assert!(is_key("sk-or-v1-0123456789abcdef"));
        assert!(is_key("abc.DEF_ghi~+/=:-"));
        for bad in ["", "two words", "a\"b", "a'b", "a\\b", "a\nb", "a\tb", "é"] {
            assert!(!is_key(bad), "{bad:?}");
        }
        assert!(!is_key(&"a".repeat(1025)));
        assert!(!is_key("-w") && is_key("a-w"));
        assert!(is_account("3f2c9a1e-7b4d-4c2a-9e1f-0a1b2c3d4e5f"));
        assert!(!is_account("x y") && !is_account("") && !is_account("-s\"x") && !is_account("-a"));
    }

    #[test]
    fn a_debug_build_runs_the_fake_security_and_falls_back_to_the_real_path() {
        let fake = |v: &'static str| move |k: &str| (k == "ORGANON_SECURITY_BIN").then(|| v.into());
        assert_eq!(
            security_bin(fake("/tmp/fake-security")),
            "/tmp/fake-security"
        );
        assert_eq!(security_bin(fake("")), "/usr/bin/security");
        assert_eq!(security_bin(|_: &str| None), "/usr/bin/security");
    }

    /// A fake `security` that logs its arguments and stdin, then runs `body`.
    fn fake(dir: &std::path::Path, name: &str, body: &str) -> String {
        use std::os::unix::fs::PermissionsExt;
        let bin = dir.join(name);
        let script = format!("#!/bin/sh\necho \"$*\" >> \"$0.log\"\ncat >> \"$0.log\"\n{body}\n");
        std::fs::write(&bin, script).unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        bin.to_str().unwrap().to_owned()
    }

    fn call(input: serde_json::Value) -> Call {
        Call {
            path: "providers.saveKey".into(),
            input: Some(json!({ "json": input })),
        }
    }

    fn is_ok(answer: &Answer) -> bool {
        matches!(answer, Answer::Value(_))
    }

    #[tokio::test]
    async fn saves_reads_and_deletes_with_a_fake_security() {
        let dir = tempfile::tempdir().unwrap();
        let log = |bin: &str| std::fs::read_to_string(format!("{bin}.log")).unwrap();

        let saver = fake(dir.path(), "saver", "exit 0");
        let saved = save_with(&saver, call(json!({ "configId": "id-1", "key": "sk.1" }))).await;
        assert!(is_ok(&saved));
        // The key goes on stdin, never on the command line.
        assert_eq!(log(&saver), format!("-i\n{}", add_command("id-1", "sk.1")));

        let reader = fake(dir.path(), "reader", "[ \"$5\" = id-1 ] && echo ' sk.1 '");
        assert_eq!(read_with(&reader, "id-1").await.as_deref(), Some("sk.1"));
        assert_eq!(read_with(&reader, "id-2").await, None);
        assert_eq!(read_with(&reader, "-bad").await, None);

        let gone = fake(dir.path(), "gone", "exit 44");
        assert!(is_ok(
            &delete_with(&gone, call(json!({ "configId": "id-1" }))).await
        ));
        assert_eq!(
            log(&gone),
            "delete-generic-password -s Organon provider -a id-1\n"
        );
        let broken = fake(dir.path(), "broken", "exit 1");
        assert!(matches!(
            delete_with(&broken, call(json!({ "configId": "id-1" }))).await,
            Answer::Error(..)
        ));
        let noisy = fake(dir.path(), "noisy", "echo warn >&2");
        assert!(matches!(
            save_with(&noisy, call(json!({ "configId": "id-1", "key": "k" }))).await,
            Answer::Error(..)
        ));
    }

    #[test]
    fn writes_one_command_line() {
        assert_eq!(
            add_command("id-1", "k.1"),
            "add-generic-password -U -s \"Organon provider\" -a id-1 -w k.1\n"
        );
    }
}
