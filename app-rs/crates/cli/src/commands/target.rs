//! The host a host command talks to: `lib/host-target`, `lib/host-workspaces` and
//! `lib/resolve-host-client.ts` of the TS CLI.

use organon_host_client::target::{HostTarget, TargetOptions, resolve_host_target};
use organon_host_client::{CliError, host_id};
use serde_json::{Value, json};

use crate::context::{self, Context};
use crate::parse::Invocation;
use crate::{Env, Failure};

/// `env.RELAY_URL`'s default.
const DEFAULT_RELAY_URL: &str = "http://127.0.0.1:4890";

/// A command's context with its active organization.
pub struct Scope {
    pub ctx: Context,
    pub organization_id: String,
    /// `getHostId()`.
    pub local_host_id: String,
    api_url: String,
    relay_url: String,
}

/// The middleware's context; no check of the organization yet, as some commands check their
/// arguments first.
pub async fn context(env: &Env, invocation: &Invocation<'_>) -> Result<Context, Failure> {
    Ok(context::resolve(env, invocation.string("api-key"), true).await?)
}

/// `ctx.config.organizationId`, or the TS CLI's refusal.
pub fn scope(env: &Env, ctx: Context) -> Result<Scope, Failure> {
    let Some(organization_id) = ctx.organization_id.clone() else {
        return Err(CliError::new(
            "No active organization",
            Some("Run: organon organization switch <id-or-slug>"),
        )
        .into());
    };
    Ok(Scope {
        ctx,
        organization_id,
        local_host_id: host_id::host_id(env.get("HOST_CLIENT_ID")),
        api_url: context::api_url(env),
        relay_url: env
            .get("RELAY_URL")
            .filter(|url| !url.is_empty())
            .unwrap_or(DEFAULT_RELAY_URL)
            .to_owned(),
    })
}

/// Both in one step, for the commands that check nothing first.
pub async fn resolve(env: &Env, invocation: &Invocation<'_>) -> Result<Scope, Failure> {
    scope(env, context(env, invocation).await?)
}

impl Scope {
    /// `resolveHostFilter`: `--local` is this machine, `--host` that host, neither `None`.
    pub fn host_filter(&self, invocation: &Invocation<'_>) -> Result<Option<String>, CliError> {
        let host = invocation.string("host");
        let local = invocation.boolean("local").unwrap_or(false);
        if host.is_some_and(|h| !h.is_empty()) && local {
            return Err(CliError::new(
                "Pass either --host or --local, not both",
                Some("Use --local for this machine, --host <id> for a specific host."),
            ));
        }
        if local {
            return Ok(Some(self.local_host_id.clone()));
        }
        Ok(host.map(str::to_owned))
    }

    /// `requireHostTarget`: `--host` or `--local`, one of them.
    pub fn require_host(&self, invocation: &Invocation<'_>) -> Result<String, CliError> {
        self.host_filter(invocation)?
            .filter(|h| !h.is_empty())
            .ok_or_else(|| {
                CliError::new(
                    "Target host required",
                    Some("Pass --local for this machine, or --host <id> for a specific host."),
                )
            })
    }

    /// `resolveWorkspaceHost`: the filter, else this machine.
    pub fn workspace_host(&self, invocation: &Invocation<'_>) -> Result<String, CliError> {
        Ok(self
            .host_filter(invocation)?
            .unwrap_or_else(|| self.local_host_id.clone()))
    }

    /// `resolveHostTarget`.
    pub async fn target(&self, host_id: &str) -> Result<HostTarget, CliError> {
        resolve_host_target(TargetOptions {
            requested_host_id: host_id,
            organization_id: &self.organization_id,
            user_jwt: &self.ctx.bearer,
            local_host_id: &self.local_host_id,
            app_home: &self.ctx.app_home,
            api: &self.ctx.api,
            api_url: &self.api_url,
            relay_url: &self.relay_url,
        })
        .await
    }

    /// `resolveHostClient`: `--host`, else this machine (`--local` is not read).
    pub async fn host_client(&self, invocation: &Invocation<'_>) -> Result<HostTarget, CliError> {
        let host = invocation
            .string("host")
            .map(str::to_owned)
            .unwrap_or_else(|| self.local_host_id.clone());
        self.target(&host).await
    }

    /// `listWorkspacesOnHost`: the host's `workspace.list`.
    pub async fn workspaces(&self, target: &HostTarget) -> Result<Vec<Value>, Failure> {
        let rows = target.client.query("workspace.list", None, None).await?;
        Ok(rows
            .and_then(|rows| rows.as_array().cloned())
            .unwrap_or_default())
    }

    /// `resolveWorkspaceTarget`: the workspace row on the host `--local` or `--host` names, else
    /// on this machine, and that host.
    pub async fn workspace(
        &self,
        invocation: &Invocation<'_>,
        workspace_id: &str,
    ) -> Result<(Value, HostTarget), Failure> {
        let host_id = self.workspace_host(invocation)?;
        self.workspace_on(&host_id, workspace_id).await
    }

    pub async fn workspace_on(
        &self,
        host_id: &str,
        workspace_id: &str,
    ) -> Result<(Value, HostTarget), Failure> {
        let target = self.target(host_id).await?;
        let Some(row) = self
            .workspaces(&target)
            .await?
            .into_iter()
            .find(|row| row.get("id").and_then(Value::as_str) == Some(workspace_id))
        else {
            return Err(CliError::new(
                format!("Workspace not found on host {host_id}: {workspace_id}"),
                Some("Pass --host <id> if it lives on another machine"),
            )
            .into());
        };
        Ok((row, target))
    }

    /// The API's `host.list`, `[]` when it fails.
    pub async fn hosts(&self) -> Vec<Value> {
        let input = json!({ "organizationId": self.organization_id });
        self.ctx
            .api
            .query("host.list", Some(&input), None)
            .await
            .ok()
            .flatten()
            .and_then(|hosts| hosts.as_array().cloned())
            .unwrap_or_default()
    }
}

/// `/No procedure found on path "?<prefix>/` on the error's message: a host too old for a router.
pub fn no_procedure(failure: &Failure, prefix: &str) -> bool {
    let message = match failure {
        Failure::Trpc(error) => error.to_string(),
        Failure::Cli(error) => error.message.clone(),
    };
    message
        .match_indices("No procedure found on path ")
        .any(|(at, found)| {
            let rest = &message[at + found.len()..];
            rest.strip_prefix('"').unwrap_or(rest).starts_with(prefix)
        })
}

/// `error.data.code`.
pub fn code(failure: &Failure) -> Option<&str> {
    match failure {
        Failure::Trpc(error) => error.code(),
        Failure::Cli(_) => None,
    }
}

/// `error instanceof Error ? error.message : String(error)`.
pub fn message(failure: &Failure) -> String {
    match failure {
        Failure::Trpc(error) => error.to_string(),
        Failure::Cli(error) => error.message.clone(),
    }
}

/// A field of a row, `None` for a missing or null one (`row.x ?? …`).
pub fn field<'a>(row: &'a Value, key: &str) -> Option<&'a Value> {
    row.get(key).filter(|v| !v.is_null())
}

pub fn text<'a>(row: &'a Value, key: &str) -> Option<&'a str> {
    row.get(key).and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use organon_host_client::trpc;

    #[test]
    fn an_old_host_is_told_by_its_message() {
        let failure = |message: &str| {
            Failure::Trpc(trpc::Error::Trpc {
                message: message.into(),
                data: Value::Null,
                http_status: Some(404),
            })
        };
        assert!(no_procedure(
            &failure(r#"No procedure found on path "panes.list""#),
            "panes."
        ));
        assert!(no_procedure(
            &failure("No procedure found on path panes.list"),
            "panes."
        ));
        assert!(!no_procedure(
            &failure(r#"No procedure found on path "sessions.list""#),
            "panes."
        ));
    }
}
