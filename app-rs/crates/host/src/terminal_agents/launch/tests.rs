//! The launch builders against what the TypeScript original returns for the same inputs
//! (`agent_launch_vectors.json`, from `app-rs/scripts/agent-launch.ts`), and the launch on a
//! migrated temporary database.

use super::*;
use serde_json::Value;

static VECTORS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../agent_launch_vectors.json")).expect("valid vectors")
});

fn cases(key: &str) -> &'static [Value] {
    VECTORS[key].as_array().expect("an array of cases")
}

fn text(v: &Value) -> Option<&str> {
    v.as_str()
}

fn strings(v: &Value) -> Vec<String> {
    serde_json::from_value(v.clone()).expect("strings")
}

fn pairs(v: &Value) -> Vec<(String, String)> {
    serde_json::from_value(v.clone()).expect("pairs")
}

fn refusal(v: &Value) -> Result<(), String> {
    match v.as_str() {
        Some(message) => Err(message.to_owned()),
        None => Ok(()),
    }
}

#[test]
fn model_and_effort_choices_match_the_original() {
    assert!(
        cases("selections").len() > 100,
        "the vectors cover the catalog"
    );
    for case in cases("selections") {
        let preset = case["presetId"].as_str().unwrap();
        let model = text(&case["model"]);
        let effort = text(&case["effort"]);
        let at = format!("{preset} {model:?} {effort:?}");
        if let Some(m) = model {
            assert_eq!(
                Some(is_curated_model(preset, m)),
                case["curated"].as_bool(),
                "{at}"
            );
        }
        let offered: Vec<String> = efforts(preset, model)
            .iter()
            .map(|e| e.id.clone())
            .collect();
        assert_eq!(offered, strings(&case["efforts"]), "{at}");
        assert_eq!(
            model_args(preset, model, effort),
            strings(&case["modelArgs"]),
            "{at}"
        );
        assert_eq!(
            effort_args(preset, effort, model),
            strings(&case["effortArgs"]),
            "{at}"
        );
        assert_eq!(model_env(preset, model), pairs(&case["modelEnv"]), "{at}");
        assert_eq!(
            validate_model(preset, "Label", model),
            refusal(&case["modelRefusal"]),
            "{at}"
        );
        assert_eq!(
            validate_effort(preset, "Label", effort, model),
            refusal(&case["effortRefusal"]),
            "{at}"
        );
    }
}

#[test]
fn launch_modes_and_presets_match_the_original() {
    for case in cases("modes") {
        let preset = case["presetId"].as_str().unwrap();
        let mode = text(&case["mode"]);
        assert_eq!(
            mode_args(preset, mode),
            strings(&case["args"]),
            "{preset} {mode:?}"
        );
        assert_eq!(
            validate_mode(preset, "Label", mode, false),
            refusal(&case["refusal"]),
            "{preset} {mode:?}"
        );
    }
    for case in cases("launchPresets") {
        assert_eq!(
            launch_preset_id(
                case["presetId"].as_str().unwrap(),
                case["command"].as_str().unwrap()
            ),
            case["launch"].as_str().unwrap(),
            "{case}"
        );
    }
}

#[test]
fn shell_syntax_matches_shell_quote() {
    for case in cases("shellSyntax") {
        let command = case["command"].as_str().unwrap();
        let expected = match case.get("ok") {
            Some(ok) => Ok(ok.as_bool().unwrap()),
            None => Err(case["error"].as_str().unwrap().to_owned()),
        };
        assert_eq!(has_shell_syntax(command), expected, "{command:?}");
    }
}

#[test]
fn quoting_and_command_text_match_the_original() {
    for case in cases("tokens") {
        let value = case["value"].as_str().unwrap();
        assert_eq!(
            shell_token(value),
            case["token"].as_str().unwrap(),
            "{value:?}"
        );
        assert_eq!(
            argv_command(&[value.to_owned()]),
            case["arg"].as_str().unwrap(),
            "{value:?}"
        );
    }
    for case in cases("commandText") {
        let command = case["command"].as_str().unwrap();
        assert_eq!(
            command_text(command, &strings(&case["args"])).unwrap(),
            case["text"].as_str().unwrap(),
            "{command:?}"
        );
    }
    for case in cases("envOverlay") {
        assert_eq!(
            env_overlay_prefix(&pairs(&case["entries"])),
            case["prefix"].as_str().unwrap()
        );
    }
}

fn config_of(v: &Value) -> AgentConfig {
    AgentConfig {
        id: v["id"].as_str().unwrap().into(),
        preset_id: v["presetId"].as_str().unwrap().into(),
        label: v["label"].as_str().unwrap().into(),
        command: v["command"].as_str().unwrap().into(),
        args: strings(&v["args"]),
        prompt_transport: v["promptTransport"].as_str().unwrap().into(),
        prompt_args: strings(&v["promptArgs"]),
        resume_args: strings(&v["resumeArgs"]),
        fork_args: strings(&v["forkArgs"]),
        env: Vec::new(),
    }
}

#[test]
fn agent_commands_match_the_original() {
    for case in cases("commands") {
        let built = agent_command(
            &config_of(&case["config"]),
            case["prompt"].as_str().unwrap(),
            &strings(&case["modelArgs"]),
            text(&case["resumeSessionId"]),
            text(&case["forkSessionId"]),
            case["randomId"].as_str().unwrap(),
        );
        let expected = match case.get("ok") {
            Some(ok) => Ok(ok.as_str().unwrap().to_owned()),
            None => Err(case["error"].as_str().unwrap().to_owned()),
        };
        assert_eq!(built, expected, "{case}");
    }
    for (key, args, names) in [
        (
            "resumeRefusals",
            "resumeArgs",
            ("resuming", "resumeSessionId"),
        ),
        ("forkRefusals", "forkArgs", ("forking", "forkSessionId")),
    ] {
        for case in cases(key) {
            assert_eq!(
                validate_session("Label", &strings(&case[args]), text(&case["id"]), names),
                refusal(&case["refusal"]),
                "{case}"
            );
        }
    }
}

#[test]
fn a_spread_keeps_the_first_place_and_the_last_value() {
    let mut env = vec![("A".into(), "1".into()), ("B".into(), "2".into())];
    spread(
        &mut env,
        vec![("C".into(), "3".into()), ("A".into(), "9".into())],
    );
    assert_eq!(
        env,
        [("A", "9"), ("B", "2"), ("C", "3")].map(|(k, v)| (k.to_owned(), v.to_owned()))
    );
}

// --- The launch on a database ---

struct Fixture {
    dir: tempfile::TempDir,
    conn: Connection,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("host.db");
        let migrations = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../app/packages/host-service/drizzle");
        crate::migrate::migrate(&path, &migrations, None, 1).unwrap();
        let conn = crate::db::open_read_write(&path).unwrap();
        conn.execute(
            "insert into workspaces (id, worktree_path, branch, name, type, created_at)
             values ('w1', '/tmp/w1', 'main', 'w1', 'worktree', 1)",
            [],
        )
        .unwrap();
        Self { dir, conn }
    }

    fn config(
        &self,
        id: &str,
        preset: &str,
        command: &str,
        transport: &str,
        env: &str,
        order: i64,
    ) {
        self.conn
            .execute(
                "insert into host_agent_configs (id, preset_id, label, command, args_json,
                   prompt_transport, prompt_args_json, resume_args_json, fork_args_json, env_json,
                   display_order, created_at, updated_at)
                 values (?1, ?2, ?1, ?3, '[]', ?4, '[]', '[\"--resume\"]', '[\"--fork\"]', ?5, ?6,
                   1, 1)",
                rusqlite::params![id, preset, command, transport, env, order],
            )
            .unwrap();
    }

    fn path(&self, name: &str) -> String {
        self.dir.path().join(name).to_string_lossy().into_owned()
    }

    fn launch(&self, input: &LaunchInput<'_>) -> Result<Launch, Refused> {
        let attachments = self.path("attachments");
        let instructions = self.path("manifest");
        let home = self.path("home");
        terminal_launch(
            &self.conn,
            input,
            &Places {
                app_home: None,
                home: &home,
                attachments: Some(&attachments),
                instructions_dir: Some(&instructions),
                random_id: "00000000-0000-0000-0000-000000000001",
            },
        )
    }
}

fn run<'a>(agent: &'a str, prompt: &'a str) -> LaunchInput<'a> {
    LaunchInput {
        workspace_id: "w1",
        agent,
        prompt,
        ..LaunchInput::default()
    }
}

#[test]
fn a_launch_carries_the_config_env_the_model_and_the_instructions() {
    let f = Fixture::new();
    // A custom provider shares the preset id but is reached only by its own id.
    f.config(
        "provider",
        "claude",
        "claude",
        "argv",
        r#"{"ORGANON_PROVIDER_KEY":"k"}"#,
        0,
    );
    f.config(
        "claude-1",
        "claude",
        "claude",
        "argv",
        r#"{"B":"2","A":"it's"}"#,
        1,
    );
    let launched = f
        .launch(&LaunchInput {
            model: Some("opus"),
            effort: Some("high"),
            ..run("claude", "fix it")
        })
        .unwrap();
    let file = crate::node_path::join(&[&f.path("manifest"), INSTRUCTIONS_FILE]);
    assert_eq!(launched.label, "claude-1");
    assert_eq!(
        launched.full_command,
        format!(
            "B='2' A='it'\\''s' claude --model opus --effort high --append-system-prompt-file {file} 'fix it'"
        )
    );
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .starts_with("Answer in short sentences.")
    );

    f.conn
        .execute(
            "insert into host_settings (id, claude_instructions) values (1, '  ')",
            [],
        )
        .unwrap();
    assert_eq!(
        f.launch(&run("claude", "")).unwrap().full_command,
        "B='2' A='it'\\''s' claude",
        "cleared instructions add nothing"
    );
}

#[test]
fn a_launch_refuses_what_the_original_refuses() {
    let f = Fixture::new();
    f.config("codex-1", "codex", "codex", "stdin", "{}", 0);
    let refused = |input: LaunchInput<'_>| f.launch(&input).unwrap_err();
    assert!(matches!(
        refused(run("nobody", "")),
        Refused::NotFound(m) if m.starts_with("No host agent config matching 'nobody'")
    ));
    assert_eq!(
        refused(LaunchInput {
            model: Some("bogus"),
            ..run("codex", "")
        }),
        Refused::BadRequest(validate_model("codex", "codex-1", Some("bogus")).unwrap_err())
    );
    assert_eq!(
        refused(LaunchInput {
            resume_session_id: Some("a"),
            fork_session_id: Some("b"),
            ..run("codex", "")
        }),
        Refused::BadRequest("Choose either resumeSessionId or forkSessionId, not both.".into())
    );
    let missing = ["0b0e4a04-6a5b-4c55-9d43-5b8a2b5f0c11".to_owned()];
    assert_eq!(
        refused(LaunchInput {
            attachment_ids: &missing,
            ..run("codex", "")
        }),
        Refused::NotFound(format!("Attachment not found: {}", missing[0]))
    );
}

#[test]
fn a_launch_names_attachments_and_stamps_them_used() {
    let f = Fixture::new();
    f.config("codex-1", "codex", "codex", "stdin", "{}", 0);
    let id = "0b0e4a04-6a5b-4c55-9d43-5b8a2b5f0c11";
    let dir = crate::node_path::join(&[&f.path("attachments"), id]);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(format!("{dir}/{id}.txt"), "hi").unwrap();
    std::fs::write(
        format!("{dir}/metadata.json"),
        format!(
            r#"{{"attachmentId":"{id}","mediaType":"text/plain","originalFilename":"notes.txt","sizeBytes":2,"createdAt":1}}"#
        ),
    )
    .unwrap();
    let ids = [id.to_owned()];
    let launched = f
        .launch(&LaunchInput {
            attachment_ids: &ids,
            ..run("codex", "read this")
        })
        .unwrap();
    let delimiter = "ORGANON_PROMPT_00000000000000000000000000000001";
    assert_eq!(
        launched.full_command,
        format!(
            "codex <<'{delimiter}'\nread this\n\n# Attached files\n\nThe user attached these files. They are available on this host at:\n\n- notes.txt: {dir}/{id}.txt\n{delimiter}"
        )
    );
    let metadata: Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{dir}/metadata.json")).unwrap())
            .unwrap();
    assert!(metadata["lastUsedAt"].as_u64().is_some(), "{metadata}");
}

#[test]
fn a_fork_of_a_session_the_agent_no_longer_has_is_refused() {
    let f = Fixture::new();
    f.config(
        "claude-1",
        "claude",
        "claude",
        "argv",
        r#"{"CLAUDE_CONFIG_DIR":"/nowhere"}"#,
        0,
    );
    let fork = LaunchInput {
        fork_session_id: Some("s1"),
        ..run("claude", "")
    };
    let launched = f.launch(&fork).unwrap().full_command;
    assert!(
        launched.ends_with(" --fork s1"),
        "an unreadable store does not refuse: {launched}"
    );
    let account = f.path("account");
    let project = harness_sessions::claude_project_dir_name("/tmp/w1");
    std::fs::create_dir_all(format!("{account}/projects/{project}")).unwrap();
    f.conn
        .execute(
            "update host_agent_configs set env_json = ?1",
            [format!(r#"{{"CLAUDE_CONFIG_DIR":"{account}"}}"#)],
        )
        .unwrap();
    assert_eq!(
        f.launch(&fork).unwrap_err(),
        Refused::BadRequest(
            "claude-1 no longer has session s1, so there is nothing to fork. Start a new session instead."
                .into()
        )
    );
}

fn gateway_config(label: &str, env: &[(&str, &str)]) -> AgentConfig {
    AgentConfig {
        id: "c-1".into(),
        preset_id: "claude".into(),
        label: label.into(),
        command: "claude".into(),
        args: Vec::new(),
        prompt_transport: "argv".into(),
        prompt_args: Vec::new(),
        resume_args: Vec::new(),
        fork_args: Vec::new(),
        env: env
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    }
}

#[test]
fn a_gateway_configuration_takes_the_models_it_serves() {
    let router = gateway_config("9Router", &[("ANTHROPIC_BASE_URL", "http://127.0.0.1:1")]);
    assert_eq!(
        validate_config_model(&router, "claude", Some("antigravity")),
        Ok(())
    );
    let custom = gateway_config(
        "QA Custom",
        &[
            ("ORGANON_PROVIDER_KEY", "acct"),
            ("ANTHROPIC_MODEL", "qa-model"),
        ],
    );
    assert_eq!(
        validate_config_model(&custom, "claude", Some("qa-model")),
        Ok(())
    );
    assert!(validate_config_model(&custom, "claude", Some("other")).is_err());
    // A custom provider is never 9Router, whatever its name.
    let named = gateway_config("My 9Router", &[("ORGANON_PROVIDER_KEY", "acct")]);
    assert!(validate_config_model(&named, "claude", Some("antigravity")).is_err());
    let plain = gateway_config("Claude", &[]);
    assert_eq!(
        validate_config_model(&plain, "claude", Some("antigravity")),
        validate_model("claude", "Claude", Some("antigravity"))
    );
    assert!(validate_config_model(&plain, "claude", Some("antigravity")).is_err());
    assert_eq!(
        validate_config_model(&plain, "claude", Some("opus")),
        Ok(())
    );
}

#[test]
fn a_chat_mode_is_checked_against_its_acp_start_modes() {
    assert_eq!(
        validate_mode("claude", "Claude", Some("plan"), true),
        Ok(())
    );
    assert_eq!(
        validate_mode("codex", "Codex", Some("plan"), true),
        Err("Unsupported launch mode \"plan\" for Codex. Choose one of: read-only, workspace-write, agent, agent-full-access.".into())
    );
    // OpenCode has no ACP start modes, and a terminal launch takes none of them.
    let none = "does not support a launch mode override. Omit mode to use the agent default.";
    assert_eq!(
        validate_mode("opencode", "OpenCode", Some("plan"), true),
        Err(format!("OpenCode {none}"))
    );
    assert_eq!(
        validate_mode("claude", "Claude", Some("plan"), false),
        Err(format!("Claude {none}"))
    );
}
