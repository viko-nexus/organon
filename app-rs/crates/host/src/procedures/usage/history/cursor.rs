//! Cursor's part of `collectUsageEntries` (history/cursor.ts and cursor-events.ts), phase 13
//! step 6-3d-4. cursor-agent keeps no token counts on disk, so the original asks Cursor's
//! dashboard RPC `GetFilteredUsageEvents` with the CLI's own stored login and attributes the
//! events through the local chats folder, whose first segment is md5(cwd).
//!
//! The network half ([`fetch_events`]) is async and runs before the blocking collectors; the
//! local half ([`entries`]) runs last among them, as Cursor is the original's last collector.
//! The token is only sent to that endpoint as a bearer, never logged or kept anywhere else.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use md5::{Digest, Md5};
use serde_json::{Map, Value, json};

use super::collectors::{first_defined, join, names, parse_json, read_json_file, string_or};
use super::{Entry, Unreproduced, get, num};
use crate::js;
use crate::procedures::usage::{Env, security, truthy};

const PAGE_SIZE: usize = 300;
const MAX_PAGES: u32 = 40;
const FETCH_TIMEOUT: Duration = Duration::from_secs(15);
const EVENTS_CACHE_TTL_MS: f64 = 5.0 * 60.0 * 1000.0;
const MAX_LABEL_DB_OPENS: usize = 200;
/// The most one page's body may hold here; the original reads any size.
const MAX_PAGE_BYTES: usize = 32 * 1024 * 1024;

/// `cachedEvents`: the last fetch, keyed on its cutoff.
struct Cached {
    cutoff: f64,
    fetched_at: f64,
    events: Vec<Value>,
}

static CACHED_EVENTS: Mutex<Option<Cached>> = Mutex::new(None);

/// `readAuthJsonToken` over both files, after the Keychain: `readCursorAccessToken`.
async fn access_token(env: &Env, home: &str) -> Result<Option<String>, Unreproduced> {
    if cfg!(target_os = "macos") {
        let args = [
            "find-generic-password",
            "-s",
            "cursor-access-token",
            "-a",
            "cursor-user",
            "-w",
        ];
        // `execFile` without a timeout: a Keychain prompt the owner answers later still
        // counts. The history read's own 110 s limit bounds the wait.
        if let Some(out) = security(&env.security, &args, None).await {
            let token = js::trim(&out);
            if !token.is_empty() {
                return Ok(Some(token.to_owned()));
            }
        }
    }
    let config_home = match env.xdg_config_home.as_deref() {
        Some(dir) if crate::node_path::is_absolute(dir) => dir.to_owned(),
        Some(_) => return Err(Unreproduced("a relative agent data folder")),
        None => join(&[home, ".config"]),
    };
    for path in [
        join(&[home, ".cursor", "auth.json"]),
        join(&[&config_home, "cursor", "auth.json"]),
    ] {
        let parsed = read_json_file(&path)?;
        let token = first_defined(&[
            get(parsed.as_ref(), "accessToken"),
            get(parsed.as_ref(), "access_token"),
        ]);
        match token {
            Some(Value::String(s)) if !s.is_empty() => return Ok(Some(s.clone())),
            // `Bearer ${token}` would print it the JavaScript way.
            t if truthy(t) => return Err(Unreproduced("a Cursor token that is not a string")),
            _ => {}
        }
    }
    Ok(None)
}

/// What one page read gives: its events, or `None` where the original throws (the whole
/// collector then adds nothing).
async fn fetch_page(
    url: &str,
    token: &str,
    body: String,
) -> Result<Option<(Vec<Value>, Option<f64>)>, Unreproduced> {
    static CLIENT: std::sync::LazyLock<Option<reqwest::Client>> = std::sync::LazyLock::new(|| {
        // undici's own request headers, which `fetch` sends with every call.
        let mut headers = reqwest::header::HeaderMap::new();
        for (name, value) in [
            ("accept", "*/*"),
            ("accept-language", "*"),
            ("sec-fetch-mode", "cors"),
            ("user-agent", "node"),
        ] {
            headers.insert(name, reqwest::header::HeaderValue::from_static(value));
        }
        // Node's fetch reads no proxy settings. A failed build must not fall back to a
        // default client, which would read the system proxy and send the token through it.
        reqwest::Client::builder()
            .default_headers(headers)
            .no_proxy()
            .build()
            .ok()
    });
    let Some(client) = CLIENT.as_ref() else {
        return Err(Unreproduced("an HTTP client that could not be built"));
    };
    let send = client
        .post(url)
        .bearer_auth(token)
        .header("content-type", "application/json")
        .body(body)
        .timeout(FETCH_TIMEOUT)
        .send()
        .await;
    let Ok(mut response) = send else {
        return Ok(None);
    };
    if !response.status().is_success() {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                bytes.extend_from_slice(&chunk);
                if bytes.len() > MAX_PAGE_BYTES {
                    return Err(Unreproduced("a Cursor page past 32 MiB"));
                }
            }
            Ok(None) => break,
            Err(_) => return Ok(None),
        }
    }
    let text = String::from_utf8_lossy(&bytes);
    // `res.json()` decodes UTF-8 with its byte order mark dropped.
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let Some(data) = parse_json(text)? else {
        return Ok(None);
    };
    if data.is_null() {
        return Ok(None);
    }
    let events = match get(Some(&data), "usageEventsDisplay") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(events)) => events.clone(),
        // `push(...x)`: a string spreads into characters, anything else throws.
        Some(Value::String(_)) => return Err(Unreproduced("Cursor events that are a string")),
        Some(_) => return Ok(None),
    };
    let total = match get(Some(&data), "totalUsageEventsCount") {
        None | Some(Value::Null) => None,
        Some(Value::Number(n)) => n.as_f64(),
        Some(_) => return Err(Unreproduced("a Cursor event count that is not a number")),
    };
    Ok(Some((events, total)))
}

/// `fetchUsageEvents`, `None` where it throws.
async fn fetch_usage_events(
    base: &str,
    token: &str,
    cutoff: f64,
    now: f64,
) -> Result<Option<Vec<Value>>, Unreproduced> {
    let url = format!("{base}/aiserver.v1.DashboardService/GetFilteredUsageEvents");
    let mut events: Vec<Value> = Vec::new();
    for page in 1..=MAX_PAGES {
        let body = json!({
            "teamId": 0,
            "startDate": js::number_to_string(cutoff),
            "endDate": js::number_to_string(now),
            "page": page,
            "pageSize": PAGE_SIZE,
        });
        let Some((page_events, total)) = fetch_page(&url, token, body.to_string()).await? else {
            return Ok(None);
        };
        let short = page_events.len() < PAGE_SIZE;
        events.extend(page_events);
        if short {
            break;
        }
        let total = total.unwrap_or(0.0);
        if total > 0.0 && events.len() as f64 >= total {
            break;
        }
    }
    Ok(Some(events))
}

/// The network half of `collectCursorEntries`: the events to attribute, or `None` when the CLI
/// is signed out or the read fails (the original then adds nothing). `now` is `Date.now()`.
pub(in crate::procedures::usage) async fn fetch_events(
    env: &Env,
    home: &str,
    cutoff: f64,
    now: f64,
) -> Result<Option<Vec<Value>>, Unreproduced> {
    let Some(token) = access_token(env, home).await? else {
        return Ok(None);
    };
    if let Some(cached) = CACHED_EVENTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        && cached.cutoff == cutoff
        && now - cached.fetched_at < EVENTS_CACHE_TTL_MS
    {
        return Ok(Some(cached.events.clone()));
    }
    let base = &env.cursor_api_url;
    let started = Instant::now();
    let Some(events) = fetch_usage_events(base, &token, cutoff, now).await? else {
        return Ok(None);
    };
    *CACHED_EVENTS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Cached {
        cutoff,
        fetched_at: now + started.elapsed().as_millis() as f64,
        events: events.clone(),
    });
    Ok(Some(events))
}

/// `Number(event.timestamp)`, where JavaScript's reading is reproduced.
fn timestamp(value: Option<&Value>) -> Result<f64, Unreproduced> {
    Ok(match value {
        None => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => {
            let s = js::trim(s);
            let lower = s.to_ascii_lowercase();
            if s.is_empty() {
                0.0
            } else if s
                .bytes()
                .all(|b| b.is_ascii_digit() || b".eE+-".contains(&b))
            {
                s.parse().unwrap_or(f64::NAN)
            } else if ["0x", "0o", "0b"].iter().any(|p| lower.starts_with(p)) {
                return Err(Unreproduced("a Cursor time in another base"));
            } else {
                // "Infinity" is not finite either way; anything else is NaN.
                f64::NAN
            }
        }
        Some(_) => return Err(Unreproduced("a Cursor time that is an object")),
    })
}

/// `cursorEventsToEntries`; `None` where it throws (a null event).
fn events_to_entries(events: &[Value], cutoff: f64) -> Result<Option<Vec<Entry>>, Unreproduced> {
    let mut entries = Vec::new();
    for event in events {
        if event.is_null() {
            return Ok(None);
        }
        let usage = get(Some(event), "tokenUsage");
        if !truthy(usage) {
            continue;
        }
        let timestamp_ms = timestamp(get(Some(event), "timestamp"))?;
        if !timestamp_ms.is_finite() || timestamp_ms < cutoff {
            continue;
        }
        let cents = first_defined(&[get(usage, "totalCents"), get(Some(event), "chargedCents")])
            .and_then(Value::as_f64)
            .filter(|c| c.is_finite() && *c > 0.0);
        entries.push(Entry {
            agent: "cursor",
            model: string_or(&[get(Some(event), "model")], "unknown")?,
            timestamp_ms,
            cwd: None,
            session_id: string_or(&[get(Some(event), "conversationId")], "unknown")?,
            uncached_input: num(get(usage, "inputTokens")),
            cached_input: num(get(usage, "cacheReadTokens")),
            cache_write_5m: num(get(usage, "cacheWriteTokens")),
            cache_write_1h: 0.0,
            output: num(get(usage, "outputTokens")),
            reasoning_output: 0.0,
            cost_usd: cents.map(|c| c / 100.0),
        });
    }
    Ok(Some(entries))
}

/// `readChatTitle`: the title in store.db's meta row (JSON, maybe hex-coded).
fn chat_title(db_path: &str) -> Result<Option<String>, Unreproduced> {
    let Some(conn) = super::stores::open(db_path) else {
        return Ok(None);
    };
    let raw = conn.query_row("SELECT value FROM meta LIMIT 1", [], |row| {
        Ok(match row.get_ref(0)? {
            rusqlite::types::ValueRef::Text(b) | rusqlite::types::ValueRef::Blob(b) => {
                Some(String::from_utf8_lossy(b).into_owned())
            }
            // `toString("utf-8")` on a number, or on null, throws.
            _ => None,
        })
    });
    let Ok(Some(mut raw)) = raw else {
        return Ok(None);
    };
    if !raw.is_empty() && raw.len() % 2 == 0 && raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        let bytes: Vec<u8> = raw
            .as_bytes()
            .chunks(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap_or("00"), 16))
            .collect::<Result<_, _>>()
            .unwrap_or_default();
        raw = String::from_utf8_lossy(&bytes).into_owned();
    }
    Ok(
        match parse_json(&raw)?
            .as_ref()
            .and_then(|m| get(Some(m), "name"))
        {
            Some(Value::String(name)) if !name.is_empty() => Some(name.clone()),
            _ => None,
        },
    )
}

/// The local half of `collectCursorEntries`: the events as entries, attributed to a cwd through
/// `~/.cursor/chats/<md5(cwd)>/<conversation>`, with chat titles as labels. `None` where the
/// original throws.
pub(super) fn entries(
    events: &[Value],
    cutoff: f64,
    home: &str,
    cwd_candidates: &[String],
    labels: &mut Map<String, Value>,
) -> Result<Vec<Entry>, Unreproduced> {
    let Some(mut entries) = events_to_entries(events, cutoff)? else {
        return Ok(Vec::new());
    };
    if entries.is_empty() {
        return Ok(entries);
    }
    // `indexChatsDir`: later folders win a conversation id seen twice.
    let chats = join(&[home, ".cursor", "chats"]);
    let mut by_conversation: Map<String, Value> = Map::new();
    for hash in names(&chats, true)?.unwrap_or_default() {
        for conversation in names(&join(&[&chats, &hash]), true)?.unwrap_or_default() {
            by_conversation.insert(conversation, Value::String(hash.clone()));
        }
    }
    let mut cwd_by_hash: Map<String, Value> = Map::new();
    for cwd in cwd_candidates {
        let hash: String = Md5::digest(cwd.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        cwd_by_hash.insert(hash, Value::String(cwd.clone()));
    }
    let mut opens = 0;
    let mut labeled: Vec<String> = Vec::new();
    for entry in &mut entries {
        let hash = by_conversation
            .get(&entry.session_id)
            .and_then(Value::as_str);
        if let Some(hash) = hash {
            entry.cwd = cwd_by_hash
                .get(hash)
                .and_then(Value::as_str)
                .map(str::to_owned);
        }
        if !labels.contains_key(&entry.session_id)
            && !labeled.contains(&entry.session_id)
            && opens < MAX_LABEL_DB_OPENS
        {
            labeled.push(entry.session_id.clone());
            if let Some(hash) = hash {
                opens += 1;
                let db = join(&[&chats, hash, &entry.session_id, "store.db"]);
                if let Some(title) = chat_title(&db)? {
                    labels.insert(entry.session_id.clone(), Value::String(title));
                }
            }
        }
    }
    Ok(entries)
}

#[cfg(test)]
pub(super) fn clear_cache() {
    *CACHED_EVENTS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::{Arc, Mutex};

    use axum::extract::State;
    use axum::http::{HeaderMap, Method, StatusCode, Uri};
    use serde_json::{Map, Value, json};

    use super::super::{Collected, tests::output};
    use super::*;

    #[derive(Default)]
    struct Fake {
        pages: Vec<Value>,
        requests: Vec<Value>,
    }

    async fn answer(
        State(fake): State<Arc<Mutex<Fake>>>,
        method: Method,
        uri: Uri,
        headers: HeaderMap,
        body: String,
    ) -> (StatusCode, [(&'static str, &'static str); 1], String) {
        let mut fake = fake.lock().unwrap();
        let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
        let request = json!({
            "method": method.as_str(),
            "path": uri.path(),
            "authorization": header("authorization"),
            "contentType": header("content-type"),
            "body": body,
        });
        fake.requests.push(request);
        let page = if fake.pages.is_empty() {
            json!({"status": 599, "body": "unexpected"})
        } else {
            fake.pages.remove(0)
        };
        let status = StatusCode::from_u16(page["status"].as_u64().unwrap() as u16).unwrap();
        let body = page["body"].as_str().unwrap().to_owned();
        (status, [("content-type", "application/json")], body)
    }

    /// `tests/usage_history_cursor.json`: what the original `collectCursorEntries` read, sent and
    /// added under Node 22 for each case, against a fake Cursor API on 127.0.0.1 and a fake
    /// `security` first on `PATH`, on scratch homes with the clock pinned. Here the same fakes
    /// answer (`ORGANON_CURSOR_API_URL`, `ORGANON_SECURITY_BIN`), in the same order, so the
    /// cached case reads the first case's events.
    #[tokio::test]
    #[cfg_attr(not(target_os = "macos"), ignore = "the Keychain read is macOS-only")]
    async fn cursor_matches_the_original_on_the_shared_fixture() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../../tests/usage_history_cursor.json"))
                .unwrap();
        let fake = Arc::new(Mutex::new(Fake::default()));
        let app = axum::Router::new()
            .fallback(answer)
            .with_state(fake.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        clear_cache();
        for case in fixture["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path().join("home");
            std::fs::create_dir_all(&home).unwrap();
            let home_str = home.to_str().unwrap().to_owned();
            let keychain = home.join(".fake-keychain");
            if let Some(token) = case["keychain"].as_str() {
                std::fs::write(&keychain, token).unwrap();
            }
            let script = dir.path().join("security");
            std::fs::write(
                &script,
                format!(
                    "#!/bin/sh\necho \"$@\" >> '{home_str}/.security-args'\n[ -f '{k}' ] || exit 44\ncat '{k}'\n",
                    k = keychain.display()
                ),
            )
            .unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            for (rel, text) in case["files"].as_object().unwrap() {
                let path = home.join(rel);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, text.as_str().unwrap()).unwrap();
            }
            for (rel, sql) in case["chats"].as_object().unwrap() {
                let chat = home.join(".cursor/chats").join(rel);
                std::fs::create_dir_all(&chat).unwrap();
                if let Some(sql) = sql.as_str() {
                    rusqlite::Connection::open(chat.join("store.db"))
                        .unwrap()
                        .execute_batch(sql)
                        .unwrap();
                }
            }
            let mut vars: Map<String, Value> = case["env"].as_object().unwrap().clone();
            vars.insert(
                "ORGANON_SECURITY_BIN".into(),
                json!(script.to_str().unwrap()),
            );
            vars.insert("ORGANON_CURSOR_API_URL".into(), json!(url));
            let env = Env::from_env(&|key: &str| {
                vars.get(key)
                    .and_then(Value::as_str)
                    .map(|v| v.replace("$HOME", &home_str))
            });
            {
                let mut fake = fake.lock().unwrap();
                fake.pages = case["pages"].as_array().unwrap().clone();
                fake.requests.clear();
            }
            let cutoff = case["cutoffMs"].as_f64().unwrap();
            let mut labels: Map<String, Value> = case["seedLabels"].as_object().unwrap().clone();
            let candidates: Vec<String> = case["cwdCandidates"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c.as_str().unwrap().to_owned())
                .collect();
            let events = fetch_events(&env, &home_str, cutoff, case["now"].as_f64().unwrap())
                .await
                .unwrap();
            let got = match events {
                Some(events) => {
                    entries(&events, cutoff, &home_str, &candidates, &mut labels).unwrap()
                }
                None => Vec::new(),
            };
            let got = output(&Collected {
                entries: got,
                session_labels: labels,
                ..Collected::default()
            });
            let want = &case["expected"];
            let fake = fake.lock().unwrap();
            let security_args = std::fs::read_to_string(home.join(".security-args")).ok();
            assert_eq!(got["entries"], want["entries"], "{name}: entries");
            assert_eq!(
                serde_json::to_string(&got["sessionLabels"]).unwrap(),
                serde_json::to_string(&want["sessionLabels"]).unwrap(),
                "{name}: labels"
            );
            assert_eq!(
                Value::Array(fake.requests.clone()),
                want["requests"],
                "{name}: requests"
            );
            assert_eq!(
                json!(security_args),
                want["securityArgs"],
                "{name}: security"
            );
            assert_eq!(
                json!(fake.pages.len()),
                want["pagesLeft"],
                "{name}: pages left"
            );
        }
    }

    #[test]
    fn javascript_numbers_from_cursor_times_are_read_or_handed_back() {
        let t = |v: Value| timestamp(Some(&v));
        assert_eq!(t(json!(" 1799913600000 ")).unwrap(), 1_799_913_600_000.0);
        assert_eq!(t(json!("1.5e3")).unwrap(), 1500.0);
        assert_eq!(t(json!("")).unwrap(), 0.0);
        assert_eq!(t(json!(true)).unwrap(), 1.0);
        assert_eq!(t(json!(false)).unwrap(), 0.0);
        assert!(!t(json!("Infinity")).unwrap().is_finite());
        assert!(t(json!("12abc")).unwrap().is_nan());
        assert!(timestamp(None).unwrap().is_nan());
        assert!(t(json!("0x10")).is_err());
        assert!(t(json!([1])).is_err());
    }

    #[tokio::test]
    async fn a_login_file_token_that_is_not_a_string_goes_to_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().to_str().unwrap();
        std::fs::create_dir_all(dir.path().join(".cursor")).unwrap();
        std::fs::write(
            dir.path().join(".cursor/auth.json"),
            r#"{"accessToken": 5}"#,
        )
        .unwrap();
        // A security that finds nothing, so no test reads the real Keychain.
        let env = Env::from_env(&|key: &str| {
            (key == "ORGANON_SECURITY_BIN").then(|| "/usr/bin/false".into())
        });
        assert!(matches!(
            access_token(&env, home).await,
            Err(Unreproduced("a Cursor token that is not a string"))
        ));
        let relative = Env::from_env(&|key: &str| match key {
            "ORGANON_SECURITY_BIN" => Some("/usr/bin/false".into()),
            "XDG_CONFIG_HOME" => Some("cfg".into()),
            _ => None,
        });
        std::fs::remove_file(dir.path().join(".cursor/auth.json")).unwrap();
        assert!(matches!(
            access_token(&relative, home).await,
            Err(Unreproduced("a relative agent data folder"))
        ));
    }
}
