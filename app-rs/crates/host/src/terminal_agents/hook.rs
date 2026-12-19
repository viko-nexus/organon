//! `notifications.hook` (host-service `trpc/router/notifications/notifications.ts`): the agents'
//! lifecycle hook. A shell hook posts here; the event is normalized, the terminal's workspace
//! found, and the binding store updated.
//!
//! Unauthenticated on purpose, as host-service's is: a caller can only move a status dot, ring a
//! chime and nudge a linked task forward for a real workspace's terminal.
//!
//! shortcut: what follows a recorded event ([`Effects`]: the account a session runs on, the
//! event bus, workspace activity and naming, the task nudge) is joined at 6-4d-4 with the
//! event bus and the Usage profiles; until then the defaults do nothing.

use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Event, Hint, Store, SubagentHook, now};

/// `agentIdentityInput`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInput {
    pub agent_id: Option<String>,
    pub session_id: Option<String>,
    pub definition_id: Option<String>,
}

/// `subagentInput`: set when the hook fired inside a subagent.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentInput {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub session_id: Option<String>,
    pub transcript_path: Option<String>,
    pub agent_transcript_path: Option<String>,
}

/// `hookInput`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookInput {
    pub terminal_id: Option<String>,
    pub event_type: Option<String>,
    pub agent: Option<AgentInput>,
    pub preview: Option<String>,
    pub subagent: Option<SubagentInput>,
    pub launch_id: Option<String>,
    pub account_profile: Option<String>,
    pub api_key: Option<bool>,
    pub attribution_token: Option<String>,
    pub transcript_path: Option<String>,
}

impl HookInput {
    /// The schema's length limits; host-service answers `BAD_REQUEST` past them.
    pub fn check(&self) -> Result<(), String> {
        for (name, value, max) in [
            ("launchId", &self.launch_id, 128),
            ("accountProfile", &self.account_profile, 4096),
            ("attributionToken", &self.attribution_token, 128),
            ("transcriptPath", &self.transcript_path, 4096),
        ] {
            if value
                .as_ref()
                .is_some_and(|v| v.encode_utf16().count() > max)
            {
                return Err(format!("{name} is longer than {max} characters"));
            }
        }
        Ok(())
    }
}

/// `{ success: true, ignored }`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct HookOutcome {
    pub success: bool,
    pub ignored: bool,
}

const IGNORED: HookOutcome = HookOutcome {
    success: true,
    ignored: true,
};
const RECORDED: HookOutcome = HookOutcome {
    success: true,
    ignored: false,
};

/// `AgentIdentity`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentIdentity {
    pub agent_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub definition_id: Option<String>,
}

/// What `fanOutAgentLifecycle` is given.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Lifecycle {
    pub workspace_id: String,
    pub event_type: &'static str,
    pub terminal_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentIdentity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    pub occurred_at: i64,
}

/// What a recorded hook sets off beyond the store.
pub trait Effects: Sync {
    /// `captureSessionAccount`: the account a just-attached session runs on.
    fn capture_account(
        &self,
        _agent: Option<&str>,
        _profile: &str,
        _api_key: bool,
    ) -> BoxFuture<'static, Option<Value>> {
        Box::pin(async { None })
    }
    /// `broadcastAgentBindingsChanged`, after a subagent's event.
    fn bindings_changed(&self, _workspace: &str, _at: i64) {}
    /// `fanOutAgentLifecycle`.
    fn lifecycle(&self, _event: Lifecycle) {}
}

/// No effects, until 6-4d-4b brings the bus and the account capture.
pub struct NoEffects;
impl Effects for NoEffects {}

/// `mapEventType`: the many hook names the agent CLIs use, as the five the host knows.
pub fn map_event_type(event: &str) -> Option<&'static str> {
    Some(match event {
        "Attached" | "attached" | "SessionStart" | "sessionStart" | "session_start" => "Attached",
        "Detached" | "detached" | "SessionEnd" | "sessionEnd" | "session_end" => "Detached",
        "Start"
        | "UserPromptSubmit"
        | "PostToolUse"
        | "PostToolUseFailure"
        | "PermissionResult"
        | "BeforeAgent"
        | "AfterTool"
        | "userPromptSubmitted"
        | "user_prompt_submit"
        | "postToolUse"
        | "post_tool_use"
        | "post_tool_use_failure"
        | "task_started"
        | "pre_tool"
        | "before_tool" => "Start",
        "PermissionRequest"
        | "Notification"
        | "PreToolUse"
        | "preToolUse"
        | "pre_tool_use"
        | "exec_approval_request"
        | "apply_patch_approval_request"
        | "request_user_input" => "PermissionRequest",
        "StopFailure" | "stop_failure" | "Failed" | "failed" => "Failed",
        "Stop"
        | "Interrupt"
        | "stop"
        | "agent-turn-complete"
        | "AfterAgent"
        | "task_complete"
        | "post_agent"
        | "post_agent_turn" => "Stop",
        _ => return None,
    })
}

/// `verifyAttributionToken`: the token this host gave the terminal's shell, compared in
/// constant time.
pub fn verify_attribution_token(terminal: &str, token: Option<&str>) -> bool {
    let Some(token) = token.filter(|t| {
        t.len() == 64
            && t.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }) else {
        return false;
    };
    let expected = crate::terminal::launch::attribution_token(terminal);
    expected.len() == token.len()
        && expected
            .bytes()
            .zip(token.bytes())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0
}

/// `trimOrUndefined`.
fn trimmed(value: Option<&str>) -> Option<String> {
    value
        .map(crate::js::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

/// `hook`. Errors are the store's database's.
pub async fn hook(
    store: &Store,
    input: HookInput,
    effects: &dyn Effects,
) -> anyhow::Result<HookOutcome> {
    let subagent_id = trimmed(input.subagent.as_ref().map(|s| s.id.as_str()));
    let event = if subagent_id.is_some() {
        None
    } else {
        input.event_type.as_deref().and_then(map_event_type)
    };
    if subagent_id.is_none() && event.is_none() {
        return Ok(IGNORED);
    }
    let Some(terminal) = input.terminal_id.clone().filter(|t| !store.has_chat(t)) else {
        return Ok(IGNORED);
    };
    let workspace: Option<String> = store.db(|c| {
        use rusqlite::OptionalExtension;
        c.query_row(
            "select origin_workspace_id from terminal_sessions where id = ?1",
            [&terminal],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()
        .map(Option::flatten)
    })?;
    let Some(workspace) = workspace.filter(|w| !w.is_empty()) else {
        return Ok(IGNORED);
    };
    let occurred_at = now();

    // A subagent's activity is not the terminal's lifecycle: no chime, no status change, no
    // session id; the roster's change goes out for the sidebar to refetch.
    if let Some(subagent_id) = subagent_id {
        let sub = input.subagent.unwrap_or_default();
        let recorded = store.record_subagent_hook(SubagentHook {
            terminal_id: terminal,
            workspace_id: workspace.clone(),
            event_type: input.event_type.unwrap_or_default(),
            subagent_id: subagent_id.clone(),
            agent_type: trimmed(sub.kind.as_deref()),
            hint: Hint {
                subagent_id,
                session_id: trimmed(sub.session_id.as_deref()),
                transcript_path: trimmed(sub.transcript_path.as_deref()),
                agent_transcript_path: trimmed(sub.agent_transcript_path.as_deref()),
            },
            occurred_at,
        });
        if !recorded {
            return Ok(IGNORED);
        }
        effects.bindings_changed(&workspace, occurred_at);
        return Ok(RECORDED);
    }
    let Some(event) = event else {
        return Ok(IGNORED);
    };

    let agent = input.agent.as_ref().and_then(|a| {
        Some(AgentIdentity {
            agent_id: trimmed(a.agent_id.as_deref())?,
            session_id: trimmed(a.session_id.as_deref()),
            definition_id: trimmed(a.definition_id.as_deref()),
        })
    });
    let preview = input
        .preview
        .as_deref()
        .map(|p| crate::js::slice_utf16(p, 4000));
    let preview = trimmed(preview);

    let prior = store.get(&terminal)?;
    let agent_id = agent.as_ref().map(|a| a.agent_id.as_str());
    let session = agent.as_ref().and_then(|a| a.session_id.as_deref());
    let launch = input.launch_id.as_deref().filter(|l| !l.is_empty());
    let new_account = match &prior {
        None => true,
        Some(p) => {
            p.account.is_none()
                || Some(p.agent_id.as_str()) != agent_id
                || launch.is_some_and(|l| Some(l) != p.launch_id.as_deref())
                || session
                    .zip(p.agent_session_id.as_deref())
                    .is_some_and(|(a, b)| a != b)
        }
    };
    let account = match &input.account_profile {
        Some(profile)
            if new_account
                && event == "Attached"
                && verify_attribution_token(&terminal, input.attribution_token.as_deref()) =>
        {
            effects
                .capture_account(agent_id, profile, input.api_key.unwrap_or(false))
                .await
        }
        _ => None,
    };
    store.record_event(Event {
        launch_id: trimmed(input.launch_id.as_deref()),
        account,
        terminal_id: terminal.clone(),
        workspace_id: workspace.clone(),
        event_type: event.to_owned(),
        agent_id: agent_id.map(str::to_owned),
        agent_session_id: session.map(str::to_owned),
        definition_id: agent.as_ref().and_then(|a| a.definition_id.clone()),
        occurred_at,
    })?;
    if let (Some(session), Some(path)) = (session, trimmed(input.transcript_path.as_deref())) {
        store.record_transcript_path(&terminal, session, &path)?;
    }
    effects.lifecycle(Lifecycle {
        workspace_id: workspace,
        event_type: event,
        terminal_id: terminal,
        agent,
        preview,
        occurred_at,
    });
    Ok(RECORDED)
}
