//! `organon hosts list` (commands/hosts/list).

use organon_host_client::host_id;
use serde_json::{Value, json};

use super::target;
use crate::output::{Outcome, table, truthy};
use crate::parse::Invocation;
use crate::spec::{Cmd, Opt};
use crate::{Env, Failure};

pub fn specs() -> Vec<Cmd> {
    vec![
        Cmd::command("list", "List hosts accessible to you in an organization")
            .opt(Opt::string("org").desc("Organization (id, slug, or name); defaults to active")),
    ]
}

pub async fn list(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let ctx = target::context(env, invocation).await?;
    let org = crate::org::from_context(&ctx, invocation.string("org")).await?;
    let input = json!({ "organizationId": org.id });
    let rows = ctx.api.query("host.list", Some(&input), None).await?;
    let local = host_id::host_id(env.get("HOST_CLIENT_ID"));
    let data = Value::Array(
        rows.as_ref()
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|row| {
                let online = if truthy(row.get("online")) {
                    "yes"
                } else if row.get("id").and_then(Value::as_str) == Some(local.as_str()) {
                    "local"
                } else {
                    "no"
                };
                json!({ "id": row.get("id"), "name": row.get("name"), "online": online })
            })
            .collect(),
    );
    let text = table(
        &data,
        &["name", "online", "id"],
        &["NAME", "ONLINE", "ID"],
        &[],
    );
    Ok(Outcome::Display { data, text })
}
