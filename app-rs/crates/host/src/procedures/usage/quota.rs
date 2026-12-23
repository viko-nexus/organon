//! `usage.quota`'s readers, phase 13 step 6-3b: Claude (`claude.ts`), Codex (`codex.ts`), Grok
//! (`grok-quota.ts`), Antigravity (`agy-quota.ts`) and OpenCode (`opencode-quota.ts`), with the
//! read gates (`read-gate.ts`), the Antigravity last-good file and the shared five-minute cache
//! (`usage.ts`).
//!
//! No call reaches this yet. Two hosts that each keep a cache would each poll the providers, and
//! Anthropic answers fast pollers with 429, so the switch is all at once in 6-3e: one [`Cache`]
//! per host, and every reader of the quota (`usage.quota`, `setDefaultAccount`, `removeAccount`,
//! `defaultAccountAtLimit`, the native chat's account pools) moves to it in the same change.
//! A read handed to the original keeps the reads after it there until the original's
//! five-minute readings lapse, so the two caches never poll in the same window.
//!
//! Every local read comes first, then the network: a case the port does not model is
//! [`Unsupported`] before any provider is called, so the original can answer it alone.
//! Tokens are only sent to their own provider, never refreshed.
#![cfg_attr(not(test), allow(dead_code))]

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared, join_all};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue};
use serde_json::{Map, Value, json};

use super::{
    CLAUDE_KEYCHAIN_SERVICE, Credential, Env, SECURITY_TIMEOUT, base64url_lenient, claude_profiles,
    codex_homes, credential_in, default_login_email, home, join, keychain_secrets,
    keychain_services, now_ms, pick_freshest_by, rank, read_json, read_profile_json, security,
    sha256_hex, truthy,
};
use crate::procedures::Ctx;
use crate::project_config::js_number;
use crate::trpc::Output;
use crate::{js, node_path};

const QUOTA_CACHE_TTL_MS: f64 = 5.0 * 60_000.0;
const AGY_RECHECK_MS: f64 = 30_000.0;
const RETRY_MS: f64 = 5.0 * 60_000.0;
const RETRY_MAX_MS: f64 = 60.0 * 60_000.0;
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);
/// What `fetch` rejects with: undici's `TypeError` and `AbortSignal.timeout`'s `DOMException`.
const FETCH_FAILED: &str = "fetch failed";
const TIMED_OUT: &str = "The operation was aborted due to timeout";

const CLAUDE_OAUTH_BETA: &str = "oauth-2025-04-20";
const CLAUDE_STALE: &str = "Refreshes when Claude Code next runs.";
const CLAUDE_EXPIRED: &str = "Sign-in expired — run /login in Claude Code.";
const CODEX_EXPIRED: &str = "Codex token expired — run `codex` to refresh it.";
const GROK_EXPIRED: &str = "Grok sign-in expired — run `grok login`.";
const AGY_STALE: &str = "Refreshes when Antigravity next runs.";
const AGY_EXPIRED: &str = "Antigravity sign-in expired — run `agy` to refresh it.";
const OPENCODE_STALE: &str = "Refreshes when OpenCode next calls this provider.";
const OPENCODE_EXPIRED: &str = "Sign-in expired — run `opencode auth login`.";
const ANTHROPIC_API_BILLING: &str =
    "Billed per token through the Anthropic Console — no quota windows.";
const OPENAI_API_BILLING: &str = "Billed per token through the OpenAI Platform — no quota windows.";
const AGY_BUCKETS: [(&str, &str); 4] = [
    ("gemini-5h", "Session — Gemini Models"),
    ("gemini-weekly", "Weekly — Gemini Models"),
    ("3p-5h", "Session — Claude and GPT Models"),
    ("3p-weekly", "Weekly — Claude and GPT Models"),
];

/// A case the port does not model, found before any provider is called: the original answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Unsupported;

impl From<super::Unparsed> for Unsupported {
    fn from(_: super::Unparsed) -> Self {
        Self
    }
}

type Account = Map<String, Value>;
type Accounts = Arc<Vec<Account>>;
type Load = Shared<BoxFuture<'static, Result<Accounts, Unsupported>>>;

/// What the readers take from the host: its home, environment and data folder.
#[derive(Debug, Clone)]
pub(crate) struct Sources {
    home: String,
    env: Env,
    /// `CLAUDE_CONFIG_DIR`, a comma list.
    claude_config_dir: String,
    /// `lastAgyQuotaFile()`.
    agy_file: String,
}

impl Sources {
    pub(crate) fn from_ctx(ctx: &Ctx) -> Result<Self, Unsupported> {
        if ctx.paths_not_unicode {
            return Err(Unsupported);
        }
        let home = home(ctx).ok_or(Unsupported)?;
        let data = ctx
            .host_manifest_dir()
            .or_else(|| {
                ctx.app_home()
                    .map(|app| join(&[&app, "host", "standalone"]))
            })
            .filter(|dir| node_path::is_absolute(dir))
            .ok_or(Unsupported)?;
        Ok(Self {
            home,
            env: ctx.usage.clone(),
            claude_config_dir: ctx.claude_config_dir.clone().unwrap_or_default(),
            agy_file: join(&[&data, "agy-quota.json"]),
        })
    }
}

// ---------------------------------------------------------------------------------------------
// The cache
// ---------------------------------------------------------------------------------------------

/// The host's one quota cache and the state the readers keep between reads.
pub(crate) struct Cache {
    client: reqwest::Client,
    claude_gate: Gate,
    codex_gate: Gate,
    /// `lastGood`: the last Antigravity reading taken while its token was live.
    last_good: Mutex<Option<Reading>>,
    /// `saving`: the last-good file is written one save at a time.
    saving: tokio::sync::Mutex<()>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    cached: Option<Cached>,
    agy_checked_at: f64,
    next_id: u64,
    /// When a read last went to the original, which then loads and keeps its own readings for
    /// five minutes: until they lapse, every read goes there, so one host polls the providers.
    handed_back_at: Option<f64>,
}

struct Cached {
    load: Load,
    cached_at: f64,
    id: u64,
}

impl Cache {
    /// `Unsupported` when the HTTP client cannot be built: a default client would use the system
    /// proxy, where `fetch` uses none.
    pub(crate) fn new() -> Result<Arc<Self>, Unsupported> {
        // undici's own request headers, which `fetch` sends with every call.
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("accept", "*/*"),
            ("accept-language", "*"),
            ("sec-fetch-mode", "cors"),
            ("user-agent", "node"),
        ] {
            headers.insert(name, HeaderValue::from_static(value));
        }
        let client = reqwest::Client::builder()
            .default_headers(headers)
            .no_proxy()
            .build()
            .map_err(|_| Unsupported)?;
        Ok(Arc::new(Self {
            client,
            claude_gate: Gate::default(),
            codex_gate: Gate::default(),
            last_good: Mutex::new(None),
            saving: tokio::sync::Mutex::new(()),
            state: Mutex::new(State::default()),
        }))
    }

    /// `getQuota`: every account, from the cache while it is under five minutes old. While it
    /// is fresh, a lapsed Antigravity login is read again every 30 seconds. `Unsupported` also
    /// while the original holds the readings ([`Cache::hand_back`]).
    pub(crate) async fn quota(
        self: &Arc<Self>,
        sources: &Sources,
        force_refresh: bool,
    ) -> Result<Accounts, Unsupported> {
        let (load, id) = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let state = &mut *guard;
            let now = now_ms();
            if let Some(at) = state.handed_back_at {
                if now - at < QUOTA_CACHE_TTL_MS {
                    // The original loads again on a forced refresh.
                    if force_refresh {
                        state.handed_back_at = Some(now);
                    }
                    return Err(Unsupported);
                }
                state.handed_back_at = None;
            }
            match state.cached.as_mut() {
                Some(cached) if !force_refresh && now - cached.cached_at < QUOTA_CACHE_TTL_MS => {
                    if now - state.agy_checked_at >= AGY_RECHECK_MS {
                        state.agy_checked_at = now;
                        let previous = cached.load.clone();
                        let (this, sources) = (self.clone(), sources.clone());
                        cached.load = spawn_shared(async move {
                            let accounts = previous.await?;
                            if !has_lapsed_agy(&accounts) {
                                return Ok(accounts);
                            }
                            Ok(match this.agy_accounts(&sources).await {
                                Ok(fresh) => {
                                    Arc::new(replace_agent_accounts(&accounts, "agy", fresh))
                                }
                                Err(Unsupported) => accounts,
                            })
                        });
                    }
                    (cached.load.clone(), cached.id)
                }
                _ => {
                    let (this, sources) = (self.clone(), sources.clone());
                    let load = spawn_shared(async move { this.load(&sources).await.map(Arc::new) });
                    state.next_id += 1;
                    let id = state.next_id;
                    state.cached = Some(Cached {
                        load: load.clone(),
                        cached_at: now,
                        id,
                    });
                    (load, id)
                }
            }
        };
        let result = load.await;
        if result.is_err() {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.cached.as_ref().is_some_and(|c| c.id == id) {
                state.cached = None;
            }
            state.handed_back_at = Some(now_ms());
        }
        result
    }

    /// A quota read went to the original for a reason found outside [`Cache::quota`]: the
    /// reads after it go there too until the original's readings lapse.
    pub(crate) fn hand_back(&self) {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .handed_back_at = Some(now_ms());
    }

    /// `cachedQuota = null`, as `removeAccount` does.
    pub(crate) fn forget(&self) {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).cached = None;
    }

    /// `loadAccounts`: Claude, Codex, Grok, Antigravity and OpenCode, in that order.
    async fn load(self: &Arc<Self>, sources: &Sources) -> Result<Vec<Account>, Unsupported> {
        let now = now_ms();
        let claude = claude_plans(sources, now).await?;
        let codex = codex_plans(sources)?;
        let grok = grok_plans(sources, now)?;
        let agy = agy_plans(sources, now).await?;
        let opencode = opencode_plans(sources, now)?;
        let (claude, codex, grok, agy, opencode) = tokio::join!(
            self.run_all(sources, claude),
            self.run_all(sources, codex),
            self.run_all(sources, grok),
            self.run_all(sources, agy),
            self.run_all(sources, opencode),
        );
        let codex = dedupe_codex(codex);
        Ok([claude, codex, grok, agy, opencode]
            .into_iter()
            .flatten()
            .map(|(account, _)| account)
            .collect())
    }

    /// `fetchAgyAccounts` alone.
    async fn agy_accounts(
        self: &Arc<Self>,
        sources: &Sources,
    ) -> Result<Vec<Account>, Unsupported> {
        let plans = agy_plans(sources, now_ms()).await?;
        Ok(self
            .run_all(sources, plans)
            .await
            .into_iter()
            .map(|(account, _)| account)
            .collect())
    }

    async fn run_all(&self, sources: &Sources, plans: Vec<Plan>) -> Vec<(Account, Value)> {
        join_all(plans.into_iter().map(|plan| self.run(sources, plan))).await
    }

    /// One account: built from its plan, calling the provider where the plan says to.
    async fn run(&self, sources: &Sources, plan: Plan) -> (Account, Value) {
        let env = &sources.env;
        match plan {
            Plan::Ready(account, chatgpt) => (account, chatgpt),
            Plan::Claude { base, token, email } => {
                let quota = self.claude_quota(env, &token).await;
                let email = or_null(nullish(quota.get("email")), email);
                let mut account = spread(base, &quota);
                account.insert("email".into(), email);
                (account, Value::Null)
            }
            Plan::Codex {
                base,
                token,
                account_id,
                chatgpt,
            } => {
                let quota = self.codex_quota(env, &token, account_id.as_deref()).await;
                (spread(base, &quota), chatgpt)
            }
            Plan::Grok { base, key } => (
                spread(base, &grok_quota(&self.client, env, &key).await),
                Value::Null,
            ),
            Plan::Agy {
                base,
                token,
                renewable,
                account,
                fetched_at,
            } => {
                let reading = self
                    .agy_quota(sources, base, &token, renewable, account, fetched_at)
                    .await;
                (reading, Value::Null)
            }
            Plan::AgyLapsed {
                base,
                stale,
                account,
            } => (
                self.agy_lapsed(sources, base, stale, account.as_deref()),
                Value::Null,
            ),
            Plan::OpencodeClaude { base, token } => {
                let quota = self.claude_quota(env, &token).await;
                (opencode_spread(base, &quota), Value::Null)
            }
            Plan::OpencodeCodex {
                base,
                token,
                account_id,
            } => {
                let quota = self.codex_quota(env, &token, account_id.as_deref()).await;
                (opencode_spread(base, &quota), Value::Null)
            }
        }
    }

    /// `fetchClaudeSubscriptionQuota`, which OpenCode's Anthropic login shares.
    async fn claude_quota(&self, env: &Env, token: &str) -> Account {
        gated(
            &self.claude_gate,
            token,
            claude_read(&self.client, &env.claude_api_url, token),
        )
        .await
    }

    /// `fetchCodexSubscriptionQuota`, which OpenCode's OpenAI login shares.
    async fn codex_quota(&self, env: &Env, token: &str, account_id: Option<&str>) -> Account {
        let read = codex_read(&self.client, &env.codex_api_url, token, account_id);
        gated(&self.codex_gate, token, read).await
    }
}

/// A future every caller can await, run to the end even when they all stop waiting.
fn spawn_shared(
    future: impl Future<Output = Result<Accounts, Unsupported>> + Send + 'static,
) -> Load {
    let task = tokio::spawn(future);
    async move { task.await.unwrap_or(Err(Unsupported)) }
        .boxed()
        .shared()
}

/// `hasLapsedAgy`.
fn has_lapsed_agy(accounts: &[Account]) -> bool {
    accounts.iter().any(|a| {
        a.get("agent") == Some(&json!("agy"))
            && matches!(
                a.get("status").and_then(Value::as_str),
                Some("token_stale" | "token_expired")
            )
    })
}

/// `replaceAgentAccounts`: one agent's accounts swapped for fresh ones, in the same place.
fn replace_agent_accounts(accounts: &[Account], agent: &str, fresh: Vec<Account>) -> Vec<Account> {
    let of = |a: &Account| a.get("agent").and_then(Value::as_str) == Some(agent);
    let others: Vec<Account> = accounts.iter().filter(|a| !of(a)).cloned().collect();
    let Some(index) = accounts.iter().position(of) else {
        return others.into_iter().chain(fresh).collect();
    };
    let before = accounts[..index].iter().filter(|a| !of(a)).count();
    let mut out = others[..before].to_vec();
    out.extend(fresh);
    out.extend_from_slice(&others[before..]);
    out
}

/// `usage.quota`'s answer: `isDefault` set from the host's defaults, and the dates as superjson
/// sends them. `None` for an invalid date, which superjson cannot write either.
pub(crate) fn output(
    accounts: &[Account],
    claude_default: Option<&str>,
    codex_default: Option<&str>,
) -> Option<Output> {
    let mut meta = BTreeMap::new();
    let mut list = Vec::with_capacity(accounts.len());
    for (i, account) in accounts.iter().enumerate() {
        let mut account = account.clone();
        let selection = account.get("selection");
        let is_default = match account.get("agent").and_then(Value::as_str) {
            Some("claude") => selection == Some(&json!(claude_default)),
            Some("codex") => selection == Some(&json!(codex_default)),
            _ => false,
        };
        account.insert("isDefault".into(), json!(is_default));
        let fetched = account.get_mut("fetchedAt")?;
        *fetched = iso(fetched)?;
        meta.insert(format!("{i}.fetchedAt"), json!(["Date"]));
        if let Some(Value::Array(windows)) = account.get_mut("windows") {
            for (j, window) in windows.iter_mut().enumerate() {
                let Some(resets) = window.get_mut("resetsAt") else {
                    continue;
                };
                if !resets.is_null() {
                    *resets = iso(resets)?;
                    meta.insert(format!("{i}.windows.{j}.resetsAt"), json!(["Date"]));
                }
            }
        }
        list.push(Value::Object(account));
    }
    Some(Output::Value {
        json: Value::Array(list),
        meta,
    })
}

fn iso(date: &Value) -> Option<Value> {
    date.as_i64().map(|ms| json!(js::iso_string(ms)))
}

// ---------------------------------------------------------------------------------------------
// The read gate
// ---------------------------------------------------------------------------------------------

/// `createReadGate`: a refused read (429, 5xx) is the answer for 5 minutes, doubling to an
/// hour, keyed by access token.
#[derive(Default)]
struct Gate(Mutex<HashMap<String, Wait>>);

struct Wait {
    failures: u32,
    until: f64,
    answer: Account,
}

impl Gate {
    /// The answer while a wait runs, else the failures so far.
    fn waiting(&self, key: &str, now: f64) -> Result<Account, u32> {
        let waits = self.0.lock().unwrap_or_else(|e| e.into_inner());
        match waits.get(key) {
            Some(wait) if now < wait.until => Ok(wait.answer.clone()),
            Some(wait) => Err(wait.failures),
            None => Err(0),
        }
    }

    fn settle(&self, key: &str, answer: &Account, refused: bool, failures: u32, now: f64) {
        let mut waits = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if !refused {
            waits.remove(key);
            return;
        }
        waits.retain(|old, wait| old == key || wait.until + RETRY_MAX_MS >= now);
        let failures = failures + 1;
        let delay = (RETRY_MS * 2f64.powi(failures as i32 - 1)).min(RETRY_MAX_MS);
        waits.insert(
            key.to_owned(),
            Wait {
                failures,
                until: now + delay,
                answer: answer.clone(),
            },
        );
    }
}

async fn gated(gate: &Gate, key: &str, read: impl Future<Output = (Account, bool)>) -> Account {
    let failures = match gate.waiting(key, now_ms()) {
        Ok(answer) => return answer,
        Err(failures) => failures,
    };
    let (answer, refused) = read.await;
    gate.settle(key, &answer, refused, failures, now_ms());
    answer
}

/// `isRefusal`.
fn refusal(status: u16) -> bool {
    status == 429 || status >= 500
}

// ---------------------------------------------------------------------------------------------
// Plans: what the local reads found, before any provider is called
// ---------------------------------------------------------------------------------------------

enum Plan {
    /// An account that needs no call, and its ChatGPT account id for the Codex dedupe.
    Ready(Account, Value),
    Claude {
        base: Account,
        token: String,
        email: Value,
    },
    Codex {
        base: Account,
        token: String,
        account_id: Option<String>,
        chatgpt: Value,
    },
    Grok {
        base: Account,
        key: String,
    },
    Agy {
        base: Account,
        token: String,
        renewable: bool,
        account: Option<String>,
        fetched_at: f64,
    },
    AgyLapsed {
        base: Account,
        stale: bool,
        account: Option<String>,
    },
    OpencodeClaude {
        base: Account,
        token: String,
    },
    OpencodeCodex {
        base: Account,
        token: String,
        account_id: Option<String>,
    },
}

fn object(value: Value) -> Account {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// `{ ...base, ...extra }`: a key already there keeps its place.
fn spread(mut base: Account, extra: &Account) -> Account {
    for (key, value) in extra {
        base.insert(key.clone(), value.clone());
    }
    base
}

/// `value ?? null`.
fn nullish(value: Option<&Value>) -> Value {
    value.cloned().unwrap_or(Value::Null)
}

/// `value ?? other`.
fn or_null(value: Value, other: Value) -> Value {
    if value.is_null() { other } else { value }
}

/// `path.replace(homedir(), "~")`: the first match, wherever it is.
fn tilde(path: &str, home: &str) -> String {
    path.replacen(home, "~", 1)
}

/// A `Date` as an account holds it until [`output`]: its time value, or `"Invalid Date"`.
fn date(ms: f64) -> Value {
    let clipped = time_clip(ms);
    if clipped.is_nan() {
        json!("Invalid Date")
    } else {
        json!(clipped as i64)
    }
}

/// ECMAScript's `TimeClip`.
fn time_clip(ms: f64) -> f64 {
    if !ms.is_finite() || ms.abs() > 8.64e15 {
        f64::NAN
    } else {
        ms.trunc() + 0.0
    }
}

/// `new Date(value)` for what a provider sends.
/// shortcut: a string that is not ISO 8601 is an invalid date here, where `Date.parse` reads
/// some other forms; the providers send ISO.
fn js_date(value: &Value) -> f64 {
    match value {
        Value::String(s) => js::parse_iso(s).map_or(f64::NAN, |ms| ms as f64),
        Value::Number(n) => time_clip(n.as_f64().unwrap_or(f64::NAN)),
        Value::Bool(b) => f64::from(u8::from(*b)),
        _ => f64::NAN,
    }
}

/// `Math.round`.
fn js_round(x: f64) -> f64 {
    let floor = x.floor();
    if x - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// `String(value)`, as a template literal writes it.
fn js_string(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => js::number_to_string(n.as_f64().unwrap_or(f64::NAN)),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".into(),
        Value::Array(items) => items
            .iter()
            .map(|v| {
                if v.is_null() {
                    String::new()
                } else {
                    js_string(v)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// `Number(text)`. shortcut: hex, octal and binary literals read as NaN; nothing sends them.
fn string_to_number(text: &str) -> f64 {
    static DECIMAL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^[+-]?([0-9]+\.?[0-9]*|\.[0-9]+)([eE][+-]?[0-9]+)?$").expect("valid")
    });
    let text = js::trim(text);
    match text {
        "" => 0.0,
        "Infinity" | "+Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        _ if DECIMAL.is_match(text) => text.parse().unwrap_or(f64::NAN),
        _ => f64::NAN,
    }
}

/// `Number(value)` (`ToNumber`). shortcut: an array or object is NaN.
fn to_number(value: &Value) -> f64 {
    match value {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::Null => 0.0,
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::String(s) => string_to_number(s),
        _ => f64::NAN,
    }
}

/// `Number.parseFloat(text)`: the longest decimal prefix.
fn parse_float(text: &str) -> f64 {
    static PREFIX: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^[+-]?(Infinity|([0-9]+\.?[0-9]*|\.[0-9]+)([eE][+-]?[0-9]+)?)")
            .expect("valid")
    });
    let text = js::trim(text);
    match PREFIX.find(text).map(|m| m.as_str()) {
        Some(s) if s.ends_with("Infinity") => {
            if s.starts_with('-') {
                f64::NEG_INFINITY
            } else {
                f64::INFINITY
            }
        }
        Some(s) => s.parse().unwrap_or(f64::NAN),
        None => f64::NAN,
    }
}

/// `expiryMs` (grok-quota.ts, agy-quota.ts): seconds or milliseconds, or a date string.
fn expiry_ms(value: Option<&Value>) -> Result<f64, Unsupported> {
    let scale = |n: f64| if n < 1e12 { n * 1000.0 } else { n };
    match value {
        Some(Value::Number(n)) => Ok(scale(n.as_f64().unwrap_or(f64::NAN))),
        Some(Value::String(s)) => {
            let numeric = string_to_number(s);
            if numeric.is_finite() {
                return Ok(scale(numeric));
            }
            // shortcut: `Date.parse` reads forms besides ISO 8601; those go to the original.
            js::parse_iso(s).map(|ms| ms as f64).ok_or(Unsupported)
        }
        _ => Ok(f64::INFINITY),
    }
}

fn window(id: &str, label: &str, used_percent: f64, resets_at: Value) -> Value {
    json!({ "id": id, "label": label, "usedPercent": js_number(used_percent), "resetsAt": resets_at })
}

fn status_map(status: &str, detail: Value) -> Account {
    object(json!({ "status": status, "statusDetail": detail }))
}

// ---------------------------------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------------------------------

fn fetch_error(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        TIMED_OUT
    } else {
        FETCH_FAILED
    }
    .into()
}

async fn send(request: reqwest::RequestBuilder) -> Result<reqwest::Response, String> {
    request
        .timeout(FETCH_TIMEOUT)
        .send()
        .await
        .map_err(|e| fetch_error(&e))
}

/// `response.json()`: the body as UTF-8 without a BOM, through `JSON.parse`.
/// shortcut: a body that does not parse gives a message of its own, not V8's.
async fn json_body(response: reqwest::Response) -> Result<Value, String> {
    let bytes = response.bytes().await.map_err(|e| fetch_error(&e))?;
    let text = String::from_utf8_lossy(&bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    if text.trim().is_empty() {
        return Err("Unexpected end of JSON input".into());
    }
    serde_json::from_str(text).map_err(|_| "Response body is not valid JSON.".into())
}

fn ok(status: u16) -> bool {
    (200..300).contains(&status)
}

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

/// V8's message for `null.<key>`.
fn null_read(key: &str) -> String {
    format!("Cannot read properties of null (reading '{key}')")
}

// ---------------------------------------------------------------------------------------------
// Claude
// ---------------------------------------------------------------------------------------------

/// `ClaudeOauthCredential`.
struct Login {
    credential: Credential,
    plan: Value,
    account_key: String,
    source_label: String,
    selection: Option<String>,
    email: Value,
}

/// `parseCredential`.
fn login_in(
    parsed: &Value,
    account_key: &str,
    source_label: &str,
    selection: Option<&str>,
) -> Option<Login> {
    let credential = credential_in(parsed)?;
    let plan = parsed["claudeAiOauth"]["subscriptionType"].clone();
    Some(Login {
        credential,
        plan: if plan.is_string() { plan } else { Value::Null },
        account_key: account_key.to_owned(),
        source_label: source_label.to_owned(),
        selection: selection.map(str::to_owned),
        email: Value::Null,
    })
}

/// `readCredentialFile`: the file's path is the account key.
fn file_login(
    path: &str,
    label: &str,
    selection: Option<&str>,
) -> Result<Option<Login>, Unsupported> {
    Ok(read_profile_json(path)?.and_then(|parsed| login_in(&parsed, path, label, selection)))
}

/// Every credential the Keychain holds under `service`.
async fn keychain_logins(
    env: &Env,
    service: &str,
    account_key: &str,
    label: &str,
    selection: Option<&str>,
) -> Result<Vec<Option<Login>>, Unsupported> {
    Ok(keychain_secrets(env, service)
        .await
        .ok_or(Unsupported)?
        .iter()
        .map(|secret| {
            serde_json::from_str(secret)
                .ok()
                .and_then(|parsed| login_in(&parsed, account_key, label, selection))
        })
        .collect())
}

fn freshest(candidates: Vec<Option<Login>>, now: f64) -> Option<Login> {
    pick_freshest_by(candidates, now, |login| &login.credential)
}

/// `readClaudeQuotaIdentity`.
fn quota_identity(config_dir: &str) -> Value {
    let account = read_json(&join(&[config_dir, ".claude.json"]))
        .and_then(|state| state.get("oauthAccount").cloned())
        .unwrap_or_default();
    let ids = [&account["accountUuid"], &account["organizationUuid"]];
    if ids
        .iter()
        .all(|id| id.as_str().is_some_and(|s| !s.is_empty()))
    {
        json!(sha256_hex(json!(ids).to_string()))
    } else {
        Value::Null
    }
}

/// `fetchClaudeAccounts` up to the calls: `discoverClaudeCredentials`, then each login's plan.
async fn claude_plans(sources: &Sources, now: f64) -> Result<Vec<Plan>, Unsupported> {
    let (home, env) = (sources.home.as_str(), &sources.env);
    let default_email = default_login_email(home)?;
    let keychain = keychain_logins(
        env,
        CLAUDE_KEYCHAIN_SERVICE,
        &format!("keychain:{CLAUDE_KEYCHAIN_SERVICE}"),
        "Keychain",
        None,
    )
    .await?;
    let mut defaults = vec![freshest(keychain, now)];
    for (path, label) in [
        (join(&[home, ".claude", ".credentials.json"]), "~/.claude"),
        (
            join(&[home, ".config", "claude", "credentials.json"]),
            "~/.config/claude",
        ),
    ] {
        defaults.push(file_login(&path, label, None)?);
    }
    let mut default = freshest(defaults, now);
    if let Some(login) = default.as_mut()
        && !truthy(Some(&login.email))
        && truthy(Some(&default_email))
    {
        login.email = default_email;
    }

    let mut explicit = Vec::new();
    for dir in sources.claude_config_dir.split(',') {
        let dir = js::trim(dir);
        if dir.is_empty() {
            continue;
        }
        // A relative folder is read from the original's working folder.
        if !node_path::is_absolute(dir) {
            return Err(Unsupported);
        }
        let path = join(&[dir, ".credentials.json"]);
        explicit.push(file_login(&path, &tilde(dir, home), Some(dir))?);
    }

    let (api_profiles, profiles): (Vec<_>, Vec<_>) = claude_profiles(home, false)?
        .into_iter()
        .partition(|p| p.api_fingerprint.is_some());
    let mut profiled = Vec::new();
    for profile in &profiles {
        let dir = profile.config_dir.as_str();
        let label = tilde(dir, home);
        let path = join(&[dir, ".credentials.json"]);
        let mut candidates = vec![file_login(&path, &label, Some(dir))?];
        for service in keychain_services(dir, home) {
            candidates.extend(keychain_logins(env, &service, dir, &label, Some(dir)).await?);
        }
        profiled.push(freshest(candidates, now).map(|mut login| {
            login.email = profile.email.clone();
            login
        }));
    }

    let signed_out: Vec<bool> = profiled.iter().map(Option::is_none).collect();
    let mut seen: Vec<Value> = Vec::new();
    let mut plans = Vec::new();
    for login in std::iter::once(default)
        .chain(explicit)
        .chain(profiled)
        .flatten()
    {
        if seen.contains(&login.credential.token) {
            continue;
        }
        seen.push(login.credential.token.clone());
        plans.push(claude_plan(login, home, now)?);
    }
    let profile_account =
        |profile: &super::ClaudeProfile, kind: &str, status: &str, detail: &str| {
            let dir = &profile.config_dir;
            Plan::Ready(
                object(json!({
                    "agent": "claude",
                    "credentialKind": kind,
                    "accountKey": dir,
                    "sourceLabel": tilde(dir, home),
                    "email": profile.email,
                    "plan": null,
                    "status": status,
                    "statusDetail": detail,
                    "windows": [],
                    "creditsBalance": null,
                    "extraUsage": null,
                    "selection": dir,
                    "isDefault": false,
                    "fetchedAt": date(now_ms()),
                })),
                Value::Null,
            )
        };
    for profile in &api_profiles {
        plans.push(profile_account(
            profile,
            "api_key",
            "ok",
            ANTHROPIC_API_BILLING,
        ));
    }
    let detail = "Signed out — use Switch sign-in to reconnect, or Remove to delete this profile.";
    for (profile, _) in profiles.iter().zip(signed_out).filter(|(_, out)| *out) {
        plans.push(profile_account(
            profile,
            "subscription",
            "signed_out",
            detail,
        ));
    }
    Ok(plans)
}

/// `fetchClaudeAccount` up to the call.
fn claude_plan(login: Login, home: &str, now: f64) -> Result<Plan, Unsupported> {
    let identity = quota_identity(login.selection.as_deref().unwrap_or(home));
    let base = object(json!({
        "agent": "claude",
        "credentialKind": "subscription",
        "accountKey": login.account_key,
        "quotaIdentity": identity,
        "sourceLabel": login.source_label,
        "plan": login.plan,
        "creditsBalance": null,
        "selection": login.selection,
        "isDefault": false,
        "fetchedAt": date(now_ms()),
    }));
    let lapsed = match rank(&login.credential, now) {
        2 => None,
        1 => Some(("token_stale", CLAUDE_STALE)),
        _ => Some(("token_expired", CLAUDE_EXPIRED)),
    };
    if let Some((status, detail)) = lapsed {
        let rest = object(json!({
            "email": login.email,
            "status": status,
            "statusDetail": detail,
            "windows": [],
            "extraUsage": null,
        }));
        return Ok(Plan::Ready(spread(base, &rest), Value::Null));
    }
    // A token that is not a string is sent as JavaScript writes it; none is.
    let token = login
        .credential
        .token
        .as_str()
        .ok_or(Unsupported)?
        .to_owned();
    Ok(Plan::Claude {
        base,
        token,
        email: login.email,
    })
}

/// `readClaudeQuota`: `(answer, refused)`.
async fn claude_read(client: &reqwest::Client, base_url: &str, token: &str) -> (Account, bool) {
    let quota = |email: Value, status: &str, detail: Value, windows: Vec<Value>, extra: Value| {
        object(json!({
            "email": email,
            "status": status,
            "statusDetail": detail,
            "windows": windows,
            "extraUsage": extra,
        }))
    };
    let request = |path: &str| {
        client
            .get(format!("{base_url}{path}"))
            .header(AUTHORIZATION, bearer(token))
            .header("anthropic-beta", CLAUDE_OAUTH_BETA)
    };
    let (usage, api_email) = tokio::join!(send(request("/api/oauth/usage")), async {
        let Ok(response) = send(request("/api/oauth/profile")).await else {
            return Value::Null;
        };
        if !ok(response.status().as_u16()) {
            return Value::Null;
        }
        let Ok(profile) = json_body(response).await else {
            return Value::Null;
        };
        let account = &profile["account"];
        let email = or_null(
            nullish(account.get("email")),
            nullish(account.get("email_address")),
        );
        or_null(email, nullish(profile.get("email")))
    });
    let unavailable = |detail: String| {
        (
            quota(
                Value::Null,
                "unavailable",
                json!(detail),
                vec![],
                Value::Null,
            ),
            false,
        )
    };
    let response = match usage {
        Ok(response) => response,
        Err(message) => return unavailable(message),
    };
    let status = response.status().as_u16();
    if status == 401 || status == 403 {
        let answer = quota(
            api_email,
            "token_expired",
            json!(CLAUDE_EXPIRED),
            vec![],
            Value::Null,
        );
        return (answer, false);
    }
    if !ok(status) {
        let detail = json!(format!("Usage endpoint returned {status}."));
        return (
            quota(api_email, "unavailable", detail, vec![], Value::Null),
            refusal(status),
        );
    }
    let usage = match json_body(response).await {
        Ok(usage) => usage,
        Err(message) => return unavailable(message),
    };
    let windows = match claude_windows(&usage) {
        Ok(windows) => windows,
        Err(message) => return unavailable(message),
    };
    let extra = &usage["extra_usage"];
    let extra = match (
        extra["used_credits"].as_f64(),
        extra["monthly_limit"].as_f64(),
    ) {
        (Some(used), Some(limit)) => {
            json!({ "usedCents": js_number(used), "limitCents": js_number(limit) })
        }
        _ => Value::Null,
    };
    if windows.is_empty() {
        let detail =
            "No quota data returned (org-managed and education plans do not expose limits).";
        return (
            quota(api_email, "unavailable", json!(detail), vec![], extra),
            false,
        );
    }
    (quota(api_email, "ok", Value::Null, windows, extra), false)
}

/// `mapWindows` (claude.ts).
fn claude_windows(usage: &Value) -> Result<Vec<Value>, String> {
    if usage.is_null() {
        return Err(null_read("five_hour"));
    }
    let to_window = |id: &str, label: &str, source: Option<&Value>| {
        let source = source.filter(|w| truthy(Some(w)))?;
        let used = source.get("utilization")?.as_f64()?;
        let resets = source
            .get("resets_at")
            .filter(|v| truthy(Some(v)))
            .map_or(Value::Null, |v| date(js_date(v)));
        Some(window(id, label, js_round(used).max(0.0), resets))
    };
    let mut windows: Vec<Value> = [
        to_window("five_hour", "Session (5h)", usage.get("five_hour")),
        to_window("seven_day", "Weekly", usage.get("seven_day")),
        to_window(
            "seven_day_sonnet",
            "Weekly · Sonnet",
            usage.get("seven_day_sonnet"),
        ),
    ]
    .into_iter()
    .flatten()
    .collect();
    let limits = match usage.get("limits") {
        None | Some(Value::Null | Value::String(_)) => &[][..],
        Some(Value::Array(limits)) => limits.as_slice(),
        // shortcut: V8 names the value it cannot iterate; this message is close, not equal.
        Some(_) => return Err("usage.limits is not iterable".into()),
    };
    for limit in limits {
        if limit.is_null() {
            return Err(null_read("kind"));
        }
        let Some(percent) = limit.get("percent").and_then(Value::as_f64) else {
            continue;
        };
        if limit.get("kind") != Some(&json!("weekly_scoped")) {
            continue;
        }
        let name = &limit["scope"]["model"]["display_name"];
        if !truthy(Some(name)) {
            continue;
        }
        let name = js_string(name);
        let label = format!("Weekly · {name}");
        if windows.iter().any(|w| w["label"] == json!(label)) {
            continue;
        }
        let resets = limit
            .get("resets_at")
            .filter(|v| truthy(Some(v)))
            .map_or(Value::Null, |v| date(js_date(v)));
        windows.push(window(
            &format!("weekly_scoped:{name}"),
            &label,
            js_round(percent).max(0.0),
            resets,
        ));
    }
    Ok(windows)
}

// ---------------------------------------------------------------------------------------------
// Codex
// ---------------------------------------------------------------------------------------------

/// `fetchCodexAccounts` up to the calls.
fn codex_plans(sources: &Sources) -> Result<Vec<Plan>, Unsupported> {
    let home = sources.home.as_str();
    let homes = codex_homes(home, &sources.env).ok_or(Unsupported)?;
    let default_home = homes.first().map(|(dir, _)| dir.clone());
    let mut plans = Vec::new();
    for (dir, (kind, _)) in homes {
        let auth_path = join(&[&dir, "auth.json"]);
        let selection = if Some(&dir) == default_home.as_ref() {
            Value::Null
        } else {
            json!(dir)
        };
        let base = object(json!({
            "agent": "codex",
            "credentialKind": kind,
            "accountKey": auth_path,
            "sourceLabel": tilde(&dir, home),
            "extraUsage": null,
            "selection": selection,
            "isDefault": false,
            "fetchedAt": date(now_ms()),
        }));
        if kind == "api_key" {
            let rest = object(json!({
                "email": null,
                "plan": null,
                "status": "ok",
                "statusDetail": OPENAI_API_BILLING,
                "windows": [],
                "creditsBalance": null,
            }));
            plans.push(Plan::Ready(spread(base, &rest), Value::Null));
            continue;
        }
        let Some(auth) = read_json(&auth_path) else {
            continue;
        };
        // `null.tokens` throws, and the original's quota call fails with it.
        if auth.is_null() {
            return Err(Unsupported);
        }
        let tokens = auth.get("tokens").unwrap_or(&Value::Null);
        let token = tokens.get("access_token");
        if !truthy(token) {
            continue;
        }
        let token = token.and_then(Value::as_str).ok_or(Unsupported)?.to_owned();
        let chatgpt = nullish(tokens.get("account_id"));
        let account_id = match tokens.get("account_id") {
            Some(id) if truthy(Some(id)) => Some(id.as_str().ok_or(Unsupported)?.to_owned()),
            _ => None,
        };
        plans.push(Plan::Codex {
            base,
            token,
            account_id,
            chatgpt,
        });
    }
    Ok(plans)
}

/// `dedupeCodexAccounts`: one per email and ChatGPT account, else per account key.
fn dedupe_codex(accounts: Vec<(Account, Value)>) -> Vec<(Account, Value)> {
    let mut seen = std::collections::HashSet::new();
    accounts
        .into_iter()
        .filter(|(account, chatgpt)| {
            let email = account.get("email");
            let key = if truthy(email) && truthy(Some(chatgpt)) {
                json!([email, chatgpt]).to_string()
            } else {
                js_string(&nullish(account.get("accountKey")))
            };
            seen.insert(key)
        })
        .collect()
}

/// `readCodexQuota`: `(answer, refused)`.
async fn codex_read(
    client: &reqwest::Client,
    base_url: &str,
    token: &str,
    account_id: Option<&str>,
) -> (Account, bool) {
    let empty = |status: &str, detail: Value| {
        object(json!({
            "email": null,
            "plan": null,
            "windows": [],
            "creditsBalance": null,
            "status": status,
            "statusDetail": detail,
        }))
    };
    let mut request = client
        .get(format!("{base_url}/backend-api/wham/usage"))
        .header(AUTHORIZATION, bearer(token));
    if let Some(id) = account_id {
        request = request.header("chatgpt-account-id", id);
    }
    let unavailable = |detail: String| (empty("unavailable", json!(detail)), false);
    let response = match send(request).await {
        Ok(response) => response,
        Err(message) => return unavailable(message),
    };
    let status = response.status().as_u16();
    if status == 401 || status == 403 {
        return (empty("token_expired", json!(CODEX_EXPIRED)), false);
    }
    if !ok(status) {
        let detail = json!(format!("Usage endpoint returned {status}."));
        return (empty("unavailable", detail), refusal(status));
    }
    let usage = match json_body(response).await {
        Ok(usage) => usage,
        Err(message) => return unavailable(message),
    };
    let windows = match codex_windows(&usage, now_ms()) {
        Ok(windows) => windows,
        Err(message) => return unavailable(message),
    };
    let balance = usage["credits"]
        .get("balance")
        .filter(|v| !v.is_null())
        .map_or(String::new(), js_string);
    let balance = parse_float(&balance);
    let found = !windows.is_empty();
    let answer = object(json!({
        "email": nullish(usage.get("email")),
        "plan": nullish(usage.get("plan_type")),
        "status": if found { "ok" } else { "unavailable" },
        "statusDetail": if found { Value::Null } else { json!("No quota data returned for this plan.") },
        "windows": windows,
        "creditsBalance": if balance.is_finite() { js_number(balance) } else { Value::Null },
    }));
    (answer, false)
}

/// `windowLabel`.
fn codex_label(seconds: Option<&Value>) -> String {
    let Some(seconds) = seconds else {
        return "Limit".into();
    };
    let hours = js_round(to_number(seconds) / 3600.0);
    if hours <= 5.0 {
        format!("Session ({}h)", js::number_to_string(hours))
    } else if hours == 168.0 {
        "Weekly".into()
    } else if hours % 24.0 == 0.0 {
        format!("{}d", js::number_to_string(hours / 24.0))
    } else {
        format!("{}h", js::number_to_string(hours))
    }
}

/// `mapWindows` (codex.ts).
fn codex_windows(usage: &Value, now: f64) -> Result<Vec<Value>, String> {
    if usage.is_null() {
        return Err(null_read("rate_limit"));
    }
    let to_window = |id: &str, prefix: Option<&str>, source: &Value| {
        if !truthy(Some(source)) {
            return None;
        }
        let used = source.get("used_percent")?.as_f64()?;
        let label = codex_label(source.get("limit_window_seconds"));
        let label = prefix.map_or_else(|| label.clone(), |p| format!("{label} · {p}"));
        let resets = match (
            source.get("reset_at").and_then(Value::as_f64),
            source.get("reset_after_seconds").and_then(Value::as_f64),
        ) {
            (Some(at), _) => date(at * 1000.0),
            (None, Some(after)) => date(now + after * 1000.0),
            (None, None) => Value::Null,
        };
        Some(window(id, &label, js_round(used).max(0.0), resets))
    };
    let rate = &usage["rate_limit"];
    let mut windows: Vec<Value> = [
        to_window("primary", None, &rate["primary_window"]),
        to_window("secondary", None, &rate["secondary_window"]),
    ]
    .into_iter()
    .flatten()
    .collect();
    let extras = match usage.get("additional_rate_limits") {
        None | Some(Value::Null) => &[][..],
        Some(Value::Array(extras)) => extras.as_slice(),
        // shortcut: V8 names the value it cannot call; this message is close, not equal.
        Some(_) => {
            return Err("(usage.additional_rate_limits ?? []).entries is not a function".into());
        }
    };
    for (index, extra) in extras.iter().enumerate() {
        if extra.is_null() {
            return Err(null_read("limit_name"));
        }
        let (name, named) = match extra.get("limit_name") {
            None | Some(Value::Null) => (format!("limit_{index}"), true),
            Some(name) => (js_string(name), truthy(Some(name))),
        };
        let source = &extra["rate_limit"]["primary_window"];
        if let Some(w) = to_window(
            &format!("additional:{name}"),
            named.then_some(name.as_str()),
            source,
        ) {
            windows.push(w);
        }
    }
    Ok(windows)
}

// ---------------------------------------------------------------------------------------------
// Grok
// ---------------------------------------------------------------------------------------------

/// `fetchGrokAccounts` up to the call.
fn grok_plans(sources: &Sources, now: f64) -> Result<Vec<Plan>, Unsupported> {
    let auth_path = join(&[&sources.home, ".grok", "auth.json"]);
    let Some(Value::Object(parsed)) = read_json(&auth_path) else {
        return Ok(Vec::new());
    };
    let parsed = js::property_order(parsed);
    let Some(credential) = parsed.values().find(|entry| truthy(entry.get("key"))) else {
        return Ok(Vec::new());
    };
    let key = credential["key"].as_str().ok_or(Unsupported)?.to_owned();
    let base = object(json!({
        "agent": "grok",
        "credentialKind": "subscription",
        "accountKey": auth_path,
        "sourceLabel": "~/.grok",
        "email": nullish(credential.get("email")),
        "plan": nullish(credential.get("subscription_tier")),
        "creditsBalance": null,
        "extraUsage": null,
        "selection": null,
        "isDefault": false,
        "fetchedAt": date(now_ms()),
    }));
    let expires_at = expiry_ms(credential.get("expires_at"))?;
    if expires_at.is_finite() && expires_at <= now {
        let rest = object(
            json!({ "status": "token_expired", "statusDetail": GROK_EXPIRED, "windows": [] }),
        );
        return Ok(vec![Plan::Ready(spread(base, &rest), Value::Null)]);
    }
    Ok(vec![Plan::Grok { base, key }])
}

async fn grok_quota(client: &reqwest::Client, env: &Env, key: &str) -> Account {
    let failed = |detail: String| {
        object(json!({ "status": "unavailable", "statusDetail": detail, "windows": [] }))
    };
    let request = client
        .post(format!(
            "{}/grok_api_v2.GrokBuildBilling/GetGrokCreditsConfig",
            env.grok_api_url
        ))
        .header(AUTHORIZATION, bearer(key))
        .header("origin", "https://grok.com")
        .header("referer", "https://grok.com/?_s=usage")
        .header("accept", "*/*")
        .header(CONTENT_TYPE, "application/grpc-web+proto")
        .header("x-grpc-web", "1")
        .header("x-user-agent", "connect-es/2.1.1")
        .body(vec![0u8; 5]);
    let response = match send(request).await {
        Ok(response) => response,
        Err(message) => return failed(message),
    };
    let status = response.status().as_u16();
    if status == 401 || status == 403 {
        return object(
            json!({ "status": "token_expired", "statusDetail": GROK_EXPIRED, "windows": [] }),
        );
    }
    if !ok(status) {
        return failed(format!("Usage endpoint returned {status}."));
    }
    let bytes = match response.bytes().await {
        Ok(bytes) => bytes,
        Err(error) => return failed(fetch_error(&error)),
    };
    let Some((used, resets)) = grok_payload(&bytes, now_ms()) else {
        return failed("No weekly quota data returned.".into());
    };
    let windows = vec![window("weekly", "Weekly", used, resets)];
    object(json!({ "status": "ok", "statusDetail": null, "windows": windows }))
}

#[derive(Default)]
struct ProtoScan {
    /// `(path, value, order)`.
    fixed32: Vec<(Vec<f64>, f64, usize)>,
    varints: Vec<(Vec<f64>, f64)>,
    order: usize,
}

/// `readVarint`, in doubles as JavaScript adds them.
fn read_varint(bytes: &[u8], cursor: &mut usize) -> Option<f64> {
    let (mut value, mut shift) = (0f64, 0i32);
    while *cursor < bytes.len() && shift < 53 {
        let byte = bytes[*cursor];
        *cursor += 1;
        value += f64::from(byte & 0x7f) * 2f64.powi(shift);
        if byte & 0x80 == 0 {
            return Some(value);
        }
        shift += 7;
    }
    None
}

/// `scanProto`: every fixed32 float and varint, four messages deep.
fn scan_proto(bytes: &[u8], depth: usize, path: &[f64], start_order: usize) -> ProtoScan {
    let mut scan = ProtoScan {
        order: start_order,
        ..ProtoScan::default()
    };
    let mut cursor = 0usize;
    while cursor < bytes.len() {
        let start = cursor;
        let Some(key) = read_varint(bytes, &mut cursor).filter(|k| *k != 0.0) else {
            cursor = start + 1;
            continue;
        };
        let mut field_path = path.to_vec();
        field_path.push((key / 8.0).floor());
        match key as u64 & 7 {
            0 => match read_varint(bytes, &mut cursor) {
                Some(value) => scan.varints.push((field_path, value)),
                None => cursor = start + 1,
            },
            1 => {
                if cursor + 8 > bytes.len() {
                    break;
                }
                cursor += 8;
            }
            2 => {
                let length = read_varint(bytes, &mut cursor);
                let Some(length) = length.filter(|l| cursor as f64 + l <= bytes.len() as f64)
                else {
                    cursor = start + 1;
                    continue;
                };
                let end = cursor + length as usize;
                if depth < 4 {
                    let nested =
                        scan_proto(&bytes[cursor..end], depth + 1, &field_path, scan.order);
                    scan.fixed32.extend(nested.fixed32);
                    scan.varints.extend(nested.varints);
                    scan.order = nested.order;
                }
                cursor = end;
            }
            5 => {
                let Some(four) = bytes.get(cursor..cursor + 4) else {
                    break;
                };
                let value = f32::from_le_bytes([four[0], four[1], four[2], four[3]]);
                scan.fixed32
                    .push((field_path, f64::from(value), scan.order));
                scan.order += 1;
                cursor += 4;
            }
            _ => cursor = start + 1,
        }
    }
    scan
}

/// `dataFrames`: the gRPC-web data frames, or none when the framing does not hold.
fn data_frames(bytes: &[u8]) -> Vec<&[u8]> {
    let mut frames = Vec::new();
    let mut index = 0usize;
    while index + 5 <= bytes.len() {
        let flags = bytes[index];
        let length = i32::from_be_bytes([
            bytes[index + 1],
            bytes[index + 2],
            bytes[index + 3],
            bytes[index + 4],
        ]);
        let start = index + 5;
        let Ok(length) = usize::try_from(length) else {
            return Vec::new();
        };
        let end = start + length;
        if end > bytes.len() {
            return Vec::new();
        }
        if flags & 0x80 == 0 {
            frames.push(&bytes[start..end]);
        }
        index = end;
    }
    frames
}

/// `parseGrokQuotaPayload`: `(usedPercent, resetsAt)`.
fn grok_payload(bytes: &[u8], now: f64) -> Option<(f64, Value)> {
    let frames = data_frames(bytes);
    let payloads = if frames.is_empty() {
        vec![bytes]
    } else {
        frames
    };
    let mut combined = ProtoScan::default();
    for payload in payloads {
        let scan = scan_proto(payload, 0, &[], 0);
        combined.fixed32.extend(scan.fixed32);
        combined.varints.extend(scan.varints);
    }
    let mut percents: Vec<_> = combined
        .fixed32
        .iter()
        .filter(|(path, value, _)| {
            path.last() == Some(&1.0) && value.is_finite() && (0.0..=100.0).contains(value)
        })
        .collect();
    percents.sort_by(|a, b| a.0.len().cmp(&b.0.len()).then(a.2.cmp(&b.2)));
    let resets: Vec<_> = combined
        .varints
        .iter()
        .filter(|(_, v)| (1_700_000_000.0..=2_100_000_000.0).contains(v) && v * 1000.0 > now)
        .collect();
    let joined = |path: &[f64]| {
        path.iter()
            .map(|p| js::number_to_string(*p))
            .collect::<Vec<_>>()
            .join(".")
    };
    let reset = resets
        .iter()
        .find(|(path, _)| joined(path) == "1.5.1")
        .or(resets.first())
        .map_or(Value::Null, |(_, v)| date(v * 1000.0));
    let percent = percents.first()?.1;
    Some((percent.clamp(0.0, 100.0), reset))
}

// ---------------------------------------------------------------------------------------------
// Antigravity
// ---------------------------------------------------------------------------------------------

/// `AgyQuotaReading`: the windows with their dates as accounts hold them.
#[derive(Debug, Clone, PartialEq)]
struct Reading {
    windows: Vec<Value>,
    fetched_at: f64,
    account: Option<String>,
}

/// `agyAccountId`: the email, else a short fingerprint of the refresh token.
fn agy_account_id(auth: &Value) -> Result<Option<String>, Unsupported> {
    if let Some(email) = auth.get("email").filter(|e| truthy(Some(e))) {
        return Ok(Some(format!("email:{}", js_string(email))));
    }
    let refresh = &auth["token"]["refresh_token"];
    if !truthy(Some(refresh)) {
        return Ok(None);
    }
    // Hashing a refresh token that is not a string throws in the original.
    let refresh = refresh.as_str().ok_or(Unsupported)?;
    Ok(Some(format!("refresh:{}", &sha256_hex(refresh)[..16])))
}

/// `fetchAgyAccounts` up to the calls: the login `agy` keeps in the Keychain.
async fn agy_plans(sources: &Sources, now: f64) -> Result<Vec<Plan>, Unsupported> {
    if !cfg!(target_os = "macos") {
        return Ok(Vec::new());
    }
    let args = [
        "find-generic-password",
        "-s",
        "gemini",
        "-a",
        "antigravity",
        "-w",
    ];
    let Some(out) = security(&sources.env.security, &args, Some(SECURITY_TIMEOUT)).await else {
        return Ok(Vec::new());
    };
    let trimmed = js::trim(&out);
    let text = match trimmed.strip_prefix("go-keyring-base64:") {
        Some(encoded) => String::from_utf8_lossy(&base64url_lenient(encoded)).into_owned(),
        None => trimmed.to_owned(),
    };
    let Ok(auth) = serde_json::from_str::<Value>(&text) else {
        return Ok(Vec::new());
    };
    let token = &auth["token"];
    let access = token.get("access_token");
    if !truthy(access) {
        return Ok(Vec::new());
    }
    let access = access
        .and_then(Value::as_str)
        .ok_or(Unsupported)?
        .to_owned();
    let account = agy_account_id(&auth)?;
    let renewable = truthy(token.get("refresh_token"));
    let expiry = expiry_ms(token.get("expiry"))?;
    let fetched_at = now_ms();
    let base = object(json!({
        "agent": "agy",
        "credentialKind": "subscription",
        "accountKey": "keychain:gemini:antigravity",
        "sourceLabel": "Keychain",
        "email": nullish(auth.get("email")),
        "plan": null,
        "creditsBalance": null,
        "extraUsage": null,
        "selection": null,
        "isDefault": false,
        "fetchedAt": date(fetched_at),
    }));
    if !expiry.is_finite() || expiry > now {
        return Ok(vec![Plan::Agy {
            base,
            token: access,
            renewable,
            account,
            fetched_at,
        }]);
    }
    Ok(vec![Plan::AgyLapsed {
        base,
        stale: renewable,
        account,
    }])
}

impl Cache {
    /// `lapsedAccount`: a stale login shows its last reading, with windows that have reset since
    /// at zero.
    fn agy_lapsed(
        &self,
        sources: &Sources,
        base: Account,
        stale: bool,
        account: Option<&str>,
    ) -> Account {
        let mut last_good = self.last_good.lock().unwrap_or_else(|e| e.into_inner());
        if stale && last_good.is_none() {
            *last_good = load_last_agy_quota(&sources.agy_file);
        }
        let reading = last_good
            .as_ref()
            .filter(|r| stale && account.is_some() && r.account.as_deref() == account);
        let (status, detail) = if stale {
            ("token_stale", AGY_STALE)
        } else {
            ("token_expired", AGY_EXPIRED)
        };
        let mut rest = status_map(status, json!(detail));
        let windows = reading.map_or_else(Vec::new, |r| stale_windows(&r.windows, now_ms()));
        rest.insert("windows".into(), Value::Array(windows));
        if let Some(reading) = reading {
            rest.insert("fetchedAt".into(), date(reading.fetched_at));
        }
        spread(base, &rest)
    }

    /// The live login's quota from Google's two hosts, the daily one first.
    async fn agy_quota(
        &self,
        sources: &Sources,
        base: Account,
        token: &str,
        renewable: bool,
        account: Option<String>,
        fetched_at: f64,
    ) -> Account {
        let failed = |base: Account, detail: String| {
            let mut rest = status_map("unavailable", json!(detail));
            rest.insert("windows".into(), json!([]));
            spread(base, &rest)
        };
        let mut last_status = 0u16;
        for url in &sources.env.agy_api_urls {
            let request = self
                .client
                .post(format!("{url}/v1internal:retrieveUserQuotaSummary"))
                .header(AUTHORIZATION, bearer(token))
                .header(CONTENT_TYPE, "application/json")
                .header("user-agent", "antigravity")
                .body("{}");
            let response = match send(request).await {
                Ok(response) => response,
                Err(message) => return failed(base, message),
            };
            last_status = response.status().as_u16();
            if last_status == 401 || last_status == 403 {
                return self.agy_lapsed(sources, base, renewable, account.as_deref());
            }
            if !ok(last_status) {
                continue;
            }
            let body = match json_body(response).await {
                Ok(body) => body,
                Err(message) => return failed(base, message),
            };
            let windows = agy_windows(&body);
            if !windows.is_empty() {
                let reading = Reading {
                    windows: windows.clone(),
                    fetched_at,
                    account,
                };
                *self.last_good.lock().unwrap_or_else(|e| e.into_inner()) = Some(reading);
                self.persist_last_good(&sources.agy_file).await;
                let mut rest = status_map("ok", Value::Null);
                rest.insert("windows".into(), Value::Array(windows));
                return spread(base, &rest);
            }
        }
        let status = if last_status == 0 {
            "no data".to_owned()
        } else {
            last_status.to_string()
        };
        failed(base, format!("Usage endpoint returned {status}."))
    }

    /// `persistLastGood`: the newest reading, one save at a time; a failed save is dropped.
    async fn persist_last_good(&self, file: &str) {
        let _turn = self.saving.lock().await;
        let reading = self
            .last_good
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(reading) = reading {
            let file = file.to_owned();
            let _ = tokio::task::spawn_blocking(move || save_last_agy_quota(&file, &reading)).await;
        }
    }
}

/// `mapAgyQuotaWindows`: the four known buckets, in their own order.
fn agy_windows(value: &Value) -> Vec<Value> {
    let Some(Value::Array(groups)) = value.as_object().and_then(|v| v.get("groups")) else {
        return Vec::new();
    };
    let mut found: HashMap<&str, Value> = HashMap::new();
    for group in groups {
        let Some(Value::Array(buckets)) = group.as_object().and_then(|g| g.get("buckets")) else {
            continue;
        };
        for bucket in buckets {
            let Some((id, label)) = bucket
                .get("bucketId")
                .and_then(Value::as_str)
                .and_then(|id| AGY_BUCKETS.iter().find(|(b, _)| *b == id))
            else {
                continue;
            };
            let Some(remaining) = bucket.get("remainingFraction").and_then(Value::as_f64) else {
                continue;
            };
            let reset = bucket
                .get("resetTime")
                .and_then(Value::as_str)
                .and_then(js::parse_iso)
                .map_or(Value::Null, |ms| date(ms as f64));
            let used = js_round((1.0 - remaining.clamp(0.0, 1.0)) * 100.0);
            found.insert(id, window(id, label, used, reset));
        }
    }
    AGY_BUCKETS
        .iter()
        .filter_map(|(id, _)| found.remove(id))
        .collect()
}

/// `staleAgyWindows`.
fn stale_windows(windows: &[Value], now: f64) -> Vec<Value> {
    windows
        .iter()
        .map(|w| {
            let mut w = w.clone();
            if w["resetsAt"].as_i64().is_some_and(|ms| ms as f64 <= now) {
                w["usedPercent"] = json!(0);
            }
            w
        })
        .collect()
}

/// `saveLastAgyQuota`: through a temporary file, so a reader never sees half of it.
fn save_last_agy_quota(file: &str, reading: &Reading) -> std::io::Result<()> {
    std::fs::create_dir_all(node_path::dirname(file))?;
    let uuid = js::random_uuid().ok_or_else(|| std::io::Error::other("no random source"))?;
    let temp = format!("{file}.{uuid}.tmp");
    let windows: Vec<Value> = reading
        .windows
        .iter()
        .map(|w| {
            let mut w = w.clone();
            w["resetsAt"] = iso(&w["resetsAt"]).unwrap_or(Value::Null);
            w
        })
        .collect();
    let text = json!({
        "windows": windows,
        "fetchedAt": iso(&date(reading.fetched_at)),
        "account": reading.account,
    })
    .to_string();
    let written = std::fs::write(&temp, text).and_then(|()| std::fs::rename(&temp, file));
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

/// `loadLastAgyQuota`: `None` for a file that is missing or not in the saved shape.
fn load_last_agy_quota(file: &str) -> Option<Reading> {
    let raw = read_json(file)?;
    let fetched_at = js::parse_iso(&js_string(raw.get("fetchedAt").unwrap_or(&Value::Null)))?;
    let Some(Value::Array(items)) = raw.get("windows") else {
        return None;
    };
    let mut windows = Vec::new();
    for item in items {
        let (Some(id), Some(label), Some(used)) = (
            item.get("id").and_then(Value::as_str),
            item.get("label").and_then(Value::as_str),
            item.get("usedPercent").and_then(Value::as_f64),
        ) else {
            return None;
        };
        let resets = item
            .get("resetsAt")
            .and_then(Value::as_str)
            .and_then(js::parse_iso)
            .map_or(Value::Null, |ms| date(ms as f64));
        windows.push(window(id, label, used.clamp(0.0, 100.0), resets));
    }
    Some(Reading {
        windows,
        fetched_at: fetched_at as f64,
        account: raw
            .get("account")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

// ---------------------------------------------------------------------------------------------
// OpenCode
// ---------------------------------------------------------------------------------------------

/// `fetchOpencodeAccounts` up to the calls: the Anthropic and OpenAI logins in OpenCode's
/// `auth.json`. An API key there is never read.
fn opencode_plans(sources: &Sources, now: f64) -> Result<Vec<Plan>, Unsupported> {
    let home = sources.home.as_str();
    let data_home = sources
        .env
        .xdg_data_home
        .clone()
        .unwrap_or_else(|| join(&[home, ".local", "share"]));
    let auth_path = join(&[&data_home, "opencode", "auth.json"]);
    if !node_path::is_absolute(&auth_path) {
        return Err(Unsupported);
    }
    let Some(parsed) = read_json(&auth_path) else {
        return Ok(Vec::new());
    };
    let data_dir = tilde(&join(&[&auth_path, ".."]), home);
    let mut plans = Vec::new();
    for (provider, label, api_detail) in [
        ("anthropic", "Anthropic", ANTHROPIC_API_BILLING),
        ("openai", "OpenAI", OPENAI_API_BILLING),
    ] {
        let Some(entry) = parsed.as_object().and_then(|p| p.get(provider)) else {
            continue;
        };
        if !entry.is_object() {
            continue;
        }
        let api = entry.get("type") == Some(&json!("api"));
        let access = entry.get("access").and_then(Value::as_str);
        if !api && (entry.get("type") != Some(&json!("oauth")) || access.is_none()) {
            continue;
        }
        let base = object(json!({
            "agent": "opencode",
            "credentialKind": if api { "api_key" } else { "subscription" },
            "accountKey": format!("{auth_path}#{provider}"),
            "sourceLabel": format!("{data_dir} · {label}"),
            "email": null,
            "plan": null,
            "windows": [],
            "creditsBalance": null,
            "extraUsage": null,
            "selection": null,
            "isDefault": false,
            "fetchedAt": date(now_ms()),
        }));
        if api {
            plans.push(Plan::Ready(
                spread(base, &status_map("ok", json!(api_detail))),
                Value::Null,
            ));
            continue;
        }
        let access = access.unwrap_or_default();
        let expired = entry
            .get("expires")
            .and_then(Value::as_f64)
            .is_some_and(|at| at <= now);
        let renewable = entry
            .get("refresh")
            .and_then(Value::as_str)
            .is_some_and(|r| !r.is_empty());
        if expired || access.is_empty() {
            let rest = if expired && renewable {
                status_map("token_stale", json!(OPENCODE_STALE))
            } else {
                status_map("token_expired", json!(OPENCODE_EXPIRED))
            };
            plans.push(Plan::Ready(spread(base, &rest), Value::Null));
            continue;
        }
        let token = access.to_owned();
        plans.push(if provider == "anthropic" {
            Plan::OpencodeClaude { base, token }
        } else {
            let account_id = entry
                .get("accountId")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .map(str::to_owned);
            Plan::OpencodeCodex {
                base,
                token,
                account_id,
            }
        });
    }
    Ok(plans)
}

/// `{ ...base, ...quota, statusDetail }`: an expired token is OpenCode's to sign in again.
fn opencode_spread(base: Account, quota: &Account) -> Account {
    let mut account = spread(base, quota);
    if account.get("status") == Some(&json!("token_expired")) {
        account.insert("statusDetail".into(), json!(OPENCODE_EXPIRED));
    }
    account
}

#[cfg(test)]
mod tests;
