//! `organon organization` (commands/organization): list, switch and members list.

use organon_host_client::CliError;
use serde_json::{Value, json};

use super::target;
use crate::context;
use crate::output::{Outcome, table};
use crate::parse::Invocation;
use crate::spec::{Arg, Cmd, Opt};
use crate::{Env, Failure};

pub fn specs() -> Vec<Cmd> {
    vec![
        Cmd::command("list", "List organizations you belong to"),
        Cmd::group(
            "members",
            "Manage organization members",
            vec![
                Cmd::command("list", "List members of the active organization")
                    .opt(
                        Opt::string("search")
                            .alias("s")
                            .desc("Search by name or email"),
                    )
                    .opt(Opt::number("limit").default(json!(50)).desc("Max results")),
            ],
        ),
        Cmd::command("switch", "Switch the active organization for this CLI")
            .arg(Arg::positional("idOrSlug", "Organization id or slug").required()),
    ]
}

fn array(value: Option<Value>) -> Vec<Value> {
    match value {
        Some(Value::Array(items)) => items,
        _ => Vec::new(),
    }
}

pub async fn list(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let ctx = target::context(env, invocation).await?;
    let organizations = array(ctx.api.query("user.myOrganizations", None, None).await?);
    let current = ctx.api.query("user.myOrganization", None, None).await?;
    let active = current
        .as_ref()
        .and_then(|c| c.get("id"))
        .filter(|id| !id.is_null());
    let data = Value::Array(
        organizations
            .iter()
            .map(|o| {
                let is_active = active.is_some_and(|id| o.get("id") == Some(id));
                json!({
                    "id": o.get("id"),
                    "name": o.get("name"),
                    "slug": o.get("slug"),
                    "active": if is_active { "✓" } else { "" },
                })
            })
            .collect(),
    );
    let text = table(
        &data,
        &["name", "slug", "active"],
        &["NAME", "SLUG", "ACTIVE"],
        &[],
    );
    Ok(Outcome::Display { data, text })
}

pub async fn switch(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let ctx = target::context(env, invocation).await?;
    let id_or_slug = invocation.arg("idOrSlug").unwrap_or_default();
    let organizations = array(ctx.api.query("user.myOrganizations", None, None).await?);
    let Some(found) = organizations.iter().find(|o| {
        [o.get("id"), o.get("slug")]
            .iter()
            .any(|v| v.and_then(Value::as_str) == Some(id_or_slug))
    }) else {
        return Err(CliError::new(
            format!("Organization not found: {id_or_slug}"),
            Some("Run: organon organization list"),
        )
        .into());
    };
    let path = context::config_path(&ctx.app_home);
    let mut config = context::read_config(&path)?;
    config["organizationId"] = found.get("id").cloned().unwrap_or(Value::Null);
    context::write_config(&ctx.app_home, &config)?;
    Ok(Outcome::Data {
        data: Some(json!({
            "id": found.get("id"),
            "name": found.get("name"),
            "slug": found.get("slug"),
        })),
        message: Some(format!(
            "Switched to {}",
            crate::output::js_text(found.get("name"))
        )),
    })
}

/// `Array.prototype.slice(0, end)`'s end for a length.
fn slice_end(len: usize, end: f64) -> usize {
    let end = end.trunc();
    if end < 0.0 {
        (len as f64 + end).max(0.0) as usize
    } else {
        end.min(len as f64) as usize
    }
}

pub async fn members_list(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let ctx = target::context(env, invocation).await?;
    let search = invocation.string("search").map(str::to_lowercase);
    let members = array(
        ctx.api
            .query("organization.listMembers", None, None)
            .await?,
    );
    let lower = |m: &Value, key: &str| {
        m.pointer(&format!("/user/{key}"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_lowercase()
    };
    let matched: Vec<&Value> = members
        .iter()
        .filter(|m| {
            search.as_deref().is_none_or(|s| {
                s.is_empty() || lower(m, "name").contains(s) || lower(m, "email").contains(s)
            })
        })
        .collect();
    let end = slice_end(matched.len(), invocation.number("limit").unwrap_or(50.0));
    let data = Value::Array(
        matched[..end]
            .iter()
            .map(|m| {
                let user = |key: &str| m.pointer(&format!("/user/{key}")).cloned();
                json!({
                    "id": user("id"),
                    "name": user("name"),
                    "email": user("email"),
                    "image": user("image"),
                    "role": m.get("role"),
                })
            })
            .collect(),
    );
    let text = table(
        &data,
        &["name", "email", "role", "id"],
        &["NAME", "EMAIL", "ROLE", "ID"],
        &[],
    );
    Ok(Outcome::Display { data, text })
}

#[cfg(test)]
mod tests {
    #[test]
    fn slice_end_is_javascript_slice() {
        assert_eq!(super::slice_end(3, 50.0), 3);
        assert_eq!(super::slice_end(3, 1.9), 1);
        assert_eq!(super::slice_end(3, -1.0), 2);
        assert_eq!(super::slice_end(3, -9.0), 0);
    }
}
