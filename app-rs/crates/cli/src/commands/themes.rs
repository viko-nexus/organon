//! `organon settings theme` (commands/settings/theme, lib/settings/app-state.ts): `themeState` in
//! `app-state.json`, and the theme import of `@organon/shared/themes` (`import.ts`,
//! `editor-theme.ts`) with the culori colour maths it needs.

use std::os::unix::fs::OpenOptionsExt;
use std::sync::OnceLock;

use organon_host_client::CliError;
use serde_json::{Map, Value, json};

use crate::output::{Outcome, table};
use crate::parse::Invocation;
use crate::spec::{Arg, Cmd, Opt};
use crate::{Env, Failure};

const SYSTEM: &str = "system";
const DEFAULT_THEME: &str = "dark";
const THEME_EFFECT: &str = "Restart the Organon desktop app to apply. Quit it first if it's running; otherwise the app may overwrite this change.";
const APPLIED: &str = "Applied to the running desktop app.";
/// `MAX_THEME_FILE_SIZE`: the desktop UI's import limit.
const MAX_FILE: u64 = 256 * 1024;
const MAX_CSS: usize = 64 * 1024;

pub fn specs() -> Vec<Cmd> {
    vec![
        Cmd::command(
            "export",
            "Export a theme (built-in or custom) as JSON — a starting point for custom themes",
        )
        .arg(Arg::positional("id", "Theme id (see: settings theme list)").required())
        .opt(Opt::string("out").desc("Write to a file instead of stdout")),
        Cmd::command("get", "Print the active desktop theme"),
        Cmd::command(
            "import",
            "Import custom themes from a JSON file (single theme, array, or { themes: [...] })",
        )
        .arg(Arg::positional("file", "Path to a theme JSON file").required()),
        Cmd::command(
            "list",
            "List available themes (built-in, custom, and system)",
        ),
        Cmd::command("remove", "Remove a custom theme")
            .arg(Arg::positional("id", "Custom theme id (built-ins can't be removed)").required()),
        Cmd::command("set", "Set the active desktop theme")
            .arg(Arg::positional(
                "theme",
                "Theme id, or \"system\" to follow the OS appearance (see: settings theme list)",
            ))
            .opt(
                Opt::string("system-light")
                    .desc("Theme used for OS light mode when the active theme is \"system\""),
            )
            .opt(
                Opt::string("system-dark")
                    .desc("Theme used for OS dark mode when the active theme is \"system\""),
            ),
    ]
}

/// `themes.json`: `builtInThemes` and `getDefaultTerminalColors`, as the TS module has them.
fn data() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| serde_json::from_str(include_str!("themes.json")).unwrap())
}

fn built_in() -> &'static [Value] {
    data()["builtIn"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn built_in_theme(id: &str) -> Option<&'static Value> {
    built_in().iter().find(|t| t["id"] == id)
}

fn id_of(theme: &Value) -> Option<&str> {
    theme.get("id").and_then(Value::as_str)
}

fn defaults() -> Map<String, Value> {
    let Value::Object(map) = json!({
        "activeThemeId": DEFAULT_THEME, "customThemes": [],
        "systemLightThemeId": "light", "systemDarkThemeId": DEFAULT_THEME,
    }) else {
        unreachable!()
    };
    map
}

fn app_state_path(env: &Env) -> std::path::PathBuf {
    env.app_home().join("app-state.json")
}

/// `readAppState`.
fn read_app_state(env: &Env) -> Result<Map<String, Value>, CliError> {
    let path = app_state_path(env);
    let shown = path.display();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Err(CliError::new(
            format!("Organon app state not found at {shown}"),
            Some("Launch the Organon desktop app once on this machine first."),
        ));
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err(CliError::new(
            format!("Organon app state at {shown} is not a JSON object"),
            None,
        )),
        Err(_) => Err(CliError::new(
            format!("Organon app state at {shown} is not valid JSON"),
            Some("The desktop app rewrites it on next launch; retry after opening the app."),
        )),
    }
}

/// `{ ...a, ...b }`.
fn spread(mut a: Map<String, Value>, b: Option<&Value>) -> Map<String, Value> {
    for (k, v) in b.and_then(Value::as_object).into_iter().flatten() {
        a.insert(k.clone(), v.clone());
    }
    a
}

/// `readThemeState`: custom themes without a string id are left out.
fn read_state(env: &Env) -> Result<Map<String, Value>, CliError> {
    let app = read_app_state(env)?;
    let mut state = spread(defaults(), app.get("themeState"));
    let custom: Vec<Value> = app
        .get("themeState")
        .and_then(|s| s.get("customThemes"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|t| t.is_object() && id_of(t).is_some())
        .cloned()
        .collect();
    state.insert("customThemes".into(), Value::Array(custom));
    Ok(state)
}

fn field<'a>(state: &'a Map<String, Value>, key: &str) -> &'a Value {
    state.get(key).unwrap_or(&Value::Null)
}

fn text(state: &Map<String, Value>, key: &str) -> String {
    crate::output::js_text(state.get(key))
}

fn custom(state: &Map<String, Value>) -> &[Value] {
    field(state, "customThemes")
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// `writeThemeState`: the patch merged into `themeState`, every other field of the file kept;
/// whether a running app took the nudge.
async fn write_state(
    env: &Env,
    patch: Map<String, Value>,
) -> Result<(Map<String, Value>, bool), CliError> {
    let mut app = read_app_state(env)?;
    let state = spread(
        spread(defaults(), app.get("themeState")),
        Some(&Value::Object(patch)),
    );
    app.insert("themeState".into(), Value::Object(state.clone()));
    let path = app_state_path(env);
    let target = std::fs::canonicalize(&path).unwrap_or(path);
    let temp = target.with_file_name(format!(
        ".{}.{}.app-state.tmp",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default(),
        std::process::id()
    ));
    let io = |e: std::io::Error| CliError::new(e.to_string(), None);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)
        .and_then(|mut f| {
            std::io::Write::write_all(
                &mut f,
                crate::output::stringify_pretty(&Value::Object(app)).as_bytes(),
            )?;
            f.sync_all()
        })
        .map_err(io)?;
    if let Err(e) = std::fs::rename(&temp, &target) {
        let _ = std::fs::remove_file(&temp);
        return Err(io(e));
    }
    Ok((state, super::settings::notify(env).await))
}

/// `listThemeChoices`.
fn choices(state: &Map<String, Value>) -> Vec<Value> {
    let mut out = vec![json!({
        "id": SYSTEM, "name": "System (follows OS appearance)", "type": "auto", "source": "system",
    })];
    out.extend(built_in().iter().map(
        |t| json!({ "id": t["id"], "name": t["name"], "type": t["type"], "source": "built-in" }),
    ));
    out.extend(
        custom(state)
            .iter()
            .filter(|t| built_in_theme(id_of(t).unwrap_or_default()).is_none())
            .map(|t| {
                let or = |k: &str, d: Value| t.get(k).filter(|v| !v.is_null()).cloned().unwrap_or(d);
                json!({ "id": t["id"], "name": or("name", t["id"].clone()), "type": or("type", json!("unknown")), "source": "custom" })
            }),
    );
    out
}

/// `requireThemeId`.
fn require_id(
    state: &Map<String, Value>,
    id: &str,
    allow_system: bool,
) -> Result<String, CliError> {
    let choices: Vec<Value> = choices(state)
        .into_iter()
        .filter(|c| allow_system || c["source"] != SYSTEM)
        .collect();
    if choices.iter().any(|c| c["id"] == id) {
        return Ok(id.to_owned());
    }
    let ids: Vec<&str> = choices.iter().filter_map(id_of).collect();
    Err(CliError::new(
        format!("Unknown theme: {id}"),
        Some(&format!("Available: {}", ids.join(", "))),
    ))
}

fn mappings(state: &Map<String, Value>) -> Value {
    json!({
        "activeThemeId": field(state, "activeThemeId"),
        "systemLightThemeId": field(state, "systemLightThemeId"),
        "systemDarkThemeId": field(state, "systemDarkThemeId"),
    })
}

pub fn get(env: &Env) -> Result<Outcome, Failure> {
    let state = read_state(env)?;
    let suffix = if field(&state, "activeThemeId") == SYSTEM {
        format!(
            " (light: {}, dark: {})",
            text(&state, "systemLightThemeId"),
            text(&state, "systemDarkThemeId")
        )
    } else {
        String::new()
    };
    Ok(Outcome::Data {
        message: Some(format!("{}{suffix}", text(&state, "activeThemeId"))),
        data: Some(mappings(&state)),
    })
}

pub fn list(env: &Env) -> Result<Outcome, Failure> {
    let state = read_state(env)?;
    let themes: Vec<Value> = choices(&state)
        .into_iter()
        .map(|mut c| {
            let active = c["id"] == *field(&state, "activeThemeId");
            c["active"] = json!(if active { "*" } else { "" });
            c
        })
        .collect();
    let text = table(
        &Value::Array(themes.clone()),
        &["id", "name", "type", "source", "active"],
        &["ID", "NAME", "TYPE", "SOURCE", "ACTIVE"],
        &[],
    );
    let mut data = mappings(&state);
    data["themes"] = Value::Array(themes);
    Ok(Outcome::Display { data, text })
}

pub async fn set(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let theme = invocation.arg("theme").filter(|t| !t.is_empty());
    let light = invocation.string("system-light").filter(|t| !t.is_empty());
    let dark = invocation.string("system-dark").filter(|t| !t.is_empty());
    if theme.is_none() && light.is_none() && dark.is_none() {
        return Err(CliError::new(
            "Nothing to change",
            Some("Pass a theme id, --system-light, or --system-dark. See: organon settings theme list"),
        )
        .into());
    }
    let state = read_state(env)?;
    let mut patch = Map::new();
    if let Some(theme) = theme {
        patch.insert(
            "activeThemeId".into(),
            json!(require_id(&state, theme, true)?),
        );
    }
    if let Some(light) = light {
        patch.insert(
            "systemLightThemeId".into(),
            json!(require_id(&state, light, false)?),
        );
    }
    if let Some(dark) = dark {
        patch.insert(
            "systemDarkThemeId".into(),
            json!(require_id(&state, dark, false)?),
        );
    }
    let active = patch.contains_key("activeThemeId");
    let (next, refreshed) = write_state(env, patch).await?;
    let summary = if active {
        format!("Theme set to {}.", text(&next, "activeThemeId"))
    } else {
        format!(
            "Updated system theme mappings (light: {}, dark: {}).",
            text(&next, "systemLightThemeId"),
            text(&next, "systemDarkThemeId")
        )
    };
    Ok(Outcome::Data {
        message: Some(format!(
            "{summary} {}",
            if refreshed { APPLIED } else { THEME_EFFECT }
        )),
        data: Some(mappings(&next)),
    })
}

pub async fn import(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let file = invocation.arg("file").unwrap_or_default();
    let Ok(metadata) = std::fs::metadata(file) else {
        return Err(CliError::new(format!("Theme file not found: {file}"), None).into());
    };
    if metadata.len() > MAX_FILE {
        return Err(CliError::new("Theme file too large", Some("Maximum size is 256 KB.")).into());
    }
    let content = std::fs::read_to_string(file).map_err(|e| CliError::new(e.to_string(), None))?;
    let (themes, issues) = parse_theme_file(&content)
        .map_err(|error| CliError::new(format!("Could not import themes: {error}"), None))?;
    let state = read_state(env)?;
    let ids: Vec<&str> = themes.iter().filter_map(id_of).collect();
    let mut next: Vec<Value> = custom(&state)
        .iter()
        .filter(|t| !ids.contains(&id_of(t).unwrap_or_default()))
        .cloned()
        .collect();
    next.extend(themes.iter().map(|t| {
        let mut t = t.clone();
        t["isCustom"] = json!(true);
        t["isBuiltIn"] = json!(false);
        t
    }));
    let mut patch = Map::new();
    patch.insert("customThemes".into(), Value::Array(next));
    let (_, refreshed) = write_state(env, patch).await?;
    let issue_suffix = if issues.is_empty() {
        String::new()
    } else {
        format!(" Skipped: {}.", issues.join("; "))
    };
    Ok(Outcome::Data {
        message: Some(format!(
            "Imported {} theme{}: {}.{issue_suffix} Activate with: organon settings theme set <id>. {}",
            ids.len(),
            if ids.len() == 1 { "" } else { "s" },
            ids.join(", "),
            if refreshed {
                super::settings::REFRESHED
            } else {
                THEME_EFFECT
            },
        )),
        data: Some(json!({ "imported": ids, "issues": issues })),
    })
}

pub fn export(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let id = invocation.arg("id").unwrap_or_default();
    let found = match built_in_theme(id) {
        Some(theme) => Some(theme.clone()),
        None => custom(&read_state(env)?)
            .iter()
            .find(|t| id_of(t) == Some(id))
            .cloned(),
    };
    let Some(mut theme) = found else {
        return Err(CliError::new(
            format!("Unknown theme: {id}"),
            Some("Run: organon settings theme list"),
        )
        .into());
    };
    // Exports are starters for custom themes: they do not claim `isBuiltIn`.
    if let Some(map) = theme.as_object_mut() {
        map.shift_remove("isBuiltIn");
    }
    let text = crate::output::stringify_pretty(&theme);
    let Some(out) = invocation.string("out").filter(|o| !o.is_empty()) else {
        return Ok(Outcome::Data {
            data: Some(theme),
            message: Some(text),
        });
    };
    std::fs::write(out, format!("{text}\n")).map_err(|e| {
        CliError::new(
            format!(
                "Could not write {out} ({})",
                super::automations::read_error(out, &e)
            ),
            None,
        )
    })?;
    Ok(Outcome::Data {
        message: Some(format!(
            "Exported \"{}\" to {out}. Edit it, then: organon settings theme import '{out}'",
            crate::output::js_text(theme.get("id"))
        )),
        data: Some(theme),
    })
}

pub async fn remove(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let id = invocation.arg("id").unwrap_or_default();
    let state = read_state(env)?;
    let themes = custom(&state);
    if !themes.iter().any(|t| id_of(t) == Some(id)) {
        let ids: Vec<&str> = themes.iter().filter_map(id_of).collect();
        let hint = if ids.is_empty() {
            "There are no custom themes installed.".to_owned()
        } else {
            format!(
                "Custom themes: {} (built-ins can't be removed)",
                ids.join(", ")
            )
        };
        return Err(CliError::new(format!("No custom theme with id: {id}"), Some(&hint)).into());
    }
    let or = |key: &str, fallback: &str| {
        if field(&state, key) == id {
            json!(fallback)
        } else {
            field(&state, key).clone()
        }
    };
    let mut patch = Map::new();
    patch.insert(
        "customThemes".into(),
        Value::Array(
            themes
                .iter()
                .filter(|t| id_of(t) != Some(id))
                .cloned()
                .collect(),
        ),
    );
    patch.insert("activeThemeId".into(), or("activeThemeId", DEFAULT_THEME));
    patch.insert(
        "systemLightThemeId".into(),
        or("systemLightThemeId", "light"),
    );
    patch.insert(
        "systemDarkThemeId".into(),
        or("systemDarkThemeId", DEFAULT_THEME),
    );
    let (next, refreshed) = write_state(env, patch).await?;
    Ok(Outcome::Data {
        message: Some(format!(
            "Removed custom theme \"{id}\". Active theme: {}. {}",
            text(&next, "activeThemeId"),
            if refreshed { APPLIED } else { THEME_EFFECT }
        )),
        data: Some(json!({ "removed": id, "activeThemeId": field(&next, "activeThemeId") })),
    })
}

// ---- import.ts ----

fn js_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

const UI_KEYS: &[&str] = &[
    "background",
    "foreground",
    "card",
    "cardForeground",
    "popover",
    "popoverForeground",
    "primary",
    "primaryForeground",
    "secondary",
    "secondaryForeground",
    "muted",
    "mutedForeground",
    "accent",
    "accentForeground",
    "tertiary",
    "tertiaryActive",
    "destructive",
    "destructiveForeground",
    "warning",
    "warningForeground",
    "border",
    "input",
    "ring",
    "sidebar",
    "sidebarForeground",
    "sidebarPrimary",
    "sidebarPrimaryForeground",
    "sidebarAccent",
    "sidebarAccentForeground",
    "sidebarBorder",
    "sidebarRing",
    "chart1",
    "chart2",
    "chart3",
    "chart4",
    "chart5",
    "highlightMatch",
    "highlightActive",
    "highlight",
    "highlightForeground",
];
const TERMINAL_KEYS: &[&str] = &[
    "background",
    "foreground",
    "cursor",
    "cursorAccent",
    "selectionBackground",
    "selectionForeground",
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "white",
    "brightBlack",
    "brightRed",
    "brightGreen",
    "brightYellow",
    "brightBlue",
    "brightMagenta",
    "brightCyan",
    "brightWhite",
];
const EDITOR_COLOR_KEYS: &[&str] = &[
    "background",
    "foreground",
    "border",
    "cursor",
    "gutterBackground",
    "gutterForeground",
    "activeLine",
    "selection",
    "search",
    "searchActive",
    "panel",
    "panelBorder",
    "panelInputBackground",
    "panelInputForeground",
    "panelInputBorder",
    "panelButtonBackground",
    "panelButtonForeground",
    "panelButtonBorder",
    "diffBuffer",
    "diffHover",
    "diffSeparator",
    "addition",
    "deletion",
    "modified",
];
const SYNTAX_KEYS: &[&str] = &[
    "plainText",
    "comment",
    "keyword",
    "string",
    "number",
    "functionCall",
    "variableName",
    "typeName",
    "className",
    "constant",
    "regexp",
    "tagName",
    "attributeName",
    "invalid",
    "operator",
    "punctuation",
    "property",
    "parameter",
    "heading",
    "link",
];

/// zod's first issue for an optional object of optional strings (passthrough).
fn strings_issue(value: Option<&Value>, keys: &[&str]) -> Option<String> {
    let value = value?;
    let Some(map) = value.as_object() else {
        return Some(format!(
            "Invalid input: expected object, received {}",
            js_type(value)
        ));
    };
    keys.iter().find_map(|k| {
        map.get(*k)
            .filter(|v| !v.is_string())
            .map(|v| format!("Invalid input: expected string, received {}", js_type(v)))
    })
}

/// `themeConfigSchema.safeParse`: the first issue's message, as zod words it.
fn config_issue(entry: &Value) -> Option<String> {
    let Some(map) = entry.as_object() else {
        return Some(format!(
            "Invalid input: expected object, received {}",
            js_type(entry)
        ));
    };
    for key in ["id", "name", "author", "version", "description"] {
        if let Some(v) = map.get(key).filter(|v| !v.is_string()) {
            return Some(format!(
                "Invalid input: expected string, received {}",
                js_type(v)
            ));
        }
    }
    if map.get("type").is_some_and(|t| t != "dark" && t != "light") {
        return Some("Invalid option: expected one of \"dark\"|\"light\"".into());
    }
    strings_issue(map.get("ui"), UI_KEYS)
        .or_else(|| strings_issue(map.get("terminal"), TERMINAL_KEYS))
        .or_else(|| strings_issue(map.get("colors"), TERMINAL_KEYS))
        .or_else(|| {
            let editor = map.get("editor")?;
            let Some(editor) = editor.as_object() else {
                return Some(format!(
                    "Invalid input: expected object, received {}",
                    js_type(editor)
                ));
            };
            strings_issue(editor.get("colors"), EDITOR_COLOR_KEYS)
                .or_else(|| strings_issue(editor.get("syntax"), SYNTAX_KEYS))
        })
        .or_else(|| match map.get("css") {
            Some(Value::String(css)) if crate::output::js_len(css) > MAX_CSS => Some(format!(
                "Too big: expected string to have <={MAX_CSS} characters"
            )),
            Some(Value::String(_)) | None => None,
            Some(v) => Some(format!(
                "Invalid input: expected string, received {}",
                js_type(v)
            )),
        })
}

/// `normalizeThemeId`.
fn normalize_id(value: &str) -> String {
    let mut out = String::new();
    for c in value.trim().to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_owned()
}

fn obj(value: &Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn terminal_defaults(kind: &str) -> &'static Value {
    &data()[if kind == "light" {
        "terminalLight"
    } else {
        "terminalDark"
    }]
}

/// `parseThemeEntry`.
fn parse_entry(entry: &Value, index: usize) -> Result<Value, String> {
    let n = index + 1;
    if let Some(issue) = config_issue(entry) {
        return Err(format!("Theme {n}: {issue}"));
    }
    let config = obj(entry);
    let string = |k: &str| config.get(k).and_then(Value::as_str);
    let raw_name = string("name").map(str::trim);
    let raw_id = string("id")
        .map(str::trim)
        .or(raw_name)
        .filter(|id| !id.is_empty());
    let Some(raw_id) = raw_id else {
        return Err(format!("Theme {n}: Missing required \"id\" or \"name\""));
    };
    let id = normalize_id(raw_id);
    if id.is_empty() {
        return Err(format!("Theme {n}: Theme ID resolved to empty value"));
    }
    if id == SYSTEM || built_in_theme(&id).is_some() {
        return Err(format!("Theme {n}: \"{id}\" is reserved by Organon"));
    }
    let kind = string("type").unwrap_or("dark");
    let base = built_in_theme(if kind == "light" { "light" } else { "dark" })
        .cloned()
        .unwrap_or_default();
    let terminal = config
        .get("terminal")
        .or_else(|| config.get("colors"))
        .map(|overrides| Value::Object(spread(obj(terminal_defaults(kind)), Some(overrides))));
    let name = raw_name
        .filter(|n| !n.is_empty())
        .or_else(|| string("id").filter(|i| !i.is_empty()))
        .unwrap_or(&id);
    let mut theme = Map::new();
    theme.insert("id".into(), json!(id));
    theme.insert("name".into(), json!(name));
    for key in ["author", "version", "description"] {
        if let Some(v) = config.get(key) {
            theme.insert(key.into(), v.clone());
        }
    }
    theme.insert("type".into(), json!(kind));
    theme.insert(
        "ui".into(),
        Value::Object(spread(obj(&base["ui"]), config.get("ui"))),
    );
    if let Some(terminal) = &terminal {
        theme.insert("terminal".into(), terminal.clone());
    }
    if let Some(css) = config.get("css") {
        theme.insert("css".into(), css.clone());
    }
    if let Some(overrides) = config.get("editor") {
        let (colors, syntax) = editor_theme(&theme);
        theme.insert(
            "editor".into(),
            json!({
                "colors": spread(colors, overrides.get("colors")),
                "syntax": spread(syntax, overrides.get("syntax")),
            }),
        );
    }
    Ok(Value::Object(theme))
}

/// `parseThemeConfigFile`: the themes and the skipped entries' issues, or why none was read.
pub(crate) fn parse_theme_file(content: &str) -> Result<(Vec<Value>, Vec<String>), String> {
    let parsed: Value =
        serde_json::from_str(content).map_err(|_| "Invalid JSON file".to_owned())?;
    let entries = match &parsed {
        Value::Array(items) => items.clone(),
        Value::Object(map) if map.get("themes").is_some_and(Value::is_array) => {
            map["themes"].as_array().cloned().unwrap_or_default()
        }
        other => vec![other.clone()],
    };
    if entries.is_empty() {
        return Err("No themes found in file".into());
    }
    let (mut themes, mut issues) = (Vec::new(), Vec::new());
    for (i, entry) in entries.iter().enumerate() {
        match parse_entry(entry, i) {
            Ok(theme) => themes.push(theme),
            Err(issue) => issues.push(issue),
        }
    }
    if themes.is_empty() {
        return Err(issues
            .into_iter()
            .next()
            .unwrap_or_else(|| "No valid themes found in file".into()));
    }
    Ok((themes, issues))
}

// ---- editor-theme.ts ----

/// `MIN_COMMENT_CONTRAST`.
const MIN_COMMENT_CONTRAST: f64 = 1.8;

/// `getEditorTheme` of a theme with no editor colours of its own: `(colors, syntax)`.
fn editor_theme(theme: &Map<String, Value>) -> (Map<String, Value>, Map<String, Value>) {
    let ui = obj(&theme["ui"]);
    let kind = theme.get("type").and_then(Value::as_str).unwrap_or("dark");
    let terminal = theme.get("terminal").map(obj);
    let fallback = terminal
        .clone()
        .unwrap_or_else(|| obj(terminal_defaults(kind)));
    let u = |k: &str| ui.get(k).cloned().unwrap_or(Value::Null);
    let t = |k: &str| {
        terminal
            .as_ref()
            .and_then(|t| t.get(k))
            .filter(|v| !v.is_null())
            .cloned()
    };
    let s = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let dark = kind == "dark";
    let pick = |dark_key: &str, light_key: &str, ui_key: &str| {
        if terminal.is_some() {
            fallback
                .get(if dark { dark_key } else { light_key })
                .cloned()
                .unwrap_or(Value::Null)
        } else {
            u(ui_key)
        }
    };
    let Value::Object(colors) = json!({
        "background": u("background"),
        "foreground": u("foreground"),
        "border": u("border"),
        "cursor": t("cursor").unwrap_or_else(|| u("foreground")),
        "gutterBackground": u("background"),
        "gutterForeground": u("mutedForeground"),
        "activeLine": with_alpha(&s(&u("accent")), 0.5),
        "selection": t("selectionBackground").unwrap_or_else(|| json!(with_alpha(&s(&u("primary")), if dark { 0.28 } else { 0.18 }))),
        "search": u("highlightMatch"),
        "searchActive": u("highlightActive"),
        "panel": u("card"),
        "panelBorder": u("border"),
        "panelInputBackground": u("background"),
        "panelInputForeground": u("foreground"),
        "panelInputBorder": u("input"),
        "panelButtonBackground": u("secondary"),
        "panelButtonForeground": u("secondaryForeground"),
        "panelButtonBorder": u("border"),
        "diffBuffer": u("tertiary"),
        "diffHover": u("accent"),
        "diffSeparator": u("border"),
        "addition": pick("brightGreen", "green", "chart2"),
        "deletion": pick("brightRed", "red", "destructive"),
        "modified": pick("brightBlue", "blue", "chart3"),
    }) else {
        unreachable!()
    };
    let comment = match t("brightBlack") {
        None => u("mutedForeground"),
        Some(bright) => {
            let background = t("background").unwrap_or_else(|| u("background"));
            let (bright_s, background_s, muted) =
                (s(&bright), s(&background), u("mutedForeground"));
            let contrast = wcag_contrast(&bright_s, &background_s);
            // `muted > contrast ? muted : bright`, where a NaN contrast keeps `bright`.
            let muted_wins = wcag_contrast(&s(&muted), &background_s) > contrast;
            if contrast >= MIN_COMMENT_CONTRAST || !muted_wins {
                bright
            } else {
                muted
            }
        }
    };
    let or = |k: &str, ui_key: &str| t(k).unwrap_or_else(|| u(ui_key));
    let Value::Object(mut syntax) = json!({
        "plainText": u("foreground"),
        "comment": comment,
        "keyword": or("magenta", "primary"),
        "string": or("green", "chart2"),
        "number": or("yellow", "chart4"),
        "functionCall": or("blue", "chart3"),
        "variableName": u("foreground"),
        "typeName": or("cyan", "chart3"),
        "className": or("yellow", "chart4"),
        "constant": or("cyan", "chart5"),
        "regexp": or("red", "destructive"),
        "tagName": or("red", "chart1"),
        "attributeName": or("yellow", "chart4"),
        "invalid": or("brightRed", "destructive"),
    }) else {
        unreachable!()
    };
    for (role, from) in [
        ("operator", "keyword"),
        ("punctuation", "plainText"),
        ("property", "variableName"),
        ("parameter", "variableName"),
        ("heading", "keyword"),
        ("link", "functionCall"),
    ] {
        let value = syntax[from].clone();
        syntax.insert(role.into(), value);
    }
    (colors, syntax)
}

// ---- culori, as far as themes use it ----

/// A colour in sRGB channels (unclamped) and its alpha.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Rgb {
    r: f64,
    g: f64,
    b: f64,
    alpha: Option<f64>,
}

/// A CSS number, `n%` as `n / 100 * percent_scale`; `none` is 0.
fn css_number(token: &str, percent_scale: f64) -> Option<f64> {
    if token == "none" {
        return Some(0.0);
    }
    match token.strip_suffix('%') {
        Some(n) => n.parse::<f64>().ok().map(|n| n / 100.0 * percent_scale),
        None => token.parse::<f64>().ok(),
    }
}

fn hue(token: &str) -> Option<f64> {
    let (n, scale) = if let Some(n) = token.strip_suffix("deg") {
        (n, 1.0)
    } else if let Some(n) = token.strip_suffix("grad") {
        (n, 0.9)
    } else if let Some(n) = token.strip_suffix("rad") {
        (n, 180.0 / std::f64::consts::PI)
    } else if let Some(n) = token.strip_suffix("turn") {
        (n, 360.0)
    } else {
        (token, 1.0)
    };
    css_number(n, 1.0).map(|h| h * scale)
}

/// The channels of `name(a b c / alpha)` or `name(a, b, c, alpha)`.
fn channels<'a>(text: &'a str, names: &[&str]) -> Option<(Vec<&'a str>, Option<&'a str>)> {
    let (name, rest) = text.split_once('(')?;
    if !names.contains(&name.trim()) {
        return None;
    }
    let inner = rest.strip_suffix(')')?.trim();
    if inner.contains(',') {
        let mut parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        let alpha = (parts.len() == 4).then(|| parts.pop()).flatten();
        return (parts.len() == 3).then_some((parts, alpha));
    }
    let (main, alpha) = match inner.split_once('/') {
        Some((main, alpha)) => (main, Some(alpha.trim())),
        None => (inner, None),
    };
    let parts: Vec<&str> = main.split_whitespace().collect();
    (parts.len() == 3).then_some((parts, alpha))
}

fn lrgb_to_rgb(c: f64) -> f64 {
    let abs = c.abs();
    if abs > 0.0031308 {
        c.signum() * (1.055 * abs.powf(1.0 / 2.4) - 0.055)
    } else {
        c * 12.92
    }
}

fn rgb_to_lrgb(c: f64) -> f64 {
    let abs = c.abs();
    if abs <= 0.04045 {
        c / 12.92
    } else {
        c.signum() * ((abs + 0.055) / 1.055).powf(2.4)
    }
}

#[expect(
    clippy::excessive_precision,
    reason = "culori's constants as culori writes them"
)]
fn oklab_to_rgb(l: f64, a: f64, b: f64) -> (f64, f64, f64) {
    let l_ = (l + 0.3963377773761749 * a + 0.2158037573099136 * b).powi(3);
    let m = (l - 0.1055613458156586 * a - 0.0638541728258133 * b).powi(3);
    let s = (l - 0.0894841775298119 * a - 1.2914855480194092 * b).powi(3);
    (
        lrgb_to_rgb(4.0767416360759574 * l_ - 3.3077115392580616 * m + 0.2309699031821044 * s),
        lrgb_to_rgb(-1.2684379732850317 * l_ + 2.6097573492876887 * m - 0.3413193760026573 * s),
        lrgb_to_rgb(-0.0041960761386756 * l_ - 0.7034186179359362 * m + 1.7076146940746117 * s),
    )
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> (f64, f64, f64) {
    let h = h.rem_euclid(360.0);
    let m1 = l + s * if l < 0.5 { l } else { 1.0 - l };
    let m2 = m1 - (m1 - l) * 2.0 * (((h / 60.0) % 2.0) - 1.0).abs();
    let low = 2.0 * l - m1;
    match (h / 60.0).floor() as i32 {
        0 => (m1, m2, low),
        1 => (m2, m1, low),
        2 => (low, m1, m2),
        3 => (low, m2, m1),
        4 => (m2, low, m1),
        5 => (m1, low, m2),
        _ => (low, low, low),
    }
}

/// culori's `parse`: hex, `rgb()`, `hsl()`, `oklab()`, `oklch()` and `transparent`.
// shortcut: no named colours, lab/lch/hwb or `color()`; an unparsed colour is left as written by
// `withAlpha` and counts as no contrast. Add them if a theme needs one.
fn parse_color(text: &str) -> Option<Rgb> {
    let text = text.trim().to_lowercase();
    if text == "transparent" {
        return Some(Rgb {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            alpha: Some(0.0),
        });
    }
    if let Some(hex) = text.strip_prefix('#') {
        let digits: Vec<f64> = hex
            .chars()
            .map(|c| c.to_digit(16).map(f64::from))
            .collect::<Option<_>>()?;
        let (rgb, alpha) = match digits.len() {
            3 | 4 => (
                [digits[0] * 17.0, digits[1] * 17.0, digits[2] * 17.0],
                digits.get(3).map(|a| a * 17.0 / 255.0),
            ),
            6 | 8 => (
                [
                    digits[0] * 16.0 + digits[1],
                    digits[2] * 16.0 + digits[3],
                    digits[4] * 16.0 + digits[5],
                ],
                (digits.len() == 8).then(|| (digits[6] * 16.0 + digits[7]) / 255.0),
            ),
            _ => return None,
        };
        return Some(Rgb {
            r: rgb[0] / 255.0,
            g: rgb[1] / 255.0,
            b: rgb[2] / 255.0,
            alpha,
        });
    }
    let alpha_of = |a: Option<&str>| -> Option<Option<f64>> {
        match a {
            None => Some(None),
            Some(a) => css_number(a, 1.0).map(Some),
        }
    };
    if let Some((c, a)) = channels(&text, &["rgb", "rgba"]) {
        let channel = |t: &str| match t.strip_suffix('%') {
            Some(_) => css_number(t, 1.0),
            None => css_number(t, 1.0).map(|n| n / 255.0),
        };
        return Some(Rgb {
            r: channel(c[0])?,
            g: channel(c[1])?,
            b: channel(c[2])?,
            alpha: alpha_of(a)?,
        });
    }
    if let Some((c, a)) = channels(&text, &["hsl", "hsla"]) {
        let percent = |t: &str| css_number(t.trim_end_matches('%'), 1.0).map(|n| n / 100.0);
        let (r, g, b) = hsl_to_rgb(hue(c[0])?, percent(c[1])?, percent(c[2])?);
        return Some(Rgb {
            r,
            g,
            b,
            alpha: alpha_of(a)?,
        });
    }
    if let Some((c, a)) = channels(&text, &["oklab"]) {
        let (r, g, b) = oklab_to_rgb(
            css_number(c[0], 1.0)?,
            css_number(c[1], 0.4)?,
            css_number(c[2], 0.4)?,
        );
        return Some(Rgb {
            r,
            g,
            b,
            alpha: alpha_of(a)?,
        });
    }
    if let Some((c, a)) = channels(&text, &["oklch"]) {
        let (l, chroma, h) = (css_number(c[0], 1.0)?, css_number(c[1], 0.4)?, hue(c[2])?);
        let radians = h / 180.0 * std::f64::consts::PI;
        let (r, g, b) = oklab_to_rgb(l, chroma * radians.cos(), chroma * radians.sin());
        return Some(Rgb {
            r,
            g,
            b,
            alpha: alpha_of(a)?,
        });
    }
    None
}

fn hex_byte(v: f64) -> String {
    format!("{:02x}", (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// `withAlpha`: the colour as `#rrggbbaa`, or as written when it does not parse.
fn with_alpha(color: &str, alpha: f64) -> String {
    match parse_color(color) {
        Some(c) => format!(
            "#{}{}{}{}",
            hex_byte(c.r),
            hex_byte(c.g),
            hex_byte(c.b),
            hex_byte(alpha)
        ),
        None => color.to_owned(),
    }
}

fn luminance(color: &str) -> f64 {
    parse_color(color).map_or(f64::NAN, |c| {
        0.2126 * rgb_to_lrgb(c.r) + 0.7152 * rgb_to_lrgb(c.g) + 0.0722 * rgb_to_lrgb(c.b)
    })
}

/// `wcagContrast`.
fn wcag_contrast(a: &str, b: &str) -> f64 {
    let (l1, l2) = (luminance(a), luminance(b));
    (l1.max(l2) + 0.05) / (l1.min(l2) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_parse_as_the_desktop_parses_them() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/theme-import.json");
        let cases: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        for case in cases.as_array().unwrap() {
            let input = case["input"].as_str().unwrap();
            let got = match parse_theme_file(input) {
                Ok((themes, issues)) => json!({ "ok": true, "themes": themes, "issues": issues }),
                Err(error) => json!({ "ok": false, "error": error }),
            };
            assert_eq!(
                serde_json::to_string_pretty(&got).unwrap(),
                serde_json::to_string_pretty(&case["result"]).unwrap(),
                "{input}"
            );
        }
        let css = json!({ "id": "c", "css": "x".repeat(MAX_CSS + 1) }).to_string();
        assert_eq!(
            parse_theme_file(&css).unwrap_err(),
            "Theme 1: Too big: expected string to have <=65536 characters"
        );
    }

    #[test]
    fn colours_convert_as_culori_converts_them() {
        assert_eq!(with_alpha("#abc", 0.5), "#aabbcc80");
        assert_eq!(with_alpha("rgb(10 20 30 / 50%)", 0.5), "#0a141e80");
        assert_eq!(with_alpha("hsl(200 50% 40%)", 0.28), "#33779947");
        assert_eq!(with_alpha("oklch(0.5 0.1 30)", 0.5), "#944b4080");
        assert_eq!(with_alpha("red", 0.5), "red");
        assert!((wcag_contrast("#ffffff", "#000000") - 21.0).abs() < 1e-9);
    }
}
