//! Recording what the original host-service answers, and replaying it against the front door.
//!
//! A call file holds one `{"path", "input"?, "auth"?}` per line. `record` sends each call to
//! the original twice and writes a case with the outcome and the JSON pointers that differed
//! between the two runs (`noise`). `replay` sends the same calls to a target and compares,
//! skipping noise and the pointers in a normalization file (`{"<path>": {"<pointer>": "why"}}`).

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::trpc::{self, Outcome, Output};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CallSpec {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Value>,
    #[serde(default = "yes")]
    pub auth: bool,
    /// Extra request headers, such as `x-organon-user-id`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Case {
    #[serde(flatten)]
    pub call: CallSpec,
    pub outcome: Value,
    #[serde(default)]
    pub noise: Vec<String>,
}

pub fn outcome_json(outcome: &Outcome) -> Value {
    match outcome {
        Outcome::Result(Output::Undefined) => json!({ "result": { "undefined": true } }),
        Outcome::Result(Output::Value { json, meta }) if meta.is_empty() => {
            json!({ "result": { "json": json } })
        }
        Outcome::Result(Output::Value { json, meta }) => {
            json!({ "result": { "json": json, "meta": meta } })
        }
        Outcome::Iterable(yields) => json!({ "iterable": yields }),
        Outcome::Error(shape, meta) if meta.is_empty() => json!({ "error": shape }),
        Outcome::Error(shape, meta) => json!({ "error": shape, "errorMeta": meta }),
    }
}

/// Calls one procedure as `httpBatchStreamLink` does and decodes the stream. The HTTP status and
/// content type are part of the outcome, so a failing server cannot match by accident.
pub async fn call(
    client: &reqwest::Client,
    base: &str,
    secret: &str,
    spec: &CallSpec,
) -> Result<Value> {
    let body = match &spec.input {
        Some(input) => json!({ "0": input }),
        None => json!({}),
    };
    let mut request = client
        .post(format!(
            "{}/trpc/{}?batch=1",
            base.trim_end_matches('/'),
            spec.path
        ))
        .header("trpc-accept", "application/jsonl")
        .header("content-type", "application/json")
        .body(body.to_string());
    if spec.auth {
        request = request.bearer_auth(secret);
    }
    for (name, value) in &spec.headers {
        request = request.header(name, value);
    }
    let response = request.send().await?;
    let http = json!({
        "status": response.status().as_u16(),
        "contentType": response.headers().get("content-type").and_then(|v| v.to_str().ok()),
    });
    let text = response.text().await?;
    let outcomes = trpc::decode_stream(&text).map_err(|e| anyhow::anyhow!("{e}: {text}"))?;
    let outcome = outcomes.first().context("no outcome in the stream")?;
    let mut value = outcome_json(outcome);
    if let Value::Object(map) = &mut value {
        map.insert("http".into(), http);
    }
    Ok(value)
}

/// JSON pointers where `a` and `b` differ.
pub fn differences(a: &Value, b: &Value) -> Vec<String> {
    fn walk(a: &Value, b: &Value, at: String, out: &mut Vec<String>) {
        match (a, b) {
            (Value::Object(x), Value::Object(y)) => {
                let keys: std::collections::BTreeSet<&String> = x.keys().chain(y.keys()).collect();
                for key in keys {
                    let next = format!("{at}/{}", key.replace('~', "~0").replace('/', "~1"));
                    match (x.get(key), y.get(key)) {
                        (Some(p), Some(q)) => walk(p, q, next, out),
                        _ => out.push(next),
                    }
                }
            }
            (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
                for (i, (p, q)) in x.iter().zip(y).enumerate() {
                    walk(p, q, format!("{at}/{i}"), out);
                }
            }
            _ if a == b => {}
            _ => out.push(at),
        }
    }
    let mut out = Vec::new();
    walk(a, b, String::new(), &mut out);
    out
}

fn read_lines<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<Vec<T>> {
    let text = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).with_context(|| format!("bad line: {l}")))
        .collect()
}

/// Replaces `${NAME}` in every string of a call with the environment variable `NAME`, so a
/// call file can name machine-specific paths and ids without holding them.
fn expand(value: &mut Value) -> Result<()> {
    match value {
        Value::String(text) => {
            while let Some(start) = text.find("${") {
                let end = text[start..].find('}').context("unclosed ${ in a call")? + start;
                let name = &text[start + 2..end];
                let with = std::env::var(name).with_context(|| format!("{name} is not set"))?;
                text.replace_range(start..=end, &with);
            }
        }
        Value::Array(items) => items.iter_mut().try_for_each(expand)?,
        Value::Object(map) => map.values_mut().try_for_each(expand)?,
        _ => {}
    }
    Ok(())
}

pub async fn record(base: &str, secret: &str, calls: &Path, out: &Path) -> Result<()> {
    let client = reqwest::Client::new();
    let mut lines = String::new();
    for mut spec in read_lines::<CallSpec>(calls)? {
        if let Some(input) = spec.input.as_mut() {
            expand(input)?;
        }
        let first = call(&client, base, secret, &spec).await?;
        let second = call(&client, base, secret, &spec).await?;
        let noise = differences(&first, &second);
        let case = Case {
            call: spec,
            outcome: first,
            noise,
        };
        lines.push_str(&serde_json::to_string(&case)?);
        lines.push('\n');
    }
    std::fs::write(out, lines)?;
    Ok(())
}

pub type Normalize = BTreeMap<String, BTreeMap<String, String>>;

/// Replays every case against `base`. Returns the number of cases that matched.
pub async fn replay(
    base: &str,
    secret: &str,
    cases: &Path,
    normalize: Option<&Path>,
) -> Result<usize> {
    let client = reqwest::Client::new();
    let normalize: Normalize = match normalize {
        Some(path) => serde_json::from_str(&std::fs::read_to_string(path)?)?,
        None => Normalize::new(),
    };
    if let Some(path) = normalize
        .iter()
        .find(|(_, pointers)| pointers.keys().any(|p| p.is_empty() || p == "/"))
        .map(|(path, _)| path)
    {
        bail!("normalize for {path} skips the whole result; name the fields instead");
    }
    let cases = read_lines::<Case>(cases)?;
    let mut matched = 0;
    for case in &cases {
        let actual = call(&client, base, secret, &case.call).await?;
        let ignored: Vec<String> = case
            .noise
            .iter()
            .cloned()
            .chain(
                normalize
                    .get(&case.call.path)
                    .into_iter()
                    .flat_map(|m| m.keys().map(|p| format!("/result/json{p}"))),
            )
            .collect();
        let left: Vec<String> = differences(&case.outcome, &actual)
            .into_iter()
            .filter(|d| !skipped(d, &ignored, &case.outcome, &actual))
            .collect();
        if left.is_empty() {
            matched += 1;
            println!("{}", json!({ "path": case.call.path, "match": true }));
        } else {
            println!(
                "{}",
                json!({ "path": case.call.path, "match": false, "differences": left, "expected": case.outcome, "actual": actual })
            );
        }
    }
    println!("{}", json!({ "matched": matched, "cases": cases.len() }));
    if matched != cases.len() {
        bail!("{} of {} cases differ", cases.len() - matched, cases.len());
    }
    Ok(matched)
}

/// A difference at a skipped pointer still counts when the kind of value changed: a number that
/// became a string, or a field that appeared or went away.
fn skipped(at: &str, ignored: &[String], expected: &Value, actual: &Value) -> bool {
    let kind = |v: Option<&Value>| match v {
        None => "missing",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "bool",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(Value::Array(_)) => "array",
        Some(Value::Object(_)) => "object",
    };
    ignored
        .iter()
        .any(|i| at == i || at.starts_with(&format!("{i}/")))
        && kind(expected.pointer(at)) == kind(actual.pointer(at))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skipped_pointer_still_catches_a_change_of_kind() {
        let expected = json!({"result": {"json": {"pid": 1}}});
        let ignored = vec!["/result/json/pid".to_owned()];
        let same_kind = json!({"result": {"json": {"pid": 2}}});
        let other_kind = json!({"result": {"json": {"pid": "2"}}});
        let missing = json!({"result": {"json": {}}});
        assert!(skipped("/result/json/pid", &ignored, &expected, &same_kind));
        assert!(!skipped(
            "/result/json/pid",
            &ignored,
            &expected,
            &other_kind
        ));
        assert!(!skipped("/result/json/pid", &ignored, &expected, &missing));
    }

    #[test]
    fn finds_the_pointers_that_differ() {
        let a = json!({"result": {"json": {"pid": 1, "list": [1, 2], "same": "x", "a/b": 1}}});
        let b = json!({"result": {"json": {"pid": 2, "list": [1, 3], "same": "x", "extra": true, "a/b": 2}}});
        assert_eq!(
            differences(&a, &b),
            [
                "/result/json/a~1b",
                "/result/json/extra",
                "/result/json/list/1",
                "/result/json/pid"
            ]
        );
        assert!(differences(&a, &a).is_empty());
    }
}
