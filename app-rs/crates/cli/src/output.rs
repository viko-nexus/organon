//! What a command prints (cli-framework `output.ts`, `runner.ts`).

use serde_json::Value;

use crate::Env;

/// `AGENT_ENV_VARS` (parser.ts): set and not empty, `--json` is on unless `--quiet` is given.
const AGENT_ENV_VARS: [&str; 7] = [
    "CLAUDE_CODE",
    "CLAUDECODE",
    "CLAUDE_CODE_ENTRYPOINT",
    "CODEX_CLI",
    "GEMINI_CLI",
    "ORGANON_AGENT",
    "CI",
];

pub fn is_agent_mode(env: &Env) -> bool {
    AGENT_ENV_VARS
        .iter()
        .any(|var| env.get(var).is_some_and(|v| !v.is_empty()))
}

/// A command's result (`CommandResult`).
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// `{ data, message }`: `data` is `None` for `undefined`.
    Data {
        data: Option<Value>,
        message: Option<String>,
    },
    /// `{ raw }`: a document printed as is, also under `--json` and `--quiet`.
    Raw(String),
    /// A result with a command's `display` function: `text` is what it printed for `data`.
    Display { data: Value, text: String },
}

pub struct Flags {
    pub json: bool,
    pub quiet: bool,
}

/// `formatOutput`. `None` prints nothing.
pub fn format(outcome: &Outcome, flags: &Flags) -> Option<String> {
    let (data, message, display) = match outcome {
        Outcome::Raw(raw) => return Some(raw.clone()),
        Outcome::Data { data, message } => (data.as_ref(), message.as_deref(), None),
        Outcome::Display { data, text } => (Some(data), None, Some(text)),
    };
    if flags.json {
        return data.map(stringify_pretty);
    }
    if flags.quiet {
        return Some(extract_ids(data));
    }
    if let Some(text) = display {
        return Some(text.clone());
    }
    // `if (message)`: an empty message falls back to the JSON too.
    if let Some(message) = message.filter(|m| !m.is_empty()) {
        return Some(message.to_owned());
    }
    data.map(stringify_pretty)
}

/// `${value}` in a template literal: `String(value)`, and `undefined` for a missing one.
pub fn js_text(value: Option<&Value>) -> String {
    value.map_or_else(|| "undefined".into(), js_string)
}

/// `String(value)`.
pub fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(_) => match js_number(value.as_f64().unwrap_or_default()) {
            Value::Number(n) => n.to_string(),
            other => other.to_string(),
        },
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                other => js_string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// JavaScript truthiness of a field that may be missing.
pub fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|n| n != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// The length JavaScript gives a string: UTF-16 code units.
pub fn js_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// cli-framework's `table`, for a stdout that is not a terminal: a URL cell is never cut, so no
/// OSC 8 link is needed to keep it whole.
// shortcut: no OSC 8 hyperlinks on a TTY; add them when someone reads tables in a terminal that
// needs them.
pub fn table(data: &Value, columns: &[&str], headers: &[&str], caps: &[usize]) -> String {
    let rows = data.as_array().map(Vec::as_slice).unwrap_or_default();
    if rows.is_empty() {
        return "No results.".into();
    }
    let rows: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            columns
                .iter()
                .enumerate()
                .map(|(i, column)| {
                    let value = column
                        .split('.')
                        .try_fold(row, |at, key| at.as_object()?.get(key));
                    let text = match value {
                        None | Some(Value::Null) => "—".to_owned(),
                        Some(value) => js_string(value),
                    };
                    let cap = caps.get(i).copied().unwrap_or(60);
                    // `/^https?:\/\/\S+$/`
                    let url = ["http://", "https://"].iter().any(|scheme| {
                        text.strip_prefix(scheme).is_some_and(|rest| {
                            !rest.is_empty() && !rest.contains(char::is_whitespace)
                        })
                    });
                    if url || js_len(&text) <= cap {
                        return text;
                    }
                    let units: Vec<u16> = text.encode_utf16().take(cap - 1).collect();
                    format!("{}…", String::from_utf16_lossy(&units))
                })
                .collect()
        })
        .collect();
    let widths: Vec<usize> = headers
        .iter()
        .enumerate()
        .map(|(i, h)| {
            rows.iter()
                .map(|r| js_len(&r[i]))
                .fold(js_len(h), usize::max)
        })
        .collect();
    let line = |cells: Vec<&str>| {
        cells
            .iter()
            .zip(&widths)
            .map(|(cell, width)| {
                format!("{cell}{}", " ".repeat(width.saturating_sub(js_len(cell))))
            })
            .collect::<Vec<_>>()
            .join("  ")
    };
    std::iter::once(line(headers.to_vec()))
        .chain(
            rows.iter()
                .map(|r| line(r.iter().map(String::as_str).collect())),
        )
        .collect::<Vec<_>>()
        .join("\n")
}

/// `JSON.stringify(data, null, 2)`.
pub fn stringify_pretty(value: &Value) -> String {
    serde_json::to_string_pretty(&js_value(value)).unwrap_or_default()
}

/// `JSON.stringify(data)`.
pub fn stringify(value: &Value) -> String {
    serde_json::to_string(&js_value(value)).unwrap_or_default()
}

/// A number as JavaScript prints it: a whole float without its `.0`.
pub fn js_number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 {
        Value::from(n as i64)
    } else {
        Value::from(n)
    }
}

/// Every number of `value` as JavaScript prints it.
fn js_value(value: &Value) -> Value {
    match value {
        Value::Number(n) if n.is_f64() => n.as_f64().map(js_number).unwrap_or(Value::Null),
        Value::Array(items) => Value::Array(items.iter().map(js_value).collect()),
        Value::Object(map) => {
            Value::Object(map.iter().map(|(k, v)| (k.clone(), js_value(v))).collect())
        }
        other => other.clone(),
    }
}

/// `extractIds`: `--quiet` prints ids, one per line.
fn extract_ids(data: Option<&Value>) -> String {
    let Some(data) = data else {
        // JSON.stringify(undefined) is undefined, which prints as nothing.
        return String::new();
    };
    if let Some(items) = data
        .get("items")
        .filter(|items| items.is_array() && data.get("nextCursor").is_some())
    {
        return extract_ids(Some(items));
    }
    let id = |v: &Value| match v {
        Value::String(s) => s.clone(),
        other => stringify(other),
    };
    match data {
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::String(s) => s.clone(),
                Value::Object(map) if map.contains_key("id") => id(&map["id"]),
                other => stringify(other),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Object(map) if map.contains_key("id") => id(&map["id"]),
        other => stringify(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn data(value: Value, message: Option<&str>) -> Outcome {
        Outcome::Data {
            data: Some(value),
            message: message.map(str::to_owned),
        }
    }

    const TEXT: Flags = Flags {
        json: false,
        quiet: false,
    };
    const JSON: Flags = Flags {
        json: true,
        quiet: false,
    };
    const QUIET: Flags = Flags {
        json: false,
        quiet: true,
    };

    #[test]
    fn json_is_two_space_pretty_with_js_numbers() {
        let outcome = data(
            json!({ "a": [], "b": {}, "n": 5.0, "f": 1.5, "list": [1] }),
            Some("m"),
        );
        assert_eq!(
            format(&outcome, &JSON).unwrap(),
            "{\n  \"a\": [],\n  \"b\": {},\n  \"n\": 5,\n  \"f\": 1.5,\n  \"list\": [\n    1\n  ]\n}"
        );
        assert_eq!(format(&outcome, &TEXT).unwrap(), "m");
        assert_eq!(
            format(&data(json!({ "x": 1 }), None), &TEXT).unwrap(),
            "{\n  \"x\": 1\n}"
        );
        let undefined = Outcome::Data {
            data: None,
            message: None,
        };
        assert_eq!(format(&undefined, &JSON), None);
        assert_eq!(
            format(&Outcome::Raw("doc".into()), &JSON).as_deref(),
            Some("doc")
        );
    }

    #[test]
    fn quiet_prints_ids() {
        let list = data(json!([{ "id": "a" }, "b", { "id": 3 }, { "x": 1 }]), None);
        assert_eq!(format(&list, &QUIET).unwrap(), "a\nb\n3\n{\"x\":1}");
        let page = data(
            json!({ "items": [{ "id": "p" }], "nextCursor": null }),
            None,
        );
        assert_eq!(format(&page, &QUIET).unwrap(), "p");
        assert_eq!(
            format(&data(json!({ "running": false }), Some("m")), &QUIET).unwrap(),
            "{\"running\":false}"
        );
    }

    #[test]
    fn table_pads_caps_and_keeps_urls() {
        let rows = json!([
            { "a": "abcdef", "b": null, "u": "https://example.test/a/long/path", "n": { "x": 2 } },
            { "a": "é", "b": [1, null, true], "u": "x", "n": {} },
        ]);
        assert_eq!(
            table(
                &rows,
                &["a", "b", "u", "n.x"],
                &["A", "BB", "U", "X"],
                &[4, 60, 5]
            ),
            "A     BB       U                                 X\nabc…  —        https://example.test/a/long/path  2\né     1,,true  x                                 —"
        );
        assert_eq!(table(&json!([]), &["a"], &["A"], &[]), "No results.");
        let shown = Outcome::Display {
            data: json!([{ "id": "a" }]),
            text: "T".into(),
        };
        assert_eq!(format(&shown, &TEXT).as_deref(), Some("T"));
        assert_eq!(format(&shown, &QUIET).as_deref(), Some("a"));
        let empty = data(json!({ "x": 1 }), Some(""));
        assert_eq!(format(&empty, &TEXT).unwrap(), "{\n  \"x\": 1\n}");
    }

    #[test]
    fn agent_env_vars_turn_json_on() {
        assert!(is_agent_mode(&Env::from([("CLAUDECODE", "1")])));
        assert!(!is_agent_mode(&Env::from([
            ("CLAUDECODE", ""),
            ("HOME", "/x")
        ])));
    }
}
