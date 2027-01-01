//! `organon config check` (commands/config/check, lib/config-check.ts).

use serde_json::{Value, json};

use crate::output::Outcome;
use crate::spec::Cmd;
use crate::{Env, Failure};

pub fn specs() -> Vec<Cmd> {
    vec![Cmd::command(
        "check",
        "Validate the config file under ~/.organon before a hand edit or a bad restore surfaces as an auth failure; exits 1 on an error",
    )]
}

fn issue(severity: &str, message: String) -> Value {
    json!({ "severity": severity, "message": message })
}

fn non_empty(value: &Value) -> bool {
    value.as_str().is_some_and(|s| !s.trim().is_empty())
}

/// `checkConfig`: `raw` is the file's text, `None` when there is none.
fn check(raw: Option<&str>, path: &str) -> Value {
    let result = |exists: bool, valid: bool, logged_in: bool, issues: Vec<Value>| json!({ "path": path, "exists": exists, "valid": valid, "loggedIn": logged_in, "issues": issues });
    let Some(raw) = raw else {
        return result(false, true, false, Vec::new());
    };
    let parsed: Value = match serde_json::from_str(raw) {
        Ok(parsed) => parsed,
        Err(e) => {
            // shortcut: serde's wording, not JavaScriptCore's, after "JSON Parse error:".
            let detail = format!("JSON Parse error: {e}");
            return result(
                true,
                false,
                false,
                vec![issue("error", format!("Invalid JSON: {detail}"))],
            );
        }
    };
    let Some(map) = parsed.as_object() else {
        return result(
            true,
            false,
            false,
            vec![issue(
                "error",
                "Top-level value must be a JSON object".into(),
            )],
        );
    };
    let mut issues = Vec::new();
    let mut logged_in = false;
    for (key, value) in map {
        match key.as_str() {
            "apiKey" if !non_empty(value) => {
                issues.push(issue("error", "`apiKey` must be a non-empty string".into()));
            }
            "apiKey" => {
                if !value.as_str().is_some_and(|k| k.starts_with("sk_")) {
                    issues.push(issue(
                        "warning",
                        "`apiKey` does not look like a Organon API key (expected an sk_ prefix)"
                            .into(),
                    ));
                }
                logged_in = true;
            }
            "organizationId" if !non_empty(value) => {
                issues.push(issue(
                    "error",
                    "`organizationId` must be a non-empty string".into(),
                ));
            }
            "organizationId" => {}
            _ => issues.push(issue(
                "warning",
                format!("Unknown key \"{key}\" (this CLI version ignores it)"),
            )),
        }
    }
    if !logged_in && !map.contains_key("apiKey") {
        issues.push(issue(
            "warning",
            "No `apiKey`: this file holds no login".into(),
        ));
    }
    let valid = !issues.iter().any(|i| i["severity"] == "error");
    result(true, valid, logged_in, issues)
}

fn describe(result: &Value) -> String {
    let path = result["path"].as_str().unwrap_or_default();
    if result["exists"] != true {
        return format!("{path}: no config file (not logged in)");
    }
    let status = if result["valid"] == true {
        "valid"
    } else {
        "INVALID"
    };
    let login = if result["loggedIn"] == true {
        ""
    } else {
        " (not logged in)"
    };
    std::iter::once(format!("{path}: {status}{login}"))
        .chain(result["issues"].as_array().into_iter().flatten().map(|i| {
            format!(
                "  [{}] {}",
                i["severity"].as_str().unwrap_or_default(),
                i["message"].as_str().unwrap_or_default()
            )
        }))
        .collect::<Vec<_>>()
        .join("\n")
}

/// No middleware; exits 1 when the file has an error, after printing the result.
pub fn run(env: &Env) -> Result<Outcome, Failure> {
    let path = crate::context::config_path(&env.app_home());
    let shown = path.display().to_string();
    let result = match std::fs::read_to_string(&path) {
        Ok(raw) => check(Some(&raw), &shown),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => check(None, &shown),
        Err(e) => json!({
            "path": shown, "exists": true, "valid": false, "loggedIn": false,
            "issues": [issue("error", format!("Could not read the file: {}", super::automations::read_error(&shown, &e)))],
        }),
    };
    if result["valid"] != true {
        crate::set_exit_code(1);
    }
    Ok(Outcome::Data {
        message: Some(describe(&result)),
        data: Some(result),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_files_are_checked_as_the_ts_cli_checks_them() {
        let check = |raw: &str| check(Some(raw), "/c.json");
        assert_eq!(
            describe(&check(r#"{"apiKey":"k","organizationId":" ","extra":1}"#)),
            "/c.json: INVALID\n  [warning] `apiKey` does not look like a Organon API key (expected an sk_ prefix)\n  [error] `organizationId` must be a non-empty string\n  [warning] Unknown key \"extra\" (this CLI version ignores it)"
        );
        let ok = check(r#"{"apiKey":"sk_live_x","organizationId":"o"}"#);
        assert_eq!(
            (ok["valid"].clone(), ok["loggedIn"].clone()),
            (json!(true), json!(true))
        );
        assert_eq!(describe(&ok), "/c.json: valid");
        assert_eq!(
            describe(&check(r#"{"organizationId":"o"}"#)),
            "/c.json: valid (not logged in)\n  [warning] No `apiKey`: this file holds no login"
        );
        assert_eq!(
            describe(&check(r#"{"apiKey":""}"#)),
            "/c.json: INVALID (not logged in)\n  [error] `apiKey` must be a non-empty string"
        );
        assert_eq!(
            describe(&check("[]")),
            "/c.json: INVALID (not logged in)\n  [error] Top-level value must be a JSON object"
        );
        assert!(describe(&check("{")).starts_with(
            "/c.json: INVALID (not logged in)\n  [error] Invalid JSON: JSON Parse error:"
        ));
    }
}
