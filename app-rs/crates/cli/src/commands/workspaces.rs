//! `organon workspaces list` and `get` (commands/workspaces/).

use organon_host_client::CliError;
use serde_json::{Map, Value, json};

use super::target::{self, field, text};
use crate::output::{Outcome, js_string, table};
use crate::parse::Invocation;
use crate::spec::{Arg, Cmd, Opt};
use crate::{Env, Failure};

/// `WORKSPACE_TAG_MAX_LENGTH`.
const TAG_MAX_LENGTH: usize = 64;

pub fn specs() -> Vec<Cmd> {
    vec![
        Cmd::command(
            "list",
            "List workspaces on this machine, or on the host --host names",
        )
        .opt(Opt::string("host").desc("List workspaces on this host (machineId)"))
        .opt(Opt::boolean("local").desc("List workspaces on this machine"))
        .opt(Opt::string("project").desc("Filter by project name (case-insensitive) or id"))
        .opt(
            Opt::string("search")
                .alias("s")
                .desc("Search by workspace name or branch substring"),
        )
        .opt(Opt::string("tag").desc("Filter to workspaces carrying this tag")),
        Cmd::command("get", "Show details for a single workspace by id")
            .arg(Arg::positional(
                "id",
                "Workspace ID (defaults to $ORGANON_WORKSPACE_ID)",
            ))
            .opt(Opt::string("host").desc("Host the workspace lives on (default: this machine)"))
            .opt(Opt::boolean("local").desc("The workspace is on this machine"))
            .opt(
                Opt::string("field")
                    .alias("f")
                    .desc("Print a single field's raw value (e.g. name, branch, worktreePath)"),
            ),
    ]
}

/// `workspaceLinks` (lib/open-url.ts): the desktop deep link and the web page.
pub(super) fn links(env: &Env, id: &str) -> (String, String) {
    let web = env
        .get("ORGANON_WEB_URL")
        .filter(|url| !url.is_empty())
        .unwrap_or("http://127.0.0.1:4890");
    // shortcut: `new URL("/workspaces/<id>", web)` as the base's origin and the path, without
    // the URL parser's percent-encoding; ids are UUIDs.
    let (scheme, rest) = web.split_once("://").unwrap_or(("http", web));
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    (
        format!("organon://v2-workspace/{id}"),
        format!("{scheme}://{authority}/workspaces/{id}"),
    )
}

/// `normalizeWorkspaceTag`.
fn normalize_tag(tag: &str) -> Option<String> {
    let tag = tag.trim().to_lowercase();
    let length = tag.encode_utf16().count();
    (length > 0 && length <= TAG_MAX_LENGTH).then_some(tag)
}

fn lower(row: &Value, key: &str) -> Option<String> {
    text(row, key).map(str::to_lowercase)
}

pub async fn list(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let scope = target::resolve(env, invocation).await?;
    let host_id = scope.workspace_host(invocation)?;
    let host = scope.target(&host_id).await?;
    let rows = scope.workspaces(&host).await?;

    let project = invocation.string("project").map(str::to_lowercase);
    let search = invocation.string("search").map(str::to_lowercase);
    // Both sides normalized: `--tag Perf` matches a workspace tagged "perf".
    let tag = invocation.string("tag");
    let tag_filter = tag.and_then(normalize_tag);
    if tag.is_some() && tag_filter.is_none() {
        return Err(CliError::new(
            "Invalid --tag value",
            Some("Tags are 1-64 characters after trimming"),
        )
        .into());
    }
    let data: Vec<Value> = rows
        .into_iter()
        .filter(|row| {
            project.as_ref().filter(|p| !p.is_empty()).is_none_or(|p| {
                lower(row, "projectId").as_ref() == Some(p)
                    || lower(row, "projectName").as_ref() == Some(p)
            })
        })
        .filter(|row| {
            search.as_ref().is_none_or(|s| {
                lower(row, "name").unwrap_or_default().contains(s.as_str())
                    || lower(row, "branch")
                        .unwrap_or_default()
                        .contains(s.as_str())
            })
        })
        .filter(|row| {
            tag_filter.as_ref().is_none_or(|t| {
                row["tags"]
                    .as_array()
                    .is_some_and(|tags| tags.iter().any(|x| x.as_str() == Some(t)))
            })
        })
        .map(|mut row| {
            let id = text(&row, "id").unwrap_or_default().to_owned();
            // Orphaned projectIds fall back to the raw id; project-less session workspaces
            // show as "session".
            let project = field(&row, "projectName")
                .or_else(|| field(&row, "projectId"))
                .cloned()
                .unwrap_or_else(|| json!("session"));
            let tags = row["tags"]
                .as_array()
                .map(|tags| {
                    tags.iter()
                        .map(|t| {
                            if t.is_null() {
                                String::new()
                            } else {
                                js_string(t)
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            let (url, web_url) = links(env, &id);
            if let Some(map) = row.as_object_mut() {
                map.insert("projectName".into(), project);
                map.insert("tags".into(), json!(tags));
                map.insert("url".into(), json!(url));
                map.insert("webUrl".into(), json!(web_url));
            }
            row
        })
        .collect();
    let data = Value::Array(data);
    let text = table(
        &data,
        &["name", "branch", "projectName", "tags", "id"],
        &["NAME", "BRANCH", "PROJECT", "TAGS", "ID"],
        &[30, 30, 24, 20, 36],
    );
    Ok(Outcome::Display { data, text })
}

/// `String(date)` of a JavaScript Date, in the local time zone: `Thu Jan 01 2026 00:00:00
/// GMT+0000 (Coordinated Universal Time)`.
fn js_date(iso: &str) -> Option<String> {
    let at = chrono::DateTime::parse_from_rfc3339(iso)
        .ok()?
        .with_timezone(&chrono::Local);
    let offset = chrono::Offset::fix(at.offset()).local_minus_utc();
    // shortcut: the zone's long name comes from ICU; only UTC's is known here, any other zone
    // shows ICU's fallback `GMT+hh:mm`. Add names when someone reads them.
    let name = if offset == 0 {
        "Coordinated Universal Time".to_owned()
    } else {
        at.format("GMT%:z").to_string()
    };
    Some(format!(
        "{} ({name})",
        at.format("%a %b %d %Y %H:%M:%S GMT%z")
    ))
}

pub async fn get(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let ctx = target::context(env, invocation).await?;
    let id = invocation
        .args
        .get("id")
        .and_then(Value::as_str)
        .or_else(|| env.get("ORGANON_WORKSPACE_ID"))
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    let Some(id) = id else {
        return Err(CliError::new(
            "No workspace id",
            Some("Pass an id or run inside a workspace where $ORGANON_WORKSPACE_ID is set"),
        )
        .into());
    };
    let scope = target::scope(env, ctx)?;
    let host_id = scope.workspace_host(invocation)?;
    let (found, hosts) = tokio::join!(scope.workspace_on(&host_id, &id), scope.hosts());
    let (row, _) = found?;

    // The row carries its host-served project name; the host id gets its name for display.
    let got = |key: &str| row.get(key).cloned();
    let host_name = hosts
        .iter()
        .find(|h| h.get("id") == row.get("hostId"))
        .and_then(|h| h.get("name").cloned())
        .filter(|n| !n.is_null())
        .or_else(|| got("hostId"));
    let (url, web_url) = links(env, text(&row, "id").unwrap_or_default());
    // `None` is `undefined`: listed in the text, left out of the JSON.
    let detail: Vec<(&str, Option<Value>)> = vec![
        ("id", got("id")),
        ("name", got("name")),
        ("branch", got("branch")),
        ("type", got("type")),
        ("projectId", got("projectId")),
        (
            "projectName",
            field(&row, "projectName")
                .cloned()
                .or_else(|| got("projectId")),
        ),
        ("hostId", got("hostId")),
        ("hostName", host_name),
        ("taskId", got("taskId")),
        ("worktreePath", got("worktreePath")),
        ("worktreeExists", got("worktreeExists")),
        ("createdAt", got("createdAt")),
        ("url", Some(json!(url))),
        ("webUrl", Some(json!(web_url))),
    ];
    let data: Map<String, Value> = detail
        .iter()
        .filter_map(|(k, v)| Some(((*k).to_owned(), v.clone()?)))
        .collect();
    let data = Value::Object(data);
    // The row's createdAt is a Date on the wire, so `String(value)` is the Date's.
    let shown = |key: &str, value: &Value| match value {
        Value::String(iso) if key == "createdAt" => js_date(iso).unwrap_or_else(|| iso.clone()),
        other => js_string(other),
    };

    if let Some(wanted) = invocation.string("field") {
        let Some((key, value)) = detail.iter().find(|(k, _)| *k == wanted) else {
            let keys: Vec<&str> = detail.iter().map(|(k, _)| *k).collect();
            return Err(CliError::new(
                format!("Unknown field: {wanted}"),
                Some(&format!("Available fields: {}", keys.join(", "))),
            )
            .into());
        };
        let message = match value {
            None | Some(Value::Null) => String::new(),
            Some(value) => shown(key, value),
        };
        return Ok(Outcome::Data {
            data: Some(data),
            message: Some(message),
        });
    }
    let width = detail.iter().map(|(k, _)| k.len()).max().unwrap_or(0);
    let message = detail
        .iter()
        .map(|(key, value)| {
            let value = match value {
                None | Some(Value::Null) => "—".to_owned(),
                Some(value) => shown(key, value),
            };
            format!("{key:width$}  {value}")
        })
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Outcome::Data {
        data: Some(data),
        message: Some(message),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_links_and_dates() {
        assert_eq!(normalize_tag(" Perf "), Some("perf".into()));
        assert_eq!(normalize_tag("  "), None);
        assert_eq!(normalize_tag(&"x".repeat(65)), None);
        let env = Env::from([("ORGANON_WEB_URL", "https://web.test/app/")]);
        assert_eq!(
            links(&env, "w1"),
            (
                "organon://v2-workspace/w1".into(),
                "https://web.test/workspaces/w1".into()
            )
        );
        assert_eq!(js_date("not a date"), None);
    }
}
