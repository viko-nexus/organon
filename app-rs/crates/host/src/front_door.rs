//! The front door: owns the host port, answers ported procedures in Rust and hands the rest,
//! HTTP and WebSocket alike, to the original host-service behind it.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::ws::{self, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRequestParts, Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Map, Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use crate::procedures::{self, Answer, Caller, Ctx};
use crate::trpc::{self, Call, ChunkIds, Renumber};

pub struct FrontDoor {
    upstream: String,
    client: reqwest::Client,
    ctx: Ctx,
    secret: String,
    allowed_origins: Vec<String>,
    rust_calls: AtomicU64,
    original_calls: AtomicU64,
}

impl FrontDoor {
    pub fn new(
        upstream: String,
        secret: String,
        mut ctx: Ctx,
        allowed_origins: Vec<String>,
    ) -> Arc<Self> {
        let client = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(5))
            .build()
            .unwrap_or_default();
        ctx.bridge = Some(crate::bridge::Bridge::new(
            &upstream,
            secret.clone(),
            client.clone(),
        ));
        Arc::new(Self {
            upstream: upstream.trim_end_matches('/').to_owned(),
            client,
            ctx,
            secret,
            allowed_origins,
            rust_calls: AtomicU64::new(0),
            original_calls: AtomicU64::new(0),
        })
    }

    fn authenticated(&self, headers: &HeaderMap) -> bool {
        let token = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "));
        token.is_some_and(|t| self.matches_secret(t))
    }

    fn matches_secret(&self, token: &str) -> bool {
        let (a, b) = (self.secret.as_bytes(), token.as_bytes());
        a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
    }

    // Node owns startup migrations and recovery of interrupted turns.
    async fn chat_live(&self) -> Option<crate::chat_reads::LiveSessions> {
        let response = self
            .client
            .get(format!("{}/front-door/chat-live", self.upstream))
            .bearer_auth(&self.secret)
            .timeout(std::time::Duration::from_secs(2))
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?;
        serde_json::from_slice(&response.bytes().await.ok()?).ok()
    }

    /// Hono's `cors()` as host-service configures it: a list of origins.
    fn cors_headers(&self, request: &HeaderMap, response: &mut HeaderMap) {
        let origin = request
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if self.allowed_origins.iter().any(|o| o == origin)
            && let Ok(value) = HeaderValue::from_str(origin)
        {
            response.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
        }
    }

    /// Keeps `health.check`'s version the original's: the desktop waits for it to equal the
    /// version it installed. Every 30 s, or every second while it is unknown.
    pub fn track_original_version(self: &Arc<Self>) {
        let door = self.clone();
        tokio::spawn(async move {
            loop {
                let known = door.ctx.original_version().is_some();
                if let Some(version) = door.read_original_version().await {
                    door.ctx.set_original_version(version);
                } else {
                    door.ctx.forget_original_version();
                }
                let wait = if known { 30 } else { 1 };
                tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
            }
        });
    }

    /// Counts the calls of a `/trpc/` request the original answers whole.
    fn count_whole(&self, path: &str) {
        let calls = path
            .strip_prefix("/trpc/")
            .map_or(0, |paths| paths.split(',').count()) as u64;
        self.original_calls.fetch_add(calls, Ordering::Relaxed);
    }

    async fn read_original_version(&self) -> Option<String> {
        let text = self
            .client
            .post(format!("{}/trpc/health.check?batch=1", self.upstream))
            .header("trpc-accept", "application/jsonl")
            .header(header::CONTENT_TYPE, "application/json")
            .body("{}")
            .send()
            .await
            .ok()?
            .text()
            .await
            .ok()?;
        match trpc::decode_stream(&text).ok()?.first()? {
            trpc::Outcome::Result(trpc::Output::Value { json, .. }) => {
                json.get("version")?.as_str().map(str::to_owned)
            }
            _ => None,
        }
    }
}

pub fn router(door: Arc<FrontDoor>) -> Router {
    Router::new()
        .route("/next/stats", get(stats))
        .route("/chat-v3/trpc/{*paths}", any(chat_trpc))
        .route("/trpc/{*paths}", any(trpc_route))
        .fallback(any(fallback))
        .with_state(door)
}

async fn stats(State(door): State<Arc<FrontDoor>>, headers: HeaderMap) -> Response {
    if !door.authenticated(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let rust = door.rust_calls.load(Ordering::Relaxed);
    let original = door.original_calls.load(Ordering::Relaxed);
    let total = rust + original;
    axum::Json(json!({
        "rustCalls": rust,
        "originalCalls": original,
        "fallbackRate": if total == 0 { 0.0 } else { original as f64 / total as f64 },
    }))
    .into_response()
}

const HOP_BY_HOP: [&str; 8] = [
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

fn forwardable(name: &HeaderName) -> bool {
    name != header::HOST && name != header::CONTENT_LENGTH && !HOP_BY_HOP.contains(&name.as_str())
}

/// How much of a `/trpc/` body Rust reads to split a batch. The original has no limit, so a
/// larger body goes to it as it arrives.
const BATCH_BODY_LIMIT: usize = 64 * 1024 * 1024;

/// A request body read up to `limit`, or the whole body again, as a stream, when it is larger.
enum Read {
    Whole(Bytes),
    TooLarge(reqwest::Body),
}

async fn read_body(body: Body, limit: usize) -> Result<Read, axum::Error> {
    let mut stream = body.into_data_stream();
    let mut chunks: Vec<Bytes> = Vec::new();
    let mut size = 0;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        size += chunk.len();
        chunks.push(chunk);
        if size > limit {
            let read = futures_util::stream::iter(chunks.into_iter().map(Ok::<_, axum::Error>));
            return Ok(Read::TooLarge(reqwest::Body::wrap_stream(
                read.chain(stream),
            )));
        }
    }
    Ok(Read::Whole(chunks.concat().into()))
}

/// What one call of a batch needs to answer into the shared stream.
struct Turn {
    door: Arc<FrontDoor>,
    tx: mpsc::UnboundedSender<Bytes>,
    ids: Arc<Mutex<ChunkIds>>,
    headers: HeaderMap,
    caller: Caller,
}

impl Turn {
    /// Answers one call in Rust, or hands it to the original, and waits until it is written.
    async fn answer(&self, index: usize, call: Call, procedure: procedures::Procedure) {
        let path = call.path.clone();
        // A panic in a procedure must still settle its call.
        let answer = procedures::settle(
            &procedure,
            self.door.ctx.clone(),
            call.clone(),
            self.caller.clone(),
        )
        .await;
        let lines = match answer {
            Answer::Value(output) => match self.ids.lock() {
                Ok(mut ids) => trpc::result_lines(index, &output, &mut ids),
                Err(_) => vec![trpc::error_line(
                    index,
                    &trpc::internal_error(&path, "chunk ids poisoned"),
                    &BTreeMap::new(),
                )],
            },
            Answer::Error(shape, meta) => vec![trpc::error_line(index, &shape, &meta)],
            Answer::Original => {
                self.door.rust_calls.fetch_sub(1, Ordering::Relaxed);
                self.door.original_calls.fetch_add(1, Ordering::Relaxed);
                forward_calls(
                    &self.door,
                    &self.headers,
                    vec![(index, call)],
                    &self.tx,
                    &self.ids,
                )
                .await;
                return;
            }
        };
        for line in lines {
            let _ = self.tx.send(Bytes::from(line));
        }
    }
}

async fn proxy_http(
    door: &FrontDoor,
    method: Method,
    path_and_query: &str,
    headers: &HeaderMap,
    body: impl Into<reqwest::Body>,
) -> Response {
    let url = format!("{}{}", door.upstream, path_and_query);
    let mut request = door.client.request(method, url).body(body);
    for (name, value) in headers.iter().filter(|(n, _)| forwardable(n)) {
        request = request.header(name, value);
    }
    match request.send().await {
        Ok(upstream) => {
            let mut response = Response::builder().status(upstream.status());
            for (name, value) in upstream
                .headers()
                .iter()
                .filter(|(n, _)| !HOP_BY_HOP.contains(&n.as_str()))
            {
                response = response.header(name, value);
            }
            response
                .body(Body::from_stream(upstream.bytes_stream()))
                .unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response())
        }
        Err(error) => (
            StatusCode::BAD_GATEWAY,
            format!("original host-service: {error}"),
        )
            .into_response(),
    }
}

async fn chat_trpc(State(door): State<Arc<FrontDoor>>, request: Request) -> Response {
    if request.method() != Method::GET
        || is_websocket(request.headers())
        || !door.authenticated(request.headers())
        || request.headers().contains_key("trpc-accept")
        || request.headers().contains_key(header::CONTENT_TYPE)
        || request.headers().get(header::ACCEPT).is_some_and(|value| {
            value.as_bytes() == b"application/jsonl" || value.as_bytes() == b"text/event-stream"
        })
    {
        return fallback(State(door), request).await;
    }
    let uri = request.uri().clone();
    let answer = async {
        let paths = uri.path().strip_prefix("/chat-v3/trpc/")?;
        let url = reqwest::Url::parse(&format!("http://localhost{uri}")).ok()?;
        let mut batch = false;
        let mut raw_input = None;
        for (key, value) in url.query_pairs() {
            match key.as_ref() {
                "batch" if !batch && value == "1" => batch = true,
                "input" if raw_input.is_none() => raw_input = Some(value),
                _ => return None,
            }
        }
        let paths = percent_encoding::percent_decode_str(paths)
            .decode_utf8()
            .ok()?;
        let input: Value = serde_json::from_str(&raw_input?).ok()?;
        let mut queries = Vec::new();
        if batch {
            for (index, path) in paths.split(',').enumerate() {
                queries.push(crate::chat_reads::Query::parse(
                    path,
                    input.get(index.to_string())?.clone(),
                )?);
            }
        } else {
            queries.push(crate::chat_reads::Query::parse(&paths, input)?);
        }
        let live = door.chat_live().await?;
        let count = queries.len() as u64;
        let answer =
            crate::chat_reads::answer(door.ctx.db_path.as_deref(), queries, live, batch).await?;
        door.rust_calls.fetch_add(count, Ordering::Relaxed);
        Some(answer)
    }
    .await;
    let Some(answer) = answer else {
        return fallback(State(door), request).await;
    };
    let mut response = axum::Json(answer).into_response();
    response.headers_mut().insert(
        header::VARY,
        HeaderValue::from_static("trpc-accept, accept, Origin"),
    );
    door.cors_headers(request.headers(), response.headers_mut());
    response
}

async fn trpc_route(State(door): State<Arc<FrontDoor>>, request: Request) -> Response {
    if is_websocket(request.headers()) {
        return fallback(State(door), request).await;
    }
    let (parts, body) = request.into_parts();
    let path_and_query = parts
        .uri
        .path_and_query()
        .map_or("/", |p| p.as_str())
        .to_owned();
    let body = match read_body(body, BATCH_BODY_LIMIT).await {
        Ok(Read::Whole(body)) => body,
        Ok(Read::TooLarge(body)) => {
            door.count_whole(parts.uri.path());
            return proxy_http(&door, parts.method, &path_and_query, &parts.headers, body).await;
        }
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let wants_stream = parts
        .headers
        .get("trpc-accept")
        .is_some_and(|v| v.as_bytes() == b"application/jsonl");
    let calls = parts
        .uri
        .path()
        .strip_prefix("/trpc/")
        .and_then(|paths| trpc::parse_calls(paths, parts.uri.query(), &body).ok());
    // tRPC reads a JSON body only for `application/json`; GET falls back to JSON. Any other
    // content type is the original's to answer (UNSUPPORTED_MEDIA_TYPE, or form data).
    let content_type = parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let json_body = content_type.starts_with("application/json")
        || (parts.method == Method::GET
            && !content_type.starts_with("multipart/form-data")
            && !content_type.starts_with("application/octet-stream"));
    // tRPC answers a streaming request only as a batch, and only by GET or POST; a mutation
    // only by POST. Anything else is the original's to refuse.
    let method_ok = parts.method == Method::POST
        || (parts.method == Method::GET
            && calls
                .as_ref()
                .is_some_and(|c| !c.iter().any(|c| procedures::is_mutation(&c.path))));
    let (Some(calls), true, true, true, true) = (
        calls,
        wants_stream,
        method_ok,
        trpc::is_batch(parts.uri.query()),
        json_body,
    ) else {
        if parts.method != Method::OPTIONS {
            door.count_whole(parts.uri.path());
        }
        return proxy_http(&door, parts.method, &path_and_query, &parts.headers, body).await;
    };

    let authenticated = door.authenticated(&parts.headers);
    let mut caller = Caller {
        user_id: parts
            .headers
            .get("x-organon-user-id")
            .and_then(|v| v.to_str().ok())
            .map(|v| crate::js::trim(v).to_owned())
            .filter(|v| !v.is_empty()),
        gone: procedures::Gone::default(),
    };
    let answered_here: Vec<Option<procedures::Procedure>> = calls
        .iter()
        .map(|call| {
            procedures::lookup(&call.path, &door.ctx).filter(|p| !p.protected || authenticated)
        })
        .collect();
    let mut here = answered_here.iter().filter(|p| p.is_some()).count() as u64;
    // A batch of mutations: tRPC starts its calls together, and the ones that write without
    // waiting write in the order sent. Split between two hosts not even that holds, so such a
    // batch goes to the original whole; one Rust answers runs its calls one after another.
    let in_order = calls.len() > 1 && calls.iter().any(|c| procedures::is_mutation(&c.path));
    if in_order && here < calls.len() as u64 {
        here = 0;
    }
    door.rust_calls.fetch_add(here, Ordering::Relaxed);
    door.original_calls
        .fetch_add(calls.len() as u64 - here, Ordering::Relaxed);
    if here == 0 {
        return proxy_http(&door, parts.method, &path_and_query, &parts.headers, body).await;
    }

    let (tx, rx) = mpsc::unbounded_channel::<Bytes>();
    // Dropped with the answer stream, when the client has gone.
    let (reader, gone) = tokio::sync::watch::channel(());
    caller.gone = procedures::Gone::watching(gone);
    let ids = Arc::new(Mutex::new(ChunkIds::after_head(calls.len())));
    let _ = tx.send(Bytes::from(trpc::head_line(calls.len())));

    let mut elsewhere: Vec<(usize, Call)> = Vec::new();
    let mut in_sequence: Vec<(usize, Call, procedures::Procedure)> = Vec::new();
    for (index, (call, procedure)) in calls.into_iter().zip(answered_here).enumerate() {
        match procedure {
            Some(procedure) if in_order => in_sequence.push((index, call, procedure)),
            Some(procedure) => {
                let turn = Turn {
                    door: door.clone(),
                    tx: tx.clone(),
                    ids: ids.clone(),
                    headers: parts.headers.clone(),
                    caller: caller.clone(),
                };
                tokio::spawn(async move { turn.answer(index, call, procedure).await });
            }
            None => elsewhere.push((index, call)),
        }
    }
    if !in_sequence.is_empty() {
        let turn = Turn {
            door: door.clone(),
            tx: tx.clone(),
            ids: ids.clone(),
            headers: parts.headers.clone(),
            caller: caller.clone(),
        };
        tokio::spawn(async move {
            for (index, call, procedure) in in_sequence {
                turn.answer(index, call, procedure).await;
            }
        });
    }
    if !elsewhere.is_empty() {
        let (door, tx, ids, headers) =
            (door.clone(), tx.clone(), ids.clone(), parts.headers.clone());
        tokio::spawn(async move { forward_calls(&door, &headers, elsewhere, &tx, &ids).await });
    }
    drop(tx);

    let mut response_headers = HeaderMap::new();
    response_headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response_headers.insert(
        header::VARY,
        HeaderValue::from_static("trpc-accept, accept, Origin"),
    );
    door.cors_headers(&parts.headers, &mut response_headers);
    let stream = futures_util::stream::unfold((rx, reader), |(mut rx, reader)| async move {
        let bytes = rx.recv().await?;
        if bytes.is_empty() {
            let broken = std::io::Error::other("the original host-service broke off its answer");
            // Nothing follows a broken stream.
            rx.close();
            return Some((Err(broken), (rx, reader)));
        }
        Some((Ok(bytes), (rx, reader)))
    });
    (response_headers, Body::from_stream(stream)).into_response()
}

/// Sent in place of a line to break the response off. Lines are never empty.
const BREAK: Bytes = Bytes::new();

/// Sends the calls Rust does not answer to the original as one batch, and splices its
/// stream into ours.
async fn forward_calls(
    door: &FrontDoor,
    headers: &HeaderMap,
    calls: Vec<(usize, Call)>,
    tx: &mpsc::UnboundedSender<Bytes>,
    ids: &Mutex<ChunkIds>,
) {
    let paths: Vec<&str> = calls.iter().map(|(_, c)| c.path.as_str()).collect();
    let body: Map<String, Value> = calls
        .iter()
        .enumerate()
        .filter_map(|(i, (_, c))| c.input.clone().map(|input| (i.to_string(), input)))
        .collect();
    let url = format!("{}/trpc/{}?batch=1", door.upstream, paths.join(","));
    let mut request = door.client.post(url).body(Value::Object(body).to_string());
    for (name, value) in headers.iter().filter(|(n, _)| forwardable(n)) {
        request = request.header(name, value);
    }
    request = request.header(header::CONTENT_TYPE, "application/json");

    let fail_all = |message: String| {
        for (index, call) in &calls {
            let _ = tx.send(Bytes::from(trpc::error_line(
                *index,
                &trpc::internal_error(&call.path, &message),
                &BTreeMap::new(),
            )));
        }
    };
    let upstream = match request.send().await {
        Ok(upstream) if upstream.status().is_success() => upstream,
        Ok(upstream) => {
            return fail_all(format!(
                "original host-service answered {}",
                upstream.status()
            ));
        }
        Err(error) => {
            if error.is_connect() {
                door.ctx.forget_original_version();
            }
            return fail_all(format!("original host-service: {error}"));
        }
    };
    let mut renumber = Renumber::new(calls.iter().map(|(i, _)| *i).collect());
    // Bytes, not text: a UTF-8 character can be split across two network chunks.
    let mut pending: Vec<u8> = Vec::new();
    let mut body = upstream.bytes_stream();
    while let Some(chunk) = body.next().await {
        let Ok(chunk) = chunk else {
            // The original broke off its answer, as it does when superjson throws while
            // writing one: break ours too, so the client fails the same way.
            let _ = tx.send(BREAK);
            return;
        };
        pending.extend_from_slice(&chunk);
        while let Some(end) = pending.iter().position(|&b| b == b'\n') {
            let raw: Vec<u8> = pending.drain(..=end).collect();
            let rewritten = match (std::str::from_utf8(&raw), ids.lock()) {
                (Ok(raw), Ok(mut ids)) => renumber.line(raw, &mut ids),
                (Err(error), _) => Err(error.to_string()),
                (_, Err(_)) => Err("chunk ids poisoned".into()),
            };
            match rewritten {
                Ok(Some(line)) => {
                    let _ = tx.send(Bytes::from(line));
                }
                Ok(None) => {}
                Err(error) => eprintln!("[front-door] dropped a line from the original: {error}"),
            }
        }
    }
    for index in renumber.unsettled() {
        let path = calls
            .iter()
            .find(|(i, _)| *i == index)
            .map_or("", |(_, c)| c.path.as_str());
        let message = "original host-service closed the stream before answering";
        let _ = tx.send(Bytes::from(trpc::error_line(
            index,
            &trpc::internal_error(path, message),
            &BTreeMap::new(),
        )));
    }
}

fn is_websocket(headers: &HeaderMap) -> bool {
    headers
        .get(header::UPGRADE)
        .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"websocket"))
}

async fn fallback(State(door): State<Arc<FrontDoor>>, request: Request) -> Response {
    let is_websocket = is_websocket(request.headers());
    let (mut parts, body) = request.into_parts();
    let path_and_query = parts
        .uri
        .path_and_query()
        .map_or("/", |p| p.as_str())
        .to_owned();
    if is_websocket {
        return match WebSocketUpgrade::from_request_parts(&mut parts, &door).await {
            Ok(upgrade) => {
                if let Some((resume_path, replay)) =
                    chat_stream_prefix(&door, &parts.uri, &parts.headers).await
                    && let Ok((upstream, protocol)) =
                        connect_ws(&door, &resume_path, &parts.headers).await
                {
                    return upgrade_ws(upgrade, upstream, protocol, replay);
                }
                proxy_ws(&door, &path_and_query, &parts.headers, upgrade).await
            }
            Err(rejection) => rejection.into_response(),
        };
    }
    let body = reqwest::Body::wrap_stream(body.into_data_stream());
    proxy_http(&door, parts.method, &path_and_query, &parts.headers, body).await
}

async fn chat_stream_prefix(
    door: &FrontDoor,
    uri: &axum::http::Uri,
    headers: &HeaderMap,
) -> Option<(String, Vec<serde_json::Value>)> {
    use crate::chat_db;

    let path = uri.path();
    let id = path
        .strip_prefix("/chat-v3/sessions/")?
        .strip_suffix("/stream")?;
    if id.is_empty() || id.contains('/') {
        return None;
    }
    let id = percent_encoding::percent_decode_str(id)
        .decode_utf8()
        .ok()?
        .into_owned();
    let mut url = reqwest::Url::parse(&format!("http://localhost{uri}")).ok()?;
    let mut params = BTreeMap::new();
    for (key, value) in url.query_pairs() {
        if params
            .insert(key.into_owned(), value.into_owned())
            .is_some()
        {
            return None;
        }
    }
    if !door.authenticated(headers)
        && !params
            .get("token")
            .is_some_and(|token| !token.is_empty() && door.matches_secret(token))
    {
        return None;
    }
    let since = match params.get("since") {
        Some(raw) => Some(chat_db::parse_cursor(raw)?),
        None => None,
    };
    let nested = params
        .get("nestedSubagents")
        .is_some_and(|value| value == "1");
    door.chat_live().await?;
    let replay = chat_db::read_chat_db(door.ctx.db_path.as_deref(), move |conn| {
        chat_db::replay_closed_stream(conn, &id, since.as_ref(), nested)
    })
    .await??;
    let cursor: chat_db::Cursor =
        serde_json::from_value(replay.last()?.get("cursor")?.clone()).ok()?;
    params.insert("since".into(), format!("{}:{}", cursor.epoch, cursor.seq));
    url.query_pairs_mut().clear().extend_pairs(params);
    Some((format!("{}?{}", path, url.query()?), replay))
}

const WS_FORWARDED: [&str; 4] = [
    "authorization",
    "sec-websocket-protocol",
    "origin",
    "cookie",
];

async fn proxy_ws(
    door: &FrontDoor,
    path_and_query: &str,
    headers: &HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    match connect_ws(door, path_and_query, headers).await {
        Ok((upstream, protocol)) => upgrade_ws(upgrade, upstream, protocol, Vec::new()),
        Err(tungstenite::Error::Http(response)) => StatusCode::from_u16(response.status().as_u16())
            .unwrap_or(StatusCode::BAD_GATEWAY)
            .into_response(),
        Err(error) => (
            StatusCode::BAD_GATEWAY,
            format!("original host-service: {error}"),
        )
            .into_response(),
    }
}

async fn connect_ws(
    door: &FrontDoor,
    path_and_query: &str,
    headers: &HeaderMap,
) -> Result<(Upstream, Option<String>), tungstenite::Error> {
    let url = format!(
        "{}{}",
        door.upstream.replacen("http", "ws", 1),
        path_and_query
    );
    let mut request = url.into_client_request()?;
    for (name, value) in headers.iter() {
        if WS_FORWARDED.contains(&name.as_str()) || name.as_str().starts_with("x-organon-") {
            request.headers_mut().insert(name.clone(), value.clone());
        }
    }
    let (upstream, response) = tokio_tungstenite::connect_async(request).await?;
    let protocol = response
        .headers()
        .get(header::SEC_WEBSOCKET_PROTOCOL)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    Ok((upstream, protocol))
}

fn upgrade_ws(
    upgrade: WebSocketUpgrade,
    upstream: Upstream,
    protocol: Option<String>,
    replay: Vec<Value>,
) -> Response {
    let upgrade = match protocol {
        Some(protocol) => upgrade.protocols([protocol]),
        None => upgrade,
    };
    // Keep Node subscribed from the last replayed cursor: a closed session can still settle or resume.
    upgrade.on_upgrade(move |mut client| async move {
        for envelope in replay {
            if client
                .send(ws::Message::Text(envelope.to_string().into()))
                .await
                .is_err()
            {
                return;
            }
        }
        pump(client, upstream).await;
    })
}

type Upstream =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// Copies messages both ways, close frames with their code and reason included. When one side
/// closes, the other is closed too.
async fn pump(client: WebSocket, upstream: Upstream) {
    use tungstenite::protocol::CloseFrame as UpstreamClose;
    let (mut client_tx, mut client_rx) = client.split();
    let (mut upstream_tx, mut upstream_rx) = upstream.split();
    let to_upstream = async {
        while let Some(Ok(message)) = client_rx.next().await {
            let (message, closing) = match message {
                ws::Message::Text(text) => (tungstenite::Message::text(text.as_str()), false),
                ws::Message::Binary(data) => (tungstenite::Message::binary(data), false),
                ws::Message::Ping(data) => (tungstenite::Message::Ping(data), false),
                ws::Message::Pong(data) => (tungstenite::Message::Pong(data), false),
                ws::Message::Close(frame) => (
                    tungstenite::Message::Close(frame.map(|f| UpstreamClose {
                        code: f.code.into(),
                        reason: f.reason.as_str().into(),
                    })),
                    true,
                ),
            };
            if upstream_tx.send(message).await.is_err() || closing {
                break;
            }
        }
        let _ = upstream_tx.close().await;
    };
    let to_client = async {
        while let Some(Ok(message)) = upstream_rx.next().await {
            let (message, closing) = match message {
                tungstenite::Message::Text(text) => {
                    (ws::Message::Text(text.as_str().into()), false)
                }
                tungstenite::Message::Binary(data) => (ws::Message::Binary(data), false),
                tungstenite::Message::Ping(data) => (ws::Message::Ping(data), false),
                tungstenite::Message::Pong(data) => (ws::Message::Pong(data), false),
                tungstenite::Message::Close(frame) => (
                    ws::Message::Close(frame.map(|f| ws::CloseFrame {
                        code: f.code.into(),
                        reason: f.reason.as_str().into(),
                    })),
                    true,
                ),
                tungstenite::Message::Frame(_) => continue,
            };
            if client_tx.send(message).await.is_err() || closing {
                break;
            }
        }
        let _ = client_tx.close().await;
    };
    tokio::select! {
        () = to_upstream => {}
        () = to_client => {}
    }
}
