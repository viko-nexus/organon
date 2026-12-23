//! The readers against a fake provider on 127.0.0.1, a scratch home and a fake `security`:
//! no test reaches a real provider, the real Keychain or the real home.

use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::IntoResponse;
use serde_json::{Value, json};

use super::*;

const FIXTURE: &str = include_str!("../../../../tests/usage_quota.json");

/// What the fake provider was asked: `(method path token, headers)`.
type Hits = Arc<Mutex<Vec<(String, HeaderMap)>>>;

struct Fake {
    url: String,
    hits: Hits,
}

impl Fake {
    async fn start(routes: Vec<Value>) -> Self {
        let hits = Hits::default();
        let state = (Arc::new(routes), hits.clone());
        let app = axum::Router::new().fallback(answer).with_state(state);
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self { url, hits }
    }

    fn count(&self, route: &str) -> usize {
        self.hits
            .lock()
            .unwrap()
            .iter()
            .filter(|(r, _)| r == route)
            .count()
    }

    fn headers(&self, route: &str) -> HeaderMap {
        let hits = self.hits.lock().unwrap();
        hits.iter().find(|(r, _)| r == route).unwrap().1.clone()
    }
}

async fn answer(
    State((routes, hits)): State<(Arc<Vec<Value>>, Hits)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
) -> axum::response::Response {
    let token = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or_default()
        .to_owned();
    let key = format!("{method} {} {token}", uri.path());
    hits.lock().unwrap().push((key, headers));
    let Some(route) = routes.iter().find(|r| {
        r["method"] == json!(method.as_str())
            && r["path"] == json!(uri.path())
            && r["token"] == json!(token)
    }) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let status = StatusCode::from_u16(route["status"].as_u64().unwrap() as u16).unwrap();
    let body = match route["hex"].as_str() {
        Some(hex) => (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect(),
        None => route["json"].to_string().into_bytes(),
    };
    (status, body).into_response()
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn hex(text: &str) -> String {
    text.bytes().map(|b| format!("{b:02x}")).collect()
}

/// A `security` that prints the secret filed under its `-s` service, and fails for any other.
fn fake_security(dir: &Path, keychain: &serde_json::Map<String, Value>) -> String {
    for (service, secret) in keychain {
        write(
            &dir.join("secrets").join(hex(service)),
            secret.as_str().unwrap(),
        );
    }
    let path = dir.join("security");
    let script = r#"#!/bin/sh
while [ $# -gt 0 ]; do [ "$1" = "-s" ] && svc="$2"; shift; done
f="$(dirname "$0")/secrets/$(printf '%s' "$svc" | od -An -tx1 | tr -d ' \n')"
[ -f "$f" ] && exec cat "$f"
exit 44
"#;
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.to_str().unwrap().to_owned()
}

/// A scratch home holding the fixture's files, and the sources that read it.
struct Scene {
    _dir: tempfile::TempDir,
    home: String,
    fake: Fake,
    sources: Sources,
    fixture: Value,
}

impl Scene {
    async fn new(extra_env: &[(&str, &str)]) -> Self {
        let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let home = root.join("home");
        for (name, content) in fixture["files"].as_object().unwrap() {
            let text = content
                .as_str()
                .map_or_else(|| content.to_string(), str::to_owned);
            write(&home.join(name), &text);
        }
        let security = fake_security(&root.join("bin"), fixture["keychain"].as_object().unwrap());
        let fake = Fake::start(fixture["routes"].as_array().unwrap().clone()).await;
        let agy = format!("{0}/daily,{0}/prod", fake.url);
        let mut vars: HashMap<String, String> = [
            ("USER", fixture["user"].as_str().unwrap()),
            ("ORGANON_SECURITY_BIN", security.as_str()),
            ("ORGANON_CLAUDE_API_URL", fake.url.as_str()),
            ("ORGANON_CODEX_API_URL", fake.url.as_str()),
            ("ORGANON_GROK_API_URL", fake.url.as_str()),
            ("ORGANON_AGY_API_URLS", agy.as_str()),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        for (k, v) in extra_env {
            vars.insert((*k).to_owned(), (*v).to_owned());
        }
        let env = Env::from_env(&|key: &str| vars.get(key).cloned());
        let home = home.to_str().unwrap().to_owned();
        let sources = Sources {
            home: home.clone(),
            env,
            claude_config_dir: vars.get("CLAUDE_CONFIG_DIR").cloned().unwrap_or_default(),
            agy_file: root
                .join("manifest/agy-quota.json")
                .to_str()
                .unwrap()
                .to_owned(),
        };
        Self {
            _dir: dir,
            home,
            fake,
            sources,
            fixture,
        }
    }

    /// The fixture's accounts for this platform, with the scratch home in place.
    fn expected(&self) -> Vec<Value> {
        let text = self.fixture["accounts"]
            .to_string()
            .replace("$HOME", &self.home);
        let accounts: Vec<Value> = serde_json::from_str(&text).unwrap();
        accounts
            .into_iter()
            .filter(|a| cfg!(target_os = "macos") || a.get("macos").is_none())
            .map(|mut a| {
                a.as_object_mut().unwrap().shift_remove("macos");
                a
            })
            .collect()
    }
}

/// The accounts as `usage.quota` sends them, with no default set and each date checked.
fn sent(accounts: &[Account], expected: &[Value]) -> Vec<Value> {
    let Some(Output::Value { json, .. }) = output(accounts, Some("-"), Some("-")) else {
        panic!("no answer");
    };
    let mut list = json.as_array().unwrap().clone();
    for (got, want) in list.iter_mut().zip(expected) {
        if want["fetchedAt"] == json!("$ANY") {
            let at = got["fetchedAt"].as_str().unwrap();
            assert!(js::parse_iso(at).is_some(), "{at}");
            got["fetchedAt"] = json!("$ANY");
        }
    }
    list
}

#[tokio::test]
async fn the_readers_answer_as_the_original_does() {
    let scene = Scene::new(&[]).await;
    let cache = Cache::new().unwrap();
    let accounts = cache.quota(&scene.sources, false).await.unwrap();
    let expected = scene.expected();
    let got = sent(&accounts, &expected);
    assert_eq!(got.len(), expected.len(), "{got:#?}");
    for (got, want) in got.iter().zip(&expected) {
        assert_eq!(got, want);
        let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        assert_eq!(keys(got), keys(want), "key order of {}", want["accountKey"]);
    }

    let fake = &scene.fake;
    let codex = fake.headers("GET /backend-api/wham/usage codex-a");
    assert_eq!(codex["chatgpt-account-id"], "acct-1");
    assert!(
        fake.headers("GET /backend-api/wham/usage codex-c")
            .get("chatgpt-account-id")
            .is_none()
    );
    assert_eq!(
        fake.headers("GET /api/oauth/usage claude-live")["anthropic-beta"],
        "oauth-2025-04-20"
    );
    let grok = fake.headers("POST /grok_api_v2.GrokBuildBilling/GetGrokCreditsConfig grok-key");
    assert_eq!(grok["content-type"], "application/grpc-web+proto");
    assert_eq!(grok["x-user-agent"], "connect-es/2.1.1");
    assert_eq!(
        fake.count("GET /api/oauth/usage claude-stale"),
        0,
        "a lapsed token is not sent"
    );
    assert_eq!(fake.count("GET /api/oauth/usage claude-keychain-old"), 0);
    // OpenCode's Anthropic login is the default login's token: read twice, as the original does.
    assert_eq!(fake.count("GET /api/oauth/usage claude-live"), 2);

    if cfg!(target_os = "macos") {
        let agy = fake.headers("POST /prod/v1internal:retrieveUserQuotaSummary agy-token");
        assert_eq!(agy["user-agent"], "antigravity");
        assert_eq!(
            fake.count("POST /daily/v1internal:retrieveUserQuotaSummary agy-token"),
            1
        );
        let saved: Value =
            serde_json::from_str(&std::fs::read_to_string(&scene.sources.agy_file).unwrap())
                .unwrap();
        assert_eq!(saved["account"], json!("email:a@example.com"));
        assert_eq!(
            saved["windows"][1]["resetsAt"],
            json!("2099-01-07T00:00:00.000Z")
        );
    }

    // Within five minutes the cache answers; a refresh reads again, except where a refusal waits.
    let before = fake.hits.lock().unwrap().len();
    cache.quota(&scene.sources, false).await.unwrap();
    assert_eq!(
        fake.hits.lock().unwrap().len(),
        before,
        "served from the cache"
    );
    let again = cache.quota(&scene.sources, true).await.unwrap();
    assert_eq!(fake.count("GET /api/oauth/usage claude-live"), 4);
    assert_eq!(
        fake.count("GET /api/oauth/usage claude-429"),
        1,
        "the refusal waits"
    );
    assert_eq!(fake.count("GET /api/oauth/profile claude-429"), 1);
    assert_eq!(fake.count("GET /backend-api/wham/usage codex-429"), 1);
    assert_eq!(sent(&again, &expected), expected);
}

#[tokio::test]
async fn a_case_the_port_does_not_model_calls_no_provider() {
    let scene = Scene::new(&[("CLAUDE_CONFIG_DIR", "relative/claude")]).await;
    let cache = Cache::new().unwrap();
    assert_eq!(
        cache.quota(&scene.sources, false).await.err(),
        Some(Unsupported)
    );
    assert!(scene.fake.hits.lock().unwrap().is_empty());
    assert!(cache.state.lock().unwrap().cached.is_none(), "not kept");
}

#[tokio::test]
async fn a_read_handed_back_keeps_the_reads_with_the_original_until_its_readings_lapse() {
    let mut scene = Scene::new(&[("CLAUDE_CONFIG_DIR", "relative/claude")]).await;
    let cache = Cache::new().unwrap();
    assert_eq!(
        cache.quota(&scene.sources, false).await.err(),
        Some(Unsupported)
    );
    scene.sources.claude_config_dir = String::new();
    let handed_back_at = || cache.state.lock().unwrap().handed_back_at.unwrap();
    let first = handed_back_at();
    assert_eq!(
        cache.quota(&scene.sources, false).await.err(),
        Some(Unsupported)
    );
    assert_eq!(
        handed_back_at(),
        first,
        "the original answers from its cache"
    );
    std::thread::sleep(Duration::from_millis(2));
    assert_eq!(
        cache.quota(&scene.sources, true).await.err(),
        Some(Unsupported)
    );
    assert!(
        handed_back_at() > first,
        "the original loads again on a refresh"
    );
    assert!(scene.fake.hits.lock().unwrap().is_empty());

    cache.state.lock().unwrap().handed_back_at = Some(now_ms() - QUOTA_CACHE_TTL_MS);
    cache.quota(&scene.sources, false).await.unwrap();
    assert!(cache.state.lock().unwrap().handed_back_at.is_none());
    assert!(
        !scene.fake.hits.lock().unwrap().is_empty(),
        "read here again"
    );

    cache.hand_back();
    assert_eq!(
        cache.quota(&scene.sources, false).await.err(),
        Some(Unsupported)
    );
}

#[tokio::test]
#[cfg_attr(
    not(target_os = "macos"),
    ignore = "the Antigravity login is read from the macOS Keychain"
)]
async fn a_lapsed_antigravity_login_is_read_again_within_the_cache() {
    let scene = Scene::new(&[]).await;
    let secrets = Path::new(&scene.sources.env.security)
        .parent()
        .unwrap()
        .join("secrets");
    let gemini = secrets.join(hex("gemini"));
    let stale = json!({"token": {"access_token": "agy-token", "refresh_token": "agy-refresh", "expiry": 1000}});
    std::fs::write(&gemini, stale.to_string()).unwrap();
    let cache = Cache::new().unwrap();
    let first = cache.quota(&scene.sources, false).await.unwrap();
    let agy = first.iter().find(|a| a["agent"] == json!("agy")).unwrap();
    assert_eq!(agy["status"], json!("token_stale"));
    assert_eq!(agy["statusDetail"], json!(AGY_STALE));
    let prod = "POST /prod/v1internal:retrieveUserQuotaSummary agy-token";
    assert_eq!(scene.fake.count(prod), 0);

    let live = json!({"token": {"access_token": "agy-token", "refresh_token": "agy-refresh"}, "email": "a@example.com"});
    std::fs::write(&gemini, live.to_string()).unwrap();
    let second = cache.quota(&scene.sources, false).await.unwrap();
    assert_eq!(scene.fake.count(prod), 1, "only Antigravity is read again");
    assert_eq!(scene.fake.count("GET /api/oauth/usage claude-live"), 2);
    let position = |list: &[Account]| list.iter().position(|a| a["agent"] == json!("agy"));
    assert_eq!(position(&second), position(&first), "in the same place");
    assert_eq!(second[position(&second).unwrap()]["status"], json!("ok"));
    // Not lapsed any more: the next read within 30 s keeps it.
    cache.quota(&scene.sources, false).await.unwrap();
    assert_eq!(scene.fake.count(prod), 1);
}

#[test]
fn a_stale_antigravity_login_shows_its_own_last_reading() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("host/agy-quota.json");
    let file = file.to_str().unwrap();
    let reading = Reading {
        windows: vec![
            window("gemini-5h", "Session — Gemini Models", 40.0, json!(1_000)),
            window(
                "gemini-weekly",
                "Weekly — Gemini Models",
                75.0,
                json!(4_070_908_800_000_i64),
            ),
        ],
        fetched_at: 1_766_000_000_000.0,
        account: Some("email:a@example.com".into()),
    };
    save_last_agy_quota(file, &reading).unwrap();
    assert_eq!(load_last_agy_quota(file), Some(reading.clone()));
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    assert_eq!(
        saved,
        json!({
            "windows": [
                {"id": "gemini-5h", "label": "Session — Gemini Models", "usedPercent": 40, "resetsAt": "1970-01-01T00:00:01.000Z"},
                {"id": "gemini-weekly", "label": "Weekly — Gemini Models", "usedPercent": 75, "resetsAt": "2099-01-01T00:00:00.000Z"},
            ],
            "fetchedAt": "2025-12-17T19:33:20.000Z",
            "account": "email:a@example.com",
        })
    );

    let sources = Sources {
        home: "/nowhere".into(),
        env: Env::default(),
        claude_config_dir: String::new(),
        agy_file: file.into(),
    };
    let base = object(json!({"agent": "agy", "fetchedAt": 5, "status": null}));
    let cache = Cache::new().unwrap();
    let account = cache.agy_lapsed(&sources, base.clone(), true, Some("email:a@example.com"));
    assert_eq!(account["fetchedAt"], json!(1_766_000_000_000_i64));
    assert_eq!(
        account["windows"][0]["usedPercent"],
        json!(0),
        "reset since"
    );
    assert_eq!(account["windows"][1]["usedPercent"], json!(75));
    let keys: Vec<_> = account.keys().cloned().collect();
    assert_eq!(
        keys,
        ["agent", "fetchedAt", "status", "statusDetail", "windows"]
    );
    let other = cache.agy_lapsed(&sources, base.clone(), true, Some("email:b@example.com"));
    assert_eq!(
        (other["windows"].clone(), other["fetchedAt"].clone()),
        (json!([]), json!(5))
    );
    let expired = cache.agy_lapsed(&sources, base, false, Some("email:a@example.com"));
    assert_eq!(expired["status"], json!("token_expired"));
    assert_eq!(expired["windows"], json!([]));

    // A file not in the saved shape is no reading.
    std::fs::write(
        file,
        r#"{"windows":[{"id":"x","label":"y"}],"fetchedAt":"2025-12-17T19:33:20Z"}"#,
    )
    .unwrap();
    assert_eq!(load_last_agy_quota(file), None);
    std::fs::write(file, r#"{"windows":[],"fetchedAt":"soon"}"#).unwrap();
    assert_eq!(load_last_agy_quota(file), None);
}

#[test]
fn a_refused_read_waits_twice_as_long_each_time() {
    let gate = Gate::default();
    let answer = object(json!({"status": "unavailable"}));
    assert_eq!(gate.waiting("t", 0.0), Err(0));
    gate.settle("t", &answer, true, 0, 0.0);
    assert_eq!(gate.waiting("t", RETRY_MS - 1.0), Ok(answer.clone()));
    assert_eq!(gate.waiting("t", RETRY_MS), Err(1));
    gate.settle("t", &answer, true, 1, RETRY_MS);
    assert_eq!(gate.waiting("t", 3.0 * RETRY_MS - 1.0), Ok(answer.clone()));
    assert_eq!(gate.waiting("t", 3.0 * RETRY_MS), Err(2));
    // An hour at most.
    gate.settle("t", &answer, true, 20, 0.0);
    assert_eq!(gate.waiting("t", RETRY_MAX_MS), Err(21));
    // A good read clears the wait; a refusal drops another key's wait an hour past its end.
    gate.settle("t", &answer, false, 21, 0.0);
    assert_eq!(gate.waiting("t", 0.0), Err(0));
    gate.settle("old", &answer, true, 0, 0.0);
    gate.settle("new", &answer, true, 0, RETRY_MS + RETRY_MAX_MS);
    assert_eq!(
        gate.waiting("old", 0.0),
        Ok(answer.clone()),
        "kept at exactly an hour"
    );
    gate.settle("new", &answer, true, 1, RETRY_MS + RETRY_MAX_MS + 1.0);
    assert_eq!(gate.waiting("old", 0.0), Err(0));
    assert!(refusal(429) && refusal(500) && refusal(503) && !refusal(404) && !refusal(401));
}

#[test]
fn grok_reads_its_quota_from_protobuf() {
    // From grok-quota.test.ts: a percent at 1.1 and a reset at 1.5.1, in one data frame.
    let framed: Vec<u8> = vec![
        0, 0, 0, 0, 15, 10, 13, 13, 0, 0, 42, 66, 42, 6, 8, 128, 164, 167, 218, 6,
    ];
    let now = 1_767_225_600_000.0;
    assert_eq!(
        grok_payload(&framed, now),
        Some((42.5, json!(1_800_000_000_000_i64)))
    );
    // The reset at 1.5.1 wins over an earlier one elsewhere; a trailer frame is skipped.
    let mut two = vec![0, 0, 0, 0, 6, 16, 128, 230, 254, 137, 7];
    two.extend_from_slice(&framed);
    two.extend_from_slice(&[0x80, 0, 0, 0, 2, 8, 1]);
    assert_eq!(
        grok_payload(&two, now),
        Some((42.5, json!(1_800_000_000_000_i64)))
    );
    // A past reset is none; no percent is no reading.
    assert_eq!(
        grok_payload(&framed, 1_900_000_000_000.0),
        Some((42.5, Value::Null))
    );
    assert_eq!(grok_payload(&[0, 0, 0, 0, 2, 8, 1], now), None);
    // A frame longer than the body is not framing: the whole body is scanned.
    assert_eq!(
        grok_payload(&[0, 0, 0, 0, 6, 13, 0, 0, 200, 65], now),
        Some((25.0, Value::Null))
    );
}

#[test]
fn codex_labels_and_windows_follow_the_original() {
    for (seconds, label) in [
        (None, "Limit"),
        (Some(json!(18_000)), "Session (5h)"),
        (Some(json!(604_800)), "Weekly"),
        (Some(json!(172_800)), "2d"),
        (Some(json!(36_000)), "10h"),
        (Some(json!(null)), "Session (0h)"),
        (Some(json!("x")), "NaNh"),
    ] {
        assert_eq!(codex_label(seconds.as_ref()), label);
    }
    let usage = json!({"rate_limit": {"primary_window": {"used_percent": 5, "reset_after_seconds": 60}},
        "additional_rate_limits": [{"limit_name": "", "rate_limit": {"primary_window": {"used_percent": 1}}}]});
    let windows = codex_windows(&usage, 1_000.0).unwrap();
    assert_eq!(windows[0]["resetsAt"], json!(61_000));
    assert_eq!(
        windows[1]["label"],
        json!("Limit"),
        "an empty name adds nothing"
    );
    assert_eq!(windows[1]["id"], json!("additional:"));
    assert_eq!(
        codex_windows(&Value::Null, 0.0),
        Err("Cannot read properties of null (reading 'rate_limit')".into())
    );
    assert_eq!(
        codex_windows(&json!({"additional_rate_limits": [null]}), 0.0),
        Err("Cannot read properties of null (reading 'limit_name')".into())
    );
}

#[test]
fn javascript_numbers_and_dates_read_as_node_reads_them() {
    for (x, round) in [
        (2.5, 3.0),
        (-2.5, -2.0),
        (0.499_999_999_999_999_94, 0.0),
        (12.4, 12.0),
    ] {
        assert_eq!(js_round(x), round, "{x}");
    }
    for (text, n) in [
        ("12.50", 12.5),
        ("  7e2xyz", 700.0),
        ("-.5", -0.5),
        ("1e", 1.0),
    ] {
        assert_eq!(parse_float(text), n, "{text}");
    }
    assert!(parse_float("abc").is_nan());
    assert_eq!(parse_float("-Infinity"), f64::NEG_INFINITY);
    for (text, n) in [
        (" 42 ", 42.0),
        ("", 0.0),
        ("1.", 1.0),
        ("+Infinity", f64::INFINITY),
    ] {
        assert_eq!(string_to_number(text), n, "{text}");
    }
    assert!(string_to_number("4 2").is_nan() && string_to_number("inf").is_nan());
    assert_eq!(
        expiry_ms(Some(&json!(1_700_000_000))),
        Ok(1_700_000_000_000.0)
    );
    assert_eq!(
        expiry_ms(Some(&json!("1700000000000"))),
        Ok(1_700_000_000_000.0)
    );
    assert_eq!(
        expiry_ms(Some(&json!("2100-01-01T00:00:00Z"))),
        Ok(4_102_444_800_000.0)
    );
    assert_eq!(expiry_ms(Some(&json!("next week"))), Err(Unsupported));
    assert_eq!(expiry_ms(Some(&json!(null))), Ok(f64::INFINITY));
    assert_eq!(expiry_ms(None), Ok(f64::INFINITY));
    assert_eq!(date(1.9), json!(1));
    assert_eq!(date(9e15), json!("Invalid Date"));
    assert_eq!(js_date(&json!(true)), 1.0);
    assert_eq!(js_string(&json!([1, null, "a"])), "1,,a");
}

#[test]
fn the_answer_marks_the_default_and_its_dates() {
    let account = |agent: &str, selection: Value| {
        object(
            json!({"agent": agent, "selection": selection, "isDefault": false, "fetchedAt": 0,
            "windows": [{"id": "w", "resetsAt": null}, {"id": "v", "resetsAt": 1_000}]}),
        )
    };
    let accounts = [
        account("claude", Value::Null),
        account("claude", json!("/p")),
        account("codex", json!("/c")),
        account("grok", Value::Null),
    ];
    let Some(Output::Value { json, meta }) = output(&accounts, None, Some("/c")) else {
        panic!("no answer");
    };
    let defaults: Vec<_> = json
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["isDefault"].clone())
        .collect();
    assert_eq!(
        defaults,
        [json!(true), json!(false), json!(true), json!(false)]
    );
    assert_eq!(json[0]["fetchedAt"], json!("1970-01-01T00:00:00.000Z"));
    assert_eq!(
        json[0]["windows"][1]["resetsAt"],
        json!("1970-01-01T00:00:01.000Z")
    );
    assert_eq!(meta.get("0.windows.1.resetsAt"), Some(&json!(["Date"])));
    assert!(!meta.contains_key("0.windows.0.resetsAt"));
    assert_eq!(meta.len(), 8);
    let mut invalid = account("grok", Value::Null);
    invalid["fetchedAt"] = json!("Invalid Date");
    assert!(
        output(&[invalid], None, None).is_none(),
        "superjson cannot write it either"
    );
}

#[test]
fn one_agent_is_swapped_in_its_place() {
    let a = |agent: &str, n: u8| object(json!({"agent": agent, "n": n}));
    let ns = |list: Vec<Account>| list.iter().map(|x| x["n"].clone()).collect::<Vec<_>>();
    let accounts = [a("claude", 1), a("agy", 2), a("agy", 3), a("grok", 4)];
    assert_eq!(
        ns(replace_agent_accounts(&accounts, "agy", vec![a("agy", 9)])),
        [json!(1), json!(9), json!(4)]
    );
    assert_eq!(
        ns(replace_agent_accounts(
            &accounts[..1],
            "agy",
            vec![a("agy", 9)]
        )),
        [json!(1), json!(9)]
    );
    assert!(has_lapsed_agy(&[object(
        json!({"agent": "agy", "status": "token_expired"})
    )]));
    assert!(!has_lapsed_agy(&[object(
        json!({"agent": "claude", "status": "token_stale"})
    )]));
}

#[tokio::test]
async fn the_sources_come_from_the_host_and_a_removal_forgets_the_cache() {
    let ctx = |vars: &[(&str, &str)]| {
        let vars: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        Ctx::from_env(|key| vars.get(key).cloned())
    };
    let sources =
        Sources::from_ctx(&ctx(&[("HOME", "/h"), ("CLAUDE_CONFIG_DIR", " /a, /b ")])).unwrap();
    assert_eq!(
        sources.agy_file,
        "/h/.organon/host/standalone/agy-quota.json"
    );
    assert_eq!(sources.claude_config_dir, "/a, /b");
    let manifest =
        Sources::from_ctx(&ctx(&[("HOME", "/h"), ("HOST_MANIFEST_DIR", "/m ")])).unwrap();
    assert_eq!(manifest.agy_file, "/m/agy-quota.json");
    let relative = ctx(&[("HOME", "/h"), ("HOST_MANIFEST_DIR", "m")]);
    assert_eq!(Sources::from_ctx(&relative).err(), Some(Unsupported));
    assert_eq!(
        Sources::from_ctx(&ctx(&[])).err(),
        Some(Unsupported),
        "no home"
    );

    let scene = Scene::new(&[]).await;
    let cache = Cache::new().unwrap();
    cache.quota(&scene.sources, false).await.unwrap();
    cache.forget();
    let before = scene.fake.count("GET /api/oauth/usage claude-live");
    cache.quota(&scene.sources, false).await.unwrap();
    assert_eq!(
        scene.fake.count("GET /api/oauth/usage claude-live"),
        before + 2,
        "read again"
    );
}

#[tokio::test]
async fn usage_quota_is_answered_from_the_one_cache_when_switched_on() {
    use crate::procedures::{Answer, Caller, lookup, settle};
    use crate::trpc::Call;
    let scene = Scene::new(&[]).await;
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("host.db");
    let migrations =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../app/packages/host-service/drizzle");
    crate::migrate::migrate(&db, &migrations, None, 1).unwrap();
    let app = dir.path().join("app");
    let vars: HashMap<&str, String> = [
        ("HOME", scene.home.clone()),
        ("ORGANON_HOME_DIR", app.to_str().unwrap().to_owned()),
        ("HOST_DB_PATH", db.to_str().unwrap().to_owned()),
        ("ORGANON_NEXT_USAGE", "1".to_owned()),
    ]
    .into();
    let mut ctx = Ctx::from_env(|key| vars.get(key).cloned());
    ctx.usage = scene.sources.env.clone();
    let ask_raw = |input: Option<Value>| {
        let (ctx, procedure) = (ctx.clone(), lookup("usage.quota", &ctx).expect("Rust's"));
        let call = Call {
            path: "usage.quota".into(),
            input,
        };
        async move { settle(&procedure, ctx, call, Caller::default()).await }
    };
    let ask = |input: Option<Value>| ask_raw(input.map(|json| json!({ "json": json })));

    // No default chosen: the system logins of Claude and Codex are the defaults.
    let mut expected = scene.expected();
    for want in &mut expected {
        let system = want["selection"].is_null()
            && ["claude", "codex"].contains(&want["agent"].as_str().unwrap());
        want["isDefault"] = json!(system);
    }
    let Answer::Value(Output::Value { json, meta }) = ask(None).await else {
        panic!("not answered here");
    };
    let mut got = json.as_array().unwrap().clone();
    for (got, want) in got.iter_mut().zip(&expected) {
        if want["fetchedAt"] == json!("$ANY") {
            got["fetchedAt"] = json!("$ANY");
        }
    }
    assert_eq!(got, expected);
    assert_eq!(meta.get("0.fetchedAt"), Some(&json!(["Date"])));

    // The cache answers again, and the pools read the same cache; a refresh reads again.
    let before = scene.fake.hits.lock().unwrap().len();
    assert!(matches!(ask(Some(json!({}))).await, Answer::Value(_)));
    assert_eq!(
        super::super::quota_accounts(&ctx).await.unwrap(),
        json.as_array().unwrap().clone()
    );
    assert_eq!(
        scene.fake.hits.lock().unwrap().len(),
        before,
        "served from the cache"
    );
    assert!(matches!(
        ask(Some(json!({ "forceRefresh": true }))).await,
        Answer::Value(_)
    ));
    assert_eq!(scene.fake.count("GET /api/oauth/usage claude-live"), 4);

    // `client.usage.quota.query()` as superjson 2.2.6 writes it, and an undefined key.
    for input in [
        json!({ "json": null, "meta": { "values": ["undefined"], "v": 1 } }),
        json!({ "json": { "forceRefresh": null }, "meta": { "values": { "forceRefresh": ["undefined"] }, "v": 1 } }),
    ] {
        assert!(
            matches!(ask_raw(Some(input.clone())).await, Answer::Value(_)),
            "{input}"
        );
    }
    // Input zod refuses goes to the original, as does the switch left off.
    for input in [json!({ "forceRefresh": "yes" }), Value::Null, json!([])] {
        assert!(
            matches!(ask(Some(input.clone())).await, Answer::Original),
            "{input}"
        );
    }
    let mut off = ctx.clone();
    off.next_usage = false;
    assert!(lookup("usage.quota", &off).is_none());
}
