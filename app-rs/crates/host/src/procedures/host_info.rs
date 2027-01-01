//! `host.info` and `host.apiToken` (trpc/router/host/host.ts) and `system.updateStatus` and
//! `system.update` (trpc/router/system/system.ts) for a host the desktop started
//! (6-5d).
//!
//! The "cloud API" here is the desktop's own local API at `ORGANON_API_URL`: the JWT is minted
//! from `AUTH_TOKEN` (JwtAuthProvider.ts) and the organization read as host-service reads it, with
//! the same caches and the same errors. A failure whose wording only Node's fetch knows goes back
//! to the original, which answers it. No token is ever logged.

use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{Answer, Caller, Ctx};
use crate::trpc::{Call, Output};

const JWT_REFRESH_BUFFER: Duration = Duration::from_secs(5 * 60);
const JWT_CACHE_DURATION: Duration = Duration::from_secs(55 * 60);
const MINT_RETRY_BASE: Duration = Duration::from_secs(5);
const MINT_RETRY_MAX: Duration = Duration::from_secs(2 * 60);
const MINT_TIMEOUT: Duration = Duration::from_secs(15);
const ORGANIZATION_CACHE_TTL: Duration = Duration::from_secs(60 * 60);
const MIN_API_TOKEN_LIFETIME_MS: f64 = 5.0 * 60.0 * 1000.0;
const AUTHORIZE_UPDATE_TIMEOUT: Duration = Duration::from_secs(10);
const ORGANIZATION_HEADER: &str = "x-organon-organization-id";
const SESSION_REJECTED: &str = "The Organon session of this host is no longer valid.";

/// When this host started, for `uptime`.
pub(crate) static STARTED: LazyLock<Instant> = LazyLock::new(Instant::now);

/// A credential from the environment; never shown by `Debug`.
#[derive(Clone)]
pub(crate) struct Secret(pub(crate) String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(..)")
    }
}

/// The JWT provider's and `getOrganization`'s caches, one per host run.
#[derive(Default)]
pub(crate) struct State {
    jwt: Mutex<Option<(String, Instant)>>,
    failure: Mutex<Option<MintFailure>>,
    organization: Mutex<Option<(Value, Instant)>>,
    /// The key's machine id in place of `getMachineId()`, for tests that must not read the real one.
    machine_id: Option<fn() -> &'static str>,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("State(..)")
    }
}

struct MintFailure {
    session_token: String,
    fail: Fail,
    count: u32,
    retry_at: Instant,
}

#[derive(Clone, Debug, PartialEq)]
enum Fail {
    /// An error worded as the original words it.
    Error(&'static str, String),
    /// The local API refused the JWT (`isUnauthorizedError`): retried once with a fresh one.
    Unauthorized(String),
    /// Only the original knows how its fetch words this failure.
    Original,
}

fn error(code: &str, message: &str, path: &str) -> Answer {
    let (shape, meta) = crate::trpc::procedure_error(code, message, path);
    Answer::Error(shape, meta)
}

fn answer_fail(fail: Fail, path: &str) -> Answer {
    match fail {
        Fail::Error(code, message) => error(code, &message, path),
        // A second refusal reaches the caller as the API's own error.
        Fail::Unauthorized(message) => error("INTERNAL_SERVER_ERROR", &message, path),
        Fail::Original => Answer::Refused,
    }
}

fn client() -> Option<&'static reqwest::Client> {
    static CLIENT: LazyLock<Option<reqwest::Client>> =
        LazyLock::new(|| reqwest::Client::builder().build().ok());
    CLIENT.as_ref()
}

/// `rethrowCloudUnreachable` and `rethrowSessionRejected` for a request that never got an
/// answer: a refused connection to an IPv4 address, or the mint's timeout. Anything else (a
/// name to resolve, TLS) Node words through undici: the original answers it.
fn transport(err: &reqwest::Error, url: &reqwest::Url) -> Fail {
    if err.is_timeout() {
        return Fail::Error(
            "INTERNAL_SERVER_ERROR",
            "The operation was aborted due to timeout".into(),
        );
    }
    let mut source: Option<&dyn std::error::Error> = Some(err);
    let mut refused = false;
    while let Some(e) = source {
        if let Some(io) = e.downcast_ref::<std::io::Error>() {
            refused = io.kind() == std::io::ErrorKind::ConnectionRefused;
            break;
        }
        source = e.source();
    }
    let ip = url
        .host_str()
        .and_then(|h| h.parse::<std::net::Ipv4Addr>().ok());
    match (refused, ip, url.port_or_known_default()) {
        (true, Some(ip), Some(port)) => Fail::Error(
            "SERVICE_UNAVAILABLE",
            format!("Could not reach the Organon cloud API: connect ECONNREFUSED {ip}:{port}"),
        ),
        _ => Fail::Original,
    }
}

/// The Fetch standard's bad ports, which Node's fetch refuses before it connects ("fetch
/// failed", caused by "bad port"), as listed by the installed app's fetch on 2026-12-25.
const BAD_PORTS: [u16; 82] = [
    1, 7, 9, 11, 13, 15, 17, 19, 20, 21, 22, 23, 25, 37, 42, 43, 53, 69, 77, 79, 87, 95, 101, 102,
    103, 104, 109, 110, 111, 113, 115, 117, 119, 123, 135, 137, 139, 143, 161, 179, 389, 427, 465,
    512, 513, 514, 515, 526, 530, 531, 532, 540, 548, 554, 556, 563, 587, 601, 636, 989, 990, 993,
    995, 1719, 1720, 1723, 2049, 3659, 4045, 4190, 5060, 5061, 6000, 6566, 6665, 6666, 6667, 6668,
    6669, 6679, 6697, 10080,
];

/// A URL Node's fetch would ask; any other is the original's to refuse in its own words.
fn fetchable(url: &str) -> Result<reqwest::Url, Fail> {
    let url = reqwest::Url::parse(url).map_err(|_| Fail::Original)?;
    let port = url.port_or_known_default().ok_or(Fail::Original)?;
    if url.scheme() != "http" && url.scheme() != "https" || BAD_PORTS.contains(&port) {
        return Err(Fail::Original);
    }
    Ok(url)
}

fn looks_like_jwt(token: &str) -> bool {
    let parts: Vec<&str> = token.split('.').collect();
    parts.len() == 3 && parts.iter().all(|p| !p.is_empty())
}

/// `JwtApiAuthProvider.getJwt`.
// shortcut: calls that miss the cache together mint one JWT each, where Node shares one mint in
// flight; the local API signs any number, so add sharing only if the mints ever cost anything.
async fn jwt(ctx: &Ctx) -> Result<String, Fail> {
    let state = &ctx.host_rest;
    if let Ok(cached) = state.jwt.lock()
        && let Some((token, expires)) = cached.as_ref()
        && Instant::now() + JWT_REFRESH_BUFFER < *expires
    {
        return Ok(token.clone());
    }
    let Some(api) = ctx.api_url.as_deref() else {
        return Err(Fail::Original);
    };
    let session = &session_token(ctx).await?;
    if looks_like_jwt(session) {
        return Ok(session.clone());
    }
    if let Ok(failure) = state.failure.lock()
        && let Some(failure) = failure.as_ref()
        && failure.session_token == *session
        && Instant::now() < failure.retry_at
    {
        return Err(failure.fail.clone());
    }
    match mint(api, session).await {
        Ok(token) => {
            if let Ok(mut failure) = state.failure.lock() {
                *failure = None;
            }
            if let Ok(mut cached) = state.jwt.lock() {
                *cached = Some((token.clone(), Instant::now() + JWT_CACHE_DURATION));
            }
            Ok(token)
        }
        Err(fail) => {
            if let Ok(mut failure) = state.failure.lock() {
                let previous = failure
                    .as_ref()
                    .filter(|f| f.session_token == *session)
                    .map_or(0, |f| f.count);
                let count = previous + 1;
                let delay = MINT_RETRY_BASE
                    .saturating_mul(2u32.saturating_pow(count - 1))
                    .min(MINT_RETRY_MAX);
                *failure = Some(MintFailure {
                    session_token: session.clone(),
                    fail: fail.clone(),
                    count,
                    retry_at: Instant::now() + delay,
                });
            }
            Err(fail)
        }
    }
}

/// `getSessionToken`: the desktop's stored token, read fresh so a re-login needs no restart,
/// else the boot `AUTH_TOKEN`.
async fn session_token(ctx: &Ctx) -> Result<String, Fail> {
    if let Some(file) = ctx.auth_token_file.clone() {
        // scrypt's key derivation takes tens of milliseconds: off the async threads.
        let machine_id = ctx
            .host_rest
            .machine_id
            .unwrap_or(session_token::machine_id);
        let stored = tokio::task::spawn_blocking(move || {
            session_token::load_undecided_as_none(&file, machine_id)
        })
        .await
        .map_err(|_| Fail::Original)?;
        match stored {
            session_token::Stored::Token(token) => return Ok(token.0),
            session_token::Stored::Missing => {}
            session_token::Stored::Original => return Err(Fail::Original),
        }
    }
    ctx.auth_token
        .as_ref()
        .map(|token| token.0.clone())
        .ok_or(Fail::Original)
}

fn invalidate(ctx: &Ctx) {
    if let Ok(mut cached) = ctx.host_rest.jwt.lock() {
        *cached = None;
    }
}

/// `JwtApiAuthProvider.mint`: `/api/auth/token` with the session token.
async fn mint(api: &str, session: &str) -> Result<String, Fail> {
    let client = client().ok_or(Fail::Original)?;
    let url = fetchable(&format!("{api}/api/auth/token"))?;
    let request = client.get(url.clone()).timeout(MINT_TIMEOUT);
    let request = if session.starts_with("sk_live_") {
        request.header("x-api-key", session)
    } else {
        request.bearer_auth(session)
    };
    let response = request.send().await.map_err(|e| transport(&e, &url))?;
    let status = response.status();
    if !status.is_success() {
        return Err(if status.as_u16() == 401 {
            Fail::Error("UNAUTHORIZED", SESSION_REJECTED.into())
        } else {
            Fail::Error(
                "INTERNAL_SERVER_ERROR",
                format!("Failed to mint JWT: {}", status.as_u16()),
            )
        });
    }
    let body = response.bytes().await.map_err(|_| Fail::Original)?;
    let body: Value = serde_json::from_slice(&body).map_err(|_| Fail::Original)?;
    match body.get("token") {
        Some(Value::String(token)) => Ok(token.clone()),
        _ => Err(Fail::Original),
    }
}

/// One query to the local API as the host's tRPC client sends it (`httpBatchLink`, GET), retried
/// once with a fresh JWT on UNAUTHORIZED (`retryOnUnauthorizedLink`). Answers `result.data`.
async fn api_query(
    ctx: &Ctx,
    path: &str,
    input: Value,
    timeout: Option<Duration>,
) -> Result<Value, Fail> {
    match api_query_once(ctx, path, &input, timeout).await {
        Err(Fail::Unauthorized(_)) => {
            invalidate(ctx);
            api_query_once(ctx, path, &input, timeout).await
        }
        other => other,
    }
}

async fn api_query_once(
    ctx: &Ctx,
    path: &str,
    input: &Value,
    timeout: Option<Duration>,
) -> Result<Value, Fail> {
    api_call_once(ctx, path, input, timeout, false).await
}

/// Tells the local API that automation runs changed, so its nudge socket makes open windows
/// refetch them (phase 29). A failure is logged: the next refetch shows the runs anyway.
pub(crate) async fn nudge_automation_runs(ctx: &Ctx) {
    let path = "realtime.automationRunsChanged";
    let mut sent =
        api_call_once(ctx, path, &Value::Null, Some(Duration::from_secs(10)), true).await;
    if matches!(sent, Err(Fail::Unauthorized(_))) {
        invalidate(ctx);
        sent = api_call_once(ctx, path, &Value::Null, Some(Duration::from_secs(10)), true).await;
    }
    if let Err(fail) = sent {
        eprintln!("[automations] could not nudge the windows: {fail:?}");
    }
}

/// One call to the local API: a query by GET, a mutation by POST, in a batch of one.
async fn api_call_once(
    ctx: &Ctx,
    path: &str,
    input: &Value,
    timeout: Option<Duration>,
    mutation: bool,
) -> Result<Value, Fail> {
    let (Some(api), Some(organization)) = (ctx.api_url.as_deref(), ctx.organization_id.as_deref())
    else {
        return Err(Fail::Original);
    };
    let token = jwt(ctx).await?;
    let client = client().ok_or(Fail::Original)?;
    let mut url = fetchable(&format!("{api}/api/trpc/{path}"))?;
    let batch = json!({ "0": { "json": input } }).to_string();
    url.query_pairs_mut().append_pair("batch", "1");
    let request = if mutation {
        client
            .post(url.clone())
            .header("content-type", "application/json")
            .body(batch)
    } else {
        url.query_pairs_mut().append_pair("input", &batch);
        client.get(url.clone())
    };
    let mut request = request
        .bearer_auth(&token)
        .header(ORGANIZATION_HEADER, organization);
    if let Some(timeout) = timeout {
        request = request.timeout(timeout);
    }
    let response = request
        .send()
        .await
        .map_err(|e| match transport(&e, &url) {
            // The abort signal's own wording, not the mint's: the original's.
            Fail::Error("INTERNAL_SERVER_ERROR", _) => Fail::Original,
            other => other,
        })?;
    let body = response.bytes().await.map_err(|_| Fail::Original)?;
    let body: Value = serde_json::from_slice(&body).map_err(|_| Fail::Original)?;
    let item = body.get(0).ok_or(Fail::Original)?;
    if let Some(data) = item.get("result").and_then(|r| r.get("data")) {
        return Ok(data.clone());
    }
    let shape = item
        .get("error")
        .and_then(|e| e.get("json"))
        .ok_or(Fail::Original)?;
    let message = shape
        .get("message")
        .and_then(Value::as_str)
        .ok_or(Fail::Original)?
        .to_owned();
    let data = shape.get("data");
    let unauthorized = data.and_then(|d| d.get("code")).and_then(Value::as_str)
        == Some("UNAUTHORIZED")
        || data
            .and_then(|d| d.get("httpStatus"))
            .and_then(Value::as_u64)
            == Some(401);
    Err(if unauthorized {
        Fail::Unauthorized(message)
    } else {
        Fail::Error("INTERNAL_SERVER_ERROR", message)
    })
}

/// `getOrganization`: cached an hour for the same organization.
async fn organization(ctx: &Ctx, organization_id: &str) -> Result<Value, Fail> {
    if let Ok(cached) = ctx.host_rest.organization.lock()
        && let Some((organization, at)) = cached.as_ref()
        && organization.get("id").and_then(Value::as_str) == Some(organization_id)
        && at.elapsed() < ORGANIZATION_CACHE_TTL
    {
        return Ok(organization.clone());
    }
    let data = api_query(
        ctx,
        "organization.getByIdFromJwt",
        json!({ "id": organization_id }),
        None,
    )
    .await?;
    // Values superjson annotates (dates and the like) are the original's to pass on.
    if data.get("meta").is_some() {
        return Err(Fail::Original);
    }
    match data.get("json") {
        Some(organization @ Value::Object(_)) => {
            if let Ok(mut cached) = ctx.host_rest.organization.lock() {
                *cached = Some((organization.clone(), Instant::now()));
            }
            Ok(organization.clone())
        }
        Some(Value::Null) | None => Err(Fail::Error(
            "PRECONDITION_FAILED",
            "Organization not found or not accessible from JWT".into(),
        )),
        Some(_) => Err(Fail::Original),
    }
}

/// `getHostName()` (shared/host-info.ts).
fn host_name() -> String {
    let os = match std::env::consts::OS {
        "macos" => "Mac",
        "windows" => "Windows",
        _ => "Linux",
    };
    let raw = rustix::system::uname()
        .nodename()
        .to_string_lossy()
        .into_owned();
    let short = match raw.split('.').next() {
        Some(first) if !first.is_empty() => first.to_owned(),
        _ => raw,
    };
    if short.chars().count() < 3 || short == "localhost" {
        format!("{os} Desktop")
    } else {
        short
    }
}

/// `os.platform()` and `os.arch()`.
fn platform_and_arch() -> (&'static str, &'static str) {
    let platform = match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        "x86" => "ia32",
        other => other,
    };
    (platform, arch)
}

/// `host.info`.
pub async fn info(ctx: Ctx, call: Call) -> Answer {
    let (Some(version), Some(organization_id)) = (ctx.host_version(), ctx.organization_id.clone())
    else {
        return Answer::Refused;
    };
    let organization = match organization(&ctx, &organization_id).await {
        Ok(organization) => organization,
        Err(fail) => return answer_fail(fail, &call.path),
    };
    let (platform, arch) = platform_and_arch();
    Answer::Value(Output::json(json!({
        "hostId": ctx.host_id(),
        "hostName": host_name(),
        "version": version,
        "installSource": ctx.install_source,
        "organization": organization,
        "platform": platform,
        "arch": arch,
        "uptime": STARTED.elapsed().as_secs_f64(),
    })))
}

/// The local user the minted JWT names (`sub` and `name`), for the automations this host keeps
/// for them (phase 29). `None` without a local API to mint from.
pub(crate) async fn local_user(ctx: &Ctx) -> Option<(String, String)> {
    use base64::Engine as _;
    let token = jwt(ctx).await.ok()?;
    let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(token.split('.').nth(1)?.trim_end_matches('='))
        .ok()?;
    let claims: Value = serde_json::from_slice(&payload).ok()?;
    let id = claims.get("sub")?.as_str()?.to_owned();
    let name = claims
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    Some((id, name.to_owned()))
}

/// The local user's chat setting (`userSettings.get`'s `experimentalChat`); off when unread.
pub(crate) async fn experimental_chat(ctx: &Ctx) -> bool {
    api_query(
        ctx,
        "userSettings.get",
        Value::Null,
        Some(Duration::from_secs(10)),
    )
    .await
    .ok()
    .and_then(|data| data.get("json")?.get("experimentalChat")?.as_bool())
    .unwrap_or(false)
}

/// `host.list` for this machine alone: the one host of the organization, online as it answers.
/// The CLI's local create path checks its own host id here (phase 29).
pub async fn list(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    if caller.relayed {
        return error(
            "FORBIDDEN",
            "The host list is only given to callers on this machine.",
            &call.path,
        );
    }
    let asked = call
        .input_json()
        .and_then(|i| i.get("organizationId"))
        .and_then(Value::as_str);
    let Some(organization) = ctx.organization_id.clone() else {
        return Answer::Refused;
    };
    if asked != Some(organization.as_str()) {
        return error("FORBIDDEN", "Not a member of this organization", &call.path);
    }
    let (platform, _) = platform_and_arch();
    Answer::Value(Output::json(json!([{
        "id": ctx.host_id(),
        "name": host_name(),
        "online": true,
        "wakeCommand": null,
        "organizationId": organization,
        "version": ctx.host_version(),
        "platform": platform,
        "installSource": ctx.install_source,
        "allowCloudWorkspaces": false,
    }])))
}

/// `outlivesCommand`: a token whose `exp` is more than five minutes away, or that has none.
fn outlives_command(token: &str) -> bool {
    use base64::Engine as _;
    let payload = token.split('.').nth(1).unwrap_or_default();
    // Buffer.from(…, "base64url") skips what is not base64url and ignores padding.
    let cleaned: String = payload
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let Ok(bytes) = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(cleaned.as_bytes())
    else {
        return true;
    };
    let Ok(payload) = serde_json::from_slice::<Value>(&bytes) else {
        return true;
    };
    let Some(exp) = payload.get("exp").and_then(Value::as_f64) else {
        return true;
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_millis() as f64);
    exp * 1000.0 - now > MIN_API_TOKEN_LIFETIME_MS
}

/// `host.apiToken`: the account's API token, only for a caller on this machine.
pub async fn api_token(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    if caller.relayed {
        return error(
            "FORBIDDEN",
            "The API token is only given to callers on this machine.",
            &call.path,
        );
    }
    let mut token = match jwt(&ctx).await {
        Ok(token) => token,
        Err(fail) => return answer_fail(fail, &call.path),
    };
    // `readBearer` gives "" for an empty minted token, which `!token` refuses without a re-mint.
    if !token.is_empty() && !outlives_command(&token) {
        invalidate(&ctx);
        token = match jwt(&ctx).await {
            Ok(token) => token,
            Err(fail) => return answer_fail(fail, &call.path),
        };
    }
    if token.is_empty() || !outlives_command(&token) {
        return error(
            "PRECONDITION_FAILED",
            "This host has no unexpired API token to give.",
            &call.path,
        );
    }
    Answer::Value(Output::json(json!({ "token": token })))
}

/// `getSelfUpdater()` for a host the desktop started: a standalone (`cli`) host may have an
/// updater configured, which is the original's to answer.
fn embedded_install_source(ctx: &Ctx) -> Option<&str> {
    (ctx.install_source != "cli").then_some(ctx.install_source.as_str())
}

/// `system.updateStatus`: idle and never updatable; the last result is the marker the
/// restarting process leaves beside the database, as written.
pub async fn update_status(ctx: Ctx) -> Answer {
    let (Some(install_source), Some(db)) = (embedded_install_source(&ctx), ctx.db_path.as_ref())
    else {
        return Answer::Refused;
    };
    let marker = db.parent().map(|dir| dir.join("host-update.json"));
    let last_result = marker
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .unwrap_or(Value::Null);
    Answer::Value(Output::json(json!({
        "phase": "idle",
        "target": null,
        "startedAt": null,
        "error": null,
        "updatable": false,
        "installSource": install_source,
        "lastResult": last_result,
    })))
}

/// `z.object({ version: semver.optional(), force: z.boolean().optional() })`.
fn valid_update_input(input: Option<&Value>) -> bool {
    let Some(Value::Object(input)) = input else {
        return false;
    };
    let version_ok = match input.get("version") {
        None => true,
        Some(Value::String(v)) => {
            // ASCII digits as in the original's JS regex; Rust's `\d` also takes other scripts' digits.
            static SEMVER: LazyLock<Option<regex::Regex>> =
                LazyLock::new(|| regex::Regex::new(r"^[0-9]+\.[0-9]+\.[0-9]+$").ok());
            SEMVER.as_ref().is_some_and(|r| r.is_match(v))
        }
        Some(_) => false,
    };
    version_ok && matches!(input.get("force"), None | Some(Value::Bool(_)))
}

/// `system.update`: the owner's check through the local API, then the embedded updater's
/// refusal. Input the schema refuses is the original's to word.
pub async fn update(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    let Some(install_source) = embedded_install_source(&ctx) else {
        return Answer::Refused;
    };
    if !valid_update_input(call.input_json()) {
        return Answer::Refused;
    }
    let Some(user_id) = caller.user_id.as_deref() else {
        return error(
            "FORBIDDEN",
            "An authenticated host owner is required to update",
            &call.path,
        );
    };
    let Some(organization_id) = ctx.organization_id.as_deref() else {
        return Answer::Refused;
    };
    let input = json!({
        "organizationId": organization_id,
        "machineId": ctx.host_id(),
        "userId": user_id,
    });
    let data = match api_query(
        &ctx,
        "host.authorizeUpdate",
        input,
        Some(AUTHORIZE_UPDATE_TIMEOUT),
    )
    .await
    {
        Ok(data) => data,
        // system.ts's `update` passes these on unworded: no `rethrowCloudUnreachable` or
        // `rethrowSessionRejected` there, so the original words them.
        Err(Fail::Error("SERVICE_UNAVAILABLE" | "UNAUTHORIZED", _)) => return Answer::Refused,
        Err(fail) => return answer_fail(fail, &call.path),
    };
    match data.get("json").and_then(|j| j.get("allowed")) {
        Some(Value::Bool(true)) => error(
            "PRECONDITION_FAILED",
            &format!("A {install_source} host-service cannot update itself"),
            &call.path,
        ),
        Some(Value::Bool(false)) => error(
            "FORBIDDEN",
            "Only a host owner can update this host",
            &call.path,
        ),
        _ => Answer::Refused,
    }
}

mod session_token;

#[cfg(test)]
mod tests;
