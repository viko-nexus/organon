//! Which host a command talks to and how (the CLI's `lib/host-target/resolveHostTarget.ts`), and
//! the credential headers of the API client (`lib/api-client.ts`).

use std::path::Path;

use base64::Engine;
use serde_json::Value;

use crate::trpc::Client;
use crate::{CliError, manifest};

/// `ORGANIZATION_HEADER` (shared/constants.ts).
pub const ORGANIZATION_HEADER: &str = "x-organon-organization-id";
/// `ORGANON_USER_ID_HEADER` (shared/host-routing.ts).
pub const USER_ID_HEADER: &str = "x-organon-user-id";
const MACHINE_ID_HEADER: &str = "x-organon-client-machine-id";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Local,
    Remote,
}

/// `HostWsEndpoint`: the WebSocket origin of the host's WS routes and their `?token=`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WsEndpoint {
    pub base_ws_url: String,
    pub token: String,
}

#[derive(Debug, Clone)]
pub struct HostTarget {
    pub kind: Kind,
    pub host_id: String,
    pub client: Client,
    pub ws: WsEndpoint,
}

pub struct TargetOptions<'a> {
    /// Always a concrete host id: there is no implicit local fallback.
    pub requested_host_id: &'a str,
    pub organization_id: &'a str,
    pub user_jwt: &'a str,
    /// `getHostId()` of this machine.
    pub local_host_id: &'a str,
    pub app_home: &'a Path,
    /// The API client, which names the relay a remote host is on.
    pub api: &'a Client,
    /// `env.ORGANON_API_URL`, where an API key is traded for a JWT.
    pub api_url: &'a str,
    /// `env.RELAY_URL`, used only when the API does not answer.
    pub relay_url: &'a str,
}

/// `resolveHostTarget`.
pub async fn resolve_host_target(options: TargetOptions<'_>) -> Result<HostTarget, CliError> {
    let local = options.local_host_id;
    if options.requested_host_id == local {
        let dir = manifest::dir(options.app_home, options.organization_id);
        let Some(manifest) = manifest::read(&dir) else {
            return Err(CliError::new(
                "Host service for this machine isn't running",
                Some("Run: organon start"),
            ));
        };
        if !manifest::is_process_alive(manifest.pid) {
            return Err(CliError::new(
                "Host service manifest is stale (recorded PID is dead)",
                Some("Run: organon start"),
            ));
        }
        let mut headers = vec![
            (
                "Authorization".to_owned(),
                format!("Bearer {}", manifest.auth_token),
            ),
            (MACHINE_ID_HEADER.to_owned(), local.to_owned()),
        ];
        // Names the user to the local host so it can stamp createdByUserId.
        if let Some(user) = read_jwt_subject(options.user_jwt) {
            headers.push((USER_ID_HEADER.to_owned(), user));
        }
        return Ok(HostTarget {
            kind: Kind::Local,
            host_id: local.to_owned(),
            client: Client::new(format!("{}/trpc", manifest.endpoint), headers),
            ws: WsEndpoint {
                base_ws_url: ws_origin(&manifest.endpoint),
                token: manifest.auth_token,
            },
        });
    }
    // Encoded, unlike the TS CLI: a `--host` with `/`, `?` or `#` must not change the relay path.
    let encode = |part: &str| {
        percent_encoding::utf8_percent_encode(part, crate::trpc::URI_COMPONENT).to_string()
    };
    let routing_key = format!(
        "{}:{}",
        encode(options.organization_id),
        encode(options.requested_host_id)
    );
    let relay = relay_url(options.api, options.relay_url).await;
    let jwt = jwt_for_api_key(options.user_jwt, options.api_url).await?;
    let mut headers = Vec::new();
    // A cloud workspace has no bearer; its firewall adds its credential.
    if !jwt.is_empty() {
        headers.push(("Authorization".to_owned(), format!("Bearer {jwt}")));
    }
    headers.push((MACHINE_ID_HEADER.to_owned(), local.to_owned()));
    Ok(HostTarget {
        kind: Kind::Remote,
        host_id: options.requested_host_id.to_owned(),
        client: Client::new(format!("{relay}/hosts/{routing_key}/trpc"), headers),
        ws: WsEndpoint {
            base_ws_url: format!("{}/hosts/{routing_key}", ws_origin(&relay)),
            token: jwt,
        },
    })
}

/// `replace(/^http/, "ws")`.
fn ws_origin(url: &str) -> String {
    match url.strip_prefix("http") {
        Some(rest) => format!("ws{rest}"),
        None => url.to_owned(),
    }
}

/// `getRelayUrl`: the relay the API names, else `fallback`.
async fn relay_url(api: &Client, fallback: &str) -> String {
    api.query("host.relayEndpoint", None, None)
        .await
        .ok()
        .flatten()
        .and_then(|endpoint| endpoint.get("url")?.as_str().map(str::to_owned))
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| fallback.to_owned())
}

/// `jwtForApiKey`: an `sk_live_` key is traded for a JWT at the API; any other credential is
/// returned as is.
pub async fn jwt_for_api_key(bearer: &str, api_url: &str) -> Result<String, CliError> {
    if !bearer.starts_with("sk_live_") {
        return Ok(bearer.to_owned());
    }
    let response = crate::http_client()
        .get(format!("{api_url}/api/auth/token"))
        .header("x-api-key", bearer)
        .send()
        .await
        .map_err(|_| CliError::new("Could not connect to API", Some("Is the API running?")))?;
    let status = response.status();
    let body: Option<Value> = if status.is_success() {
        let text = response.text().await.unwrap_or_default();
        serde_json::from_str(&text).ok()
    } else {
        None
    };
    body.and_then(|b| b.get("token")?.as_str().map(str::to_owned))
        .ok_or_else(|| {
            CliError::new(
                format!(
                    "Could not get a token for this API key ({})",
                    status.as_u16()
                ),
                Some("Check the key with: organon auth whoami"),
            )
        })
}

/// `readJwtSubject`: the unverified `sub` claim of a JWT, `None` for anything else.
pub fn read_jwt_subject(token: &str) -> Option<String> {
    let parts: Vec<&str> = token.split('.').collect();
    let [_, payload, _] = parts[..] else {
        return None;
    };
    if payload.is_empty() {
        return None;
    }
    let base64 = payload.replace('-', "+").replace('_', "/");
    let padded = format!("{base64}{}", "=".repeat((4 - base64.len() % 4) % 4));
    let payload = base64::engine::general_purpose::STANDARD
        .decode(padded)
        .ok()?;
    let claims: Value = serde_json::from_slice(&payload).ok()?;
    claims
        .get("sub")?
        .as_str()
        .filter(|sub| !sub.is_empty())
        .map(str::to_owned)
}

/// The API client's headers (`createApiClient`): an `sk_live_` key goes in `x-api-key`, any other
/// credential as a bearer, none at all when empty; then the organization and the client version.
pub fn api_headers(
    bearer: &str,
    organization_id: Option<&str>,
    version: &str,
) -> Vec<(String, String)> {
    let mut headers = Vec::new();
    if bearer.starts_with("sk_live_") {
        headers.push(("x-api-key".to_owned(), bearer.to_owned()));
    } else if !bearer.is_empty() {
        headers.push(("Authorization".to_owned(), format!("Bearer {bearer}")));
    }
    if let Some(organization) = organization_id.filter(|id| !id.is_empty()) {
        headers.push((ORGANIZATION_HEADER.to_owned(), organization.to_owned()));
    }
    headers.push(("x-organon-client".to_owned(), format!("cli/{version}")));
    headers
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Manifest;

    fn jwt(claims: &str) -> String {
        let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        format!("h.{}.s", engine.encode(claims))
    }

    fn options<'a>(
        home: &'a Path,
        api: &'a Client,
        host: &'a str,
        user: &'a str,
    ) -> TargetOptions<'a> {
        TargetOptions {
            requested_host_id: host,
            organization_id: "org-1",
            user_jwt: user,
            local_host_id: "local-host",
            app_home: home,
            api,
            api_url: "http://127.0.0.1:1",
            relay_url: "http://127.0.0.1:2",
        }
    }

    #[tokio::test]
    async fn local_target_comes_from_a_live_manifest() {
        let home = tempfile::tempdir().unwrap();
        let api = Client::new("http://127.0.0.1:1/api/trpc", vec![]);
        let user = jwt(r#"{"sub":"user-9"}"#);
        let missing = resolve_host_target(options(home.path(), &api, "local-host", &user))
            .await
            .unwrap_err();
        assert_eq!(
            missing.message,
            "Host service for this machine isn't running"
        );
        assert_eq!(missing.hint.as_deref(), Some("Run: organon start"));

        let dir = manifest::dir(home.path(), "org-1");
        let mut held = Manifest {
            pid: 4_000_000,
            endpoint: "http://127.0.0.1:5123".into(),
            auth_token: "fake-secret".into(),
            started_at: 1,
            organization_id: "org-1".into(),
        };
        manifest::write(&dir, &held).unwrap();
        let stale = resolve_host_target(options(home.path(), &api, "local-host", &user))
            .await
            .unwrap_err();
        assert_eq!(
            stale.message,
            "Host service manifest is stale (recorded PID is dead)"
        );

        held.pid = std::process::id();
        manifest::write(&dir, &held).unwrap();
        let target = resolve_host_target(options(home.path(), &api, "local-host", &user))
            .await
            .unwrap();
        assert_eq!(target.kind, Kind::Local);
        assert_eq!(target.client.url(), "http://127.0.0.1:5123/trpc");
        assert_eq!(
            target.client.headers(),
            [
                ("Authorization".to_owned(), "Bearer fake-secret".to_owned()),
                (MACHINE_ID_HEADER.to_owned(), "local-host".to_owned()),
                (USER_ID_HEADER.to_owned(), "user-9".to_owned()),
            ]
        );
        assert_eq!(
            target.ws,
            WsEndpoint {
                base_ws_url: "ws://127.0.0.1:5123".into(),
                token: "fake-secret".into(),
            }
        );
    }

    #[tokio::test]
    async fn remote_targets_go_through_the_relay() {
        let home = tempfile::tempdir().unwrap();
        let api = Client::new("http://127.0.0.1:1/api/trpc", vec![]);
        // The API does not answer: the relay falls back to RELAY_URL.
        let target = resolve_host_target(options(home.path(), &api, "other", "user-jwt"))
            .await
            .unwrap();
        assert_eq!(target.kind, Kind::Remote);
        assert_eq!(
            target.client.url(),
            "http://127.0.0.1:2/hosts/org-1:other/trpc"
        );
        assert_eq!(target.ws.base_ws_url, "ws://127.0.0.1:2/hosts/org-1:other");
        assert_eq!(target.ws.token, "user-jwt");
        let odd = resolve_host_target(options(home.path(), &api, "a/b?c#d e", "user-jwt"))
            .await
            .unwrap();
        assert_eq!(odd.host_id, "a/b?c#d e");
        assert_eq!(
            odd.client.url(),
            "http://127.0.0.1:2/hosts/org-1:a%2Fb%3Fc%23d%20e/trpc"
        );
    }

    #[test]
    fn jwt_subject_and_api_headers() {
        assert_eq!(
            read_jwt_subject(&jwt(r#"{"sub":"u"}"#)).as_deref(),
            Some("u")
        );
        assert_eq!(read_jwt_subject(&jwt(r#"{"sub":""}"#)), None);
        assert_eq!(read_jwt_subject("sk_live_abc"), None);
        assert_eq!(
            api_headers("sk_live_k", Some("org"), "2.0.9"),
            [
                ("x-api-key".to_owned(), "sk_live_k".to_owned()),
                (ORGANIZATION_HEADER.to_owned(), "org".to_owned()),
                ("x-organon-client".to_owned(), "cli/2.0.9".to_owned()),
            ]
        );
        assert_eq!(
            api_headers("", None, "1")[..],
            [("x-organon-client".to_owned(), "cli/1".to_owned())]
        );
        assert_eq!(api_headers("jwt", None, "1")[0].1, "Bearer jwt");
    }
}
