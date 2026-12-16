//! A Claude chat whose saved configuration points it at a gateway: 9Router, or a custom provider
//! with its key in the Keychain (D-96). Node's `gatewayModelConfig`.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use reqwest::Url;
use serde_json::{Value, json};

use crate::git_env::Env;
use crate::procedures::provider_keys::{self, KEY_ENV};

const ANSWER: Duration = Duration::from_secs(3);
const KEPT: Duration = Duration::from_secs(10 * 60);
/// A gateway that did not answer is asked again after this, not on every chat start.
const KEPT_FAILURE: Duration = Duration::from_secs(30);

static CLIENT: LazyLock<Option<reqwest::Client>> = LazyLock::new(|| {
    reqwest::Client::builder()
        // Node's `fetch` reads no proxy settings.
        .no_proxy()
        // The token is for this gateway only, never for where it redirects.
        .redirect(reqwest::redirect::Policy::none())
        .timeout(ANSWER)
        .build()
        .ok()
});

type Kept = HashMap<(String, String), (Instant, Option<String>)>;
static MODELS: LazyLock<Mutex<Kept>> = LazyLock::new(Mutex::default);

/// The claude wrapper's rule: a provider key goes only to https, or to this Mac.
fn sends_key_safely(base: &str) -> bool {
    Url::parse(base).is_ok_and(|url| {
        url.scheme() == "https"
            || url.scheme() == "http" && matches!(url.host_str(), Some("localhost" | "127.0.0.1"))
    })
}

/// The models the gateway serves, as the `CLAUDE_MODEL_CONFIG` allowlist claude-agent-acp reads,
/// so the chat offers those instead of Claude's own. `None` keeps Claude's list: no gateway, a
/// configuration with its own allowlist, or a gateway that does not answer.
pub(super) async fn model_config(env: &Env) -> Option<String> {
    model_config_with(env, async |account| provider_keys::read(account).await).await
}

async fn model_config_with(
    env: &Env,
    read_key: impl AsyncFnOnce(&str) -> Option<String>,
) -> Option<String> {
    let set = |key: &str| env.get(key).filter(|value| !value.is_empty());
    let base = set("ANTHROPIC_BASE_URL")?.trim_end_matches('/');
    if base.is_empty() || set("CLAUDE_MODEL_CONFIG").is_some() {
        return None;
    }
    let token = match set(KEY_ENV) {
        Some(account) if sends_key_safely(base) => read_key(account).await,
        Some(_) => None,
        None => set("ANTHROPIC_AUTH_TOKEN")
            .or_else(|| set("ANTHROPIC_API_KEY"))
            .cloned(),
    };
    let key = (base.to_owned(), token.clone().unwrap_or_default());
    let kept = |models: &Kept| {
        let (at, config) = models.get(&key)?;
        let ttl = if config.is_some() { KEPT } else { KEPT_FAILURE };
        (at.elapsed() < ttl).then(|| config.clone())
    };
    if let Some(config) = kept(&MODELS.lock().unwrap_or_else(|held| held.into_inner())) {
        return config;
    }
    let config = ask(base, token.as_deref()).await;
    MODELS
        .lock()
        .unwrap_or_else(|held| held.into_inner())
        .insert(key, (Instant::now(), config.clone()));
    config
}

async fn ask(base: &str, token: Option<&str>) -> Option<String> {
    let mut request = CLIENT.as_ref()?.get(format!("{base}/v1/models"));
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    let answer = request.send().await.ok()?;
    if !answer.status().is_success() {
        return None;
    }
    let body: Value = serde_json::from_slice(&answer.bytes().await.ok()?).ok()?;
    let ids: Vec<&str> = body["data"]
        .as_array()?
        .iter()
        .filter_map(|model| model["id"].as_str().filter(|id| !id.is_empty()))
        .collect();
    (!ids.is_empty()).then(|| json!({"availableModels":ids}).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, Router, http::HeaderMap, response::Redirect, routing::get};
    use std::sync::Arc;

    /// A gateway that says which token each question carried.
    async fn gateway() -> (String, Arc<Mutex<Vec<String>>>) {
        let heard: Arc<Mutex<Vec<String>>> = Arc::default();
        let hears = heard.clone();
        let answer = move |headers: HeaderMap| {
            let token = headers
                .get("authorization")
                .map(|value| value.to_str().unwrap().to_owned())
                .unwrap_or_default();
            hears.lock().unwrap().push(token);
            async { Json(json!({"data":[{"id":"cc/opus"},{"id":"codex"},{"id":""},{}]})) }
        };
        let app = Router::new()
            .route("/v1/models", get(answer))
            .route(
                "/empty/v1/models",
                get(|| async { Json(json!({"data":[]})) }),
            )
            .route(
                "/moved/v1/models",
                get(|| async { Redirect::temporary("/v1/models") }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        (base, heard)
    }

    fn env(pairs: &[(&str, &str)]) -> Env {
        pairs
            .iter()
            .map(|(key, value)| ((*key).into(), (*value).into()))
            .collect()
    }

    async fn unread(_: &str) -> Option<String> {
        panic!("the Keychain was read")
    }

    #[tokio::test]
    async fn a_gateways_models_are_asked_for_once_and_become_the_allowlist() {
        let (base, heard) = gateway().await;
        let on = env(&[
            ("ANTHROPIC_BASE_URL", &format!("{base}/")),
            ("ANTHROPIC_AUTH_TOKEN", "sk-own"),
        ]);
        for _ in 0..2 {
            let config = model_config_with(&on, unread).await.unwrap();
            assert_eq!(config, r#"{"availableModels":["cc/opus","codex"]}"#);
        }
        assert_eq!(*heard.lock().unwrap(), ["Bearer sk-own"]);
    }

    #[tokio::test]
    async fn a_provider_key_goes_only_where_the_wrapper_sends_it() {
        let (base, heard) = gateway().await;
        let on = env(&[
            ("ANTHROPIC_BASE_URL", &base),
            ("ANTHROPIC_AUTH_TOKEN", "organon-keychain"),
            (KEY_ENV, "acct-1"),
        ]);
        let key = async |account: &str| Some(format!("sk-{account}"));
        assert!(model_config_with(&on, key).await.is_some());
        assert_eq!(*heard.lock().unwrap(), ["Bearer sk-acct-1"]);

        for (base, safe) in [
            ("https://custom.test", true),
            ("http://localhost:20128", true),
            ("http://remote.test", false),
            ("http://localhost.remote.test", false),
            ("http://127.0.0.1@remote.test", false),
            ("not a url", false),
        ] {
            assert_eq!(sends_key_safely(base), safe, "{base}");
        }
        // `.invalid` never resolves, so nothing is asked either.
        let off = env(&[("ANTHROPIC_BASE_URL", "http://a.invalid"), (KEY_ENV, "a")]);
        assert_eq!(model_config_with(&off, unread).await, None);
    }

    #[tokio::test]
    async fn claudes_own_list_stays_without_an_answer() {
        let (base, heard) = gateway().await;
        assert_eq!(model_config_with(&env(&[]), unread).await, None);
        for path in ["empty", "moved", "missing"] {
            let on = env(&[("ANTHROPIC_BASE_URL", &format!("{base}/{path}"))]);
            assert_eq!(model_config_with(&on, unread).await, None, "{path}");
        }
        let own = env(&[("ANTHROPIC_BASE_URL", &base), ("CLAUDE_MODEL_CONFIG", "{}")]);
        assert_eq!(model_config_with(&own, unread).await, None);
        assert!(heard.lock().unwrap().is_empty());
    }
}
