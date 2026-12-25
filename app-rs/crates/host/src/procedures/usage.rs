//! `usage.logins` and `usage.sessionAccount` (trpc/router/usage/usage.ts), phase 13 step 6-3a:
//! the Usage page's local-only reads, which call no provider. Answered only with
//! `ORGANON_NEXT_USAGE=1`. The logins come from `profiles.ts` and `claude.ts`, a session's
//! account check from `session-account.ts`. A case the port does not model goes to the original.
//!
//! Hard rule there, kept here: an API-billed profile's credential file is never opened, and
//! tokens are only hashed, never refreshed or sent anywhere.

use std::process::Stdio;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{Answer, Ctx, input};
use crate::terminal_agents::ListFilter;
use crate::trpc::{Call, Output};
use crate::{js, node_path};

mod history;
mod provision;
mod quota;
mod session_share;

/// What the usage procedures keep for one host run, shared by every clone of its [`Ctx`].
#[derive(Default)]
pub(crate) struct State {
    quota: OnceLock<Result<Arc<quota::Cache>, quota::Unsupported>>,
    history: history::InFlight,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State").finish_non_exhaustive()
    }
}

/// The host's one quota cache.
fn quota_cache(ctx: &Ctx) -> Result<Arc<quota::Cache>, quota::Unsupported> {
    ctx.usage_state.quota.get_or_init(quota::Cache::new).clone()
}

/// `getDefaultAccountSelections` (default-account.ts), read only: a pointer file, which wins
/// even when empty, else the `host_settings` column older builds wrote. A column with no pointer
/// is one the original would first copy into a pointer file, so that case is `Unsupported`.
fn default_selections(
    app_home: &str,
    db: &rusqlite::Connection,
) -> Result<(Option<String>, Option<String>), quota::Unsupported> {
    use rusqlite::OptionalExtension;
    let row: Option<(Option<String>, Option<String>)> = db
        .query_row(
            "select \"default_claude_config_dir\", \"default_codex_home\" from \"host_settings\" limit 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|_| quota::Unsupported)?;
    let (claude, codex) = row.unwrap_or_default();
    let selection = |name: &str, legacy: Option<String>| match std::fs::read_to_string(join(&[
        app_home, "state", name,
    ])) {
        Ok(value) => Ok((!value.is_empty()).then_some(value)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => match legacy {
            Some(legacy) if !legacy.is_empty() => Err(quota::Unsupported),
            legacy => Ok(legacy),
        },
        Err(_) => Err(quota::Unsupported),
    };
    Ok((
        selection("default-claude-config-dir", claude)?,
        selection("default-codex-home", codex)?,
    ))
}

type Selections = (Option<String>, Option<String>);

/// [`default_selections`] from this host's app home and database.
async fn defaults(ctx: &Ctx) -> Result<Selections, quota::Unsupported> {
    let app_home = ctx
        .app_home()
        .filter(|home| node_path::is_absolute(home))
        .ok_or(quota::Unsupported)?;
    super::read_db(ctx, move |db| Ok(default_selections(&app_home, db)))
        .await
        .ok_or(quota::Unsupported)?
}

/// `usage.quota`'s answer from the host's one cache. The local reads come first, so a case the
/// port does not model calls no provider, and the reads after it go to the original too. The
/// defaults are read again after the quota, as the original reads them per call.
async fn quota_output(ctx: &Ctx, force_refresh: bool) -> Result<Output, quota::Unsupported> {
    let cache = quota_cache(ctx)?;
    let handed_back = |e| {
        cache.hand_back();
        e
    };
    let sources = quota::Sources::from_ctx(ctx).map_err(handed_back)?;
    defaults(ctx).await.map_err(handed_back)?;
    let accounts = cache.quota(&sources, force_refresh).await?;
    let (claude, codex) = defaults(ctx).await.map_err(handed_back)?;
    quota::output(&accounts, claude.as_deref(), codex.as_deref())
        .ok_or_else(|| handed_back(quota::Unsupported))
}

/// `usage.quota`'s accounts as it sends them: what the native chat's account pools and the
/// memory review's `defaultAccountAtLimit` read instead of asking the original.
pub(crate) async fn quota_accounts(ctx: &Ctx) -> Result<Vec<Value>, quota::Unsupported> {
    match quota_output(ctx, false).await? {
        Output::Value {
            json: Value::Array(list),
            ..
        } => Ok(list),
        _ => Err(quota::Unsupported),
    }
}

/// `usage.quota`: each account's usage windows, from the cache while it is under five minutes
/// old, or read again with `forceRefresh`. Input zod refuses, and any case the port does not
/// model, goes to the original, which then keeps the reads until its readings lapse.
pub(super) async fn usage_quota(ctx: Ctx, call: Call) -> Answer {
    let force_refresh = match input::plain(&call) {
        Ok(None) => false,
        Ok(Some(Value::Object(input))) => match input.get("forceRefresh") {
            None => false,
            Some(Value::Bool(force)) => *force,
            Some(_) => return Answer::Original,
        },
        _ => return Answer::Original,
    };
    match quota_output(&ctx, force_refresh).await {
        Ok(output) => Answer::Value(output),
        Err(quota::Unsupported) => Answer::Original,
    }
}

/// Left in a profile folder by the API-billing login command; it holds the agent id.
const API_BILLING_MARKER: &str = ".organon-api-billing";
const MAX_MARKER_BYTES: u64 = 64;
const MAX_STATE_FILE_BYTES: u64 = 50 * 1024 * 1024;
const CLAUDE_KEYCHAIN_SERVICE: &str = "Claude Code-credentials";
const KEYCHAIN_ACCOUNT_FALLBACK: &str = "claude-code-user";
const SECURITY_TIMEOUT: Duration = Duration::from_secs(5);
/// A boot hand-off of one account's provisioning to the original.
const PREPARE_TIMEOUT: Duration = Duration::from_secs(60);
/// `execFile`'s default `maxBuffer`: more output than this is an error there.
const MAX_BUFFER: usize = 1024 * 1024;

/// What these reads take from the host's environment.
#[derive(Debug, Clone, Default)]
pub(crate) struct Env {
    /// `USER`, which names the Keychain account Claude Code files its items under.
    user: Option<String>,
    codex_home: Option<String>,
    organon_codex_home: Option<String>,
    ambient_codex_home: Option<String>,
    /// `/usr/bin/security`, which the original runs as `security`. `ORGANON_SECURITY_BIN` is for
    /// tests only, and read only in debug builds: it points at a fake, so no test reaches the
    /// real Keychain, and a release build never runs anything else.
    security: String,
    /// `XDG_DATA_HOME`, trimmed, where OpenCode keeps its logins and the usage history finds
    /// OpenCode, Muse and Devin; `GROK_HOME` and `HERMES_HOME`, trimmed, for Grok and Hermes;
    /// `XDG_CONFIG_HOME` for Cursor's login file.
    xdg_data_home: Option<String>,
    xdg_config_home: Option<String>,
    grok_home: Option<String>,
    hermes_home: Option<String>,
    /// The quota endpoints' hosts and Cursor's dashboard API for the usage history.
    /// `ORGANON_CLAUDE_API_URL`, `ORGANON_CODEX_API_URL`, `ORGANON_GROK_API_URL`,
    /// `ORGANON_AGY_API_URLS` (a comma list) and `ORGANON_CURSOR_API_URL` point them at a local fake
    /// server in tests, read only in debug builds (D-112): a release build calls the real hosts.
    claude_api_url: String,
    codex_api_url: String,
    grok_api_url: String,
    agy_api_urls: Vec<String>,
    cursor_api_url: String,
}

impl Env {
    pub(crate) fn from_env(get: &impl Fn(&str) -> Option<String>) -> Self {
        let trimmed = |key: &str| {
            get(key)
                .map(|v| js::trim(&v).to_owned())
                .filter(|v| !v.is_empty())
        };
        Self {
            user: get("USER").filter(|v| !v.is_empty()),
            codex_home: trimmed("CODEX_HOME"),
            organon_codex_home: trimmed("ORGANON_DEFAULT_CODEX_HOME"),
            ambient_codex_home: trimmed("ORGANON_AMBIENT_CODEX_HOME"),
            security: get("ORGANON_SECURITY_BIN")
                .filter(|v| cfg!(debug_assertions) && !v.is_empty())
                .unwrap_or_else(|| "/usr/bin/security".into()),
            xdg_data_home: trimmed("XDG_DATA_HOME"),
            xdg_config_home: trimmed("XDG_CONFIG_HOME"),
            grok_home: trimmed("GROK_HOME"),
            hermes_home: trimmed("HERMES_HOME"),
            claude_api_url: test_url(get, "ORGANON_CLAUDE_API_URL")
                .unwrap_or_else(|| "https://api.anthropic.com".into()),
            codex_api_url: test_url(get, "ORGANON_CODEX_API_URL")
                .unwrap_or_else(|| "https://chatgpt.com".into()),
            grok_api_url: test_url(get, "ORGANON_GROK_API_URL")
                .unwrap_or_else(|| "https://grok.com".into()),
            agy_api_urls: test_url(get, "ORGANON_AGY_API_URLS").map_or_else(
                || {
                    vec![
                        "https://daily-cloudcode-pa.googleapis.com".into(),
                        "https://cloudcode-pa.googleapis.com".into(),
                    ]
                },
                |list| {
                    list.split(',')
                        .map(|url| js::trim(url).to_owned())
                        .collect()
                },
            ),
            cursor_api_url: test_url(get, "ORGANON_CURSOR_API_URL")
                .unwrap_or_else(|| "https://api2.cursor.sh".into()),
        }
    }
}

/// A test-only base URL: read only in debug builds.
fn test_url(get: &impl Fn(&str) -> Option<String>, key: &str) -> Option<String> {
    get(key).filter(|v| cfg!(debug_assertions) && !v.is_empty())
}

/// `os.homedir()` as these reads use it: `HOME`, when it is an absolute path in the form
/// `path.join` keeps and has no trailing slash, so `join(home, name)` is `home + "/" + name` as
/// the original slices it. With a trailing slash the original's slice drops a character.
fn home(ctx: &Ctx) -> Option<String> {
    ctx.home
        .clone()
        .filter(|h| !h.ends_with('/') && node_path::is_absolute(h) && node_path::normalize(h) == *h)
}

/// A folder's name under `home`: `path.slice(home.length + 1)`.
fn name_under<'a>(path: &'a str, home: &str) -> &'a str {
    path.strip_prefix(home)
        .and_then(|rest| rest.strip_prefix('/'))
        .unwrap_or_default()
}

fn join(parts: &[&str]) -> String {
    node_path::join(parts)
}

fn sha256_hex(bytes: impl AsRef<[u8]>) -> String {
    Sha256::digest(bytes.as_ref())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// JavaScript truthiness of a parsed JSON value; `None` is `undefined`.
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// `JSON.parse(await readFile(path, "utf-8"))`: bad UTF-8 reads as U+FFFD, as Node decodes it.
fn read_json(path: &str) -> Option<Value> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_str(&String::from_utf8_lossy(&bytes)).ok()
}

/// A file that is there but that serde_json refuses, where `JSON.parse` may not (a lone
/// surrogate escape, nesting past 128): what the original makes of it is unknown here, so the
/// original answers the call.
#[derive(Debug)]
struct Unparsed;

/// `read_json` for a Claude profile's file: `Ok(None)` when it cannot be read, as the original
/// skips it, and [`Unparsed`] when it reads but does not parse.
fn read_profile_json(path: &str) -> Result<Option<Value>, Unparsed> {
    let Ok(bytes) = std::fs::read(path) else {
        return Ok(None);
    };
    serde_json::from_str(&String::from_utf8_lossy(&bytes))
        .map(Some)
        .map_err(|_| Unparsed)
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_millis() as f64)
}

/// `realpath(path).catch(() => resolve(path))`; `None` for a relative path, which Node resolves
/// against its own working directory, or for a real path that is not UTF-8, which the original
/// uses where the lexical one would name another folder.
fn canonical(path: &str) -> Option<String> {
    if !node_path::is_absolute(path) {
        return None;
    }
    match std::fs::canonicalize(path) {
        Ok(real) => real.into_os_string().into_string().ok(),
        Err(_) => node_path::resolve(&[path]),
    }
}

/// `readApiBillingFingerprint`: the marker's `mtimeMs`, when the folder is API-billed for `agent`.
fn api_billing_fingerprint(dir: &str, agent: &str) -> Option<String> {
    let path = join(&[dir, API_BILLING_MARKER]);
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > MAX_MARKER_BYTES {
        return None;
    }
    let text = String::from_utf8_lossy(&std::fs::read(&path).ok()?).into_owned();
    (js::trim(&text) == agent).then(|| js::number_to_string(node_path::mtime_ms(&meta)))
}

/// `hasApiMarker` (session-account.ts).
fn has_api_marker(agent: &str, dir: &str) -> bool {
    let path = join(&[dir, API_BILLING_MARKER]);
    std::fs::metadata(&path).is_ok_and(|m| m.len() <= MAX_MARKER_BYTES)
        && std::fs::read(&path)
            .is_ok_and(|bytes| js::trim(&String::from_utf8_lossy(&bytes)) == agent)
}

/// `listSubdirectories`, in the order libuv's `scandir` lists them (byte order).
fn subdirectories(dir: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names.iter().map(|name| join(&[dir, name])).collect()
}

// ---------------------------------------------------------------------------------------------
// Claude
// ---------------------------------------------------------------------------------------------

/// `ClaudeOauthCredential`, the parts the fingerprint needs.
#[derive(Debug, Clone)]
struct Credential {
    /// Truthy, but not always a string: hashing one that is not throws in the original.
    token: Value,
    expires_at: Option<f64>,
    refresh_expires_at: Option<f64>,
}

/// `parseCredential`.
fn parse_credential(raw: &str) -> Option<Credential> {
    credential_in(&serde_json::from_str(raw).ok()?)
}

fn credential_in(parsed: &Value) -> Option<Credential> {
    let oauth = parsed.get("claudeAiOauth")?;
    let token = oauth.get("accessToken");
    if !truthy(token) {
        return None;
    }
    let number = |key: &str| oauth.get(key).and_then(Value::as_f64);
    let has_refresh = matches!(oauth.get("refreshToken"), Some(Value::String(s)) if !s.is_empty());
    Some(Credential {
        token: token.cloned().unwrap_or_default(),
        expires_at: number("expiresAt"),
        refresh_expires_at: number("refreshTokenExpiresAt").filter(|_| has_refresh),
    })
}

fn credential_file(path: &str) -> Result<Option<Credential>, Unparsed> {
    Ok(read_profile_json(path)?.as_ref().and_then(credential_in))
}

/// `classifyLapsedToken` as `LAPSED_RANK`: live 2, stale 1, expired 0.
fn rank(credential: &Credential, now: f64) -> u8 {
    match (credential.expires_at, credential.refresh_expires_at) {
        (None, _) => 2,
        (Some(at), _) if at > now => 2,
        (_, Some(refresh)) if refresh > now => 1,
        _ => 0,
    }
}

/// `pickFreshest`: live beats stale beats expired; among equals the latest expiry, first kept.
fn pick_freshest(
    candidates: impl IntoIterator<Item = Option<Credential>>,
    now: f64,
) -> Option<Credential> {
    pick_freshest_by(candidates, now, |c| c)
}

/// [`pick_freshest`] over anything that holds a credential.
fn pick_freshest_by<T>(
    candidates: impl IntoIterator<Item = Option<T>>,
    now: f64,
    credential: impl Fn(&T) -> &Credential,
) -> Option<T> {
    let mut best: Option<T> = None;
    for candidate in candidates.into_iter().flatten() {
        let better = best.as_ref().is_none_or(|b| {
            let (c, b) = (credential(&candidate), credential(b));
            let (r, br) = (rank(c, now), rank(b, now));
            r > br
                || (r == br
                    && c.expires_at.unwrap_or(f64::INFINITY)
                        > b.expires_at.unwrap_or(f64::INFINITY))
        });
        if better {
            best = Some(candidate);
        }
    }
    best
}

/// The end of `readClaudeLoginFingerprint`: the live token's SHA-256. `Err` where the original
/// throws (a live token that is not a string).
fn fingerprint(credential: Option<Credential>, now: f64) -> Result<Option<String>, ()> {
    match credential {
        Some(c) if rank(&c, now) == 2 => c.token.as_str().map(|t| Some(sha256_hex(t))).ok_or(()),
        _ => Ok(None),
    }
}

/// `keychainServicesForConfigDir`: every spelling Claude Code may have hashed for this folder.
fn keychain_services(config_dir: &str, home: &str) -> Vec<String> {
    let mut spellings = vec![config_dir.to_owned()];
    let mut add = |spelling: String| {
        if !spellings.contains(&spelling) {
            spellings.push(spelling);
        }
    };
    if let Some(rest) = config_dir.strip_prefix(home) {
        add(format!("~{rest}"));
        add(format!("$HOME{rest}"));
    }
    match config_dir.strip_suffix('/') {
        Some(trimmed) => add(trimmed.to_owned()),
        None => add(format!("{config_dir}/")),
    }
    let nfc = icu_normalizer::ComposingNormalizerBorrowed::new_nfc();
    spellings
        .iter()
        .map(|s| {
            let hash = sha256_hex(nfc.normalize(s).as_bytes());
            format!("Claude Code-credentials-{}", &hash[..8])
        })
        .collect()
}

/// A pipe read up to `execFile`'s `maxBuffer`; `Err` once it holds more.
async fn capped(mut pipe: impl tokio::io::AsyncRead + Unpin) -> Result<Vec<u8>, ()> {
    use tokio::io::AsyncReadExt;
    let mut buf = Vec::new();
    (&mut pipe)
        .take(MAX_BUFFER as u64 + 1)
        .read_to_end(&mut buf)
        .await
        .map_err(|_| ())?;
    if buf.len() > MAX_BUFFER {
        Err(())
    } else {
        Ok(buf)
    }
}

/// One `security` run, as `execFile` with a five-second limit: its stdout, or `None` for a
/// failure, a time-out or too much output. Either way out, the child is killed when dropped.
/// Runs `security`; `limit` is `None` where the original's `execFile` sets no timeout.
async fn security(bin: &str, args: &[&str], limit: Option<Duration>) -> Option<String> {
    let mut child = tokio::process::Command::new(bin)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let (stdout, stderr) = (child.stdout.take()?, child.stderr.take()?);
    let run = async {
        let (out, _) = tokio::try_join!(capped(stdout), capped(stderr)).ok()?;
        let status = child.wait().await.ok()?;
        status
            .success()
            .then(|| String::from_utf8_lossy(&out).into_owned())
    };
    match limit {
        Some(limit) => tokio::time::timeout(limit, run).await.ok()?,
        None => run.await,
    }
}

/// `readKeychainSecrets`: every distinct secret under `service`, the CLI's own account first,
/// then unscoped. `None` without `USER`.
async fn keychain_secrets(env: &Env, service: &str) -> Option<Vec<String>> {
    if !cfg!(target_os = "macos") {
        return Some(Vec::new());
    }
    // shortcut: without USER the original also probes the passwd name and Bun's "unknown";
    // that case goes to the original until a launch without USER needs it here.
    let user = env.user.as_deref()?;
    let valid = user
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    let account = if valid {
        user
    } else {
        KEYCHAIN_ACCOUNT_FALLBACK
    };
    let mut secrets: Vec<String> = Vec::new();
    for scoped in [true, false] {
        let mut args = vec!["find-generic-password"];
        if scoped {
            args.extend(["-a", account]);
        }
        args.extend(["-s", service, "-w"]);
        if let Some(out) = security(&env.security, &args, Some(SECURITY_TIMEOUT)).await {
            let secret = js::trim(&out).to_owned();
            if !secret.is_empty() && !secrets.contains(&secret) {
                secrets.push(secret);
            }
        }
    }
    Some(secrets)
}

/// The keychain's credentials under `services`, in the order the original reads them.
async fn keychain_credentials(env: &Env, services: &[String]) -> Option<Vec<Option<Credential>>> {
    let mut out = Vec::new();
    for service in services {
        out.extend(
            keychain_secrets(env, service)
                .await?
                .iter()
                .map(|s| parse_credential(s)),
        );
    }
    Some(out)
}

/// `readClaudeIdentity`: the email of a folder whose `.claude.json` names an OAuth account.
fn claude_identity(config_dir: &str) -> Result<Option<Value>, Unparsed> {
    let path = join(&[config_dir, ".claude.json"]);
    let Ok(meta) = std::fs::metadata(&path) else {
        return Ok(None);
    };
    if !meta.is_file() || meta.len() > MAX_STATE_FILE_BYTES {
        return Ok(None);
    }
    let Some(account) = read_profile_json(&path)?.and_then(|v| v.get("oauthAccount").cloned())
    else {
        return Ok(None);
    };
    if !truthy(account.get("accountUuid")) && !truthy(account.get("emailAddress")) {
        return Ok(None);
    }
    Ok(Some(
        account.get("emailAddress").cloned().unwrap_or(Value::Null),
    ))
}

/// A Claude profile `discoverClaudeProfiles` finds, with its credential file read.
struct ClaudeProfile {
    config_dir: String,
    email: Value,
    api_fingerprint: Option<String>,
    file: Option<Credential>,
}

/// `discoverClaudeProfiles`: dot-dirs at home and dirs under `~/.config`, without the defaults.
/// `credentials` reads each subscription profile's credential file too.
/// shortcut: the original stops after a 1.5 s scan budget; this reads every candidate.
fn claude_profiles(home: &str, credentials: bool) -> Result<Vec<ClaudeProfile>, Unparsed> {
    let excluded = [join(&[home, ".claude"]), join(&[home, ".config", "claude"])];
    let mut candidates: Vec<String> = subdirectories(home)
        .into_iter()
        .filter(|path| name_under(path, home).starts_with('.'))
        .chain(subdirectories(&join(&[home, ".config"])))
        .collect();
    // `Array.prototype.sort`: UTF-16 code unit order.
    candidates.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    candidates
        .into_iter()
        .filter(|c| !excluded.contains(c))
        .map(|config_dir| {
            let identity = claude_identity(&config_dir)?;
            let api_fingerprint = api_billing_fingerprint(&config_dir, "claude");
            if identity.is_none() && api_fingerprint.is_none() {
                return Ok(None);
            }
            // An API profile's credentials are never opened.
            let file = if credentials && api_fingerprint.is_none() {
                credential_file(&join(&[&config_dir, ".credentials.json"]))?
            } else {
                None
            };
            Ok(Some(ClaudeProfile {
                email: identity.unwrap_or(Value::Null),
                config_dir,
                api_fingerprint,
                file,
            }))
        })
        .filter_map(Result::transpose)
        .collect()
}

/// `readDefaultLoginEmail`.
fn default_login_email(home: &str) -> Result<Value, Unparsed> {
    Ok(read_profile_json(&join(&[home, ".claude.json"]))?
        .filter(|v| !v.is_null())
        .and_then(|v| v.get("oauthAccount")?.get("emailAddress").cloned())
        .unwrap_or(Value::Null))
}

// ---------------------------------------------------------------------------------------------
// Codex
// ---------------------------------------------------------------------------------------------

/// `resolveAmbientCodexHome`: a `CODEX_HOME` the user set, not one Organon injected.
fn ambient_codex_home(home: &str, env: &Env) -> Option<String> {
    if let Some(own) = &env.codex_home {
        let injected = match &env.organon_codex_home {
            Some(organon) => canonical(own)? == canonical(organon)?,
            None => false,
        };
        if !injected {
            return node_path::resolve(&[own]);
        }
    }
    if let Some(preserved) = &env.ambient_codex_home {
        return node_path::resolve(&[preserved]);
    }
    Some(join(&[home, ".codex"]))
}

/// `readCodexProfileKind`: `(credentialKind, loginFingerprint)`, or `None` without a login. The
/// marker comes first, so an API-billed home's `auth.json` (the raw key) is never opened.
fn codex_profile_kind(home: &str) -> Option<(&'static str, Option<String>)> {
    if let Some(fingerprint) = api_billing_fingerprint(home, "codex") {
        return Some(("api_key", Some(fingerprint)));
    }
    let parsed = read_json(&join(&[home, "auth.json"]))?;
    truthy(parsed.get("tokens").and_then(|t| t.get("access_token")))
        .then_some(("subscription", None))
}

/// A Codex home and its `(credentialKind, loginFingerprint)`.
type CodexHome = (String, (&'static str, Option<String>));

/// `discoverCodexHomes`: the default home first, listed even without a login, then every
/// `~/.codex*` dot-dir with one.
fn codex_homes(home: &str, env: &Env) -> Option<Vec<CodexHome>> {
    let default_home = ambient_codex_home(home, env)?;
    let mut homes = vec![(
        default_home.clone(),
        codex_profile_kind(&default_home).unwrap_or(("subscription", None)),
    )];
    for candidate in subdirectories(home) {
        if !name_under(&candidate, home).starts_with(".codex") || candidate == default_home {
            continue;
        }
        if let Some(kind) = codex_profile_kind(&candidate) {
            homes.push((candidate, kind));
        }
    }
    Some(homes)
}

/// The Codex homes with the fingerprints `logins` adds: `auth.json`'s hash for a subscription.
fn codex_logins(home: &str, env: &Env) -> Option<Vec<Value>> {
    Some(
        codex_homes(home, env)?
            .into_iter()
            .map(|(home, (kind, login_fingerprint))| {
                let mut fingerprint = login_fingerprint;
                if kind == "subscription"
                    && codex_profile_kind(&home).is_some_and(|(k, _)| k == "subscription")
                    && let Ok(bytes) = std::fs::read(join(&[&home, "auth.json"]))
                {
                    fingerprint = Some(sha256_hex(bytes));
                }
                json!({ "home": home, "fingerprint": fingerprint, "credentialKind": kind })
            })
            .collect(),
    )
}

// ---------------------------------------------------------------------------------------------
// The procedures
// ---------------------------------------------------------------------------------------------

/// `usage.logins`: local login discovery, safe to poll while a sign-in runs in a terminal.
pub(super) async fn logins(ctx: Ctx, _call: Call) -> Answer {
    let Some(home) = home(&ctx) else {
        return Answer::Original;
    };
    let env = ctx.usage.clone();
    let scan = {
        let (home, env) = (home.clone(), env.clone());
        tokio::task::spawn_blocking(move || {
            let files = [
                join(&[&home, ".claude", ".credentials.json"]),
                join(&[&home, ".config", "claude", "credentials.json"]),
            ]
            .map(|path| credential_file(&path).ok());
            let codex = codex_logins(&home, &env)?;
            Some((
                claude_profiles(&home, true).ok()?,
                codex,
                default_login_email(&home).ok()?,
                files.into_iter().collect::<Option<Vec<_>>>()?,
            ))
        })
        .await
    };
    let Ok(Some((profiles, codex, default_email, default_files))) = scan else {
        return Answer::Original;
    };
    let now = now_ms();

    let default = async {
        let mut candidates =
            keychain_credentials(&env, &[CLAUDE_KEYCHAIN_SERVICE.to_owned()]).await?;
        candidates.extend(default_files);
        fingerprint(pick_freshest(candidates, now), now).ok()
    };
    let claude = futures_util::future::join_all(profiles.into_iter().map(|profile| {
        let (env, home) = (&env, &home);
        async move {
            let kind = if profile.api_fingerprint.is_some() {
                "api_key"
            } else {
                "subscription"
            };
            let fingerprint = match profile.api_fingerprint {
                Some(api) => Some(api),
                None => {
                    let services = keychain_services(&profile.config_dir, home);
                    let mut candidates = vec![profile.file];
                    candidates.extend(keychain_credentials(env, &services).await?);
                    fingerprint(pick_freshest(candidates, now), now).ok()?
                }
            };
            Some(json!({
                "configDir": profile.config_dir,
                "email": profile.email,
                "credentialKind": kind,
                "fingerprint": fingerprint,
            }))
        }
    }));
    let (default, claude) = futures_util::join!(default, claude);
    let (Some(default), Some(claude)) = (default, claude.into_iter().collect::<Option<Vec<_>>>())
    else {
        return Answer::Original;
    };
    Answer::Value(Output::json(json!({
        "homeDir": home,
        "claudeDefaultFingerprint": default,
        "claude": claude,
        "codex": codex,
        "claudeDefaultEmail": default_email,
    })))
}

/// `days` as the procedures' input schemas take it: an integer from 1 to 90
/// (`MAX_BACKFILL_DAYS` for the leaderboard, also 90). Anything else is the original's error.
fn days_input(call: &Call) -> Option<u32> {
    let days = input::object(call)?.get("days")?.as_f64()?;
    (days.fract() == 0.0 && (1.0..=90.0).contains(&days)).then_some(days as u32)
}

fn history_host(ctx: &Ctx) -> Option<history::Host> {
    Some(history::Host {
        home: home(ctx)?,
        claude_config_dir: ctx.claude_config_dir.clone(),
        env: ctx.usage.clone(),
    })
}

/// `usage.history`: token and cost history from the agents' own logs and stores, read by
/// [`history`]; any input it does not reproduce goes to the original.
pub(super) async fn usage_history(ctx: Ctx, call: Call) -> Answer {
    let (Some(days), Some(host)) = (days_input(&call), history_host(&ctx)) else {
        return Answer::Original;
    };
    match history::history(&ctx, host, days).await {
        Ok(Some(value)) => Answer::Value(Output::json(value)),
        Ok(None) => Answer::Original,
        Err(timed_out) => super::terminals::internal(timed_out.0, &call.path),
    }
}

/// `usage.leaderboardPayload`: the same entries bucketed by UTC day, with merged agent PRs.
pub(super) async fn leaderboard_payload(ctx: Ctx, call: Call) -> Answer {
    let (Some(days), Some(host)) = (days_input(&call), history_host(&ctx)) else {
        return Answer::Original;
    };
    match history::leaderboard_payload(&ctx, host, days).await {
        Ok(Some(value)) => Answer::Value(Output::json(value)),
        Ok(None) => Answer::Original,
        Err(timed_out) => super::terminals::internal(timed_out.0, &call.path),
    }
}

/// `usage.sessionAccount`: the account a terminal agent's session started on, while that login
/// is still the folder's.
pub(super) async fn session_account(ctx: Ctx, call: Call) -> Answer {
    let (Some(layer), Some(home)) = (super::terminals::layer(&ctx), home(&ctx)) else {
        return Answer::Original;
    };
    let Some(input) = input::object(&call) else {
        return Answer::Original;
    };
    let (Some(Value::String(workspace)), Some(Value::String(terminal)), Some(Value::Number(at))) = (
        input.get("workspaceId").cloned(),
        input.get("terminalId").cloned(),
        input.get("startedAt").cloned(),
    ) else {
        return Answer::Original;
    };
    let answer = tokio::task::spawn_blocking(move || {
        let bindings = layer
            .store
            .list_by_workspace(&workspace, &ListFilter::default())
            .ok()?;
        let snapshot = bindings
            .into_iter()
            .find(|b| b.terminal_id == terminal && Some(b.started_at as f64) == at.as_f64())
            .and_then(|b| b.account)
            .filter(|account| !account.is_null());
        let Some(snapshot) = snapshot else {
            return Some(Output::json(Value::Null));
        };
        if !validate_session_account(&snapshot, &home)? {
            return Some(Output::json(Value::Null));
        }
        let source = if snapshot.get("identity") == Some(&json!("api-env")) {
            "environment"
        } else {
            "profile"
        };
        let keys = ["agent", "selection", "credentialKind", "email"];
        let mut out = serde_json::Map::new();
        for key in keys {
            out.insert(
                key.into(),
                snapshot.get(key).cloned().unwrap_or(Value::Null),
            );
        }
        out.insert("source".into(), source.into());
        let mut output = Output::json(Value::Object(out));
        for key in keys {
            if snapshot.get(key).is_none() {
                output = output.with_undefined(key);
            }
        }
        Some(output)
    })
    .await;
    match answer {
        Ok(Some(output)) => Answer::Value(output),
        _ => Answer::Original,
    }
}

/// `validateSessionAccount`; `None` for a snapshot the original may read differently.
fn validate_session_account(snapshot: &Value, home: &str) -> Option<bool> {
    let snapshot = snapshot.as_object()?;
    if snapshot.get("credentialKind") == Some(&json!("api_key")) {
        return Some(true);
    }
    let agent = snapshot.get("agent")?.as_str()?;
    let directory = match snapshot.get("directory") {
        Some(Value::String(dir)) if !dir.is_empty() => dir,
        value if !truthy(value) => return Some(false),
        _ => return None,
    };
    if has_api_marker(agent, directory) {
        return Some(false);
    }
    let current = account_identity(agent, directory, home)?;
    Some(current.is_some_and(|identity| snapshot.get("identity") == Some(&Value::String(identity))))
}

/// `readAccountIdentity`'s `identity`: see [`account_login`].
fn account_identity(agent: &str, directory: &str, home: &str) -> Option<Option<String>> {
    Some(account_login(agent, directory, home)?.map(|(identity, _)| identity))
}

/// `readAccountIdentity`: a hash of the login's account id, subject and email, and the email,
/// or `Some(None)` when there is no readable login. `None` for a relative folder.
fn account_login(agent: &str, directory: &str, home: &str) -> Option<Option<(String, String)>> {
    if !node_path::is_absolute(directory) {
        return None;
    }
    let (claude, codex) = (agent == "claude", agent == "codex");
    let file = if codex {
        join(&[directory, "auth.json"])
    } else if canonical(directory)? == canonical(&join(&[home, ".claude"]))? {
        // Only the default `~/.claude` keeps its state next door.
        join(&[home, ".claude.json"])
    } else {
        join(&[directory, ".claude.json"])
    };
    // A Claude state file serde_json refuses but `JSON.parse` may take: the original answers.
    if claude
        && std::fs::metadata(&file).is_ok_and(|m| m.len() <= MAX_STATE_FILE_BYTES)
        && read_profile_json(&file).is_err()
    {
        return None;
    }
    let read = || -> Option<(String, String)> {
        if std::fs::metadata(&file).ok()?.len() > MAX_STATE_FILE_BYTES {
            return None;
        }
        let data = read_json(&file).filter(|d| !d.is_null())?;
        let claims = match data.get("tokens").and_then(|t| t.get("id_token")) {
            Some(Value::String(token)) if codex => {
                let payload = token.split('.').nth(1)?;
                let decoded = base64url_lenient(payload);
                Some(serde_json::from_str::<Value>(&String::from_utf8_lossy(&decoded)).ok()?)
            }
            _ => None,
        };
        let claims = claims.unwrap_or(Value::Null);
        let account = data.get("oauthAccount").unwrap_or(&Value::Null);
        let id = if claude {
            account.get("accountUuid")
        } else {
            data.get("tokens").and_then(|t| t.get("account_id"))
        };
        let email = if claude {
            account.get("emailAddress")
        } else {
            claims.get("email")
        };
        let (Some(Value::String(id)), Some(Value::String(email))) = (id, email) else {
            return None;
        };
        if id.is_empty() || email.is_empty() {
            return None;
        }
        let sub = claims.get("sub").cloned();
        if codex && !matches!(sub, Some(Value::String(_))) {
            return None;
        }
        // `JSON.stringify([id, claims?.sub, email])`: an undefined entry is `null`.
        let text = serde_json::to_string(&json!([id, sub.unwrap_or(Value::Null), email])).ok()?;
        Some((sha256_hex(text), email.clone()))
    };
    Some(read())
}

/// `captureSessionAccount` (session-account.ts), for a terminal agent's `Attached` hook (7-11c):
/// the login a session starts on, or `Some(None)` without one. `None` for a case the port does
/// not model (a home not in `path.join` form, a relative folder, a state file serde_json
/// refuses), which the caller leaves to the original.
pub(crate) fn capture_session_account(
    agent: Option<&str>,
    profile: &str,
    api_key: bool,
    home: &str,
    env: &Env,
) -> Option<Option<Value>> {
    let agent = match agent {
        Some(agent @ ("claude" | "codex")) => agent,
        _ => return Some(None),
    };
    if api_key {
        return Some(Some(json!({
            "agent": agent, "selection": null, "credentialKind": "api_key", "identity": "api-env",
        })));
    }
    if home.ends_with('/') || !node_path::is_absolute(home) || node_path::normalize(home) != home {
        return None;
    }
    let kind = |api: bool| if api { "api_key" } else { "subscription" };
    let profiles: Vec<(String, Value, &str)> = if agent == "claude" {
        let default = join(&[home, ".claude"]);
        let default_kind = kind(has_api_marker("claude", &default));
        std::iter::once((default, Value::Null, default_kind))
            .chain(claude_profiles(home, false).ok()?.into_iter().map(|p| {
                let api = p.api_fingerprint.is_some();
                (p.config_dir.clone(), Value::String(p.config_dir), kind(api))
            }))
            .collect()
    } else {
        codex_homes(home, env)?
            .into_iter()
            .enumerate()
            .map(|(index, (dir, (kind, _)))| {
                let selection = if index == 0 { Value::Null } else { json!(dir) };
                (dir, selection, kind)
            })
            .collect()
    };
    let wanted = if profile.is_empty() {
        profiles.first().map_or("", |(dir, _, _)| dir.as_str())
    } else {
        profile
    };
    let directory = canonical(wanted)?;
    for (dir, selection, kind) in profiles {
        if canonical(&dir)? != directory {
            continue;
        }
        if kind == "api_key" {
            return Some(Some(json!({
                "agent": agent, "selection": selection, "credentialKind": "api_key",
                "identity": "api-profile",
            })));
        }
        if let Some((identity, email)) = account_login(agent, &dir, home)? {
            return Some(Some(json!({
                "agent": agent, "selection": selection, "credentialKind": "subscription",
                "identity": identity, "email": email, "directory": dir,
            })));
        }
    }
    Some(None)
}

/// `Buffer.from(text, "base64url")`: both alphabets, characters outside them skipped, up to the
/// first `=`; leftover bits dropped.
fn base64url_lenient(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let (mut bits, mut count) = (0u32, 0u32);
    for c in text.bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => continue,
        };
        bits = (bits << 6) | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// The writes (6-3c)
// ---------------------------------------------------------------------------------------------

/// The pointer file the agent wrappers read at every launch, and its legacy `host_settings` column.
fn pointer_and_column(agent: Option<&Value>) -> Option<(&'static str, &'static str)> {
    match agent?.as_str()? {
        "claude" => Some(("default-claude-config-dir", "default_claude_config_dir")),
        "codex" => Some(("default-codex-home", "default_codex_home")),
        _ => None,
    }
}

/// `usage.setDefaultAccount`: the settings row, then the pointer, then, for a profile folder,
/// its provisioning. A profile must be an account the quota cache lists, and is checked for
/// what the port does not provision alike before anything is written; such a case goes to the
/// original. Both writes are idempotent, so a pointer that cannot be written goes to the
/// original as well, which writes both again and answers its own error.
///
/// A call handed back after the quota read keeps the reads after it in the original
/// ([`quota::Cache::hand_back`]); the flag goes on only in 6-3e, with `usage.quota`.
pub(super) async fn set_default_account(ctx: Ctx, call: Call) -> Answer {
    let Some(input) = input::object(&call) else {
        return Answer::Original;
    };
    let Some((pointer, column)) = pointer_and_column(input.get("agent")) else {
        return Answer::Original;
    };
    let Some(app_home) = ctx.app_home().filter(|h| node_path::is_absolute(h)) else {
        return Answer::Original;
    };
    let selection = match input.get("selection") {
        Some(Value::Null) => {
            return if set_default(&ctx, app_home, pointer, column, None).await {
                success()
            } else {
                Answer::Original
            };
        }
        Some(Value::String(selection)) => selection.clone(),
        _ => return Answer::Original,
    };
    let agent = agent_of(column);
    let Some(home) = home(&ctx) else {
        return Answer::Original;
    };
    let cache = match listed(&ctx, agent, &selection).await {
        Some((cache, true)) => cache,
        Some((_, false)) => {
            let message = format!(
                "No {agent} login found at {selection} \u{2014} refresh usage and pick again."
            );
            let (shape, meta) = crate::trpc::procedure_error("BAD_REQUEST", &message, &call.path);
            return Answer::Error(shape, meta);
        }
        None => return Answer::Original,
    };
    let back = || {
        cache.hand_back();
        Answer::Original
    };
    let Some(provisioning) = Provisioning::checked(&ctx, agent, &selection, home, &app_home).await
    else {
        return back();
    };
    if !set_default(&ctx, app_home, pointer, column, Some(selection.clone())).await {
        return back();
    }
    // Best effort, as the original's: a failed provisioning keeps the switch.
    if let Ok(Err(e)) = tokio::task::spawn_blocking(move || provisioning.run()).await {
        eprintln!(
            "[host-service] provisioning {agent} account {selection} failed (continuing): {e}"
        );
    }
    success()
}

fn agent_of(column: &str) -> &'static str {
    if column == "default_claude_config_dir" {
        "claude"
    } else {
        "codex"
    }
}

/// Whether the quota cache lists the account, with the cache; `None` when it cannot be read.
async fn listed(ctx: &Ctx, agent: &str, selection: &str) -> Option<(Arc<quota::Cache>, bool)> {
    let cache = quota_cache(ctx).ok()?;
    let Ok(sources) = quota::Sources::from_ctx(ctx) else {
        cache.hand_back();
        return None;
    };
    let accounts = cache.quota(&sources, false).await.ok()?;
    let known = accounts.iter().any(|account| {
        account.get("agent").and_then(Value::as_str) == Some(agent)
            && account.get("selection").and_then(Value::as_str) == Some(selection)
    });
    Some((cache, known))
}

fn success() -> Answer {
    Answer::Value(Output::json(json!({ "success": true })))
}

/// `setDefaultAccountSelection(db, agent, selection)`: the settings row, then the pointer.
/// `false` when either fails; both writes are idempotent.
async fn set_default(
    ctx: &Ctx,
    app_home: String,
    pointer: &'static str,
    column: &str,
    selection: Option<String>,
) -> bool {
    let sql = format!(
        "insert into \"host_settings\" (\"id\", \"{column}\") values (1, ?1) \
         on conflict (\"id\") do update set \"{column}\" = excluded.\"{column}\""
    );
    let value = selection.clone();
    if super::write_db(ctx, move |tx| tx.execute(&sql, [value]))
        .await
        .is_none()
    {
        return false;
    }
    let written = tokio::task::spawn_blocking(move || {
        write_pointer(&app_home, pointer, selection.as_deref().unwrap_or_default())
    })
    .await;
    matches!(written, Ok(Ok(())))
}

/// `provisionClaudeAccount` / `provisionCodexAccount`: the default account's session state
/// shared into a profile, then agent-setup's provisioning of it.
struct Provisioning {
    agent: provision::Agent,
    profile: String,
    home: String,
    app_home: String,
    default_dir: String,
}

impl Provisioning {
    /// `None` when the port would not provision this profile as the original does; nothing is
    /// written either way.
    async fn checked(
        ctx: &Ctx,
        agent: &str,
        profile: &str,
        home: String,
        app_home: &str,
    ) -> Option<Self> {
        let (agent, env) = (agent.to_owned(), ctx.usage.clone());
        let (profile, app_home) = (profile.to_owned(), app_home.to_owned());
        tokio::task::spawn_blocking(move || {
            let (agent, default_dir) = match agent.as_str() {
                "claude" => (provision::Agent::Claude, join(&[&home, ".claude"])),
                _ => (provision::Agent::Codex, ambient_codex_home(&home, &env)?),
            };
            let this = Self {
                agent,
                profile,
                home,
                app_home,
                default_dir,
            };
            // A relative path is resolved against the original's own working directory.
            let absolute =
                node_path::is_absolute(&this.profile) && node_path::is_absolute(&this.default_dir);
            (absolute
                && session_share::names_readable(
                    &this.profile,
                    &this.default_dir,
                    &this.home,
                    this.spec(),
                )
                && provision::check(agent, &this.profile, &this.places()).is_ok())
            .then_some(this)
        })
        .await
        .ok()
        .flatten()
    }

    fn spec(&self) -> &'static session_share::Spec {
        match self.agent {
            provision::Agent::Claude => &session_share::CLAUDE_SHARE,
            provision::Agent::Codex => &session_share::CODEX_SHARE,
        }
    }

    fn places(&self) -> provision::Places<'_> {
        provision::Places {
            home: &self.home,
            app_home: &self.app_home,
            default_dir: &self.default_dir,
        }
    }

    /// `Err` where the original throws.
    fn run(&self) -> std::io::Result<()> {
        session_share::share_session_state(
            &self.profile,
            &self.default_dir,
            &self.home,
            self.spec(),
        )
        .map_err(|_| std::io::Error::other("a relative path"))?;
        provision::provision(self.agent, &self.profile, &self.places()).map(drop)
    }
}

/// `provisionSelectedAccounts` (account-provisioning.ts), once at host start while this host
/// answers the usage writes; the original skips its own boot run then (6-3e-b).
pub(crate) async fn provision_selected_accounts(ctx: Ctx) {
    if !ctx.next_usage || ctx.db_path.is_none() {
        return;
    }
    // The original has migrated the database once it answers, or with `next_self_start` this host.
    ctx.database_ready().await;
    let app_home = ctx.app_home().filter(|h| node_path::is_absolute(h));
    let (Some(app_home), Some(home)) = (app_home, home(&ctx)) else {
        eprintln!("[host-service] account provisioning failed: no absolute home folder");
        return;
    };
    let db_home = app_home.clone();
    let Some(Ok((claude, codex))) =
        super::read_db(&ctx, move |db| Ok(boot_selections(&db_home, db))).await
    else {
        eprintln!(
            "[host-service] account provisioning failed: the selected accounts were not read"
        );
        return;
    };
    for (agent, dir) in [("claude", claude), ("codex", codex)] {
        // A pointer at a vanished folder is skipped, not made again.
        let Some(dir) = dir.filter(|d| !d.is_empty() && std::path::Path::new(d).exists()) else {
            continue;
        };
        let checked = Provisioning::checked(&ctx, agent, &dir, home.clone(), &app_home).await;
        // A profile this port does not provision alike, such as one with its own `skills/`,
        // is handed to the original, which shares and provisions it as its own boot run does.
        let Some(provisioning) = checked else {
            let input = json!({"agent": agent, "dir": dir});
            let handed = match ctx.bridge.as_ref() {
                Some(bridge) => bridge
                    .call("/front-door/provision-account", &input, PREPARE_TIMEOUT)
                    .await
                    .map(drop),
                None => Err(anyhow::anyhow!("no bridge to the original")),
            };
            if let Err(e) = handed {
                eprintln!(
                    "[host-service] provisioning the selected account {dir} failed (continuing): {e}"
                );
            }
            continue;
        };
        if let Ok(Err(e)) = tokio::task::spawn_blocking(move || provisioning.run()).await {
            eprintln!(
                "[host-service] provisioning the selected account {dir} failed (continuing): {e}"
            );
        }
    }
}

/// `getDefaultAccountSelections` with its migration: a legacy column with no pointer file is
/// first linked into one, unless another host made it already. `Err` where the original throws.
fn boot_selections(app_home: &str, db: &rusqlite::Connection) -> Result<Selections, ()> {
    use rusqlite::OptionalExtension;
    let row: Option<(Option<String>, Option<String>)> = db
        .query_row(
            "select \"default_claude_config_dir\", \"default_codex_home\" from \"host_settings\" limit 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(drop)?;
    let (claude, codex) = row.unwrap_or_default();
    let pointer = |name: &str| match std::fs::read(join(&[app_home, "state", name])) {
        Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(()),
    };
    let pick = |name: &str, legacy: Option<String>| -> Result<Option<String>, ()> {
        let mut found = pointer(name)?;
        if found.is_none()
            && let Some(legacy) = legacy.as_deref().filter(|v| !v.is_empty())
        {
            migrate_pointer(app_home, name, legacy);
            found = pointer(name)?;
        }
        Ok(match found {
            Some(value) => (!value.is_empty()).then_some(value),
            None => legacy,
        })
    };
    Ok((
        pick("default-claude-config-dir", claude)?,
        pick("default-codex-home", codex)?,
    ))
}

/// `migrateDefaultAccountPointer`, best effort: the written file is linked into place, so it
/// claims the pointer only while none exists.
fn migrate_pointer(app_home: &str, name: &str, selection: &str) {
    let dir = join(&[app_home, "state"]);
    let pointer = join(&[&dir, name]);
    let Some(uuid) = js::random_uuid() else {
        return;
    };
    let temporary = format!("{pointer}.{}.{uuid}.tmp", std::process::id());
    if std::fs::create_dir_all(&dir).is_ok() && std::fs::write(&temporary, selection).is_ok() {
        let _ = std::fs::hard_link(&temporary, &pointer);
    }
    let _ = std::fs::remove_file(&temporary);
}

const ELOOP: i32 = 62;

/// `syncDefaultAccountPointer`: a temporary file renamed over the pointer, or over what a
/// symlinked pointer points at, so the link survives.
fn write_pointer(app_home: &str, name: &str, selection: &str) -> std::io::Result<()> {
    let dir = join(&[app_home, "state"]);
    std::fs::create_dir_all(&dir)?;
    let path = join(&[&dir, name]);
    let target = match std::fs::canonicalize(&path) {
        Ok(real) => real.to_string_lossy().into_owned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound || e.raw_os_error() == Some(ELOOP) => {
            path
        }
        Err(e) => return Err(e),
    };
    let uuid = js::random_uuid().ok_or_else(|| std::io::Error::other("no random source"))?;
    let temporary = format!("{target}.{}.{uuid}.tmp", std::process::id());
    let written =
        std::fs::write(&temporary, selection).and_then(|()| std::fs::rename(&temporary, &target));
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

/// `usage.prepareAccount`: a discovered profile gets the default account's session state and
/// agent-setup's provisioning, as at a switch. What the port does not provision alike goes to
/// the original before anything is written; a failed step goes to it after, which repeats the
/// idempotent steps and answers its own error.
pub(super) async fn prepare_account(ctx: Ctx, call: Call) -> Answer {
    let Some(input) = input::object(&call) else {
        return Answer::Original;
    };
    let app_home = ctx.app_home().filter(|h| node_path::is_absolute(h));
    let (Some(agent), Some(Value::String(selection)), Some(home), Some(app_home)) = (
        input
            .get("agent")
            .and_then(Value::as_str)
            .map(str::to_owned),
        input.get("selection").cloned(),
        home(&ctx),
        app_home,
    ) else {
        return Answer::Original;
    };
    if agent != "claude" && agent != "codex" {
        return Answer::Original;
    }
    let env = ctx.usage.clone();
    let (claude, wanted, root) = (agent == "claude", selection.clone(), home.clone());
    let discovered = tokio::task::spawn_blocking(move || {
        Some(if claude {
            claude_profiles(&root, false)
                .ok()?
                .iter()
                .any(|p| p.config_dir == wanted)
        } else {
            codex_homes(&root, &env)?.iter().any(|(h, _)| *h == wanted)
        })
    })
    .await;
    match discovered {
        Ok(Some(true)) => {}
        Ok(Some(false)) => {
            let message = format!("No {agent} profile found at {selection}.");
            let (shape, meta) = crate::trpc::procedure_error("BAD_REQUEST", &message, &call.path);
            return Answer::Error(shape, meta);
        }
        _ => return Answer::Original,
    }
    let Some(provisioning) = Provisioning::checked(&ctx, &agent, &selection, home, &app_home).await
    else {
        return Answer::Original;
    };
    match tokio::task::spawn_blocking(move || provisioning.run()).await {
        Ok(Ok(())) => success(),
        _ => Answer::Original,
    }
}

/// `usage.removeAccount`: a discovered profile's folder and, for Claude on macOS, its scoped
/// Keychain items; then the default pointer, when it named that profile. Everything that could
/// make the original answer differently is checked before the first delete, and goes to it.
///
/// ORGANON_NEXT_USAGE turns this on only in 6-3e, with the `usage.quota` arm, so the original's
/// quota cache is no longer the reader by then. A call handed back after the quota read keeps
/// the reads after it in the original ([`quota::Cache::hand_back`]).
pub(super) async fn remove_account(ctx: Ctx, call: Call) -> Answer {
    let Some(input) = input::object(&call) else {
        return Answer::Original;
    };
    let Some((pointer, column)) = pointer_and_column(input.get("agent")) else {
        return Answer::Original;
    };
    let agent = if column == "default_claude_config_dir" {
        "claude"
    } else {
        "codex"
    };
    let app_home = ctx.app_home().filter(|h| node_path::is_absolute(h));
    let (Some(Value::String(selection)), Some(home), Some(app_home)) =
        (input.get("selection").cloned(), home(&ctx), app_home)
    else {
        return Answer::Original;
    };
    let Some((cache, known)) = listed(&ctx, agent, &selection).await else {
        return Answer::Original;
    };
    let back = || {
        cache.hand_back();
        Answer::Original
    };
    if !known {
        let message = format!("No removable {agent} profile at {selection}.");
        let (shape, meta) = crate::trpc::procedure_error("BAD_REQUEST", &message, &call.path);
        return Answer::Error(shape, meta);
    }
    // The original refuses these with its own error.
    let Some(dir) = removable_dir(&selection, &home, &ctx.usage) else {
        return back();
    };
    let (db_app_home, wanted) = (app_home.clone(), selection.clone());
    let Some(Some(clear)) = super::read_db(&ctx, move |c| {
        Ok(pointer_names(c, &db_app_home, agent, &wanted))
    })
    .await
    else {
        return back();
    };
    if agent == "claude" && cfg!(target_os = "macos") {
        for service in keychain_services(&dir, &home) {
            // An item absent under this spelling is nothing to delete.
            let _ = security(
                &ctx.usage.security,
                &["delete-generic-password", "-s", &service],
                None,
            )
            .await;
        }
    }
    // A failed delete is the original's to answer; it deletes again from where this stopped.
    let removed = tokio::task::spawn_blocking(move || remove_tree(&dir)).await;
    if !matches!(removed, Ok(Ok(()))) {
        return back();
    }
    if clear && !set_default(&ctx, app_home, pointer, column, None).await {
        return back();
    }
    cache.forget();
    success()
}

/// `assertRemovableProfileDir`: under the home, and not a default home.
fn removable_dir(selection: &str, home: &str, env: &Env) -> Option<String> {
    let dir = node_path::resolve(&[selection]).filter(|_| node_path::is_absolute(selection))?;
    if !dir.starts_with(&format!("{home}/")) {
        return None;
    }
    let protected = [
        home.to_owned(),
        join(&[home, ".claude"]),
        join(&[home, ".config", "claude"]),
        join(&[home, ".config"]),
        join(&[home, ".codex"]),
        ambient_codex_home(home, env)?,
    ];
    (!protected.contains(&dir)).then_some(dir)
}

/// `rm(dir, { recursive: true, force: true })`: a link is removed, never followed.
fn remove_tree(dir: &str) -> std::io::Result<()> {
    match std::fs::symlink_metadata(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(dir),
        Ok(_) => std::fs::remove_file(dir),
    }
}

/// Whether `getDefaultAccountSelections` names `selection` for `agent`. `None` where the
/// original would do more than read: migrate a legacy row into a missing pointer, or fail.
fn pointer_names(
    c: &rusqlite::Connection,
    app_home: &str,
    agent: &str,
    selection: &str,
) -> Option<bool> {
    let row: Option<(Option<String>, Option<String>)> = c
        .query_row(
            "select default_claude_config_dir, default_codex_home from host_settings",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            e => Err(e),
        })
        .ok()?;
    let (claude, codex) = row.unwrap_or_default();
    let mut named = false;
    for (this, name, legacy) in [
        ("claude", "default-claude-config-dir", claude),
        ("codex", "default-codex-home", codex),
    ] {
        let value = match std::fs::read(join(&[app_home, "state", name])) {
            Ok(bytes) => Some(String::from_utf8(bytes).ok()?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if legacy.as_deref().is_some_and(|v| !v.is_empty()) {
                    return None;
                }
                legacy
            }
            Err(_) => return None,
        };
        if this == agent {
            named = value.as_deref() == Some(selection);
        }
    }
    Some(named)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn the_default_accounts_are_read_as_the_original_reads_them() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().to_str().unwrap();
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch(
            "create table host_settings (id integer primary key, default_claude_config_dir text, default_codex_home text);",
        )
        .unwrap();
        assert_eq!(default_selections(app, &db), Ok((None, None)));

        db.execute("insert into host_settings values (1, '', null)", [])
            .unwrap();
        assert_eq!(
            default_selections(app, &db),
            Ok((Some(String::new()), None))
        );
        db.execute(
            "update host_settings set default_codex_home = '/legacy'",
            [],
        )
        .unwrap();
        assert_eq!(
            default_selections(app, &db),
            Err(quota::Unsupported),
            "the original copies it into a pointer file first"
        );

        let state = dir.path().join("state");
        write(&state.join("default-codex-home"), "");
        write(&state.join("default-claude-config-dir"), "/profile");
        assert_eq!(
            default_selections(app, &db),
            Ok((Some("/profile".into()), None)),
            "a pointer wins, also when empty"
        );
        std::fs::write(state.join("default-codex-home"), [0xff]).unwrap();
        assert_eq!(default_selections(app, &db), Err(quota::Unsupported));
    }

    fn credential(expires: Option<f64>, refresh: Option<f64>, token: &str) -> Option<Credential> {
        Some(Credential {
            token: json!(token),
            expires_at: expires,
            refresh_expires_at: refresh,
        })
    }

    #[test]
    fn base64url_reads_as_buffer_from_does() {
        // Node 22's `Buffer.from(s, "base64url").toString("hex")` for each.
        for (text, hex) in [
            ("eyJhIjoxfQ", "7b2261223a317d"),
            ("eyJh$IjoxfQ", "7b2261223a317d"),
            ("eyJh IjoxfQ==", "7b2261223a317d"),
            ("eyJhIjoxfQ=x", "7b2261223a317d"),
            ("e+/-_", "7beffe"),
            ("a", ""),
            ("ab=cd", "69"),
        ] {
            let got: String = base64url_lenient(text)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            assert_eq!(got, hex, "{text}");
        }
    }

    #[test]
    fn the_freshest_live_token_is_the_fingerprint() {
        let now = 1_000.0;
        let expired = credential(Some(1.0), None, "expired");
        let stale = credential(Some(1.0), Some(2_000.0), "stale");
        let live = credential(Some(5_000.0), None, "live");
        let later = credential(Some(9_000.0), None, "later");
        let forever = credential(None, None, "forever");
        let token = |c: Option<Credential>| c.map(|c| c.token);
        assert_eq!(
            token(pick_freshest([expired.clone(), stale.clone()], now)),
            Some(json!("stale"))
        );
        assert_eq!(
            token(pick_freshest(
                [None, live.clone(), later.clone(), stale.clone()],
                now
            )),
            Some(json!("later"))
        );
        // No expiry counts as the latest; among equals the first stays.
        assert_eq!(
            token(pick_freshest([later, forever.clone(), forever], now)),
            Some(json!("forever"))
        );
        assert_eq!(
            fingerprint(live, now),
            Ok(Some(sha256_hex("live"))),
            "a live token is hashed"
        );
        assert_eq!(fingerprint(stale, now), Ok(None));
        assert_eq!(fingerprint(None, now), Ok(None));
        let number = Some(Credential {
            token: json!(7),
            expires_at: None,
            refresh_expires_at: None,
        });
        assert_eq!(fingerprint(number, now), Err(()), "the original throws");
        let parsed = parse_credential(
            r#"{"claudeAiOauth":{"accessToken":"t","expiresAt":1,"refreshToken":"","refreshTokenExpiresAt":9}}"#,
        )
        .unwrap();
        assert_eq!(parsed.refresh_expires_at, None, "an empty refresh token");
        assert!(parse_credential(r#"{"claudeAiOauth":{"accessToken":""}}"#).is_none());
        assert!(parse_credential("null").is_none());
    }

    #[test]
    fn keychain_services_are_the_spellings_claude_code_may_hash() {
        // `keychainServicesForConfigDir` with HOME=/h, run by the original.
        assert_eq!(
            keychain_services("/h/.claude-work", "/h"),
            [
                "Claude Code-credentials-55414178",
                "Claude Code-credentials-250d1b22",
                "Claude Code-credentials-0c895194",
                "Claude Code-credentials-1b708bf3"
            ]
        );
        assert_eq!(
            keychain_services("/h/cafe\u{301}/", "/h"),
            [
                "Claude Code-credentials-5df20234",
                "Claude Code-credentials-bbffc05b",
                "Claude Code-credentials-0483f65a",
                "Claude Code-credentials-10b957e4"
            ]
        );
        assert_eq!(
            keychain_services("/other", "/h"),
            [
                "Claude Code-credentials-bf2faee2",
                "Claude Code-credentials-39a8b628"
            ]
        );
    }

    #[test]
    fn a_session_account_holds_while_its_login_is_the_folders() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().to_str().unwrap();
        write(
            &dir.path().join(".claude.json"),
            r#"{"oauthAccount":{"emailAddress":"default@example.com","accountUuid":"u-default"}}"#,
        );
        std::fs::create_dir(dir.path().join(".claude")).unwrap();
        let work = dir.path().join(".claude-work");
        write(
            &work.join(".claude.json"),
            r#"{"oauthAccount":{"emailAddress":"work@example.com","accountUuid":"u-work"}}"#,
        );
        // A JWT payload with padding and an escape, as `Buffer.from` reads it.
        let jwt = dir.path().join(".codex-jwt");
        write(
            &jwt.join("auth.json"),
            r#"{"tokens":{"access_token":"c","account_id":"acct-1","id_token":"h.eyJzdWIiOiJzdWItMSIsImVtYWlsIjoiand0QGV4YW1wbGUuY29tIiwibiI6Ilx1MDBlOSJ9==.s"}}"#,
        );
        let id = |agent: &str, folder: &Path| {
            account_identity(agent, folder.to_str().unwrap(), home).unwrap()
        };
        // `readAccountIdentity` on the same files, run by the original.
        let work_identity = "df39f0dda8819c269cab2c77684e7b1ea6c47eb822bae8cd103f7598b9978593";
        assert_eq!(id("claude", &work).as_deref(), Some(work_identity));
        assert_eq!(
            id("claude", &dir.path().join(".claude")).as_deref(),
            Some("34bd59ab56a2e59aac385eda84d368bea882fa37b361eaa3f46f1ca3a5feb78a"),
            "the default folder keeps its state next door"
        );
        assert_eq!(
            id("codex", &jwt).as_deref(),
            Some("d8c4e7767c79f65b08009e88a7adfa5b111c58268c06b865b6039586b9bba243")
        );
        assert_eq!(id("codex", &work), None);
        assert_eq!(id("gemini", &work), None);
        assert_eq!(account_identity("claude", "relative", home), None);

        let snapshot = |extra: Value| {
            let mut s = json!({
                "agent": "claude", "selection": work, "credentialKind": "subscription",
                "identity": work_identity, "email": "work@example.com", "directory": work,
            });
            s.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            s
        };
        assert_eq!(
            validate_session_account(&snapshot(json!({})), home),
            Some(true)
        );
        assert_eq!(
            validate_session_account(&snapshot(json!({ "identity": "other" })), home),
            Some(false)
        );
        assert_eq!(
            validate_session_account(&snapshot(json!({ "directory": "" })), home),
            Some(false)
        );
        assert_eq!(
            validate_session_account(&snapshot(json!({ "directory": 5 })), home),
            None
        );
        assert_eq!(
            validate_session_account(
                &json!({ "agent": "codex", "credentialKind": "api_key", "identity": "api-env" }),
                home
            ),
            Some(true)
        );
        write(&work.join(API_BILLING_MARKER), " claude\n");
        assert_eq!(
            validate_session_account(&snapshot(json!({})), home),
            Some(false),
            "the folder is API-billed now"
        );
        assert_eq!(validate_session_account(&json!("x"), home), None);
    }

    /// `captureSessionAccount`'s answers for the hook's account capture (7-11c), on a temp home.
    #[test]
    fn a_session_captures_the_login_it_starts_on() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().to_str().unwrap();
        write(
            &dir.path().join(".claude.json"),
            r#"{"oauthAccount":{"emailAddress":"default@example.com","accountUuid":"u-default"}}"#,
        );
        std::fs::create_dir(dir.path().join(".claude")).unwrap();
        let work = dir.path().join(".claude-work");
        write(
            &work.join(".claude.json"),
            r#"{"oauthAccount":{"emailAddress":"work@example.com","accountUuid":"u-work"}}"#,
        );
        let billed = dir.path().join(".claude-billed");
        write(&billed.join(API_BILLING_MARKER), "claude\n");
        let jwt = dir.path().join(".codex-jwt");
        write(
            &jwt.join("auth.json"),
            r#"{"tokens":{"access_token":"c","account_id":"acct-1","id_token":"h.eyJzdWIiOiJzdWItMSIsImVtYWlsIjoiand0QGV4YW1wbGUuY29tIiwibiI6Ilx1MDBlOSJ9==.s"}}"#,
        );
        let env = Env {
            codex_home: Some(home.to_owned() + "/.codex"),
            ..Env::default()
        };
        let capture = |agent: Option<&str>, profile: &Path, api: bool| {
            capture_session_account(agent, profile.to_str().unwrap(), api, home, &env).unwrap()
        };
        let none = Path::new("");
        assert_eq!(
            capture(Some("claude"), none, false),
            Some(json!({
                "agent": "claude", "selection": null, "credentialKind": "subscription",
                "identity": "34bd59ab56a2e59aac385eda84d368bea882fa37b361eaa3f46f1ca3a5feb78a",
                "email": "default@example.com", "directory": home.to_owned() + "/.claude",
            })),
            "no profile is the default folder"
        );
        assert_eq!(
            capture(Some("claude"), &work, false),
            Some(json!({
                "agent": "claude", "selection": work, "credentialKind": "subscription",
                "identity": "df39f0dda8819c269cab2c77684e7b1ea6c47eb822bae8cd103f7598b9978593",
                "email": "work@example.com", "directory": work,
            }))
        );
        assert_eq!(
            capture(Some("claude"), &billed, false),
            Some(json!({
                "agent": "claude", "selection": billed, "credentialKind": "api_key",
                "identity": "api-profile",
            }))
        );
        assert_eq!(
            capture(Some("codex"), &work, true),
            Some(json!({
                "agent": "codex", "selection": null, "credentialKind": "api_key",
                "identity": "api-env",
            }))
        );
        assert_eq!(
            capture(Some("codex"), &jwt, false),
            Some(json!({
                "agent": "codex", "selection": jwt, "credentialKind": "subscription",
                "identity": "d8c4e7767c79f65b08009e88a7adfa5b111c58268c06b865b6039586b9bba243",
                "email": "jwt@example.com", "directory": jwt,
            }))
        );
        assert_eq!(
            capture(Some("codex"), none, false),
            None,
            "no login in the default home"
        );
        assert_eq!(
            capture(Some("claude"), &dir.path().join(".other"), false),
            None
        );
        assert_eq!(capture(Some("gemini"), &work, true), None);
        assert_eq!(capture(None, &work, false), None);
        assert_eq!(
            capture_session_account(Some("claude"), "relative", false, home, &env),
            None,
            "a relative folder is the original's"
        );
        assert_eq!(
            capture_session_account(Some("claude"), "", false, &(home.to_owned() + "/"), &env),
            None
        );
    }

    #[test]
    fn the_ambient_codex_home_is_the_users_own() {
        let env = |own: Option<&str>, organon: Option<&str>, preserved: Option<&str>| Env {
            codex_home: own.map(str::to_owned),
            organon_codex_home: organon.map(str::to_owned),
            ambient_codex_home: preserved.map(str::to_owned),
            ..Env::default()
        };
        let home = |e: Env| ambient_codex_home("/h", &e);
        assert_eq!(home(env(None, None, None)).as_deref(), Some("/h/.codex"));
        assert_eq!(
            home(env(Some("/x/../own"), None, None)).as_deref(),
            Some("/own")
        );
        assert_eq!(
            home(env(Some("/own"), Some("/own/"), Some("/real"))).as_deref(),
            Some("/real"),
            "Organon's own injection is not the user's"
        );
        assert_eq!(home(env(Some("own"), None, None)), None);
        // A relative path is never resolved against this host's own folder.
        assert_eq!(home(env(Some("src"), Some("/own"), None)), None);
        assert_eq!(home(env(Some("/own"), Some("src"), None)), None);
    }

    #[test]
    fn a_home_with_a_trailing_slash_is_the_originals_and_names_can_be_any_text() {
        let ctx = |home: &str| {
            let home = home.to_owned();
            Ctx::from_env(move |key| (key == "HOME").then(|| home.clone()))
        };
        assert_eq!(super::home(&ctx("/x/")), None);
        assert_eq!(super::home(&ctx("/")), None);
        assert_eq!(super::home(&ctx("x")), None);
        assert_eq!(super::home(&ctx("/x/./y")), None);
        assert_eq!(super::home(&ctx("/x")).as_deref(), Some("/x"));

        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("hömé");
        let profile = home.join(".claude-ö");
        write(
            &profile.join(".claude.json"),
            r#"{"oauthAccount":{"emailAddress":"ö@example.com"}}"#,
        );
        write(
            &home.join("é/.claude.json"),
            r#"{"oauthAccount":{"emailAddress":"x"}}"#,
        );
        let home = home.to_str().unwrap();
        let found: Vec<String> = claude_profiles(home, true)
            .unwrap()
            .into_iter()
            .map(|p| p.config_dir)
            .collect();
        assert_eq!(found, [profile.to_str().unwrap()], "not a dot-dir: é");
        assert_eq!(name_under(&format!("{home}/.ö"), home), ".ö");
        assert_eq!(name_under("/elsewhere/.x", home), "");
    }

    #[test]
    fn a_claude_file_serde_json_refuses_is_unknown() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let odd = home.join(".claude-odd");
        let state = odd.join(".claude.json");
        // A lone surrogate escape, which `JSON.parse` takes.
        write(
            &state,
            r#"{"oauthAccount":{"accountUuid":"u","emailAddress":"\ud83d"}}"#,
        );
        let (home, odd) = (home.to_str().unwrap(), odd.to_str().unwrap());
        assert!(claude_profiles(home, false).is_err());
        assert_eq!(account_identity("claude", odd, home), None);
        // Nesting past serde_json's 128 levels.
        write(&state, &format!("{}{}", "[".repeat(200), "]".repeat(200)));
        assert!(claude_identity(odd).is_err());
        // A missing file is no profile, as before.
        std::fs::remove_file(&state).unwrap();
        assert!(claude_profiles(home, true).unwrap().is_empty());
        assert_eq!(account_identity("claude", odd, home), Some(None));
    }

    #[tokio::test]
    async fn security_output_past_max_buffer_is_a_failure() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let fake = |name: &str, script: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path.to_str().unwrap().to_owned()
        };
        // Exactly 1 MiB is still an answer; one byte more, on either pipe, is not.
        let fits = fake("fits", "head -c 1048576 /dev/zero | tr '\\0' a");
        assert_eq!(
            security(&fits, &[], Some(SECURITY_TIMEOUT))
                .await
                .map(|s| s.len()),
            Some(MAX_BUFFER)
        );
        let endless = fake("endless", "yes");
        let started = std::time::Instant::now();
        assert_eq!(security(&endless, &[], Some(SECURITY_TIMEOUT)).await, None);
        assert!(
            started.elapsed() < SECURITY_TIMEOUT,
            "cut off, not timed out"
        );
        let noisy = fake("noisy", "echo ok; yes >&2");
        assert_eq!(security(&noisy, &[], Some(SECURITY_TIMEOUT)).await, None);
        let failed = fake("failed", "echo secret; exit 44");
        assert_eq!(security(&failed, &[], Some(SECURITY_TIMEOUT)).await, None);
        assert_eq!(
            security(
                &fake("ok", "echo \"$@\""),
                &["a", "b c"],
                Some(SECURITY_TIMEOUT)
            )
            .await
            .as_deref(),
            Some("a b c\n")
        );
        // Without a limit (Cursor's read) a slow answer still counts.
        let slow = fake("slow", "sleep 0.3; echo late");
        let short = Some(Duration::from_millis(50));
        assert_eq!(security(&slow, &[], short).await, None);
        assert_eq!(security(&slow, &[], None).await.as_deref(), Some("late\n"));
    }

    #[test]
    fn the_pointer_is_written_as_the_original_writes_it() {
        // `syncDefaultAccountPointer(agent, null)` on the same cases, run by the original:
        // fresh {"default-claude-config-dir":"file:\"\""}; a symlinked pointer stays a link and
        // its target is emptied; a looping or dangling link is replaced by an empty file.
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let app_text = app.to_str().unwrap();
        let state = app.join("state");
        let show = || {
            let mut names: Vec<_> = std::fs::read_dir(&state)
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
                .into_iter()
                .map(|n| {
                    let path = state.join(&n);
                    let kind = match std::fs::read_link(&path) {
                        Ok(link) => format!("link->{}", link.display()),
                        Err(_) => format!("file:{:?}", std::fs::read_to_string(&path).unwrap()),
                    };
                    format!("{n}={kind}")
                })
                .collect::<Vec<_>>()
        };
        write_pointer(app_text, "default-claude-config-dir", "").unwrap();
        assert_eq!(show(), ["default-claude-config-dir=file:\"\""]);

        let dotfile = app.join("dotfile");
        std::fs::write(&dotfile, "/x").unwrap();
        std::fs::remove_file(state.join("default-claude-config-dir")).unwrap();
        std::os::unix::fs::symlink(&dotfile, state.join("default-claude-config-dir")).unwrap();
        write_pointer(app_text, "default-claude-config-dir", "").unwrap();
        let linked = format!("default-claude-config-dir=link->{}", dotfile.display());
        assert_eq!(show(), std::slice::from_ref(&linked));
        assert_eq!(std::fs::read_to_string(&dotfile).unwrap(), "");

        let codex = state.join("default-codex-home");
        std::os::unix::fs::symlink(&codex, &codex).unwrap();
        write_pointer(app_text, "default-codex-home", "").unwrap();
        assert_eq!(
            show(),
            [linked.clone(), "default-codex-home=file:\"\"".into()]
        );
        std::fs::remove_file(&codex).unwrap();
        std::os::unix::fs::symlink(app.join("gone"), &codex).unwrap();
        write_pointer(app_text, "default-codex-home", "").unwrap();
        assert_eq!(show(), [linked, "default-codex-home=file:\"\"".into()]);
        assert!(
            !app.join("gone").exists(),
            "a dangling link is not followed"
        );
    }

    /// `usage.history` and `usage.leaderboardPayload` answer from a scratch home and host.db
    /// (Cursor signed out through a `security` that finds nothing), and hand back what their
    /// input schemas or host.db would refuse.
    #[tokio::test]
    async fn the_history_procedures_answer_and_hand_back() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let now = now_ms();
        let line = json!({
            "timestamp": crate::js::iso_string(now as i64 - 60_000),
            "workspace": {"current_dir": "/w/agy"},
            "usage": {"input_tokens": 10, "output_tokens": 5}
        });
        write(
            &home.join(
                ".gemini/antigravity-cli/brain/s/.system_generated/logs/transcript_full.jsonl",
            ),
            &format!("{line}\n"),
        );
        let db = dir.path().join("host.db");
        rusqlite::Connection::open(&db)
            .unwrap()
            .execute_batch(
                "create table projects (id text, repo_path text, name text);
                 create table workspaces (id text primary key, worktree_path text, name text,
                   type text, project_id text, archived_at integer);
                 create table pull_requests (id text primary key, merged_at integer);
                 create table workspace_pull_requests (workspace_id text, pull_request_id text);
                 create table terminal_agent_bindings (workspace_id text, terminal_id text);",
            )
            .unwrap();
        let vars = [
            ("HOME", home.to_str().unwrap().to_owned()),
            ("HOST_DB_PATH", db.to_str().unwrap().to_owned()),
            ("ORGANON_SECURITY_BIN", "/usr/bin/false".to_owned()),
        ];
        let ctx =
            Ctx::from_env(move |key| vars.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone()));
        let call = |path: &str, input: Value| Call {
            path: path.into(),
            input: Some(json!({ "json": input })),
        };
        let Answer::Value(out) =
            usage_history(ctx.clone(), call("usage.history", json!({"days": 7}))).await
        else {
            panic!("usage.history not answered");
        };
        let history = out.json_value();
        assert_eq!(history["totals"]["tokens"], json!(15), "{history}");
        let Answer::Value(out) = leaderboard_payload(
            ctx.clone(),
            call("usage.leaderboardPayload", json!({"days": 7})),
        )
        .await
        else {
            panic!("usage.leaderboardPayload not answered");
        };
        let payload = out.json_value();
        assert_eq!(payload["payloadVersion"], json!(2));
        assert_eq!(payload["days"][0]["provider"], json!("agy"), "{payload}");
        for days in [json!(0), json!(91), json!(1.5), json!("7"), Value::Null] {
            for path in ["usage.history", "usage.leaderboardPayload"] {
                let answer = if path == "usage.history" {
                    usage_history(ctx.clone(), call(path, json!({ "days": days }))).await
                } else {
                    leaderboard_payload(ctx.clone(), call(path, json!({ "days": days }))).await
                };
                assert!(matches!(answer, Answer::Original), "{path} {days}");
            }
        }
        // A host.db without the tables the original reads is the original's error to give.
        rusqlite::Connection::open(&db)
            .unwrap()
            .execute_batch("drop table pull_requests; drop table projects;")
            .unwrap();
        for path in ["usage.history", "usage.leaderboardPayload"] {
            let answer = if path == "usage.history" {
                usage_history(ctx.clone(), call(path, json!({"days": 7}))).await
            } else {
                leaderboard_payload(ctx.clone(), call(path, json!({"days": 7}))).await
            };
            assert!(matches!(answer, Answer::Original), "{path} without tables");
        }
    }

    #[test]
    fn boot_selections_link_a_legacy_column_into_a_missing_pointer() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().to_str().unwrap();
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch(
            "create table host_settings (id integer primary key, default_claude_config_dir text, default_codex_home text);
             insert into host_settings values (1, '/legacy', '/old-codex');",
        )
        .unwrap();
        let state = dir.path().join("state");
        write(&state.join("default-codex-home"), "");
        assert_eq!(
            boot_selections(app, &db),
            Ok((Some("/legacy".into()), None))
        );
        let read = |name: &str| std::fs::read_to_string(state.join(name)).unwrap();
        assert_eq!(read("default-claude-config-dir"), "/legacy");
        assert_eq!(read("default-codex-home"), "");
        assert_eq!(
            std::fs::read_dir(&state).unwrap().count(),
            2,
            "no temporary file left"
        );
        // An existing pointer wins and is never written at boot.
        write(&state.join("default-claude-config-dir"), "/picked");
        assert_eq!(
            boot_selections(app, &db),
            Ok((Some("/picked".into()), None))
        );
    }

    #[tokio::test]
    async fn the_selected_accounts_are_provisioned_at_start_when_switched_on() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (home, app) = (root.join("home"), root.join("app"));
        std::fs::create_dir_all(home.join(".claude/skills")).unwrap();
        let profile = home.join(".claude-work");
        std::fs::create_dir_all(&profile).unwrap();
        let db = root.join("host.db");
        rusqlite::Connection::open(&db)
            .unwrap()
            .execute(
                "create table host_settings (id integer primary key, default_claude_config_dir text, default_codex_home text);",
                [],
            )
            .unwrap();
        rusqlite::Connection::open(&db)
            .unwrap()
            .execute(
                "insert into host_settings values (1, ?1, '/gone-codex')",
                [profile.to_str().unwrap()],
            )
            .unwrap();
        let start = |switched: bool| {
            let vars = [
                ("HOME", home.to_str().unwrap().to_owned()),
                ("ORGANON_HOME_DIR", app.to_str().unwrap().to_owned()),
                ("HOST_DB_PATH", db.to_str().unwrap().to_owned()),
                ("ORGANON_SECURITY_BIN", "/usr/bin/false".to_owned()),
                (
                    "ORGANON_NEXT_USAGE",
                    if switched { "1" } else { "0" }.to_owned(),
                ),
            ];
            let ctx = Ctx::from_env(move |key| {
                vars.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone())
            });
            ctx.set_original_version("9.9.9".into());
            ctx
        };
        provision_selected_accounts(start(false)).await;
        assert!(!app.join("state").exists(), "the original runs it");

        provision_selected_accounts(start(true)).await;
        let pointer = std::fs::read_to_string(app.join("state/default-claude-config-dir"));
        assert_eq!(pointer.unwrap(), profile.to_str().unwrap());
        let skills = std::fs::read_link(profile.join("skills")).unwrap();
        assert_eq!(skills, home.join(".claude/skills"));
        // A pointer at a folder that is gone is linked, and its account is skipped.
        let codex = std::fs::read_to_string(app.join("state/default-codex-home"));
        assert_eq!(codex.unwrap(), "/gone-codex");
    }

    #[tokio::test]
    async fn a_selected_account_this_port_refuses_is_handed_to_the_original_at_start() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (home, app) = (root.join("home"), root.join("app"));
        std::fs::create_dir_all(home.join(".claude/skills")).unwrap();
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        // Its own `skills/` folder with a skill in it, which the port does not provision alike.
        let claude = home.join(".claude-own");
        std::fs::create_dir_all(claude.join("skills/mine")).unwrap();
        // A ledger `JSON.parse` would throw on: the original's to run.
        let codex = home.join(".codex-odd");
        std::fs::create_dir_all(&codex).unwrap();
        std::fs::write(codex.join(".organon-profile.json"), "{").unwrap();
        std::fs::create_dir_all(app.join("state")).unwrap();
        for (name, profile) in [
            ("default-claude-config-dir", &claude),
            ("default-codex-home", &codex),
        ] {
            std::fs::write(app.join("state").join(name), profile.to_str().unwrap()).unwrap();
        }
        let db = root.join("host.db");
        rusqlite::Connection::open(&db)
            .unwrap()
            .execute_batch(
                "create table host_settings (id integer primary key, default_claude_config_dir text, default_codex_home text);
                 insert into host_settings values (1, null, null);",
            )
            .unwrap();

        // The original fails the first hand-off; the loop goes on to the next account.
        let seen = Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
        let record = seen.clone();
        let app_router = axum::Router::new().route(
            "/front-door/provision-account",
            axum::routing::post(move |axum::Json(body): axum::Json<Value>| async move {
                let mut seen = record.lock().unwrap();
                seen.push(body);
                let status = if seen.len() == 1 {
                    axum::http::StatusCode::INTERNAL_SERVER_ERROR
                } else {
                    axum::http::StatusCode::OK
                };
                let answer = if seen.len() == 1 {
                    json!({"error": {"message": "no room"}})
                } else {
                    json!({"result": {"data": {"error": null}}})
                };
                (status, axum::Json(answer))
            }),
        );
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let upstream = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app_router).await });

        let vars = [
            ("HOME", home.to_str().unwrap().to_owned()),
            ("ORGANON_HOME_DIR", app.to_str().unwrap().to_owned()),
            ("HOST_DB_PATH", db.to_str().unwrap().to_owned()),
            ("ORGANON_SECURITY_BIN", "/usr/bin/false".to_owned()),
            ("ORGANON_NEXT_USAGE", "1".to_owned()),
        ];
        let mut ctx =
            Ctx::from_env(move |key| vars.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone()));
        ctx.bridge = Some(crate::bridge::Bridge::new(
            &upstream,
            "s".into(),
            reqwest::Client::new(),
        ));
        ctx.set_original_version("9.9.9".into());
        provision_selected_accounts(ctx).await;

        let seen = seen.lock().unwrap().clone();
        assert_eq!(
            seen,
            [
                json!({"agent": "claude", "dir": claude.to_str().unwrap()}),
                json!({"agent": "codex", "dir": codex.to_str().unwrap()}),
            ]
        );
        assert!(
            std::fs::symlink_metadata(claude.join("skills"))
                .unwrap()
                .is_dir(),
            "the port leaves the profile to the original"
        );
    }
}
