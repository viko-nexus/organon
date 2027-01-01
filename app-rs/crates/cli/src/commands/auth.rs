//! `organon auth` (commands/auth): whoami, logout and the hidden mcp-headers.

use organon_host_client::CliError;
use serde_json::{Map, Value, json};

use super::target;
use crate::context::{self, AuthSource};
use crate::output::Outcome;
use crate::parse::Invocation;
use crate::spec::Cmd;
use crate::{Env, Failure};

/// `ORGANIZATION_HEADER`.
const ORGANIZATION_HEADER: &str = "x-organon-organization-id";

pub fn specs() -> Vec<Cmd> {
    let mut mcp_headers = Cmd::command(
        "mcp-headers",
        "Print the auth headers for Organon's plugin MCP endpoints (for an agent's headers helper)",
    );
    // An agent's headers helper runs it; a person never types it.
    mcp_headers.hidden = true;
    vec![
        Cmd::command("logout", "Clear stored credentials"),
        mcp_headers,
        Cmd::command("whoami", "Show current user, organization, and auth source"),
    ]
}

pub async fn whoami(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let ctx = target::context(env, invocation).await?;
    let user = ctx
        .api
        .query("user.me", None, None)
        .await?
        .unwrap_or(Value::Null);
    let organization = ctx
        .api
        .query("user.myOrganization", None, None)
        .await?
        .filter(|o| crate::output::truthy(Some(o)))
        .ok_or_else(|| CliError::new("No organization found", None))?;
    let auth_line = match ctx.auth_source {
        AuthSource::Host => "Organon app (the account that runs this terminal's workspace)",
        AuthSource::Override => "API key (from --api-key flag or ORGANON_API_KEY env)",
        AuthSource::Config | AuthSource::Sandbox => "API key (stored in config.json)",
    };
    let text = |v: &Value, key: &str| crate::output::js_text(v.get(key));
    let message = format!(
        "Signed in as {} ({})\nOrganization: {}\nAuth: {auth_line}",
        text(&user, "name"),
        text(&user, "email"),
        text(&organization, "name"),
    );
    Ok(Outcome::Data {
        data: Some(json!({
            "userId": user.get("id"),
            "email": user.get("email"),
            "name": user.get("name"),
            "organizationId": organization.get("id"),
            "organizationName": organization.get("name"),
            "authSource": ctx.auth_source.name(),
        })),
        message: Some(message),
    })
}

/// No middleware: it works without a credential.
pub fn logout(env: &Env) -> Result<Outcome, Failure> {
    let app_home = env.app_home();
    let mut config = context::read_config(&context::config_path(&app_home))?;
    if let Some(map) = config.as_object_mut() {
        // `auth`: the OAuth login an older CLI stored.
        map.remove("auth");
        map.remove("apiKey");
    }
    context::write_config(&app_home, &config)?;
    Ok(Outcome::Data {
        data: None,
        message: Some("Logged out.".into()),
    })
}

pub async fn mcp_headers(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let ctx = target::context(env, invocation).await?;
    let mut headers = Map::new();
    if !ctx.bearer.is_empty() {
        headers.insert(
            "Authorization".into(),
            json!(format!("Bearer {}", ctx.bearer)),
        );
    }
    if let Some(organization) = &ctx.organization_id {
        headers.insert(ORGANIZATION_HEADER.into(), json!(organization));
    }
    let headers = Value::Object(headers);
    // stdout must be the JSON object and nothing else: the agent parses the whole of it.
    Ok(Outcome::Data {
        message: Some(crate::output::stringify(&headers)),
        data: Some(headers),
    })
}
