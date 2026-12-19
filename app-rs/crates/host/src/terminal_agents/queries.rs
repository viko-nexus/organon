//! The `terminalAgents` router's reads and its two small writes that need no agent launch
//! (`list`, `listByWorkspace`, `findActive`, `get`, `resumeCandidate`, `resumedSuccessor`,
//! `seedResumeCandidate`, `clearWorkspaceStatuses`), and the transcripts (`transcript`,
//! `subagentTranscript`). Their inputs are checked where they are routed, in 6-4d-4.

use super::persistence::{self, Seed, Seeded};
use super::{Binding, Store, now};
use serde::Serialize;

/// `resumeCandidate`'s answer.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeCandidate {
    pub terminal_id: String,
    pub agent_id: String,
    pub definition_id: Option<String>,
    pub agent_session_id: String,
    pub ended_at: Option<i64>,
    /// What `agents.run` takes with `resumeSessionId`.
    pub agent: String,
    pub agent_label: String,
    /// False when the agent's config has no resume args, or is gone.
    pub resume_supported: bool,
}

/// `resumeCandidate`.
pub fn resume_candidate(
    store: &Store,
    workspace: &str,
    terminal: &str,
) -> anyhow::Result<Option<ResumeCandidate>> {
    store.db(|c| {
        let Some(binding) = persistence::find_resume_candidate(c, workspace, terminal)? else {
            return Ok(None);
        };
        let Some(session) = binding.agent_session_id.clone() else {
            return Ok(None);
        };
        let key = binding
            .definition_id
            .as_deref()
            .unwrap_or(&binding.agent_id);
        let config = persistence::resolve_agent_config(c, key)?;
        Ok(Some(ResumeCandidate {
            agent: config
                .as_ref()
                .map_or_else(|| binding.agent_id.clone(), |c| c.id.clone()),
            agent_label: config
                .as_ref()
                .map_or_else(|| binding.agent_id.clone(), |c| c.label.clone()),
            resume_supported: config.as_ref().is_some_and(|c| !c.resume_args.is_empty()),
            terminal_id: binding.terminal_id,
            agent_id: binding.agent_id,
            definition_id: binding.definition_id,
            agent_session_id: session,
            ended_at: binding.ended_at,
        }))
    })
}

/// `resumedSuccessor`'s answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Successor {
    pub terminal_id: String,
    pub label: String,
}

/// `findResumedSuccessor`: the terminal a resumed session runs in now, with its agent's label.
pub fn resumed_successor(
    store: &Store,
    workspace: &str,
    terminal: &str,
) -> anyhow::Result<Option<Successor>> {
    store.db(|c| {
        let successor = persistence::resumed_successor_terminal(c, workspace, terminal)?;
        let origin = persistence::get(c, terminal)?;
        let (Some(successor), Some(origin)) = (successor, origin) else {
            return Ok(None);
        };
        let key = origin.definition_id.as_deref().unwrap_or(&origin.agent_id);
        let config = persistence::resolve_agent_config(c, key)?;
        Ok(Some(Successor {
            terminal_id: successor,
            label: config.map_or(origin.agent_id, |c| c.label),
        }))
    })
}

/// `get`: the terminal's binding, ended ones too, when it is this workspace's.
pub fn get(store: &Store, workspace: &str, terminal: &str) -> anyhow::Result<Option<Binding>> {
    Ok(store
        .db(|c| persistence::get(c, terminal))?
        .filter(|b| b.workspace_id == workspace))
}

/// `seedResumeCandidate`: none when the terminal is not this workspace's (`NOT_FOUND`), else
/// whether it was seeded.
pub fn seed_resume_candidate(
    store: &Store,
    workspace: &str,
    terminal: &str,
    agent: &str,
    session: &str,
    definition: Option<&str>,
) -> anyhow::Result<Option<bool>> {
    let seed = Seed {
        terminal,
        workspace,
        agent,
        session,
        definition,
        at: now(),
    };
    Ok(match store.db(|c| persistence::seed_ended(c, &seed))? {
        Seeded::TerminalNotFound => None,
        Seeded::Seeded => Some(true),
        Seeded::AlreadyBound => Some(false),
    })
}

/// `MAX_AGENT_TRANSCRIPT_CHARS`.
pub const MAX_AGENT_TRANSCRIPT_CHARS: usize = 400_000;

/// `transcript`: the bound agent's own transcript of its session, ended or not, bounded.
/// Blocking file work: the caller runs it in `spawn_blocking`.
pub fn transcript(
    store: &Store,
    workspace: &str,
    terminal: &str,
    app_home: Option<&std::path::Path>,
) -> anyhow::Result<Option<super::harness_sessions::HarnessTranscript>> {
    if get(store, workspace, terminal)?.is_none() {
        return Ok(None);
    }
    let Some((session, _)) = store.harness_session(terminal, app_home)? else {
        return Ok(None);
    };
    Ok(
        super::harness_sessions::read_transcript(
            &session,
            MAX_AGENT_TRANSCRIPT_CHARS,
            store.home(),
        )
        .map(|t| super::harness_sessions::HarnessTranscript {
            text: crate::terminal::mirror::bound_transcript(&t.text, MAX_AGENT_TRANSCRIPT_CHARS),
            harness: t.harness,
        }),
    )
}
