//! `promptSuggestions.next` (trpc/router/prompt-suggestions), behind `ORGANON_NEXT_HOST_REST=1`
//! (6-5e): a chat's likely next prompt, from its agent's CLI run once with its tools off or
//! read-only, on the memory review's one-shot runner.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use rusqlite::OptionalExtension;
use serde_json::json;

use super::{Answer, Ctx};
use crate::memory::review;
use crate::trpc::{Call, Output};

const SUGGESTION_TIMEOUT: Duration = Duration::from_secs(30);
/// Each suggestion is a CLI process; more at once would weigh on a laptop.
const MAX_RUNNING: usize = 2;
static RUNNING: AtomicUsize = AtomicUsize::new(0);

const USER_MESSAGE_MAX: usize = 1_500;
const AGENT_MESSAGE_MAX: usize = 3_000;
const SUGGESTION_MAX: usize = 160;

struct Input {
    agent: String,
    user_message: String,
    agent_message: String,
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The procedure's zod schema; input it refuses is the original's to word.
fn input(call: &Call) -> Option<Input> {
    let input = call.input_json()?.as_object()?;
    let text = |key: &str, max: usize| {
        input
            .get(key)?
            .as_str()
            .filter(|v| units(v) <= max)
            .map(str::to_owned)
    };
    Some(Input {
        agent: text("agent", 200).filter(|a| !a.is_empty())?,
        user_message: text("userMessage", 100_000)?,
        agent_message: text("agentMessage", 1_000_000)?,
    })
}

/// `value.slice(-units)`: the last `units` UTF-16 units. shortcut: a pair the cut would split is
/// dropped whole, where JavaScript keeps its lone low half.
fn tail_utf16(value: &str, units: usize) -> &str {
    let mut used = 0;
    for (i, c) in value.char_indices().rev() {
        used += c.len_utf16();
        if used > units {
            return &value[i + c.len_utf8()..];
        }
    }
    value
}

/// `buildSuggestionPrompt`.
fn prompt(user_message: &str, agent_message: &str) -> String {
    [
        "You suggest the next message a user will type in a chat with a coding agent.",
        "Read the last exchange below. Reply with ONE short message (at most 12 words) the user would most likely send next, written in the same language and tone the user writes in.",
        "Reply with the message only: no quotes, no label, no explanation. If no useful next message is clear, reply with NONE.",
        "",
        &format!(
            "<user>\n{}\n</user>",
            crate::js::slice_utf16(user_message, USER_MESSAGE_MAX)
        ),
        &format!(
            "<agent>\n{}\n</agent>",
            tail_utf16(agent_message, AGENT_MESSAGE_MAX)
        ),
    ]
    .join("\n")
}

/// `parseSuggestion`: the last line that is not blank, without a label or quotes.
fn parse(output: &str) -> Option<String> {
    static LABEL: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)^(suggestion|saran|next message)\s*:\s*").ok()
    });
    static NONE: std::sync::LazyLock<Option<regex::Regex>> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)^none\.?$").ok());
    const QUOTES: &[char] = &['"', '\'', '`', '“', '”', '‘', '’'];
    let line = output
        .split('\n')
        .map(|part| crate::js::trim(part.strip_suffix('\r').unwrap_or(part)))
        .rfind(|part| !part.is_empty())?;
    let line = match LABEL.as_ref() {
        Some(label) => label.replace(line, "").into_owned(),
        None => line.to_owned(),
    };
    let text = crate::js::trim(line.trim_start_matches(QUOTES).trim_end_matches(QUOTES));
    let none = NONE.as_ref().is_none_or(|none| none.is_match(text));
    (!text.is_empty() && !none && units(text) <= SUGGESTION_MAX).then(|| text.to_owned())
}

/// One of the two suggestions that may run at once; frees its place when dropped.
struct Slot;

impl Slot {
    fn take() -> Option<Self> {
        RUNNING
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < MAX_RUNNING).then_some(n + 1)
            })
            .ok()
            .map(|_| Slot)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        RUNNING.fetch_sub(1, Ordering::AcqRel);
    }
}

/// `runHeadlessAgent`: what the CLI printed, or `None` when it failed or ran out of time.
async fn suggest(
    binary: PathBuf,
    args: &[&str],
    prompt: &str,
    env: &crate::git_env::Env,
    timeout: Duration,
) -> Option<String> {
    let mut command = tokio::process::Command::new(binary);
    command
        .args(args)
        .arg(prompt)
        .env_clear()
        .envs(env)
        .current_dir(std::env::temp_dir());
    review::run(command, timeout).await.ok()
}

fn answer(suggestion: Option<String>) -> Answer {
    Answer::Value(Output::json(json!({ "suggestion": suggestion })))
}

pub async fn next(ctx: Ctx, call: Call) -> Answer {
    let Some(input) = input(&call) else {
        return Answer::Original;
    };
    // `resolveHostAgentConfig`: an agent config's own id, else the preset itself.
    let agent = input.agent.clone();
    let Some(preset) = super::read_db(&ctx, move |conn| {
        conn.query_row(
            "select preset_id from host_agent_configs where id = ?1 and parent_id is null",
            [&agent],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map(|found| found.unwrap_or(agent))
    })
    .await
    else {
        return Answer::Original;
    };
    let args = review::one_shot(&preset);
    // Presets with a safe one-shot flag this host has no runner for.
    if args.is_none() && matches!(preset.as_str(), "gemini" | "pi" | "mastracode") {
        return Answer::Original;
    }
    // A NUL cannot go in an argument: the original's spawn throws on it.
    if input.user_message.contains('\0') || input.agent_message.contains('\0') {
        return Answer::Original;
    }
    let Some(args) = args else {
        return answer(None);
    };
    if crate::js::trim(&input.agent_message).is_empty() {
        return answer(None);
    }
    let Some(_slot) = Slot::take() else {
        return answer(None);
    };
    // The CLIs prefer provider keys over the login the user signed them in with.
    let mut env = crate::native_chat::agent_env(crate::git_env::tool_env().await);
    env.remove("ANTHROPIC_API_KEY");
    env.remove("OPENAI_API_KEY");
    // The binary the login shell finds, as the original's `$SHELL -lc` does: each of these
    // presets' headless command starts with its own id.
    let Some(binary) = env
        .get("PATH")
        .and_then(|path| super::providers::find_on_path(&preset, path))
    else {
        return answer(None);
    };
    let prompt = prompt(&input.user_message, &input.agent_message);
    let output = suggest(binary, args, &prompt, &env, SUGGESTION_TIMEOUT).await;
    answer(output.as_deref().and_then(parse))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn call(input: Value) -> Call {
        Call {
            path: "promptSuggestions.next".into(),
            input: Some(json!({ "json": input })),
        }
    }

    #[test]
    fn parse_takes_the_last_line_as_the_original_does() {
        assert_eq!(
            parse("Loading model...\n\nSuggestion: \"Run the tests\"\r\n").as_deref(),
            Some("Run the tests")
        );
        assert_eq!(
            parse("saran: “Lanjut ke langkah 2”").as_deref(),
            Some("Lanjut ke langkah 2")
        );
        assert_eq!(parse("NONE."), None);
        assert_eq!(parse("none"), None);
        assert_eq!(parse("  \n \n"), None);
        assert_eq!(parse("\"\""), None);
        assert_eq!(parse(&"a".repeat(160)).map(|s| s.len()), Some(160));
        assert_eq!(parse(&"a".repeat(161)), None);
    }

    #[test]
    fn the_prompt_keeps_the_start_of_the_question_and_the_end_of_the_answer() {
        let user = format!("{}{}", "u".repeat(1_500), "CUT");
        let agent = format!("{}{}", "CUT", "a".repeat(3_000));
        let prompt = prompt(&user, &agent);
        assert!(!prompt.contains("CUT"));
        assert!(prompt.starts_with("You suggest the next message"));
        assert!(prompt.ends_with(&format!("<agent>\n{}\n</agent>", "a".repeat(3_000))));
        assert_eq!(tail_utf16("ab😀c", 3), "😀c");
        assert_eq!(tail_utf16("ab😀c", 2), "c");
    }

    #[test]
    fn input_follows_the_schema() {
        let ok = json!({ "agent": "claude", "userMessage": "", "agentMessage": "x" });
        assert!(input(&call(ok)).is_some());
        for bad in [
            json!({ "agent": "", "userMessage": "", "agentMessage": "x" }),
            json!({ "agent": "a".repeat(201), "userMessage": "", "agentMessage": "x" }),
            json!({ "agent": "claude", "agentMessage": "x" }),
            json!({ "agent": "claude", "userMessage": 1, "agentMessage": "x" }),
            json!({ "agent": "claude", "userMessage": "u".repeat(100_001), "agentMessage": "x" }),
        ] {
            assert!(input(&call(bad.clone())).is_none(), "{bad}");
        }
    }

    #[test]
    fn at_most_two_run_at_once() {
        let first = Slot::take();
        let second = Slot::take();
        assert!(first.is_some() && second.is_some());
        assert!(Slot::take().is_none());
        drop(first);
        assert!(Slot::take().is_some());
    }

    fn path_only() -> crate::git_env::Env {
        [("PATH".to_owned(), "/usr/bin:/bin".to_owned())].into()
    }

    /// A fake agent CLI in a scratch folder: never a real one, no quota.
    fn fake_agent(dir: &std::path::Path, script: &str) -> std::io::Result<PathBuf> {
        use std::os::unix::fs::PermissionsExt as _;
        let path = dir.join("claude");
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n"))?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
        Ok(path)
    }

    #[tokio::test]
    async fn the_fake_agent_gets_the_one_shot_args_and_the_prompt_last() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let seen = dir.path().join("args");
        let agent = fake_agent(
            dir.path(),
            &format!(
                "for a in \"$@\"; do printf '[%s]' \"$a\"; done > '{}'\necho banner\necho 'Suggestion: \"Run the tests\"'",
                seen.display()
            ),
        )?;
        let args = review::one_shot("claude").unwrap_or_default();
        let env = path_only();
        let output = suggest(agent, args, "the prompt", &env, Duration::from_secs(5)).await;
        assert_eq!(
            output.as_deref().and_then(parse).as_deref(),
            Some("Run the tests")
        );
        assert_eq!(
            std::fs::read_to_string(&seen)?,
            "[--model][haiku][--tools][][--strict-mcp-config][-p][the prompt]"
        );
        Ok(())
    }

    #[tokio::test]
    async fn a_failing_or_slow_agent_gives_no_suggestion() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let env = path_only();
        let failing = fake_agent(dir.path(), "echo 'Run the tests'; exit 1")?;
        assert_eq!(
            suggest(failing, &[], "p", &env, Duration::from_secs(5)).await,
            None
        );
        let slow = fake_agent(dir.path(), "sleep 5; echo late")?;
        let started = std::time::Instant::now();
        assert_eq!(
            suggest(slow, &[], "p", &env, Duration::from_millis(200)).await,
            None
        );
        assert!(started.elapsed() < Duration::from_secs(3));
        Ok(())
    }

    #[tokio::test]
    async fn presets_without_a_runner_here_go_to_the_original() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let db = dir.path().join("host.db");
        rusqlite::Connection::open(&db)
            .and_then(|c| {
                c.execute_batch(
                    "create table host_agent_configs (id text, preset_id text, parent_id text);
                     insert into host_agent_configs values ('work-gemini', 'gemini', null);",
                )
            })
            .map_err(std::io::Error::other)?;
        let db = db.to_string_lossy().into_owned();
        let ctx = super::super::tests::ctx(&[("HOST_DB_PATH", &db)]);
        let ask = |agent: &str, agent_message: &str| {
            next(
                ctx.clone(),
                call(json!({ "agent": agent, "userMessage": "u", "agentMessage": agent_message })),
            )
        };
        assert!(matches!(ask("work-gemini", "x").await, Answer::Original));
        assert!(matches!(ask("pi", "x").await, Answer::Original));
        let none = json!({ "suggestion": null });
        for (agent, message) in [("amp", "x"), ("not-an-agent", "x"), ("claude", " \n ")] {
            let Answer::Value(Output::Value { json, .. }) = ask(agent, message).await else {
                panic!("{agent}: not answered");
            };
            assert_eq!(json, none, "{agent}");
        }
        Ok(())
    }
}
