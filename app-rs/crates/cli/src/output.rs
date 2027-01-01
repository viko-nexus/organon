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
}

pub struct Flags {
    pub json: bool,
    pub quiet: bool,
}

/// `formatOutput`, without a `display` function (no ported command has one yet). `None` prints
/// nothing.
pub fn format(outcome: &Outcome, flags: &Flags) -> Option<String> {
    let (data, message) = match outcome {
        Outcome::Raw(raw) => return Some(raw.clone()),
        Outcome::Data { data, message } => (data, message),
    };
    if flags.json {
        return data.as_ref().map(stringify_pretty);
    }
    if flags.quiet {
        return Some(extract_ids(data.as_ref()));
    }
    if let Some(message) = message {
        return Some(message.clone());
    }
    data.as_ref().map(stringify_pretty)
}

/// `JSON.stringify(data, null, 2)`.
pub fn stringify_pretty(value: &Value) -> String {
    serde_json::to_string_pretty(&js_value(value)).unwrap_or_default()
}

/// `JSON.stringify(data)`.
fn stringify(value: &Value) -> String {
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
    fn agent_env_vars_turn_json_on() {
        assert!(is_agent_mode(&Env::from([("CLAUDECODE", "1")])));
        assert!(!is_agent_mode(&Env::from([
            ("CLAUDECODE", ""),
            ("HOME", "/x")
        ])));
    }
}
