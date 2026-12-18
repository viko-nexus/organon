//! `ConditionalGh` (runtime/pull-requests/utils/conditional-gh): `gh api` GETs sent with the
//! ETag of the last answer, so an unchanged answer comes back as a 304, which costs no rate
//! limit. Other calls go to `gh` as they are.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use regex::Regex;
use serde_json::Value;

use super::gate::Failure;
use super::transport::GitHub;

const MAX_ENTRIES: usize = 512;
const MAX_BYTES: usize = 16 * 1024 * 1024;

// INFALLIBLE: constant patterns.
static STATUS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^HTTP/\S+ ([0-9]{3})\b").expect("valid pattern"));
static SEPARATOR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\r?\n\r?\n").expect("valid pattern"));
static ETAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?im)^etag:[ \t]*(.+)$").expect("valid pattern"));

struct Response {
    status: u16,
    etag: Option<String>,
    body: String,
}

fn parse_response(stdout: &str) -> Option<Response> {
    let status = STATUS.captures(stdout)?.get(1)?.as_str().parse().ok()?;
    let separator = SEPARATOR.find(stdout);
    let headers = separator.map_or(stdout, |m| &stdout[..m.start()]);
    let etag = ETAG
        .captures(headers)
        .and_then(|c| c.get(1))
        .map(|m| crate::js::trim(m.as_str()).to_owned());
    let body = separator.map_or("", |m| crate::js::trim(&stdout[m.end()..]));
    Some(Response {
        status,
        etag,
        body: body.to_owned(),
    })
}

/// `execGh`'s answer: `{}` for nothing, the JSON when it is JSON, else the trimmed text.
pub fn exec_gh_value(stdout: &str) -> Value {
    let trimmed = crate::js::trim(stdout);
    if trimmed.is_empty() {
        return Value::Object(serde_json::Map::new());
    }
    serde_json::from_str(trimmed).unwrap_or_else(|_| Value::String(trimmed.to_owned()))
}

#[derive(Clone)]
struct Entry {
    id: u64,
    etag: String,
    body: String,
    bytes: usize,
}

/// Entries in the order they were stored, oldest first.
#[derive(Default)]
struct Cache {
    entries: HashMap<String, (u64, Entry)>,
    order: BTreeMap<u64, String>,
    bytes: usize,
    next: u64,
    generation: u64,
}

impl Cache {
    fn remove(&mut self, key: &str) {
        if let Some((at, entry)) = self.entries.remove(key) {
            self.bytes -= entry.bytes;
            self.order.remove(&at);
        }
    }

    fn store(&mut self, key: &str, entry: Entry) {
        self.remove(key);
        if entry.bytes > MAX_BYTES {
            return;
        }
        self.next += 1;
        self.bytes += entry.bytes;
        self.order.insert(self.next, key.to_owned());
        self.entries.insert(key.to_owned(), (self.next, entry));
        while self.entries.len() > MAX_ENTRIES || self.bytes > MAX_BYTES {
            let Some((_, oldest)) = self.order.pop_first() else {
                break;
            };
            if let Some((_, entry)) = self.entries.remove(&oldest) {
                self.bytes -= entry.bytes;
            }
        }
    }

    fn id_of(&self, key: &str) -> Option<u64> {
        self.entries.get(key).map(|(_, e)| e.id)
    }
}

pub struct ConditionalGh {
    run: Arc<dyn GitHub>,
    cache: Mutex<Cache>,
}

impl ConditionalGh {
    pub fn new(run: Arc<dyn GitHub>) -> Self {
        Self {
            run,
            cache: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Cache> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn clear(&self) {
        let mut cache = self.lock();
        let generation = cache.generation + 1;
        *cache = Cache {
            generation,
            next: cache.next,
            ..Cache::default()
        };
    }

    pub async fn exec(&self, args: Vec<String>) -> Result<Value, Failure> {
        let method = args
            .iter()
            .position(|a| a == "--method")
            .and_then(|i| args.get(i + 1));
        if args.first().map(String::as_str) != Some("api")
            || method.map(String::as_str) != Some("GET")
        {
            return self.run.gh(args).await.map(|out| exec_gh_value(&out));
        }
        let key = args.join("\0");
        let (generation, cached) = {
            let cache = self.lock();
            let cached = cache.entries.get(&key).map(|(_, e)| e.clone());
            (cache.generation, cached)
        };
        let cached_id = cached.as_ref().map(|e| e.id);
        let mut request = args.clone();
        request.push("--include".into());
        if let Some(entry) = &cached {
            request.push("--header".into());
            request.push(format!("If-None-Match: {}", entry.etag));
        }
        // Still the entry this call started from, in the cache this call started with.
        let unchanged =
            |cache: &Cache| cache.generation == generation && cache.id_of(&key) == cached_id;

        let raw = match self.run.gh(request).await {
            Ok(stdout) => exec_gh_value(&stdout),
            Err(error) => {
                // gh exits 1 for a 304 and leaves the response headers on stdout.
                let not_modified = cached.is_some()
                    && error.exit_code == Some(1)
                    && error
                        .stdout
                        .as_deref()
                        .and_then(parse_response)
                        .is_some_and(|r| r.status == 304);
                if not_modified {
                    Value::String(error.stdout.clone().unwrap_or_default())
                } else {
                    let mut cache = self.lock();
                    if unchanged(&cache) {
                        cache.remove(&key);
                    }
                    return Err(error);
                }
            }
        };
        let Some(response) = raw.as_str().and_then(parse_response) else {
            return Ok(raw);
        };
        if response.status == 304
            && let Some(entry) = cached
        {
            let mut cache = self.lock();
            if unchanged(&cache) {
                cache.store(&key, entry.clone());
            }
            return serde_json::from_str(&entry.body).map_err(|e| Failure::other(e.to_string()));
        }
        if response.status != 200 {
            return Err(Failure::other(format!(
                "Unexpected GitHub response: HTTP {}",
                response.status
            )));
        }
        let result: Value =
            serde_json::from_str(&response.body).map_err(|e| Failure::other(e.to_string()))?;
        let mut cache = self.lock();
        if !unchanged(&cache) {
            return Ok(result);
        }
        cache.remove(&key);
        if let Some(etag) = response.etag {
            cache.next += 1;
            let id = cache.next;
            let bytes = key.len() + etag.len() + response.body.len();
            cache.store(
                &key,
                Entry {
                    id,
                    etag,
                    body: response.body,
                    bytes,
                },
            );
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use futures_util::future::BoxFuture;
    use serde_json::json;

    use super::*;
    use crate::pull_request_runtime::transport::Api;

    /// Answers each call with the next scripted answer and keeps the arguments.
    #[derive(Default)]
    struct Script {
        answers: Mutex<Vec<Result<String, Failure>>>,
        seen: Mutex<Vec<Vec<String>>>,
    }

    impl GitHub for Script {
        fn gh(&self, args: Vec<String>) -> BoxFuture<'static, Result<String, Failure>> {
            self.seen
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(args);
            let answer = self
                .answers
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(0);
            Box::pin(async move { answer })
        }

        fn api(&self, _: Api) -> BoxFuture<'static, Result<Value, Failure>> {
            Box::pin(async { Err(Failure::other("no api")) })
        }
    }

    fn get() -> Vec<String> {
        ["api", "--method", "GET", "repos/a/b/pulls"]
            .map(str::to_owned)
            .to_vec()
    }

    #[tokio::test]
    async fn a_304_answers_from_the_cache_and_sends_the_etag() {
        let script = Arc::new(Script::default());
        *script
            .answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = vec![
            Ok("HTTP/2.0 200 OK\r\nEtag: \"v1\"\r\n\r\n[1]".into()),
            Err(Failure {
                exit_code: Some(1),
                stdout: Some("HTTP/2.0 304 Not Modified\r\nEtag: \"v1\"\r\n\r\n".into()),
                ..Failure::other("Command failed")
            }),
            Ok("HTTP/2.0 200 OK\r\n\r\n[2]".into()),
            Ok("HTTP/2.0 200 OK\r\n\r\n[3]".into()),
        ];
        let gh = ConditionalGh::new(script.clone());
        assert_eq!(gh.exec(get()).await.ok(), Some(json!([1])));
        assert_eq!(gh.exec(get()).await.ok(), Some(json!([1])));
        // A 200 without an ETag forgets the old one.
        assert_eq!(gh.exec(get()).await.ok(), Some(json!([2])));
        assert_eq!(gh.exec(get()).await.ok(), Some(json!([3])));
        let seen = script
            .seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        assert_eq!(seen[0][4..], ["--include"]);
        assert_eq!(
            seen[1][4..],
            ["--include", "--header", "If-None-Match: \"v1\""]
        );
        assert_eq!(
            seen[2][4..],
            ["--include", "--header", "If-None-Match: \"v1\""]
        );
        assert_eq!(seen[3][4..], ["--include"]);
    }

    #[tokio::test]
    async fn other_calls_and_failures_pass_through() {
        let script = Arc::new(Script::default());
        *script
            .answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = vec![
            Ok("{\"data\":{}}\n".into()),
            Ok("HTTP/2.0 200 OK\r\nEtag: x\r\n\r\n{}".into()),
            Err(Failure::other("boom")),
            Ok("HTTP/2.0 200 OK\r\n\r\n{}".into()),
            Ok("HTTP/2.0 500 Oops\r\n\r\n{}".into()),
        ];
        let gh = ConditionalGh::new(script.clone());
        let graphql = ["api", "graphql", "-f", "query=x"]
            .map(str::to_owned)
            .to_vec();
        assert_eq!(gh.exec(graphql).await.ok(), Some(json!({"data": {}})));
        assert!(gh.exec(get()).await.is_ok());
        assert!(gh.exec(get()).await.is_err_and(|e| e.message == "boom"));
        // The failure dropped the ETag.
        assert!(gh.exec(get()).await.is_ok());
        assert!(
            gh.exec(get())
                .await
                .is_err_and(|e| e.message == "Unexpected GitHub response: HTTP 500")
        );
        let seen = script
            .seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        assert_eq!(seen[0].len(), 4);
        assert_eq!(seen[3][4..], ["--include"]);
    }

    #[test]
    fn the_cache_drops_the_oldest_past_its_limit() {
        let mut cache = Cache::default();
        for n in 0..=MAX_ENTRIES {
            let entry = Entry {
                id: n as u64,
                etag: String::new(),
                body: String::new(),
                bytes: 1,
            };
            cache.store(&n.to_string(), entry);
        }
        assert_eq!(cache.entries.len(), MAX_ENTRIES);
        assert!(!cache.entries.contains_key("0"));
        assert_eq!(cache.bytes, MAX_ENTRIES);
    }
}
