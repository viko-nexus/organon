//! The project config read as the TypeScript reads it: vectors written by
//! app-rs/scripts/project-config-vectors.ts from smol-toml 1.9.1 and shared/project-config.

use organon_next_host::js;
use organon_next_host::project_config::{
    Environment, Fail, Tab, Toml, default_terminal, from_v1_json, line_column, parse_toml, resolve,
    validate,
};
use serde_json::{Value, json};

fn vectors() -> Value {
    serde_json::from_str(include_str!("project_config_vectors.json"))
        .unwrap_or_else(|e| panic!("vectors: {e}"))
}

/// A parsed value tagged as the vectors tag it: numbers as `String(n)`, tables as entries in
/// JavaScript's key order.
fn tag(v: &Toml) -> Value {
    match v {
        Toml::Str(s) => json!(s),
        Toml::Bool(b) => json!(b),
        Toml::Int(i) => json!({ "number": js::number_to_string(*i as f64) }),
        Toml::Float(f) => {
            let text = if *f == 0.0 && f.is_sign_negative() {
                "-0".to_owned()
            } else {
                js::number_to_string(*f)
            };
            json!({ "number": text })
        }
        Toml::Arr(items) => Value::Array(items.iter().map(tag).collect()),
        Toml::Tab(t) => tag_table(t),
    }
}

fn tag_table(t: &Tab) -> Value {
    let map: serde_json::Map<String, Value> =
        t.iter().map(|(k, v)| (k.to_owned(), tag(v))).collect();
    let entries: Vec<Value> = js::property_order(map)
        .into_iter()
        .map(|(k, v)| json!([k, v]))
        .collect();
    json!({ "table": entries })
}

fn nesting(text: &str) -> usize {
    let (mut depth, mut max) = (0usize, 0usize);
    for c in text.chars() {
        match c {
            '[' | '{' => {
                depth += 1;
                max = max.max(depth);
            }
            ']' | '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    max
}

fn has_date(v: &Value) -> bool {
    match v {
        Value::Object(m) => m.contains_key("date") || m.values().any(has_date),
        Value::Array(items) => items.iter().any(has_date),
        _ => false,
    }
}

#[test]
fn toml_parses_as_smol_toml_parses_it() {
    let vectors = vectors();
    let cases = vectors["toml"].as_array().unwrap_or_else(|| panic!("toml"));
    assert!(cases.len() > 120);
    for case in cases {
        let text = case["text"].as_str().unwrap_or_default();
        match parse_toml(text) {
            Ok(doc) => assert_eq!(tag_table(&doc), case["ok"], "{text:?}"),
            Err(Fail::Toml { message, ptr }) => {
                let (line, column) = line_column(text, ptr);
                assert_eq!(
                    json!({
                        "error": format!("Invalid TOML document: {message}"),
                        "line": line,
                        "column": column,
                    }),
                    json!({ "error": case["error"], "line": case["line"], "column": case["column"] }),
                    "{text:?}"
                );
            }
            // A date stops the Rust parser; the original either read one or refused the file.
            Err(Fail::Date) => assert!(
                case.get("error").is_some() || has_date(&case["ok"]),
                "{text:?}: {case}"
            ),
            // Deep nesting stops it too, wherever the original stops.
            Err(Fail::TooDeep) => assert!(nesting(text) > 64, "{text:?}"),
        }
    }
}

#[test]
fn configs_are_checked_as_zod_checks_them() {
    let vectors = vectors();
    for case in vectors["configs"]
        .as_array()
        .unwrap_or_else(|| panic!("configs"))
    {
        let text = case["text"].as_str().unwrap_or_default();
        let ours = parse_toml(text).ok().and_then(|doc| validate(&doc));
        match &ours {
            Some(config) => assert_eq!(config.json(), case["ok"], "{text:?}"),
            // Refused here: refused there too, or a `__proto__` key left to the original.
            None => assert!(
                case.get("errors").is_some() || text.contains("__proto__"),
                "{text:?} was refused here"
            ),
        }
        let Some(config) = ours else { continue };
        for env in [Environment::Local, Environment::Cloud] {
            let name = if env == Environment::Local {
                "local"
            } else {
                "cloud"
            };
            let r = resolve(&config, None, env);
            let expected = &case["resolved"][name];
            assert_eq!(r.json(), expected["resolved"], "{text:?} {name}");
            assert_eq!(
                default_terminal(&r).map_or(Value::Null, |t| t.json()),
                expected["defaultTerminal"],
                "{text:?} {name}"
            );
        }
    }
}

#[test]
fn a_personal_layer_resolves_as_the_original_resolves_it() {
    let vectors = vectors();
    for case in vectors["locals"]
        .as_array()
        .unwrap_or_else(|| panic!("locals"))
    {
        let parse = |key: &str| {
            parse_toml(case[key].as_str().unwrap_or_default())
                .ok()
                .and_then(|d| validate(&d))
        };
        let (Some(base), Some(local)) = (parse("base"), parse("local")) else {
            assert!(case["resolved"].is_null(), "refused here: {case}");
            continue;
        };
        for (env, name) in [(Environment::Local, "local"), (Environment::Cloud, "cloud")] {
            let r = resolve(&base, Some(&local), env);
            assert_eq!(r.json(), case["resolved"][name]["resolved"], "{name}");
            assert_eq!(
                default_terminal(&r).map_or(Value::Null, |t| t.json()),
                case["resolved"][name]["defaultTerminal"]
            );
        }
    }
}

#[test]
fn v1_json_converts_as_from_v1_json_converts_it() {
    let vectors = vectors();
    for case in vectors["v1"].as_array().unwrap_or_else(|| panic!("v1")) {
        assert_eq!(
            from_v1_json(&case["json"]).json(),
            case["config"],
            "{}",
            case["json"]
        );
    }
}

#[test]
fn json_is_written_as_json_stringify_writes_it() {
    let vectors = vectors();
    for case in vectors["stringify"]
        .as_array()
        .unwrap_or_else(|| panic!("stringify"))
    {
        assert_eq!(
            js::stringify_pretty(&case["value"]),
            case["json"].as_str().unwrap_or_default(),
            "{}",
            case["value"]
        );
    }
}
