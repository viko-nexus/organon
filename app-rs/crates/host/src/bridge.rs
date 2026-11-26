//! The Rust host's way into what the original still owns (phase 13, wave 3-0): its event bus
//! and its git status cache. A Rust write that the original would follow with
//! `project:changed`, `workspace:changed` or a git status mark sends the same message to
//! `POST /front-door/bridge` on the original (`front-door-bridge.ts`), after the write has
//! committed. It goes when host-service retires.

use anyhow::{Result, anyhow};
use reqwest::header::CONTENT_TYPE;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Change {
    Created,
    Updated,
    Deleted,
}

/// No `Deleted`: a deleted workspace's event needs the row the delete removed, which the
/// bridge could not read back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceChange {
    Created,
    Updated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind")]
pub enum Message {
    #[serde(rename = "project")]
    Project {
        #[serde(rename = "projectId")]
        project_id: String,
        change: Change,
    },
    #[serde(rename = "workspace")]
    Workspace {
        #[serde(rename = "workspaceId")]
        workspace_id: String,
        change: WorkspaceChange,
    },
    #[serde(rename = "gitStatus")]
    GitStatus {
        #[serde(rename = "workspaceId")]
        workspace_id: String,
    },
}

#[derive(Clone)]
pub struct Bridge {
    url: String,
    secret: String,
    client: reqwest::Client,
}

/// The secret stays out of logs and panics.
impl std::fmt::Debug for Bridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bridge").field("url", &self.url).finish()
    }
}

impl Bridge {
    pub fn new(upstream: &str, secret: String, client: reqwest::Client) -> Self {
        Self {
            url: format!("{}/front-door/bridge", upstream.trim_end_matches('/')),
            secret,
            client,
        }
    }

    /// Sends the messages, trying twice: the write has already committed, and a lost event
    /// leaves the UI showing what was there before it.
    pub async fn publish(&self, messages: &[Message]) -> Result<()> {
        if messages.is_empty() {
            return Ok(());
        }
        let body = serde_json::to_vec(&serde_json::json!({ "messages": messages }))?;
        let mut last = anyhow!("the bridge was not reached");
        for _ in 0..2 {
            let sent = self
                .client
                .post(&self.url)
                .bearer_auth(&self.secret)
                .header(CONTENT_TYPE, "application/json")
                .body(body.clone())
                .send()
                .await;
            match sent {
                Ok(response) if response.status().is_success() => return Ok(()),
                Ok(response) => last = anyhow!("the bridge answered {}", response.status()),
                Err(e) => last = e.into(),
            }
        }
        Err(last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, extract::State, http::HeaderMap, http::StatusCode, routing::post};
    use std::sync::{Arc, Mutex};

    type Seen = Arc<Mutex<Vec<(Option<String>, serde_json::Value)>>>;

    async fn server(status: StatusCode) -> (String, Seen) {
        let seen: Seen = Arc::default();
        let app = Router::new()
            .route(
                "/front-door/bridge",
                post(
                    |State((seen, status)): State<(Seen, StatusCode)>,
                     headers: HeaderMap,
                     body: String| async move {
                        let auth = headers
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_owned);
                        let value = serde_json::from_str(&body).unwrap_or_default();
                        if let Ok(mut seen) = seen.lock() {
                            seen.push((auth, value));
                        }
                        status
                    },
                ),
            )
            .with_state((seen.clone(), status));
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("addr"));
        tokio::spawn(async move { axum::serve(listener, app).await });
        (base, seen)
    }

    #[tokio::test]
    async fn sends_the_messages_with_the_host_secret() {
        let (base, seen) = server(StatusCode::OK).await;
        let bridge = Bridge::new(&format!("{base}/"), "s3cret".into(), reqwest::Client::new());
        bridge
            .publish(&[
                Message::Project {
                    project_id: "p1".into(),
                    change: Change::Updated,
                },
                Message::Workspace {
                    workspace_id: "w1".into(),
                    change: WorkspaceChange::Created,
                },
                Message::GitStatus {
                    workspace_id: "w1".into(),
                },
            ])
            .await
            .expect("published");
        let seen = seen.lock().expect("seen").clone();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0.as_deref(), Some("Bearer s3cret"));
        assert_eq!(
            seen[0].1,
            serde_json::json!({ "messages": [
                { "kind": "project", "projectId": "p1", "change": "updated" },
                { "kind": "workspace", "workspaceId": "w1", "change": "created" },
                { "kind": "gitStatus", "workspaceId": "w1" },
            ]})
        );
    }

    #[tokio::test]
    async fn tries_twice_then_reports_the_failure() {
        let (base, seen) = server(StatusCode::INTERNAL_SERVER_ERROR).await;
        let bridge = Bridge::new(&base, "s".into(), reqwest::Client::new());
        let message = Message::GitStatus {
            workspace_id: "w".into(),
        };
        let failed = bridge.publish(&[message]).await;
        assert!(failed.is_err());
        assert_eq!(seen.lock().expect("seen").len(), 2);
    }

    #[tokio::test]
    async fn sends_nothing_for_no_messages() {
        let (base, seen) = server(StatusCode::OK).await;
        let bridge = Bridge::new(&base, "s".into(), reqwest::Client::new());
        bridge.publish(&[]).await.expect("nothing to send");
        assert!(seen.lock().expect("seen").is_empty());
    }

    #[test]
    fn keeps_the_secret_out_of_debug_output() {
        let bridge = Bridge::new("http://h", "s3cret".into(), reqwest::Client::new());
        assert!(!format!("{bridge:?}").contains("s3cret"));
    }
}
