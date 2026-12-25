//! tRPC 11 over HTTP as host-service speaks it: batched calls, superjson values, and the
//! JSONL stream that `httpBatchStreamLink` reads (`jsonlStreamProducer` in @trpc/server).
//!
//! A stream is one head line, then one line per settled chunk. Every line is a
//! superjson-serialized `{"json": ..., "meta": ...}` object.

use std::collections::{BTreeMap, HashMap};

use percent_encoding::percent_decode_str;
use serde_json::{Map, Value, json};

const PROMISE: u64 = 0;
const ITERABLE: u64 = 1;
const ITERABLE_YIELD: u64 = 1;
const ITERABLE_ERROR: u64 = 2;
const FULFILLED: u64 = 0;
const REJECTED: u64 = 1;
/// Where a chunk's value sits in `[chunkId, status, [[value], ...defs]]`, for superjson meta paths.
const VALUE_PATH: &str = "2.0.0";

#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    pub path: String,
    /// The superjson input, `{"json": ..., "meta": ...}`; `None` when the client sent `undefined`.
    pub input: Option<Value>,
}

impl Call {
    pub fn input_json(&self) -> Option<&Value> {
        self.input.as_ref().and_then(|input| input.get("json"))
    }
}

/// Parses `/trpc/<a.b,c.d>` plus `?batch=1` and the body (POST) or `?input=` (GET).
pub fn parse_calls(paths: &str, query: Option<&str>, body: &[u8]) -> Result<Vec<Call>, String> {
    let paths = percent_decode_str(paths)
        .decode_utf8()
        .map_err(|e| e.to_string())?;
    let params = parse_query(query.unwrap_or_default());
    let is_batch = params.get("batch").is_some_and(|v| v == "1" || v == "true");
    let raw: Value = if body.is_empty() {
        match params.get("input") {
            Some(input) => serde_json::from_str(input).map_err(|e| e.to_string())?,
            None => Value::Null,
        }
    } else {
        serde_json::from_slice(body).map_err(|e| e.to_string())?
    };
    let names: Vec<&str> = if is_batch {
        paths.split(',').collect()
    } else {
        vec![paths.as_ref()]
    };
    Ok(names
        .into_iter()
        .enumerate()
        .map(|(index, path)| Call {
            path: path.to_owned(),
            input: if is_batch {
                raw.get(index.to_string()).cloned()
            } else {
                (!raw.is_null()).then(|| raw.clone())
            },
        })
        .collect())
}

/// Whether the query asks for a batch (`batch=1` or `batch=true`), as tRPC reads it.
pub fn is_batch(query: Option<&str>) -> bool {
    parse_query(query.unwrap_or_default())
        .get("batch")
        .is_some_and(|v| v == "1" || v == "true")
}

fn parse_query(query: &str) -> HashMap<String, String> {
    query
        .split('&')
        .filter_map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let decode = |s: &str| {
                percent_decode_str(&s.replace('+', " "))
                    .decode_utf8_lossy()
                    .into_owned()
            };
            (!key.is_empty()).then(|| (decode(key), decode(value)))
        })
        .collect()
}

/// A procedure's result as superjson: the JSON plus `meta.values` keyed by path from the value's root.
#[derive(Debug, Clone, PartialEq)]
pub enum Output {
    Undefined,
    Value {
        json: Value,
        meta: BTreeMap<String, Value>,
    },
}

impl Output {
    pub fn json(json: Value) -> Self {
        Self::Value {
            json,
            meta: BTreeMap::new(),
        }
    }

    /// The JSON value, `null` for `undefined`.
    pub fn json_value(&self) -> Value {
        match self {
            Self::Undefined => Value::Null,
            Self::Value { json, .. } => json.clone(),
        }
    }

    /// Marks a field superjson writes as `undefined` (sent as `null` with a meta entry).
    pub fn with_undefined(mut self, path: &str) -> Self {
        if let Self::Value { meta, .. } = &mut self {
            meta.insert(path.to_owned(), json!(["undefined"]));
        }
        self
    }
}

/// Builds one stream line: `{"json": chunk}` plus `meta` when any value needs it.
fn line(chunk: Value, meta: &BTreeMap<String, Value>) -> String {
    let mut object = Map::new();
    object.insert("json".into(), chunk);
    if !meta.is_empty() {
        let values: Map<String, Value> = meta.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        object.insert("meta".into(), json!({ "values": values, "v": 1 }));
    }
    format!("{}\n", Value::Object(object))
}

/// The head line: one pending promise per call, chunk id = call index.
pub fn head_line(calls: usize) -> String {
    let head: Map<String, Value> = (0..calls)
        .map(|i| (i.to_string(), json!([[0], [null, PROMISE, i]])))
        .collect();
    line(Value::Object(head), &BTreeMap::new())
}

/// Hands out chunk ids after the head's, shared by everything writing to one stream.
#[derive(Debug)]
pub struct ChunkIds {
    next: u64,
}

impl ChunkIds {
    pub fn after_head(calls: usize) -> Self {
        Self { next: calls as u64 }
    }

    pub fn take(&mut self) -> u64 {
        let id = self.next;
        self.next += 1;
        id
    }
}

/// The lines that settle call `index` with a result, as host-service writes them:
/// `{result: Promise<{data: Promise<value>}>}`, so three chunks.
pub fn result_lines(index: usize, output: &Output, ids: &mut ChunkIds) -> Vec<String> {
    let result_id = ids.take();
    let data_id = ids.take();
    let value_line = match output {
        Output::Undefined => line(json!([data_id, FULFILLED, [[]]]), &BTreeMap::new()),
        Output::Value { json, meta } => {
            let meta: BTreeMap<String, Value> = meta
                .iter()
                .map(|(path, kind)| {
                    let full = if path.is_empty() {
                        VALUE_PATH.to_owned()
                    } else {
                        format!("{VALUE_PATH}.{path}")
                    };
                    (full, kind.clone())
                })
                .collect();
            line(json!([data_id, FULFILLED, [[json]]]), &meta)
        }
    };
    vec![
        line(
            json!([index, FULFILLED, [[{"result": 0}], ["result", PROMISE, result_id]]]),
            &BTreeMap::new(),
        ),
        line(
            json!([result_id, FULFILLED, [[{"data": 0}], ["data", PROMISE, data_id]]]),
            &BTreeMap::new(),
        ),
        value_line,
    ]
}

/// The line that settles call `index` with an error shape and its superjson meta.
pub fn error_line(index: usize, shape: &Value, meta: &BTreeMap<String, Value>) -> String {
    let meta: BTreeMap<String, Value> = meta
        .iter()
        .map(|(path, kind)| (format!("{VALUE_PATH}.error.{path}"), kind.clone()))
        .collect();
    line(json!([index, FULFILLED, [[{ "error": shape }]]]), &meta)
}

/// The error a host-service procedure throws, shaped by its `errorFormatter`
/// (trpc/index.ts): the five cause fields are `undefined`, the two i18n fields `null`.
pub fn procedure_error(code: &str, message: &str, path: &str) -> (Value, BTreeMap<String, Value>) {
    let (rpc, http) = match code {
        "BAD_REQUEST" => (-32600, 400),
        "UNAUTHORIZED" => (-32001, 401),
        "FORBIDDEN" => (-32003, 403),
        "TIMEOUT" => (-32008, 408),
        "NOT_FOUND" => (-32004, 404),
        "CONFLICT" => (-32009, 409),
        "BAD_GATEWAY" => (-32603, 502),
        "PRECONDITION_FAILED" => (-32012, 412),
        "SERVICE_UNAVAILABLE" => (-32603, 503),
        _ => (-32603, 500),
    };
    const UNDEFINED: [&str; 6] = [
        "teardownFailure",
        "projectNotSetup",
        "projectDirMissing",
        "deleteInProgress",
        "gitEnvironment",
        "githubRepoUnavailable",
    ];
    let mut data = Map::new();
    data.insert("code".into(), json!(code));
    data.insert("httpStatus".into(), json!(http));
    data.insert("path".into(), json!(path));
    for field in UNDEFINED {
        data.insert(field.into(), Value::Null);
    }
    data.insert("i18nKey".into(), Value::Null);
    data.insert("i18nParams".into(), Value::Null);
    let meta = UNDEFINED
        .iter()
        .map(|field| (format!("data.{field}"), json!(["undefined"])))
        .collect();
    (
        json!({ "message": message, "code": rpc, "data": data }),
        meta,
    )
}

/// [`procedure_error`] for `userError` (trpc/src/i18n-error.ts): its key and params in
/// `data.i18nKey` and `data.i18nParams`, as the `errorFormatter` copies them from the cause.
pub fn user_error(
    code: &str,
    message: &str,
    path: &str,
    key: &str,
    params: Value,
) -> (Value, BTreeMap<String, Value>) {
    let (mut shape, meta) = procedure_error(code, message, path);
    shape["data"]["i18nKey"] = json!(key);
    shape["data"]["i18nParams"] = params;
    (shape, meta)
}

/// The error shape tRPC writes when a call cannot be answered at all.
pub fn internal_error(path: &str, message: &str) -> Value {
    json!({
        "message": message,
        "code": -32603,
        "data": { "code": "INTERNAL_SERVER_ERROR", "httpStatus": 500, "path": path },
    })
}

/// Whether a chunk line carries an encoded value (and so may define more chunks) or an error.
/// Promises: 0 fulfilled, 1 rejected. Async iterables: 0 return, 1 yield, 2 error.
fn carries_value(kind: u64, status: u64) -> bool {
    match kind {
        ITERABLE => status != ITERABLE_ERROR,
        _ => status != REJECTED,
    }
}

/// Renumbers the chunk ids of another server's stream into this stream's id space.
/// `calls` maps the other stream's call index to this stream's call index.
pub struct Renumber {
    calls: Vec<usize>,
    ids: HashMap<u64, u64>,
    /// Chunk kind (promise or async iterable) by our id.
    kinds: HashMap<u64, u64>,
    settled: std::collections::HashSet<usize>,
}

impl Renumber {
    pub fn new(calls: Vec<usize>) -> Self {
        Self {
            calls,
            ids: HashMap::new(),
            kinds: HashMap::new(),
            settled: std::collections::HashSet::new(),
        }
    }

    /// Our call indexes whose call chunk has not arrived, for failing them when the stream ends.
    pub fn unsettled(&self) -> Vec<usize> {
        self.calls
            .iter()
            .copied()
            .filter(|i| !self.settled.contains(i))
            .collect()
    }

    /// Rewrites one line. The head maps the other server's call chunks onto ours and
    /// is not forwarded (`None`): this stream already sent its own head.
    pub fn line(&mut self, raw: &str, ids: &mut ChunkIds) -> Result<Option<String>, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let mut envelope: Value = serde_json::from_str(trimmed).map_err(|e| e.to_string())?;
        let chunk = envelope.get_mut("json").ok_or("line without json")?;
        if let Value::Object(head) = chunk {
            for (index, encoded) in head.iter() {
                let theirs: usize = index.parse().map_err(|_| "bad head index")?;
                let ours = *self.calls.get(theirs).ok_or("head index out of range")?;
                let their_id = encoded
                    .get(1)
                    .and_then(|def| def.get(2))
                    .and_then(Value::as_u64)
                    .ok_or("head without chunk id")?;
                self.ids.insert(their_id, ours as u64);
                self.kinds.insert(ours as u64, PROMISE);
            }
            return Ok(None);
        }
        let parts = chunk.as_array_mut().ok_or("chunk is not an array")?;
        let their_id = parts
            .first()
            .and_then(Value::as_u64)
            .ok_or("chunk without id")?;
        let ours = *self.ids.get(&their_id).ok_or("chunk id not announced")?;
        parts[0] = json!(ours);
        if let Some(call) = self.calls.iter().find(|&&c| c as u64 == ours) {
            self.settled.insert(*call);
        }
        let kind = self.kinds.get(&ours).copied().unwrap_or(PROMISE);
        let status = parts.get(1).and_then(Value::as_u64).unwrap_or(FULFILLED);
        if carries_value(kind, status)
            && let Some(Value::Array(encoded)) = parts.get_mut(2)
        {
            for def in encoded.iter_mut().skip(1) {
                let def_kind = def.get(1).and_then(Value::as_u64).unwrap_or(PROMISE);
                if let Some(slot) = def.get_mut(2)
                    && let Some(id) = slot.as_u64()
                {
                    let mapped = *self.ids.entry(id).or_insert_with(|| ids.take());
                    self.kinds.insert(mapped, def_kind);
                    *slot = json!(mapped);
                }
            }
        }
        Ok(Some(format!("{envelope}\n")))
    }
}

/// A call's settled outcome, rebuilt from a whole stream: what a client would see.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Result(Output),
    /// A procedure that returned an async iterable: every yielded value, in order.
    Iterable(Vec<Value>),
    /// The error shape, with superjson meta keyed from the shape's root.
    Error(Value, BTreeMap<String, Value>),
}

type ChunkLine = (u64, Value, BTreeMap<String, Value>);

/// Decodes a complete JSONL stream into one outcome per call.
pub fn decode_stream(text: &str) -> Result<Vec<Outcome>, String> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let head: Value =
        serde_json::from_str(lines.next().ok_or("empty stream")?).map_err(|e| e.to_string())?;
    let head = head
        .get("json")
        .and_then(Value::as_object)
        .ok_or("bad head")?;
    let mut kinds: HashMap<u64, u64> = HashMap::new();
    let mut chunks: HashMap<u64, Vec<ChunkLine>> = HashMap::new();
    for raw in lines {
        let envelope: Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        let chunk = envelope
            .get("json")
            .and_then(Value::as_array)
            .ok_or("bad chunk")?;
        let id = chunk
            .first()
            .and_then(Value::as_u64)
            .ok_or("chunk without id")?;
        let status = chunk.get(1).and_then(Value::as_u64).unwrap_or(FULFILLED);
        let payload = chunk.get(2).cloned().unwrap_or(Value::Null);
        if carries_value(kinds.get(&id).copied().unwrap_or(PROMISE), status)
            && let Some(defs) = payload.as_array()
        {
            for def in defs.iter().skip(1) {
                if let (Some(kind), Some(child)) = (
                    def.get(1).and_then(Value::as_u64),
                    def.get(2).and_then(Value::as_u64),
                ) {
                    kinds.insert(child, kind);
                }
            }
        }
        let meta = envelope
            .pointer("/meta/values")
            .and_then(Value::as_object)
            .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default();
        chunks.entry(id).or_default().push((status, payload, meta));
    }
    let first = |id: u64| chunks.get(&id).and_then(|lines| lines.first());
    let mut out = Vec::with_capacity(head.len());
    for index in 0..head.len() {
        let encoded = head.get(&index.to_string()).ok_or("head index missing")?;
        let id = encoded
            .pointer("/1/2")
            .and_then(Value::as_u64)
            .ok_or("head without id")?;
        let (status, payload, call_meta) = first(id).ok_or("call never settled")?;
        if *status == REJECTED {
            out.push(Outcome::Error(payload.clone(), BTreeMap::new()));
            continue;
        }
        let envelope = payload.pointer("/0/0").ok_or("call chunk without value")?;
        if let Some(error) = envelope.get("error") {
            out.push(Outcome::Error(
                error.clone(),
                relative_meta(call_meta, &format!("{VALUE_PATH}.error")),
            ));
            continue;
        }
        let result_id = chunk_ref(payload, "result").ok_or("result not deferred")?;
        let (_, result_payload, _) = first(result_id).ok_or("result never settled")?;
        let data_id = chunk_ref(result_payload, "data").ok_or("data not deferred")?;
        if kinds.get(&data_id) == Some(&ITERABLE) {
            let yields = chunks
                .get(&data_id)
                .into_iter()
                .flatten()
                .filter(|(status, _, _)| *status == ITERABLE_YIELD)
                .filter_map(|(_, payload, _)| payload.pointer("/0/0").cloned())
                .collect();
            out.push(Outcome::Iterable(yields));
            continue;
        }
        let (_, data_payload, data_meta) = first(data_id).ok_or("data never settled")?;
        let output = match data_payload.pointer("/0/0") {
            None => Output::Undefined,
            Some(json) => Output::Value {
                json: json.clone(),
                meta: relative_meta(data_meta, VALUE_PATH),
            },
        };
        out.push(Outcome::Result(output));
    }
    Ok(out)
}

/// A complete stream as tRPC answers without one, for `httpBatchLink` and plain requests, with its
/// HTTP status: the one all calls share, or 207.
pub fn plain_answer(stream: &str, batch: bool) -> Result<(u16, Value), String> {
    let superjson = |json: Value, meta: BTreeMap<String, Value>| {
        let mut value = json!({ "json": json });
        // A value that is itself `undefined` has its kind without a path.
        if let Some(root) = meta.get("") {
            value["meta"] = json!({ "values": root, "v": 1 });
        } else if !meta.is_empty() {
            value["meta"] = json!({ "values": meta, "v": 1 });
        }
        value
    };
    let mut statuses = std::collections::BTreeSet::new();
    let mut answers = Vec::new();
    for outcome in decode_stream(stream)? {
        let (status, answer) = match outcome {
            Outcome::Result(Output::Value { json, meta }) => {
                (200, json!({ "result": { "data": superjson(json, meta) } }))
            }
            Outcome::Result(Output::Undefined) => {
                let meta = BTreeMap::from([(String::new(), json!(["undefined"]))]);
                (
                    200,
                    json!({ "result": { "data": superjson(Value::Null, meta) } }),
                )
            }
            Outcome::Error(shape, meta) => {
                let status = shape["data"]["httpStatus"].as_u64().unwrap_or(500);
                (status, json!({ "error": superjson(shape, meta) }))
            }
            Outcome::Iterable(_) => return Err("a stream cannot be answered at once".into()),
        };
        statuses.insert(status);
        answers.push(answer);
    }
    let status = match statuses.iter().collect::<Vec<_>>()[..] {
        [one] => u16::try_from(*one).map_err(|e| e.to_string())?,
        _ => 207,
    };
    let answer = if batch {
        Value::Array(answers)
    } else {
        answers.into_iter().next().ok_or("no answer")?
    };
    Ok((status, answer))
}

/// Superjson meta paths under `root`, rewritten relative to it.
fn relative_meta(meta: &BTreeMap<String, Value>, root: &str) -> BTreeMap<String, Value> {
    meta.iter()
        .filter_map(|(path, kind)| {
            let rest = if path == root {
                ""
            } else {
                path.strip_prefix(root)?.strip_prefix('.')?
            };
            Some((rest.to_owned(), kind.clone()))
        })
        .collect()
}

fn chunk_ref(payload: &Value, key: &str) -> Option<u64> {
    payload
        .as_array()?
        .iter()
        .skip(1)
        .find(|def| def.get(0).and_then(Value::as_str) == Some(key))?
        .get(2)?
        .as_u64()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Recorded from Organon 2.0.9's host-service: health.check, system.updateStatus, nope.missing.
    const RECORDED: &str = r#"{"json":{"0":[[0],[null,0,0]],"1":[[0],[null,0,1]],"2":[[0],[null,0,2]]}}
{"json":[2,0,[[{"error":{"message":"No procedure found on path \"nope.missing\"","code":-32004,"data":{"code":"NOT_FOUND","httpStatus":404,"path":"nope.missing"}}}]]]}
{"json":[0,0,[[{"result":0}],["result",0,3]]]}
{"json":[3,0,[[{"data":0}],["data",0,4]]]}
{"json":[4,0,[[{"status":"ok","pid":92309,"version":"2.0.9","installSource":"unknown","cloudRegistered":false,"registrationError":null,"sandboxBoot":null}]]],"meta":{"values":{"2.0.0.sandboxBoot":["undefined"]},"v":1}}
{"json":[1,0,[[{"result":0}],["result",0,5]]]}
{"json":[5,0,[[{"data":0}],["data",0,6]]]}
{"json":[6,0,[[{"phase":"idle","target":null,"startedAt":null,"error":null,"updatable":false,"installSource":"unknown","lastResult":null}]]]}
"#;

    #[test]
    fn parses_a_post_batch_with_missing_inputs() {
        let calls = parse_calls(
            "health.check,git.status",
            Some("batch=1"),
            br#"{"1":{"json":{"workspaceId":"w"}}}"#,
        )
        .expect("parse");
        assert_eq!(calls.len(), 2);
        assert_eq!(
            calls[0],
            Call {
                path: "health.check".into(),
                input: None
            }
        );
        assert_eq!(calls[1].input_json(), Some(&json!({"workspaceId": "w"})));
    }

    #[test]
    fn parses_a_get_batch_from_the_query() {
        let calls = parse_calls(
            "a.b%2Cc.d",
            Some("batch=1&input=%7B%220%22%3A%7B%22json%22%3A1%7D%7D"),
            b"",
        )
        .expect("parse");
        assert_eq!(
            calls.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(),
            ["a.b", "c.d"]
        );
        assert_eq!(calls[0].input_json(), Some(&json!(1)));
    }

    #[test]
    fn decodes_the_recorded_stream() {
        let outcomes = decode_stream(RECORDED).expect("decode");
        assert_eq!(
            outcomes[0],
            Outcome::Result(
                Output::json(json!({
                    "status": "ok", "pid": 92309, "version": "2.0.9", "installSource": "unknown",
                    "cloudRegistered": false, "registrationError": null, "sandboxBoot": null
                }))
                .with_undefined("sandboxBoot")
            )
        );
        assert!(matches!(&outcomes[2], Outcome::Error(e, _) if e["data"]["code"] == "NOT_FOUND"));
    }

    #[test]
    fn writes_what_it_reads() {
        let output = Output::json(json!({"a": 1, "b": null})).with_undefined("b");
        let mut ids = ChunkIds::after_head(2);
        let mut text = head_line(2);
        text.extend(result_lines(1, &Output::Undefined, &mut ids));
        text.extend(result_lines(0, &output, &mut ids));
        let outcomes = decode_stream(&text).expect("decode");
        assert_eq!(
            outcomes,
            vec![Outcome::Result(output), Outcome::Result(Output::Undefined)]
        );
        assert!(
            text.contains(r#""meta":{"values":{"2.0.0.b":["undefined"]},"v":1}"#),
            "{text}"
        );
    }

    #[test]
    fn renumbers_another_stream_into_ours() {
        // Ours: call 0 answered here, calls 1 and 2 sent on as the other server's calls 0 and 1.
        let mut ids = ChunkIds::after_head(3);
        let mut text = head_line(3);
        text.extend(result_lines(0, &Output::json(json!("mine")), &mut ids));
        let theirs = parse_lines_of(RECORDED, 2);
        let mut renumber = Renumber::new(vec![1, 2]);
        for raw in theirs.lines() {
            if let Some(rewritten) = renumber.line(raw, &mut ids).expect("rewrite") {
                text.push_str(&rewritten);
            }
        }
        let outcomes = decode_stream(&text).expect("decode");
        assert_eq!(outcomes[0], Outcome::Result(Output::json(json!("mine"))));
        assert!(
            matches!(&outcomes[1], Outcome::Result(Output::Value { json, .. }) if json["status"] == "ok")
        );
        assert!(
            matches!(&outcomes[2], Outcome::Result(Output::Value { json, .. }) if json["phase"] == "idle")
        );
    }

    #[test]
    fn renumbers_and_decodes_async_iterables() {
        // The other server's call 0 returns an async iterable (chunk 7) that yields twice.
        let theirs = [
            r#"{"json":{"0":[[0],[null,0,0]]}}"#,
            r#"{"json":[0,0,[[{"result":0}],["result",0,5]]]}"#,
            r#"{"json":[5,0,[[{"data":0}],["data",1,7]]]}"#,
            r#"{"json":[7,1,[["a"]]]}"#,
            r#"{"json":[7,1,[["b"]]]}"#,
            r#"{"json":[7,0,[[]]]}"#,
        ];
        let mut ids = ChunkIds::after_head(2);
        let mut text = head_line(2);
        text.extend(result_lines(0, &Output::json(json!(1)), &mut ids));
        let mut renumber = Renumber::new(vec![1]);
        for raw in theirs {
            if let Some(line) = renumber.line(raw, &mut ids).expect("rewrite") {
                text.push_str(&line);
            }
        }
        assert!(renumber.unsettled().is_empty());
        let outcomes = decode_stream(&text).expect("decode");
        assert_eq!(outcomes[1], Outcome::Iterable(vec![json!("a"), json!("b")]));
    }

    /// The recorded stream cut to its first `calls` calls, as a server answering only those would send.
    fn parse_lines_of(recorded: &str, calls: usize) -> String {
        let mut lines = recorded.lines();
        let head: Value =
            serde_json::from_str(lines.next().unwrap_or_default()).unwrap_or_default();
        let kept: Map<String, Value> = (0..calls)
            .filter_map(|i| {
                head["json"]
                    .get(i.to_string())
                    .map(|v| (i.to_string(), v.clone()))
            })
            .collect();
        let mut out = format!("{}\n", json!({ "json": kept }));
        for raw in lines {
            let skip = raw.starts_with(r#"{"json":[2,"#);
            if !skip {
                out.push_str(raw);
                out.push('\n');
            }
        }
        out
    }

    /// Shapes as superjson 2 and tRPC 11's `getHTTPStatusCode` write them (checked 2026-12-16).
    #[test]
    fn a_stream_reads_as_a_plain_answer() {
        let mut ids = ChunkIds::after_head(3);
        let dated = Output::Value {
            json: json!({"at":"1970"}),
            meta: BTreeMap::from([("at".to_owned(), json!(["Date"]))]),
        };
        let (shape, meta) = procedure_error("NOT_FOUND", "gone", "a.b");
        let mut text = head_line(3);
        text.extend(result_lines(0, &dated, &mut ids));
        text.extend(result_lines(1, &Output::Undefined, &mut ids));
        text.push_str(&error_line(2, &shape, &meta));
        let (status, answer) = plain_answer(&text, true).unwrap();
        assert_eq!(status, 207);
        assert_eq!(
            answer[0],
            json!({"result":{"data":{"json":{"at":"1970"},"meta":{"values":{"at":["Date"]},"v":1}}}})
        );
        assert_eq!(
            answer[1],
            json!({"result":{"data":{"json":null,"meta":{"values":["undefined"],"v":1}}}})
        );
        assert_eq!(answer[2]["error"]["json"]["message"], "gone");
        let fields = &answer[2]["error"]["meta"]["values"];
        assert_eq!(fields["data.projectNotSetup"], json!(["undefined"]));

        let alone = head_line(1) + &error_line(0, &shape, &meta);
        let (status, answer) = plain_answer(&alone, false).unwrap();
        assert_eq!(
            (status, &answer["error"]["json"]["code"]),
            (404, &json!(-32004))
        );
    }
}
