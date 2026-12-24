//! `promptSuggestions.next` (trpc/router/prompt-suggestions), behind `ORGANON_NEXT_HOST_REST=1`
//! (6-5e): a chat's likely next prompt, from its agent's CLI run once with its tools off or
//! read-only, on the memory review's one-shot runner.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use rusqlite::OptionalExtension;
use serde_json::json;

use super::{Answer, Caller, Ctx};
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

pub async fn next(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    next_with(ctx, call, caller, crate::git_env::tool_environment_once()).await
}

/// [`next`] with the environment the agent runs in: the login shell's, else its fallback at
/// once after a read that failed, as the original runs with its own environment.
async fn next_with(
    ctx: Ctx,
    call: Call,
    caller: Caller,
    shell: impl Future<Output = crate::git_env::Env>,
) -> Answer {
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
    // The CLIs prefer provider keys over the login the user signed them in with.
    let mut env = crate::native_chat::agent_env(shell.await);
    env.remove("ANTHROPIC_API_KEY");
    env.remove("OPENAI_API_KEY");
    // A call whose client has gone gets no run, as with the original's aborted signal.
    if caller.gone.is_gone() {
        return answer(None);
    }
    let Some(_slot) = Slot::take() else {
        return answer(None);
    };
    // The binary the login shell finds, as the original's `$SHELL -lc` does: each of these
    // presets' headless command starts with its own id.
    let Some(binary) = env
        .get("PATH")
        .and_then(|path| super::providers::find_on_path(&preset, path))
    else {
        return answer(None);
    };
    let prompt = prompt(&input.user_message, &input.agent_message);
    // Dropping the run when the client goes ends the CLI's whole process group.
    let output = tokio::select! {
        output = suggest(binary, args, &prompt, &env, SUGGESTION_TIMEOUT) => output,
        () = caller.gone.wait() => None,
    };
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

    /// The tests that take slots run one at a time: the count is one per process.
    static SLOTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    fn running() -> usize {
        RUNNING.load(Ordering::Acquire)
    }

    #[tokio::test]
    async fn at_most_two_run_at_once() {
        let _one_at_a_time = SLOTS.lock().await;
        let first = Slot::take();
        let second = Slot::take();
        assert!(first.is_some() && second.is_some());
        assert!(Slot::take().is_none());
        drop(first);
        assert!(Slot::take().is_some());
        drop(second);
        assert_eq!(running(), 0);
    }

    /// A scratch `PATH` holding only fake agents and the shell tools their scripts use: no test
    /// can reach a real agent CLI, nor spend quota.
    struct Scratch {
        dir: tempfile::TempDir,
    }

    impl Scratch {
        fn new() -> std::io::Result<Self> {
            let dir = tempfile::tempdir()?;
            std::fs::create_dir(dir.path().join("bin"))?;
            Ok(Self { dir })
        }

        fn file(&self, name: &str) -> PathBuf {
            self.dir.path().join(name)
        }

        /// A fake agent CLI named `name`.
        fn agent(&self, name: &str, script: &str) -> std::io::Result<PathBuf> {
            use std::os::unix::fs::PermissionsExt as _;
            let path = self.dir.path().join("bin").join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{script}\n"))?;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
            Ok(path)
        }

        /// The fake agents, then the system's own tools, where no agent CLI lives.
        fn env(&self) -> crate::git_env::Env {
            let path = format!("{}:/usr/bin:/bin", self.dir.path().join("bin").display());
            [("PATH".to_owned(), path)].into()
        }
    }

    fn alive(pid: &str) -> bool {
        std::process::Command::new("/bin/kill")
            .args(["-0", pid])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }

    /// Whether `pid` ended within two seconds.
    async fn ends(pid: &str) -> bool {
        for _ in 0..40 {
            if !alive(pid) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        false
    }

    /// A pid a fake agent wrote, once it is there.
    async fn written(path: &std::path::Path) -> String {
        for _ in 0..100 {
            if let Ok(pid) = std::fs::read_to_string(path)
                && !pid.trim().is_empty()
            {
                return pid.trim().to_owned();
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the fake agent wrote no pid");
    }

    fn host(scratch: &Scratch) -> std::io::Result<Ctx> {
        let db = scratch.file("host.db");
        rusqlite::Connection::open(&db)
            .and_then(|c| {
                c.execute_batch(
                    "create table host_agent_configs (id text, preset_id text, parent_id text);
                     insert into host_agent_configs values ('work-gemini', 'gemini', null);
                     insert into host_agent_configs values ('claude-work', 'claude', null);",
                )
            })
            .map_err(std::io::Error::other)?;
        let db = db.to_string_lossy().into_owned();
        Ok(super::super::tests::ctx(&[("HOST_DB_PATH", &db)]))
    }

    async fn ask(ctx: &Ctx, scratch: &Scratch, caller: Caller, input: Value) -> Answer {
        next_with(ctx.clone(), call(input), caller, async { scratch.env() }).await
    }

    fn suggestion(answer: Answer) -> Option<Value> {
        match answer {
            Answer::Value(Output::Value { json, .. }) => Some(json["suggestion"].clone()),
            _ => None,
        }
    }

    fn exchange(agent: &str, agent_message: &str) -> Value {
        json!({ "agent": agent, "userMessage": "Fix it", "agentMessage": agent_message })
    }

    #[tokio::test]
    async fn each_cli_gets_its_one_shot_args_and_the_prompt_last() -> std::io::Result<()> {
        let scratch = Scratch::new()?;
        let expected = [
            (
                "claude",
                "[--model][haiku][--tools][][--strict-mcp-config][-p][the prompt]",
            ),
            (
                "codex",
                "[--model][gpt-5.6-luna][--sandbox][read-only][exec][--skip-git-repo-check][the prompt]",
            ),
            ("agy", "[--mode][plan][-p][the prompt]"),
            ("opencode", "[run][--agent][plan][the prompt]"),
        ];
        for (preset, args) in expected {
            let seen = scratch.file(&format!("{preset}.args"));
            let agent = scratch.agent(
                preset,
                &format!(
                    "for a in \"$@\"; do printf '[%s]' \"$a\"; done > '{}'\necho banner\necho 'Suggestion: \"Run the tests\"'",
                    seen.display()
                ),
            )?;
            let one_shot = review::one_shot(preset).unwrap_or_default();
            let env = scratch.env();
            let output = suggest(agent, one_shot, "the prompt", &env, Duration::from_secs(5)).await;
            let parsed = output.as_deref().and_then(parse);
            assert_eq!(parsed.as_deref(), Some("Run the tests"), "{preset}");
            assert_eq!(std::fs::read_to_string(&seen)?, args, "{preset}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn a_config_id_runs_its_presets_cli() -> std::io::Result<()> {
        let _one_at_a_time = SLOTS.lock().await;
        let scratch = Scratch::new()?;
        scratch.agent("claude", "echo 'Run the tests'")?;
        let ctx = host(&scratch)?;
        let answer = ask(
            &ctx,
            &scratch,
            Caller::default(),
            exchange("claude-work", "Done."),
        )
        .await;
        assert_eq!(suggestion(answer), Some(json!("Run the tests")));
        assert_eq!(running(), 0);
        Ok(())
    }

    #[tokio::test]
    async fn a_failing_or_slow_agent_gives_no_suggestion() -> std::io::Result<()> {
        let scratch = Scratch::new()?;
        let env = scratch.env();
        let failing = scratch.agent("failing", "echo 'Run the tests'; exit 1")?;
        assert_eq!(
            suggest(failing, &[], "p", &env, Duration::from_secs(5)).await,
            None
        );
        // It exits at once, but its child holds the output open past the limit.
        let pid = scratch.file("late.pid");
        let slow = scratch.agent(
            "slow",
            &format!(
                "(sleep 30; echo late) &\necho $! > '{}'\nexit 0",
                pid.display()
            ),
        )?;
        let started = std::time::Instant::now();
        assert_eq!(
            suggest(slow, &[], "p", &env, Duration::from_millis(500)).await,
            None
        );
        assert!(started.elapsed() < Duration::from_secs(3));
        assert!(
            ends(&written(&pid).await).await,
            "the child outlived the timeout"
        );
        Ok(())
    }

    #[tokio::test]
    async fn a_client_that_goes_ends_the_run_and_its_children() -> std::io::Result<()> {
        let _one_at_a_time = SLOTS.lock().await;
        let scratch = Scratch::new()?;
        let pid = scratch.file("child.pid");
        scratch.agent(
            "claude",
            &format!("sleep 30 &\necho $! > '{}'\nwait", pid.display()),
        )?;
        let ctx = host(&scratch)?;
        let (client, stream) = tokio::sync::watch::channel(());
        let caller = Caller {
            gone: super::super::Gone::watching(stream),
            ..Caller::default()
        };
        let started = std::time::Instant::now();
        let run = ask(&ctx, &scratch, caller, exchange("claude", "Done."));
        let leave = async {
            let child = written(&pid).await;
            assert_eq!(running(), 1);
            drop(client);
            child
        };
        let (answer, child) = tokio::join!(run, leave);
        assert_eq!(suggestion(answer), Some(Value::Null));
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(ends(&child).await, "the agent's child outlived its caller");
        assert_eq!(running(), 0);

        // Already gone: no run at all.
        let (client, stream) = tokio::sync::watch::channel(());
        drop(client);
        let gone = Caller {
            gone: super::super::Gone::watching(stream),
            ..Caller::default()
        };
        std::fs::remove_file(&pid)?;
        let answer = ask(&ctx, &scratch, gone, exchange("claude", "Done.")).await;
        assert_eq!(suggestion(answer), Some(Value::Null));
        assert!(!pid.exists());
        Ok(())
    }

    #[tokio::test]
    async fn early_answers_free_the_slot() -> std::io::Result<()> {
        let _one_at_a_time = SLOTS.lock().await;
        let scratch = Scratch::new()?;
        let ctx = host(&scratch)?;
        // No codex on the scratch PATH.
        let answer = ask(
            &ctx,
            &scratch,
            Caller::default(),
            exchange("codex", "Done."),
        )
        .await;
        assert_eq!(suggestion(answer), Some(Value::Null));
        assert_eq!(running(), 0);
        Ok(())
    }

    #[tokio::test]
    async fn presets_without_a_runner_here_and_nul_go_to_the_original() -> std::io::Result<()> {
        let _one_at_a_time = SLOTS.lock().await;
        let scratch = Scratch::new()?;
        let ctx = host(&scratch)?;
        let original = |answer: Answer| matches!(answer, Answer::Original);
        let me = Caller::default;
        assert!(original(
            ask(&ctx, &scratch, me(), exchange("work-gemini", "x")).await
        ));
        assert!(original(
            ask(&ctx, &scratch, me(), exchange("pi", "x")).await
        ));
        assert!(original(
            ask(&ctx, &scratch, me(), exchange("claude", "a\0b")).await
        ));
        let nul_user = json!({ "agent": "claude", "userMessage": "a\0b", "agentMessage": "x" });
        assert!(original(ask(&ctx, &scratch, me(), nul_user).await));
        for (agent, message) in [("amp", "x"), ("not-an-agent", "x"), ("claude", " \n ")] {
            let answer = ask(&ctx, &scratch, me(), exchange(agent, message)).await;
            assert_eq!(suggestion(answer), Some(Value::Null), "{agent}");
        }
        assert_eq!(running(), 0);
        Ok(())
    }
}
