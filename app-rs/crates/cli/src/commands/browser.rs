//! `organon browser` (commands/browser/).

use std::sync::LazyLock;

use base64::Engine;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use organon_host_client::CliError;
use organon_host_client::trpc::{Client, encode_uri_component};
use regex::Regex;
use serde_json::{Value, json};

use super::panes::interpolate;
use super::target::{self, text};
use crate::output::{Outcome, stringify_pretty, truthy};
use crate::parse::Invocation;
use crate::spec::{Arg, Cmd, Opt};
use crate::{Env, Failure};

const PANE: &str = "Pane ID (from `organon browser list`)";
const LISTED: &str = "Extension ID (from `organon browser extensions list`)";

fn workspace_cmd(name: &'static str, description: &'static str) -> Cmd {
    Cmd::command(name, description)
        .opt(Opt::string("workspace").required().desc("Workspace ID"))
        .opt(Opt::string("host").desc("Host the workspace lives on (default: this machine)"))
}

fn pane_cmd(name: &'static str, description: &'static str) -> Cmd {
    workspace_cmd(name, description).opt(Opt::string("pane").required().desc(PANE))
}

fn extension_cmd(
    name: &'static str,
    description: &'static str,
    argument: &'static str,
    host: &'static str,
) -> Cmd {
    Cmd::command(name, description)
        .arg(Arg::positional("extension", argument).required())
        .opt(Opt::string("host").desc(host))
}

pub fn specs() -> Vec<Cmd> {
    vec![
        pane_cmd(
            "cdp",
            "Print a raw CDP WebSocket endpoint for a pane (for browser-use / Playwright-class tools)",
        ),
        pane_cmd("console", "Read a browser pane's captured console output").opt(
            Opt::number("max-lines")
                .int()
                .desc("Cap returned entries from the bottom"),
        ),
        pane_cmd(
            "eval",
            "Evaluate JavaScript in a browser pane and return the result",
        )
        .opt(
            Opt::string("code")
                .required()
                .desc("JavaScript expression to evaluate"),
        ),
        Cmd::group(
            "extensions",
            "Manage the Chrome extensions in your browser panes. Installs and removals ask you in the app.",
            vec![
                extension_cmd(
                    "install",
                    "Install a Chrome Web Store extension in your browser panes. The app asks you first.",
                    "Extension ID or Chrome Web Store URL",
                    "Host to install on (default: this machine)",
                ),
                Cmd::command(
                    "list",
                    "List the Chrome extensions installed in your browser panes",
                )
                .opt(Opt::string("host").desc("Host to ask (default: this machine)")),
                extension_cmd(
                    "pin",
                    "Pin an extension to the browser pane toolbar",
                    LISTED,
                    "Host the extension is on (default: this machine)",
                ),
                extension_cmd(
                    "remove",
                    "Remove an extension and its data from your browser panes. The app asks you first.",
                    LISTED,
                    "Host to remove it from (default: this machine)",
                ),
                extension_cmd(
                    "unpin",
                    "Unpin an extension from the browser pane toolbar",
                    LISTED,
                    "Host the extension is on (default: this machine)",
                ),
            ],
        ),
        pane_cmd(
            "import-login",
            "Import logins (cookies) from a system browser into a browser pane's session",
        )
        .opt(Opt::string("from").desc(
            "Source browser to import from, e.g. 'Comet', 'Chrome' (an exact browser name wins, else a partial match)",
        ))
        .opt(Opt::string("profile").desc("Profile name to disambiguate when the browser has several")),
        workspace_cmd("list", "List the browser panes open in a workspace"),
        pane_cmd("navigate", "Navigate an existing browser pane to a URL")
            .opt(Opt::string("url").required().desc("URL to navigate to")),
        Cmd::command(
            "open",
            "Open a URL in a workspace browser pane and return its pane id",
        )
        .opt(Opt::boolean("show").desc("Show the browser to the user by switching to its workspace"))
        .opt(Opt::string("workspace").required().desc("Workspace ID"))
        .opt(Opt::string("host").desc("Host the workspace lives on (default: this machine)"))
        .opt(Opt::string("url").required().desc("URL to open"))
        .opt(Opt::string("target").desc("`current-tab` (default) or `new-tab`")),
        pane_cmd("screenshot", "Capture a PNG screenshot of a browser pane").opt(
            Opt::string("out").desc("Write PNG to this path instead of printing base64"),
        ),
    ]
}

/// `resolveBrowserTarget`: `--host`, else this machine.
async fn client(
    ctx: crate::context::Context,
    invocation: &Invocation<'_>,
    env: &Env,
) -> Result<Client, Failure> {
    let scope = target::scope(env, ctx)?;
    Ok(scope.host_client(invocation).await?.client)
}

fn option<'a>(invocation: &'a Invocation<'_>, name: &str) -> &'a str {
    invocation.string(name).unwrap_or_default()
}

/// `{ workspaceId, paneId }` of a pane command.
fn pane_input(invocation: &Invocation<'_>) -> Value {
    json!({ "workspaceId": option(invocation, "workspace"), "paneId": option(invocation, "pane") })
}

static EXTENSION_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("(?:^|/)([a-p]{32})(?:$|[/?#])").unwrap());

/// `parseExtensionId`: an extension ID or its Chrome Web Store URL.
fn extension_id(input: &str) -> Result<String, CliError> {
    EXTENSION_ID
        .captures(input.trim())
        .map(|c| c[1].to_owned())
        .ok_or_else(|| {
            CliError::new(
                format!("Not a Chrome extension ID or Web Store URL: {input}"),
                Some("An ID is 32 letters from a to p, as in https://chromewebstore.google.com/detail/<name>/<id>"),
            )
        })
}

/// `Buffer.from(text, "base64")`, which skips padding it does not need.
const LENIENT: GeneralPurpose = GeneralPurpose::new(
    &base64::alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

fn lines(items: &[Value], line: impl Fn(&Value) -> String) -> String {
    items.iter().map(line).collect::<Vec<_>>().join("\n")
}

/// `matchSources`: an exact browser name, or one ending in it as a word, wins over a partial
/// match; the profile narrows the browser chosen, never switches it.
fn match_sources<'a>(sources: &'a [Value], from: &str, profile: Option<&str>) -> Vec<&'a Value> {
    let browser = |s: &Value| text(s, "browserName").unwrap_or_default().to_lowercase();
    let wanted = from.to_lowercase();
    let exact: Vec<&Value> = sources
        .iter()
        .filter(|s| {
            let name = browser(s);
            name == wanted || name.ends_with(&format!(" {wanted}"))
        })
        .collect();
    let matches = if exact.is_empty() {
        sources
            .iter()
            .filter(|s| browser(s).contains(&wanted))
            .collect()
    } else {
        exact
    };
    match profile.map(str::to_lowercase).filter(|p| !p.is_empty()) {
        None => matches,
        Some(profile) => matches
            .into_iter()
            .filter(|s| {
                text(s, "profileName")
                    .unwrap_or_default()
                    .to_lowercase()
                    .contains(&profile)
            })
            .collect(),
    }
}

fn describe(source: &Value) -> String {
    format!(
        "{} — {}",
        interpolate(source.get("browserName")),
        interpolate(source.get("profileName"))
    )
}

pub async fn run(
    path: &[&str],
    invocation: &Invocation<'_>,
    env: &Env,
) -> Result<Outcome, Failure> {
    let ctx = target::context(env, invocation).await?;
    match path {
        ["cdp"] => {
            let scope = target::scope(env, ctx)?;
            let host = scope.host_client(invocation).await?;
            let (workspace, pane) = (option(invocation, "workspace"), option(invocation, "pane"));
            // The pane must exist in this workspace before a URL is handed out: a dead or foreign
            // pane id would otherwise fail only once the tool dials in.
            let input = json!({ "workspaceId": workspace });
            let result = host
                .client
                .query("browser.list", Some(&input), None)
                .await?
                .unwrap_or(Value::Null);
            let panes = result["panes"].as_array().cloned().unwrap_or_default();
            if !panes
                .iter()
                .any(|p| p.get("paneId").and_then(Value::as_str) == Some(pane))
            {
                return Err(CliError::new(
                    format!("No browser pane {pane} in workspace {workspace}"),
                    Some("Run: organon browser list --workspace <id>"),
                )
                .into());
            }
            let url = format!(
                "{}/browser/{}/cdp?workspaceId={}&token={}",
                host.ws.base_ws_url,
                encode_uri_component(pane),
                encode_uri_component(workspace),
                encode_uri_component(&host.ws.token)
            );
            // The URL embeds a bearer token: treat it as a credential.
            let message =
                format!("{url}\n\nNote: this URL contains an auth token — treat it as a secret.");
            Ok(Outcome::Data {
                data: Some(json!({ "url": url })),
                message: Some(message),
            })
        }
        ["console"] => {
            let max = invocation.number("max-lines");
            if max.is_some_and(|m| m < 0.0) {
                return Err(CliError::new("--max-lines must be >= 0", None).into());
            }
            let client = client(ctx, invocation, env).await?;
            let result = client
                .query("browser.console", Some(&pane_input(invocation)), None)
                .await?
                .unwrap_or(Value::Null);
            let entries = result["entries"].as_array().cloned().unwrap_or_default();
            // `entries.slice(entries.length - maxLines)`, negative start and all.
            let limited = match max {
                Some(max) => {
                    let len = entries.len() as f64;
                    let start = len - max;
                    let start = if start < 0.0 {
                        (len + start).max(0.0)
                    } else {
                        start
                    };
                    entries[(start as usize).min(entries.len())..].to_vec()
                }
                None => entries,
            };
            let message = if limited.is_empty() {
                "No console output captured.".into()
            } else {
                lines(&limited, |e| {
                    format!(
                        "[{}] {}",
                        interpolate(e.get("level")),
                        interpolate(e.get("message"))
                    )
                })
            };
            Ok(Outcome::Data {
                data: Some(Value::Array(limited)),
                message: Some(message),
            })
        }
        ["eval"] => {
            let client = client(ctx, invocation, env).await?;
            let mut input = pane_input(invocation);
            input["code"] = json!(option(invocation, "code"));
            let response = client
                .mutation("browser.eval", Some(&input), None)
                .await?
                .unwrap_or(Value::Null);
            let result = response.get("result");
            let message = match result {
                Some(Value::String(text)) => Some(text.clone()),
                Some(value) => Some(stringify_pretty(value)),
                None => None,
            };
            let data = match result {
                Some(value) => json!({ "result": value }),
                None => json!({}),
            };
            Ok(Outcome::Data {
                data: Some(data),
                message,
            })
        }
        ["extensions", "list"] => {
            let client = client(ctx, invocation, env).await?;
            let result = client
                .query("browser.extensions.list", None, None)
                .await?
                .unwrap_or(Value::Null);
            let extensions = result["extensions"].as_array().cloned().unwrap_or_default();
            let message = if extensions.is_empty() {
                "No extensions installed.".into()
            } else {
                lines(&extensions, |e| {
                    format!(
                        "{}\t{} {}{}",
                        interpolate(e.get("id")),
                        interpolate(e.get("name")),
                        interpolate(e.get("version")),
                        if truthy(e.get("pinned")) {
                            "\t(pinned)"
                        } else {
                            ""
                        }
                    )
                })
            };
            Ok(Outcome::Data {
                data: Some(Value::Array(extensions)),
                message: Some(message),
            })
        }
        ["extensions", op] => {
            let extension_id = extension_id(invocation.arg("extension").unwrap_or_default())?;
            let client = client(ctx, invocation, env).await?;
            match *op {
                "install" => {
                    let input = json!({ "extensionId": extension_id });
                    let result = client
                        .mutation("browser.extensions.install", Some(&input), None)
                        .await?
                        .unwrap_or(Value::Null);
                    let extension = &result["extension"];
                    let (name, version) = (
                        interpolate(extension.get("name")),
                        interpolate(extension.get("version")),
                    );
                    let message = if text(&result, "status") == Some("already-installed") {
                        format!("{name} {version} is already installed.")
                    } else {
                        format!(
                            "Installed {name} {version}. Pin it to the toolbar from the Extensions menu."
                        )
                    };
                    Ok(Outcome::Data {
                        data: Some(result),
                        message: Some(message),
                    })
                }
                "pin" | "unpin" => {
                    let pinned = *op == "pin";
                    let input = json!({ "extensionId": extension_id, "pinned": pinned });
                    client
                        .mutation("browser.extensions.setPinned", Some(&input), None)
                        .await?;
                    let done = if pinned { "Pinned" } else { "Unpinned" };
                    Ok(Outcome::Data {
                        data: Some(input),
                        message: Some(format!("{done} {extension_id}.")),
                    })
                }
                _ => {
                    let input = json!({ "extensionId": extension_id });
                    client
                        .mutation("browser.extensions.remove", Some(&input), None)
                        .await?;
                    Ok(Outcome::Data {
                        data: Some(input),
                        message: Some(format!("Removed {extension_id}.")),
                    })
                }
            }
        }
        ["import-login"] => import_login(ctx, invocation, env).await,
        ["list"] => {
            let client = client(ctx, invocation, env).await?;
            let input = json!({ "workspaceId": option(invocation, "workspace") });
            let result = client
                .query("browser.list", Some(&input), None)
                .await?
                .unwrap_or(Value::Null);
            let panes = result["panes"].as_array().cloned().unwrap_or_default();
            let message = if panes.is_empty() {
                "No browser panes open in this workspace.".into()
            } else {
                lines(&panes, |p| {
                    format!(
                        "{}\t{}\t{}{}",
                        interpolate(p.get("paneId")),
                        interpolate(p.get("url")),
                        interpolate(p.get("title")),
                        if p.get("loaded") == Some(&Value::Bool(false)) {
                            "\t(unloaded)"
                        } else {
                            ""
                        }
                    )
                })
            };
            Ok(Outcome::Data {
                data: Some(Value::Array(panes)),
                message: Some(message),
            })
        }
        ["navigate"] => {
            let client = client(ctx, invocation, env).await?;
            let mut input = pane_input(invocation);
            input["url"] = json!(option(invocation, "url"));
            client
                .mutation("browser.navigate", Some(&input), None)
                .await?;
            Ok(Outcome::Data {
                data: Some(json!({ "ok": true })),
                message: Some(format!("Navigated {}", option(invocation, "pane"))),
            })
        }
        ["open"] => {
            let client = client(ctx, invocation, env).await?;
            // Reject typos rather than silently falling back to current-tab.
            let requested = invocation.string("target").filter(|t| !t.is_empty());
            if let Some(requested) = requested
                && requested != "current-tab"
                && requested != "new-tab"
            {
                return Err(CliError::new(
                    format!("Invalid --target: {requested}"),
                    Some("Use `current-tab` or `new-tab`"),
                )
                .into());
            }
            let input = json!({
                "workspaceId": option(invocation, "workspace"),
                "url": option(invocation, "url"),
                "target": requested.unwrap_or("current-tab"),
                "show": invocation.boolean("show").unwrap_or(false),
            });
            let result = client
                .mutation("browser.open", Some(&input), None)
                .await?
                .unwrap_or(Value::Null);
            let message = format!(
                "Opened {}\npane: {}",
                interpolate(result.get("url")),
                interpolate(result.get("paneId"))
            );
            Ok(Outcome::Data {
                data: Some(result),
                message: Some(message),
            })
        }
        ["screenshot"] => {
            let client = client(ctx, invocation, env).await?;
            let result = client
                .mutation("browser.screenshot", Some(&pane_input(invocation)), None)
                .await?
                .unwrap_or(Value::Null);
            let base64 = text(&result, "base64").unwrap_or_default();
            let Some(out) = invocation.string("out").filter(|o| !o.is_empty()) else {
                return Ok(Outcome::Data {
                    data: Some(json!({ "base64": base64 })),
                    message: Some(base64.to_owned()),
                });
            };
            let bytes = LENIENT
                .decode(base64.trim())
                .map_err(|e| CliError::new(format!("The screenshot is not base64: {e}"), None))?;
            // Only the path asked for is written.
            std::fs::write(out, bytes).map_err(|e| CliError::new(format!("{e}: {out}"), None))?;
            Ok(Outcome::Data {
                data: Some(json!({ "path": out })),
                message: Some(format!("Wrote {out}")),
            })
        }
        _ => Err(CliError::new(format!("Not ported yet: browser {}", path.join(" ")), None).into()),
    }
}

async fn import_login(
    ctx: crate::context::Context,
    invocation: &Invocation<'_>,
    env: &Env,
) -> Result<Outcome, Failure> {
    let client = client(ctx, invocation, env).await?;
    let result = client
        .query("browser.importSources", None, None)
        .await?
        .unwrap_or(Value::Null);
    let sources = result["sources"].as_array().cloned().unwrap_or_default();
    if sources.is_empty() {
        return Err(CliError::new(
            "No Chromium browsers found to import from",
            Some("Organon can import from Chromium-based browsers such as Chrome, Edge, Brave, Arc, Dia, Comet, Aside, Helium, Vivaldi, and Opera."),
        )
        .into());
    }
    let Some(from) = invocation.string("from").filter(|f| !f.is_empty()) else {
        let message =
            std::iter::once("Available browsers to import from (pass one with --from):".to_owned())
                .chain(sources.iter().map(|s| format!("  {}", describe(s))))
                .collect::<Vec<_>>()
                .join("\n");
        return Ok(Outcome::Data {
            data: Some(Value::Array(sources)),
            message: Some(message),
        });
    };
    let matches = match_sources(&sources, from, invocation.string("profile"));
    let all = |items: Vec<String>| items.join(", ");
    let [source] = matches[..] else {
        return Err(if matches.is_empty() {
            CliError::new(
                format!("No browser matching \"{from}\""),
                Some(&format!(
                    "Available: {}",
                    all(sources.iter().map(describe).collect())
                )),
            )
        } else {
            CliError::new(
                format!("\"{from}\" matches several profiles"),
                Some(&format!(
                    "Narrow it with --profile. Matches: {}",
                    all(matches.iter().map(|s| describe(s)).collect())
                )),
            )
        }
        .into());
    };
    let mut input = pane_input(invocation);
    input["sourceId"] = source.get("id").cloned().unwrap_or(Value::Null);
    let result = client
        .mutation("browser.importCookies", Some(&input), None)
        .await?
        .unwrap_or(Value::Null);
    let message = if truthy(result.get("keyUnavailable")) {
        format!(
            "Could not read logins from {} — the Keychain key was unavailable. Quit that browser and grant Keychain access, then retry.",
            describe(source)
        )
    } else {
        let imported = result.get("imported");
        let one = imported.and_then(Value::as_f64) == Some(1.0);
        format!(
            "Imported {} login{} from {} into {} ({} skipped). Reload the pane to use them.",
            interpolate(imported),
            if one { "" } else { "s" },
            describe(source),
            option(invocation, "pane"),
            interpolate(result.get("skipped"))
        )
    };
    Ok(Outcome::Data {
        data: Some(result),
        message: Some(message),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_ids_and_store_urls() {
        let id = "a".repeat(32);
        assert_eq!(extension_id(&format!(" {id} ")).unwrap(), id);
        assert_eq!(
            extension_id(&format!(
                "https://chromewebstore.google.com/detail/x/{id}?hl=en"
            ))
            .unwrap(),
            id
        );
        assert!(extension_id(&"q".repeat(32)).is_err());
        assert!(extension_id(&format!("x{id}")).is_err());
    }

    #[test]
    fn sources_match_as_the_ts_cli_matches_them() {
        let source = |browser: &str, profile: &str| json!({ "browserName": browser, "profileName": profile });
        let sources = [
            source("Opera", "Default"),
            source("Opera GX", "Default"),
            source("Google Chrome", "Work"),
            source("Google Chrome", "Home"),
        ];
        assert_eq!(match_sources(&sources, "opera", None).len(), 1);
        assert_eq!(match_sources(&sources, "chrome", None).len(), 2);
        assert_eq!(match_sources(&sources, "chrome", Some("wo")).len(), 1);
        assert_eq!(match_sources(&sources, "gx", Some("")).len(), 1);
        assert!(match_sources(&sources, "safari", None).is_empty());
    }
}
