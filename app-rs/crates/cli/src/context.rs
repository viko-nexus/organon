//! The commands' context (`commands/middleware.ts`, `lib/resolve-auth.ts`, `lib/config.ts`): the
//! stored config, the credential, and the API client.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use organon_host_client::target::api_headers;
use organon_host_client::trpc::Client;
use organon_host_client::{CliError, manifest};
use serde_json::{Value, json};

use crate::Env;

/// `CANONICAL_URLS.API`: the desktop's local API.
pub const DEFAULT_API_URL: &str = "http://127.0.0.1:4890";
/// `AUTH_REFRESH_LEEWAY_MS`.
const AUTH_REFRESH_LEEWAY_MS: i64 = 5 * 60 * 1000;
/// `HOST_API_TOKEN_TIMEOUT_MS`.
const HOST_API_TOKEN_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthSource {
    Override,
    Host,
    Config,
    Oauth,
    Sandbox,
}

pub struct Context {
    pub app_home: PathBuf,
    /// `config.organizationId` after `ORGANON_ORGANIZATION_ID`.
    pub organization_id: Option<String>,
    pub api: Client,
    pub bearer: String,
    pub auth_source: AuthSource,
}

/// `env.ORGANON_API_URL`.
pub fn api_url(env: &Env) -> String {
    env.get("ORGANON_API_URL")
        .filter(|url| !url.is_empty())
        .unwrap_or(DEFAULT_API_URL)
        .to_owned()
}

pub fn config_path(app_home: &Path) -> PathBuf {
    app_home.join("config.json")
}

/// `readConfig`: `{}` when there is none; a group- or world-readable file is made 0600 first.
fn read_config(path: &Path) -> Result<Value, CliError> {
    let Ok(metadata) = std::fs::metadata(path) else {
        return Ok(json!({}));
    };
    if metadata.permissions().mode() & 0o077 != 0 {
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    let text = std::fs::read_to_string(path).map_err(|e| CliError::new(e.to_string(), None))?;
    serde_json::from_str(&text).map_err(|e| CliError::new(format!("JSON Parse error: {e}"), None))
}

/// `readHostApiToken`: in an Organon terminal, the API token of the account that runs the
/// workspace's host, so the CLI acts as that account. `None` outside one, or when the host is
/// down or does not give one.
async fn host_api_token(env: &Env, app_home: &Path) -> Option<String> {
    let organization = env.trimmed("ORGANON_ORGANIZATION_ID")?;
    if env.get("ORGANON_WORKSPACE_ID").is_none_or(str::is_empty)
        || env
            .get("ORGANON_SANDBOX_WORKSPACE_ID")
            .is_some_and(|v| !v.is_empty())
    {
        return None;
    }
    let held = manifest::read(&manifest::dir(app_home, organization))?;
    if !manifest::is_process_alive(held.pid) {
        return None;
    }
    let host = Client::new(
        format!("{}/trpc", held.endpoint),
        vec![(
            "Authorization".into(),
            format!("Bearer {}", held.auth_token),
        )],
    );
    let answer = host
        .query("host.apiToken", None, Some(HOST_API_TOKEN_TIMEOUT))
        .await
        .ok()??;
    answer.get("token")?.as_str().map(str::to_owned)
}

/// `resolveAuth`: `--api-key` or `ORGANON_API_KEY`, then the host's token (unless the command
/// spawns a host of its own), then the stored key, then the stored login.
pub async fn resolve(
    env: &Env,
    api_key: Option<&str>,
    use_host_token: bool,
) -> Result<Context, CliError> {
    let app_home = env.app_home();
    let config = read_config(&config_path(&app_home))?;
    let override_key = api_key
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .or_else(|| env.trimmed("ORGANON_API_KEY"));
    let host_token = match override_key {
        None if use_host_token => host_api_token(env, &app_home).await,
        _ => None,
    };
    let stored_key = config
        .get("apiKey")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|k| !k.is_empty());
    let (bearer, auth_source) = if let Some(key) = override_key {
        (key.to_owned(), AuthSource::Override)
    } else if let Some(token) = host_token {
        (token, AuthSource::Host)
    } else if let Some(key) = stored_key {
        (key.to_owned(), AuthSource::Config)
    } else if let Some(auth) = config.get("auth").filter(|a| a.is_object()) {
        let expires_at = auth.get("expiresAt").and_then(Value::as_f64).unwrap_or(0.0);
        // shortcut: a stale login is not refreshed, as `auth login` is gone (D-135); refresh it
        // here if a stored OAuth login comes back.
        if expires_at as i64 - AUTH_REFRESH_LEEWAY_MS <= now_ms() {
            return Err(CliError::new(
                "Session expired",
                Some("Run: organon auth login"),
            ));
        }
        let token = auth.get("accessToken").and_then(Value::as_str);
        (token.unwrap_or_default().to_owned(), AuthSource::Oauth)
    } else if env
        .get("ORGANON_SANDBOX_WORKSPACE_ID")
        .is_some_and(|v| !v.is_empty())
    {
        (String::new(), AuthSource::Sandbox)
    } else {
        return Err(CliError::new(
            "Not logged in",
            Some("Run: organon auth login (or set ORGANON_API_KEY)"),
        ));
    };
    let organization_id = env
        .trimmed("ORGANON_ORGANIZATION_ID")
        .map(str::to_owned)
        .or_else(|| {
            config
                .get("organizationId")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
        });
    let api_url = api_url(env);
    let api = Client::new(
        format!("{api_url}/api/trpc"),
        api_headers(&bearer, organization_id.as_deref(), crate::VERSION),
    )
    .rejecting_non_json_errors();
    Ok(Context {
        app_home,
        organization_id,
        api,
        bearer,
        auth_source,
    })
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn credentials_in_the_ts_cli_order() {
        let home = tempfile::tempdir().unwrap();
        let home_dir = home.path().to_str().unwrap();
        let env = Env::from([("HOME", home_dir)]);
        let error = resolve(&env, None, true).await.err().unwrap();
        assert_eq!(error.message, "Not logged in");

        let app_home = home.path().join(".organon");
        std::fs::create_dir_all(&app_home).unwrap();
        let config = config_path(&app_home);
        std::fs::write(
            &config,
            r#"{"apiKey":" sk_live_stored ","organizationId":"org-c"}"#,
        )
        .unwrap();
        std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o644)).unwrap();
        let ctx = resolve(&env, None, true).await.unwrap();
        assert_eq!(
            (ctx.bearer.as_str(), ctx.auth_source),
            ("sk_live_stored", AuthSource::Config)
        );
        assert_eq!(ctx.organization_id.as_deref(), Some("org-c"));
        assert_eq!(
            std::fs::metadata(&config).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(ctx.api.url(), "http://127.0.0.1:4890/api/trpc");

        let env = Env::from([
            ("HOME", home_dir),
            ("ORGANON_API_KEY", "env-key"),
            ("ORGANON_ORGANIZATION_ID", " org-e "),
            ("ORGANON_API_URL", "http://127.0.0.1:9"),
        ]);
        let ctx = resolve(&env, Some("  "), true).await.unwrap();
        assert_eq!(
            (ctx.bearer.as_str(), ctx.auth_source),
            ("env-key", AuthSource::Override)
        );
        assert_eq!(ctx.organization_id.as_deref(), Some("org-e"));
        assert_eq!(
            ctx.api.headers(),
            [
                ("Authorization".to_owned(), "Bearer env-key".to_owned()),
                ("x-organon-organization-id".to_owned(), "org-e".to_owned()),
                (
                    "x-organon-client".to_owned(),
                    format!("cli/{}", crate::VERSION)
                ),
            ]
        );

        std::fs::write(&config, r#"{"auth":{"accessToken":"old","expiresAt":1}}"#).unwrap();
        let env = Env::from([("HOME", home_dir)]);
        assert_eq!(
            resolve(&env, None, true).await.err().unwrap().message,
            "Session expired"
        );
        let later = now_ms() + 3_600_000;
        std::fs::write(
            &config,
            format!(r#"{{"auth":{{"accessToken":"fresh","expiresAt":{later}}}}}"#),
        )
        .unwrap();
        let ctx = resolve(&env, None, true).await.unwrap();
        assert_eq!(
            (ctx.bearer.as_str(), ctx.auth_source),
            ("fresh", AuthSource::Oauth)
        );
    }
}
