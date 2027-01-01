//! A tRPC call as the TS CLI makes it: `httpBatchLink` from @trpc/client 11 with the superjson
//! transformer, one call per request. A query is `GET <url>/<path>?batch=1&input=<{"0": input}>`,
//! a mutation `POST <url>/<path>?batch=1` with that object as the body. The answer is an array with
//! `{"result": {"data": <superjson>}}` or `{"error": <superjson error shape>}` (the host's side is
//! `trpc.rs` in the host crate).

use std::time::Duration;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Value, json};

/// What `encodeURIComponent` leaves alone.
pub(crate) const URI_COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

/// `encodeURIComponent`.
pub fn encode_uri_component(text: &str) -> String {
    utf8_percent_encode(text, URI_COMPONENT).to_string()
}

/// `fetchRejectingNonJsonErrors`' cap on the body it keeps.
const MAX_ERROR_BODY_CHARS: usize = 300;

/// A failed call, as the TS CLI's `formatError` tells them apart.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// A `TRPCClientError`: the server's error shape (`message`, `data`), or a message of the
    /// client's own when the answer was not one, with the HTTP status of the answer.
    Trpc {
        message: String,
        data: Value,
        http_status: Option<u16>,
    },
    /// `ApiHttpError`: a non-JSON error page from whatever sits in front of the API.
    Http {
        status: u16,
        status_text: String,
        body: String,
    },
    /// The request never got an answer (`fetch failed`).
    Transport(String),
    /// The request was sent but got no answer within its timeout; the server may still act on it.
    Timeout(String),
}

impl Error {
    /// `data.code`, as tRPC names it (`NOT_FOUND`, `UNAUTHORIZED`, ...).
    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Trpc { data, .. } => data.get("code").and_then(Value::as_str),
            _ => None,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Trpc { message, .. } | Self::Transport(message) | Self::Timeout(message) => {
                f.write_str(message)
            }
            Self::Http {
                status,
                status_text,
                body,
            } => f.write_str(format!("HTTP {status} {status_text}: {body}").trim_end()),
        }
    }
}

impl std::error::Error for Error {}

fn unanswered(error: reqwest::Error) -> Error {
    if error.is_timeout() {
        Error::Timeout(error.to_string())
    } else {
        Error::Transport(error.to_string())
    }
}

#[derive(Debug, Clone)]
pub struct Client {
    http: reqwest::Client,
    url: String,
    headers: Vec<(String, String)>,
    reject_non_json: bool,
}

impl Client {
    /// `url` is the link's base (`<endpoint>/trpc`), `headers` go on every call.
    pub fn new(url: impl Into<String>, headers: Vec<(String, String)>) -> Self {
        Self {
            http: crate::http_client(),
            url: url.into(),
            headers,
            reject_non_json: false,
        }
    }

    /// The API client's `fetchRejectingNonJsonErrors`: a non-JSON error answer is an [`Error::Http`].
    pub fn rejecting_non_json_errors(mut self) -> Self {
        self.reject_non_json = true;
        self
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn headers(&self) -> &[(String, String)] {
        &self.headers
    }

    /// `client.<path>.query(input)`. `None` input is `undefined`; a `None` result is `undefined`.
    pub async fn query(
        &self,
        path: &str,
        input: Option<&Value>,
        timeout: Option<Duration>,
    ) -> Result<Option<Value>, Error> {
        self.call(false, path, input, timeout).await
    }

    /// `client.<path>.mutate(input)`.
    pub async fn mutation(
        &self,
        path: &str,
        input: Option<&Value>,
        timeout: Option<Duration>,
    ) -> Result<Option<Value>, Error> {
        self.call(true, path, input, timeout).await
    }

    async fn call(
        &self,
        mutation: bool,
        path: &str,
        input: Option<&Value>,
        timeout: Option<Duration>,
    ) -> Result<Option<Value>, Error> {
        let batch = json!({ "0": serialize(input) }).to_string();
        let base = self.url.split('?').next().unwrap_or_default();
        let mut url = format!("{}/{path}?batch=1", base.trim_end_matches('/'));
        if !mutation {
            url.push_str("&input=");
            url.extend(utf8_percent_encode(&batch, URI_COMPONENT));
        }
        let mut request = if mutation {
            self.http
                .post(&url)
                .header("content-type", "application/json")
                .body(batch)
        } else {
            self.http.get(&url)
        };
        for (name, value) in &self.headers {
            request = request.header(name, value);
        }
        if let Some(timeout) = timeout {
            request = request.timeout(timeout);
        }
        let response = request.send().await.map_err(unanswered)?;
        let status = response.status();
        let json_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("json"));
        let text = response.text().await.map_err(unanswered)?;
        if self.reject_non_json && !status.is_success() && !json_type {
            let body: Vec<&str> = text
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();
            return Err(Error::Http {
                status: status.as_u16(),
                status_text: status.canonical_reason().unwrap_or_default().to_owned(),
                body: body
                    .join(" / ")
                    .chars()
                    .take(MAX_ERROR_BODY_CHARS)
                    .collect(),
            });
        }
        let client_error = |message: &str| Error::Trpc {
            message: message.to_owned(),
            data: Value::Null,
            http_status: Some(status.as_u16()),
        };
        let answer: Value = serde_json::from_str(&text)
            .map_err(|error| client_error(&format!("Failed to parse JSON: {error}")))?;
        // A non-array answer stands for every call of the batch.
        let answer = match answer {
            Value::Array(mut answers) if !answers.is_empty() => answers.swap_remove(0),
            other => other,
        };
        const UNTRANSFORMABLE: &str = "Unable to transform response from server";
        if let Some(error) = answer.get("error") {
            let shape = deserialize(error).unwrap_or(Value::Null);
            let (Some(message), true) = (
                shape.get("message").and_then(Value::as_str),
                shape.get("code").is_some_and(Value::is_number),
            ) else {
                return Err(client_error(UNTRANSFORMABLE));
            };
            return Err(Error::Trpc {
                message: message.to_owned(),
                data: shape.get("data").cloned().unwrap_or(Value::Null),
                http_status: Some(status.as_u16()),
            });
        }
        match answer.pointer("/result/data") {
            Some(data) => Ok(deserialize(data)),
            None if answer.get("result").is_some_and(Value::is_object) => Ok(None),
            None => Err(client_error(UNTRANSFORMABLE)),
        }
    }
}

/// `SuperJSON.serialize(input)` for a plain JSON input.
fn serialize(input: Option<&Value>) -> Value {
    match input {
        Some(value) => json!({ "json": value }),
        None => json!({ "json": null, "meta": { "values": ["undefined"], "v": 1 } }),
    }
}

/// `SuperJSON.deserialize`, as far as `JSON.stringify` of the result can tell: an `undefined`
/// object field is dropped (an array item stays `null`), a Map or Set prints as `{}`, and a Date
/// is already its ISO string. `None` is a value that is itself `undefined`.
pub fn deserialize(serialized: &Value) -> Option<Value> {
    let mut json = serialized.get("json").cloned().unwrap_or(Value::Null);
    let Some(values) = serialized.pointer("/meta/values") else {
        return Some(json);
    };
    if let Some(kind) = values.as_array() {
        return apply(&mut json, &[], kind).then_some(json);
    }
    for (path, kind) in values.as_object().into_iter().flatten() {
        let Some(kind) = kind.as_array() else {
            continue;
        };
        apply(&mut json, &split_path(path), kind);
    }
    Some(json)
}

/// Applies one meta entry at `path`; false when the value at the root is `undefined`.
fn apply(root: &mut Value, path: &[String], kind: &[Value]) -> bool {
    let kind = kind.first().and_then(Value::as_str).unwrap_or_default();
    let Some((last, parents)) = path.split_last() else {
        match kind {
            "undefined" => return false,
            "map" | "set" => *root = json!({}),
            _ => {}
        }
        return true;
    };
    let mut parent = &mut *root;
    for key in parents {
        parent = match parent {
            Value::Object(map) => match map.get_mut(key) {
                Some(next) => next,
                None => return true,
            },
            Value::Array(items) => match key.parse::<usize>().ok().and_then(|i| items.get_mut(i)) {
                Some(next) => next,
                None => return true,
            },
            _ => return true,
        };
    }
    match (kind, parent) {
        ("undefined", Value::Object(map)) => {
            map.shift_remove(last);
        }
        ("map" | "set", Value::Object(map)) => {
            if let Some(value) = map.get_mut(last) {
                *value = json!({});
            }
        }
        ("map" | "set", Value::Array(items)) => {
            if let Some(value) = last.parse::<usize>().ok().and_then(|i| items.get_mut(i)) {
                *value = json!({});
            }
        }
        _ => {}
    }
    true
}

/// A superjson path: keys joined by `.`, with `\.` for a dot inside a key.
fn split_path(path: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let mut key = String::new();
    let mut chars = path.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => key.extend(chars.next()),
            '.' => keys.push(std::mem::take(&mut key)),
            c => key.push(c),
        }
    }
    keys.push(key);
    keys
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::{Path, RawQuery};
    use axum::http::{HeaderMap, StatusCode};
    use axum::response::IntoResponse;
    use axum::routing::get;

    /// A stub host that echoes what it got, or answers as asked by the path.
    async fn stub() -> String {
        async fn answer(
            Path(path): Path<String>,
            RawQuery(query): RawQuery,
            headers: HeaderMap,
            body: String,
        ) -> axum::response::Response {
            let json = [("content-type", "application/json")];
            match path.as_str() {
                "boom.page" => (StatusCode::BAD_GATEWAY, "<html>\n  <b>Bad</b>\n\n gateway </html>")
                    .into_response(),
                "not.found" => (
                    StatusCode::NOT_FOUND,
                    json,
                    r#"[{"error":{"json":{"message":"Host not found","code":-32004,"data":{"code":"NOT_FOUND","httpStatus":404,"path":"not.found","gitEnvironment":null}},"meta":{"values":{"data.gitEnvironment":["undefined"]},"v":1}}}]"#,
                )
                    .into_response(),
                "plain.unauthorized" => {
                    (StatusCode::UNAUTHORIZED, json, r#"{"message":"Unauthorized"}"#).into_response()
                }
                "slow.answer" => {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    (json, "[]").into_response()
                }
                "nothing.back" => (
                    json,
                    r#"[{"result":{"data":{"json":null,"meta":{"values":["undefined"],"v":1}}}}]"#,
                )
                    .into_response(),
                _ => {
                    let seen = json!({
                        "path": path,
                        "query": query,
                        "authorization": headers.get("authorization").and_then(|v| v.to_str().ok()),
                        "contentType": headers.get("content-type").and_then(|v| v.to_str().ok()),
                        "body": body,
                        "gone": null,
                    });
                    let answer = json!([{ "result": { "data": {
                        "json": seen,
                        "meta": { "values": { "gone": ["undefined"] }, "v": 1 },
                    } } }]);
                    (json, answer.to_string()).into_response()
                }
            }
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/trpc", listener.local_addr().unwrap());
        let app = axum::Router::new().route("/trpc/{path}", get(answer).post(answer));
        tokio::spawn(async move { axum::serve(listener, app).await });
        url
    }

    fn client(url: &str) -> Client {
        Client::new(
            url,
            vec![("Authorization".into(), "Bearer fake-secret".into())],
        )
    }

    #[tokio::test]
    async fn a_query_is_a_batched_get_with_the_input_in_the_url() {
        let url = stub().await;
        let seen = client(&url)
            .query("workspaces.get", Some(&json!({ "id": "a b/é" })), None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(seen["path"], "workspaces.get");
        // encodeURIComponent('{"0":{"json":{"id":"a b/é"}}}')
        assert_eq!(
            seen["query"],
            "batch=1&input=%7B%220%22%3A%7B%22json%22%3A%7B%22id%22%3A%22a%20b%2F%C3%A9%22%7D%7D%7D"
        );
        assert_eq!(seen["authorization"], "Bearer fake-secret");
        assert_eq!(seen["contentType"], Value::Null);
        assert_eq!(seen["body"], "");
        assert!(seen.get("gone").is_none(), "an undefined field is dropped");
    }

    #[tokio::test]
    async fn a_mutation_posts_the_batch_and_undefined_input_is_marked() {
        let url = stub().await;
        let seen = client(&url)
            .mutation("terminals.close", None, None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(seen["query"], "batch=1");
        assert_eq!(seen["contentType"], "application/json");
        assert_eq!(
            seen["body"],
            r#"{"0":{"json":null,"meta":{"values":["undefined"],"v":1}}}"#
        );
        let nothing = client(&url).query("nothing.back", None, None).await;
        assert_eq!(nothing, Ok(None));
    }

    #[tokio::test]
    async fn errors_keep_the_shape_the_cli_formats() {
        let url = stub().await;
        let error = client(&url)
            .query("not.found", None, None)
            .await
            .unwrap_err();
        assert_eq!(error.to_string(), "Host not found");
        assert_eq!(error.code(), Some("NOT_FOUND"));
        let Error::Trpc {
            data, http_status, ..
        } = &error
        else {
            panic!("{error:?}");
        };
        assert_eq!(*http_status, Some(404));
        assert!(data.get("gitEnvironment").is_none());

        let error = client(&url)
            .query("plain.unauthorized", None, None)
            .await
            .unwrap_err();
        assert_eq!(
            error,
            Error::Trpc {
                message: "Unable to transform response from server".into(),
                data: Value::Null,
                http_status: Some(401),
            }
        );

        let page = client(&url).rejecting_non_json_errors();
        let error = page.query("boom.page", None, None).await.unwrap_err();
        assert_eq!(
            error.to_string(),
            "HTTP 502 Bad Gateway: <html> / <b>Bad</b> / gateway </html>"
        );

        let closed = Client::new("http://127.0.0.1:1/trpc", vec![]);
        assert!(matches!(
            closed.query("health.check", None, None).await,
            Err(Error::Transport(_))
        ));
        assert!(matches!(
            client(&url)
                .mutation("slow.answer", None, Some(Duration::from_millis(50)))
                .await,
            Err(Error::Timeout(_))
        ));
    }

    #[test]
    fn deserialize_drops_undefined_fields_and_keeps_escaped_keys() {
        let value = json!({
            "json": { "x": { "a": null, "b.c": null, "k": 1 }, "arr": [null, { "q": null }], "s": [1] },
            "meta": { "values": {
                "x.a": ["undefined"], "x.b\\.c": ["undefined"], "arr.0": ["undefined"],
                "arr.1.q": ["undefined"], "s": ["set"],
            }, "v": 1 },
        });
        assert_eq!(
            deserialize(&value),
            Some(json!({ "x": { "k": 1 }, "arr": [null, {}], "s": {} }))
        );
    }
}
