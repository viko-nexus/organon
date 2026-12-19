//! `terminal_agent_bindings` (host-service `terminal-agents/persistence.ts`): an agent session's
//! row, kept after it ends so its session id can be resumed, and the reads that join it to its
//! live terminal.

use super::{Binding, ListFilter};
use rusqlite::{Connection, OptionalExtension, Row, params, params_from_iter};

/// A detach this close to the terminal's death is the agent's goodbye on `SIGHUP`, not a quit.
const DEATH_GASP_DETACH_WINDOW_MS: i64 = 30_000;
const MAX_RESUME_HOPS: usize = 16;

const COLUMNS: &str = "b.terminal_id, b.workspace_id, b.agent_id, b.agent_session_id, \
    b.definition_id, b.started_at, b.last_event_at, b.last_event_type, b.ended_at, b.end_reason";

/// `rowToBinding`: an empty session or definition id reads as none.
fn binding(r: &Row) -> rusqlite::Result<Binding> {
    let text = |i: usize| -> rusqlite::Result<Option<String>> {
        Ok(r.get::<_, Option<String>>(i)?.filter(|s| !s.is_empty()))
    };
    Ok(Binding {
        terminal_id: r.get(0)?,
        workspace_id: r.get(1)?,
        agent_id: r.get(2)?,
        agent_session_id: text(3)?,
        definition_id: text(4)?,
        started_at: r.get(5)?,
        last_event_at: r.get(6)?,
        last_event_type: r.get(7)?,
        ended_at: r.get(8)?,
        end_reason: r.get(9)?,
        ..Binding::default()
    })
}

fn all(
    conn: &Connection,
    sql: &str,
    args: impl rusqlite::Params,
) -> rusqlite::Result<Vec<Binding>> {
    conn.prepare(sql)?.query_map(args, binding)?.collect()
}

/// `markTerminalAgentBindingEnded`: the row stays, so its session id survives. An ended row
/// keeps its time; only a detach just before the terminal died, or a dispose of a resumable
/// one, rewrites its reason. The workspace when a row changed.
pub(crate) fn mark_ended(
    conn: &Connection,
    terminal: &str,
    reason: &str,
    ended_at: i64,
) -> rusqlite::Result<Option<String>> {
    let found: Option<(String, Option<i64>, Option<String>)> = conn
        .query_row(
            "select workspace_id, ended_at, end_reason from terminal_agent_bindings
              where terminal_id = ?1",
            [terminal],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((workspace, ended, previous)) = found else {
        return Ok(None);
    };
    match ended {
        None => {
            conn.execute(
                "update terminal_agent_bindings set ended_at = ?2, end_reason = ?3
                  where terminal_id = ?1",
                params![terminal, ended_at, reason],
            )?;
        }
        Some(ended) => {
            let previous = previous.as_deref();
            let death_gasp = reason == "terminal-exited"
                && previous == Some("detached")
                && ended_at - ended <= DEATH_GASP_DETACH_WINDOW_MS;
            let dispose_of_resumable = reason == "disposed" && previous == Some("terminal-exited");
            if !death_gasp && !dispose_of_resumable {
                return Ok(None);
            }
            conn.execute(
                "update terminal_agent_bindings set end_reason = ?2 where terminal_id = ?1",
                params![terminal, reason],
            )?;
        }
    }
    Ok(Some(workspace))
}

/// `getTerminalAgentBindingSessionId`.
pub fn session_id(conn: &Connection, terminal: &str) -> rusqlite::Result<Option<String>> {
    Ok(conn
        .query_row(
            "select agent_session_id from terminal_agent_bindings where terminal_id = ?1",
            [terminal],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten())
}

/// A row a dead terminal can be resumed from: its session id known and the terminal died
/// under the agent.
const RESUME_CANDIDATE: &str =
    "b.terminal_id = ?1 and b.workspace_id = ?2 and b.ended_at is not null
    and b.end_reason = 'terminal-exited' and b.agent_session_id is not null";

/// `findResumeCandidateBinding`.
pub fn find_resume_candidate(
    conn: &Connection,
    workspace: &str,
    terminal: &str,
) -> rusqlite::Result<Option<Binding>> {
    conn.query_row(
        &format!("select {COLUMNS} from terminal_agent_bindings b where {RESUME_CANDIDATE}"),
        params![terminal, workspace],
        binding,
    )
    .optional()
}

/// `claimResumeCandidateBinding`: of any number of concurrent claimers exactly one gets it.
pub fn claim_resume_candidate(
    conn: &Connection,
    workspace: &str,
    terminal: &str,
) -> rusqlite::Result<Option<Binding>> {
    conn.query_row(
        &format!(
            "update terminal_agent_bindings as b set end_reason = 'resumed'
              where {RESUME_CANDIDATE} returning {}",
            // `returning` takes the bare column names.
            COLUMNS.replace("b.", "")
        ),
        params![terminal, workspace],
        binding,
    )
    .optional()
}

/// `unclaimResumeCandidateBinding`: a failed relaunch leaves the session resumable.
pub fn unclaim_resume_candidate(conn: &Connection, terminal: &str) -> rusqlite::Result<()> {
    conn.execute(
        "update terminal_agent_bindings set end_reason = 'terminal-exited'
          where terminal_id = ?1 and end_reason = 'resumed'",
        [terminal],
    )?;
    Ok(())
}

/// `recordTerminalAgentTranscriptPath`: only while the row still names that session.
pub fn record_transcript_path(
    conn: &Connection,
    terminal: &str,
    session: &str,
    path: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "update terminal_agent_bindings set transcript_path = ?3
          where terminal_id = ?1 and agent_session_id = ?2
            and (transcript_path is null or transcript_path != ?3)",
        params![terminal, session, path],
    )?;
    Ok(())
}

/// `markResumeCandidateResumedInto`.
pub fn mark_resumed_into(conn: &Connection, terminal: &str, into: &str) -> rusqlite::Result<()> {
    conn.execute(
        "update terminal_agent_bindings set resumed_into_terminal_id = ?2 where terminal_id = ?1",
        params![terminal, into],
    )?;
    Ok(())
}

/// `findMoveStoppedBinding`.
#[derive(Debug, PartialEq)]
pub enum MoveStopped {
    Stopped(Box<Binding>),
    Resumed(String),
}

pub fn find_move_stopped(
    conn: &Connection,
    workspace: &str,
    terminal: &str,
    ended_since: i64,
) -> rusqlite::Result<Option<MoveStopped>> {
    let found: Option<(Binding, Option<String>)> = conn
        .query_row(
            &format!(
                "select {COLUMNS}, b.resumed_into_terminal_id from terminal_agent_bindings b
                  where b.terminal_id = ?1 and b.workspace_id = ?2
                    and b.agent_session_id is not null and b.ended_at >= ?3
                    and b.end_reason in ('disposed', 'resumed')"
            ),
            params![terminal, workspace, ended_since],
            |r| Ok((binding(r)?, r.get(10)?)),
        )
        .optional()?;
    Ok(match found {
        None => None,
        Some((b, into)) if b.end_reason.as_deref() == Some("resumed") => {
            into.filter(|i| !i.is_empty()).map(MoveStopped::Resumed)
        }
        Some((b, _)) => Some(MoveStopped::Stopped(Box::new(b))),
    })
}

/// `markMoveStoppedBindingResumedInto`.
pub fn mark_move_stopped_resumed_into(
    conn: &Connection,
    terminal: &str,
    into: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "update terminal_agent_bindings set end_reason = 'resumed', resumed_into_terminal_id = ?2
          where terminal_id = ?1 and end_reason = 'disposed'",
        params![terminal, into],
    )?;
    Ok(())
}

/// `findResumedSuccessorTerminalId`: the end of a chain of resumes, at most 16 long.
pub fn resumed_successor_terminal(
    conn: &Connection,
    workspace: &str,
    terminal: &str,
) -> rusqlite::Result<Option<String>> {
    let mut current = terminal.to_owned();
    for _ in 0..MAX_RESUME_HOPS {
        let next: Option<String> = conn
            .query_row(
                "select resumed_into_terminal_id from terminal_agent_bindings
                  where terminal_id = ?1 and workspace_id = ?2 and end_reason = 'resumed'",
                params![current, workspace],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten()
            .filter(|n| !n.is_empty());
        match next {
            Some(next) => current = next,
            None => break,
        }
    }
    Ok((current != terminal).then_some(current))
}

/// `getTerminalAgentBinding`: ended ones too.
pub fn get(conn: &Connection, terminal: &str) -> rusqlite::Result<Option<Binding>> {
    conn.query_row(
        &format!("select {COLUMNS} from terminal_agent_bindings b where b.terminal_id = ?1"),
        [terminal],
        binding,
    )
    .optional()
}

/// `SeedEndedBindingResult`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seeded {
    Seeded,
    AlreadyBound,
    TerminalNotFound,
}

pub struct Seed<'a> {
    pub terminal: &'a str,
    pub workspace: &'a str,
    pub agent: &'a str,
    pub session: &'a str,
    pub definition: Option<&'a str>,
    pub at: i64,
}

/// `seedEndedTerminalAgentBinding`: a migrated pane's session as a resume candidate, never over
/// a real binding.
pub fn seed_ended(conn: &Connection, seed: &Seed) -> rusqlite::Result<Seeded> {
    let origin: Option<Option<String>> = conn
        .query_row(
            "select origin_workspace_id from terminal_sessions where id = ?1",
            [seed.terminal],
            |r| r.get(0),
        )
        .optional()?;
    if origin.flatten().as_deref() != Some(seed.workspace) {
        return Ok(Seeded::TerminalNotFound);
    }
    let bound = conn
        .query_row(
            "select 1 from terminal_agent_bindings where terminal_id = ?1",
            [seed.terminal],
            |_| Ok(()),
        )
        .optional()?;
    if bound.is_some() {
        return Ok(Seeded::AlreadyBound);
    }
    conn.execute(
        "insert into terminal_agent_bindings (terminal_id, workspace_id, agent_id,
           agent_session_id, definition_id, started_at, last_event_at, last_event_type,
           ended_at, end_reason)
         values (?1, ?2, ?3, ?4, ?5, ?6, ?6, 'Stop', ?6, 'terminal-exited')
         on conflict (terminal_id) do nothing",
        params![
            seed.terminal,
            seed.workspace,
            seed.agent,
            seed.session,
            seed.definition,
            seed.at
        ],
    )?;
    Ok(Seeded::Seeded)
}

/// Joined to a live terminal: active, not being disposed, owned by a workspace.
const LIVE: &str = "join terminal_sessions s on s.id = b.terminal_id
    where s.status = 'active' and s.dispose_requested_at is null
      and s.origin_workspace_id is not null and b.ended_at is null";

/// `load`: the rows the store starts with.
pub fn load(conn: &Connection) -> rusqlite::Result<Vec<Binding>> {
    all(
        conn,
        &format!(
            "select {COLUMNS} from terminal_agent_bindings b
               join terminal_sessions s on s.id = b.terminal_id
              where s.status != 'disposed' and s.dispose_requested_at is null
                and b.ended_at is null"
        ),
        [],
    )
}

/// `listLiveByWorkspace`.
pub fn list_live_by_workspace(
    conn: &Connection,
    workspace: &str,
    filter: &ListFilter,
) -> rusqlite::Result<Vec<Binding>> {
    let mut sql =
        format!("select {COLUMNS} from terminal_agent_bindings b {LIVE} and b.workspace_id = ?1");
    let mut args = vec![workspace.to_owned()];
    if let Some(agent) = &filter.agent_id {
        args.push(agent.clone());
        sql.push_str(&format!(" and b.agent_id = ?{}", args.len()));
    }
    if let Some(definition) = &filter.definition_id {
        args.push(definition.clone());
        sql.push_str(&format!(" and b.definition_id = ?{}", args.len()));
    }
    all(conn, &sql, params_from_iter(args))
}

/// `listLive`.
pub fn list_live(conn: &Connection) -> rusqlite::Result<Vec<Binding>> {
    all(
        conn,
        &format!("select {COLUMNS} from terminal_agent_bindings b {LIVE}"),
        [],
    )
}

/// `findLiveActive`: the most recently heard from.
pub fn find_live_active(
    conn: &Connection,
    workspace: &str,
    agent: &str,
    definition: Option<&str>,
) -> rusqlite::Result<Option<Binding>> {
    let definition_filter = if definition.is_some() {
        " and b.definition_id = ?3"
    } else {
        ""
    };
    let sql = format!(
        "select {COLUMNS} from terminal_agent_bindings b {LIVE}
            and b.workspace_id = ?1 and b.agent_id = ?2{definition_filter}
          order by b.last_event_at desc limit 1"
    );
    match definition {
        Some(d) => conn.query_row(&sql, params![workspace, agent, d], binding),
        None => conn.query_row(&sql, params![workspace, agent], binding),
    }
    .optional()
}

/// `sweepDefunct`: rows of a terminal that is gone or workspace-less are dropped; rows of one
/// that exited while the host was down are marked so they stay resumable.
pub fn sweep_defunct(conn: &Connection, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "delete from terminal_agent_bindings where terminal_id in (
           select b.terminal_id from terminal_agent_bindings b
             left join terminal_sessions s on s.id = b.terminal_id
            where s.id is null or s.origin_workspace_id is null)",
        [],
    )?;
    conn.execute(
        "update terminal_agent_bindings set ended_at = ?1, end_reason = 'terminal-exited'
          where terminal_id in (
            select b.terminal_id from terminal_agent_bindings b
              join terminal_sessions s on s.id = b.terminal_id
             where s.status in ('exited', 'disposed') and b.ended_at is null)",
        [now],
    )?;
    Ok(())
}

/// `getEnded`.
pub fn get_ended(
    conn: &Connection,
    terminal: &str,
) -> rusqlite::Result<Option<(i64, Option<String>)>> {
    let found: Option<(Option<i64>, Option<String>)> = conn
        .query_row(
            "select ended_at, agent_session_id from terminal_agent_bindings where terminal_id = ?1",
            [terminal],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(found.and_then(|(ended, session)| ended.map(|e| (e, session.filter(|s| !s.is_empty())))))
}

/// `upsert`: a fresh event revives an ended row, and a transcript path stays only with the
/// session that reported it.
pub fn upsert(conn: &Connection, b: &Binding) -> rusqlite::Result<()> {
    conn.execute(
        "insert into terminal_agent_bindings (terminal_id, workspace_id, agent_id,
           agent_session_id, definition_id, started_at, last_event_at, last_event_type,
           ended_at, end_reason)
         values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, null, null)
         on conflict (terminal_id) do update set
           workspace_id = excluded.workspace_id, agent_id = excluded.agent_id,
           agent_session_id = excluded.agent_session_id, definition_id = excluded.definition_id,
           started_at = excluded.started_at, last_event_at = excluded.last_event_at,
           last_event_type = excluded.last_event_type, ended_at = null, end_reason = null,
           transcript_path = case when terminal_agent_bindings.agent_session_id
             is excluded.agent_session_id then terminal_agent_bindings.transcript_path else null end",
        params![
            b.terminal_id,
            b.workspace_id,
            b.agent_id,
            b.agent_session_id,
            b.definition_id,
            b.started_at,
            b.last_event_at,
            b.last_event_type
        ],
    )?;
    Ok(())
}

pub fn delete(conn: &Connection, terminal: &str) -> rusqlite::Result<()> {
    conn.execute(
        "delete from terminal_agent_bindings where terminal_id = ?1",
        [terminal],
    )?;
    Ok(())
}

/// A terminal agent's `host_agent_configs` row (`ResolvedHostAgentConfig`).
#[derive(Clone, Debug, PartialEq)]
pub struct AgentConfig {
    pub id: String,
    pub preset_id: String,
    pub label: String,
    pub command: String,
    pub args: Vec<String>,
    /// `argv` or anything else, which launches as `stdin`.
    pub prompt_transport: String,
    pub prompt_args: Vec<String>,
    pub resume_args: Vec<String>,
    pub fork_args: Vec<String>,
    /// `parseEnv`, in the object's own key order: empty when any value is not a string.
    pub env: Vec<(String, String)>,
}

impl AgentConfig {
    pub fn env_value(&self, key: &str) -> Option<&str> {
        self.env
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
}

/// `parseEnv`: a JSON object whose values are all strings, else none.
fn parse_env(json: &str) -> Vec<(String, String)> {
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str(json) else {
        return Vec::new();
    };
    let map = crate::js::property_order(map);
    map.iter()
        .map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default()
}

/// `resolveHostAgentConfig`: the row by its id, or else the first by display order with that
/// preset id that is not a custom provider (one with its own key).
pub fn resolve_agent_config(
    conn: &Connection,
    agent: &str,
) -> rusqlite::Result<Option<AgentConfig>> {
    let argv = |json: String| -> Vec<String> {
        serde_json::from_str::<Vec<String>>(&json).unwrap_or_default()
    };
    let row = |r: &Row| -> rusqlite::Result<AgentConfig> {
        Ok(AgentConfig {
            id: r.get(0)?,
            preset_id: r.get(1)?,
            label: r.get(2)?,
            command: r.get(3)?,
            args: argv(r.get(4)?),
            prompt_transport: r.get(5)?,
            prompt_args: argv(r.get(6)?),
            resume_args: argv(r.get(7)?),
            fork_args: argv(r.get(8)?),
            env: parse_env(&r.get::<_, String>(9)?),
        })
    };
    const SELECT: &str = "select id, preset_id, label, command, args_json, prompt_transport, \
        prompt_args_json, resume_args_json, fork_args_json, env_json from host_agent_configs";
    if let Some(config) = conn
        .query_row(
            &format!("{SELECT} where id = ?1 and parent_id is null"),
            [agent],
            row,
        )
        .optional()?
    {
        return Ok(Some(config));
    }
    let rows: Vec<AgentConfig> = conn
        .prepare(&format!(
            "{SELECT} where preset_id = ?1 and parent_id is null order by display_order asc"
        ))?
        .query_map([agent], row)?
        .collect::<rusqlite::Result<_>>()?;
    // `!config.env[PROVIDER_KEY_ENV]`: an empty key is no key.
    Ok(rows.into_iter().find(|config| {
        config
            .env_value(crate::procedures::provider_keys::KEY_ENV)
            .is_none_or(str::is_empty)
    }))
}

/// The columns `terminalHarnessSession` reads, with the workspace's worktree.
pub struct HarnessBinding {
    pub agent_id: String,
    pub agent_session_id: Option<String>,
    pub definition_id: Option<String>,
    pub transcript_path: Option<String>,
    pub ended_at: Option<i64>,
    pub worktree_path: Option<String>,
}

pub fn harness_binding(
    conn: &Connection,
    terminal: &str,
) -> rusqlite::Result<Option<HarnessBinding>> {
    conn.query_row(
        "select b.agent_id, b.agent_session_id, b.definition_id, b.transcript_path, b.ended_at,
           (select w.worktree_path from workspaces w where w.id = b.workspace_id)
         from terminal_agent_bindings b where b.terminal_id = ?1",
        [terminal],
        |r| {
            Ok(HarnessBinding {
                agent_id: r.get(0)?,
                agent_session_id: r.get(1)?,
                definition_id: r.get(2)?,
                transcript_path: r.get(3)?,
                ended_at: r.get(4)?,
                worktree_path: r.get(5)?,
            })
        },
    )
    .optional()
}
