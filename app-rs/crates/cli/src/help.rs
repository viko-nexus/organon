//! `--help` as cli-framework's `help.ts` prints it: the root screen with cli.config.ts's branding,
//! a group's command list, and a command's usage and options.

use serde_json::Value;

use crate::spec::{Cmd, Kind, Opt};

/// cli.config.ts `help`.
const TAGLINE: &str = "Command your fleet of coding agents from any shell.";
const DOCS_URL: &str = "https://github.com/viko-nexus/organon/tree/main/docs/cli/getting-started";
const TIP: &str = "`organon` is an alias for `organon`. Agents in Organon terminals already have both on PATH — tell them to use it.";
const SECTIONS: &[(&str, &[&str])] = &[
    (
        "Workspaces & agents",
        &[
            "workspaces",
            "worktrees",
            "sessions",
            "agents",
            "terminals",
            "panes",
            "snapshot",
            "scripts",
        ],
    ),
    ("Automations", &["automations"]),
    ("Plugins", &["plugins", "skills"]),
    (
        "Hosts & projects",
        &["hosts", "projects", "start", "status", "stop"],
    ),
    ("Account & app", &["auth", "organization", "settings"]),
    ("Shell & tooling", &["completion", "schema", "config"]),
];
const EXAMPLES: &[(&str, &str)] = &[
    (
        r#"organon ws create --local --project <id> --name fix-tests --branch fix-tests --agent claude --prompt "fix the flaky tests""#,
        "Spin up an isolated workspace and put an agent to work",
    ),
    (
        "organon terminals read --local --workspace <id> --terminal <id>",
        "Peek at what an agent is doing right now",
    ),
    (
        r#"organon automations create --name nightly-audit --local --project <id> --rrule "FREQ=DAILY" --prompt "audit deps""#,
        "Schedule a recurring agent run",
    ),
];

/// `paint`: ANSI styles, only when stdout is a terminal and `NO_COLOR` is unset.
struct Paint(bool);

impl Paint {
    fn ansi(&self, open: &str, text: &str) -> String {
        if self.0 {
            format!("{open}{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }
    fn bold(&self, text: &str) -> String {
        self.ansi("\x1b[1m", text)
    }
    fn dim(&self, text: &str) -> String {
        self.ansi("\x1b[2m", text)
    }
    fn cyan(&self, text: &str) -> String {
        self.ansi("\x1b[36m", text)
    }
    fn green(&self, text: &str) -> String {
        self.ansi("\x1b[32m", text)
    }
    fn heading(&self, text: &str) -> String {
        self.ansi("\x1b[1m\x1b[4m", text)
    }
}

/// `String.prototype.padEnd`, counted in UTF-16 code units as JavaScript counts.
fn pad_end(text: &str, width: usize) -> String {
    let len = text.encode_utf16().count();
    format!("{text}{}", " ".repeat(width.saturating_sub(len)))
}

fn width(text: &str) -> usize {
    text.encode_utf16().count()
}

fn command_label(node: &Cmd) -> String {
    if node.aliases.is_empty() {
        node.name.to_owned()
    } else {
        format!("{} ({})", node.name, node.aliases.join(", "))
    }
}

/// `generateRootHelp`, with the branding of cli.config.ts.
pub fn root(name: &str, version: &str, root: &Cmd, color: bool) -> String {
    let paint = Paint(color);
    let mut lines = vec![
        format!(
            "{} {}",
            paint.bold(&paint.cyan(name)),
            paint.dim(&format!("v{version}"))
        ),
        paint.dim(TAGLINE),
        String::new(),
        format!(
            "{}  {name} {} {}",
            paint.heading("Usage"),
            paint.cyan("<command>"),
            paint.dim("[options]")
        ),
        String::new(),
        paint.heading("Examples"),
    ];
    for (cmd, desc) in EXAMPLES {
        lines.push(format!("  {} {}", paint.dim("$"), paint.green(cmd)));
        lines.push(format!("    {}", paint.dim(desc)));
    }
    lines.push(String::new());

    let entries = root.visible_children();
    if !entries.is_empty() {
        let max = entries
            .iter()
            .map(|n| width(&command_label(n)))
            .max()
            .unwrap_or(0);
        let entry = |node: &Cmd| {
            let label = pad_end(&command_label(node), max + 2);
            format!(
                "    {}{}",
                paint.cyan(&label),
                node.description.unwrap_or_default()
            )
        };
        lines.push(paint.heading("Commands"));
        let mut seen = Vec::new();
        for (title, names) in SECTIONS {
            let listed: Vec<&Cmd> = names
                .iter()
                .filter_map(|n| entries.iter().find(|e| e.name == *n).copied())
                .collect();
            if listed.is_empty() {
                continue;
            }
            lines.push(format!("  {}", paint.bold(title)));
            for node in listed {
                seen.push(node.name);
                lines.push(entry(node));
            }
        }
        let rest: Vec<&&Cmd> = entries.iter().filter(|e| !seen.contains(&e.name)).collect();
        if !rest.is_empty() {
            lines.push(format!("  {}", paint.bold("Other")));
            lines.extend(rest.into_iter().map(|node| entry(node)));
        }
        lines.push(String::new());
    }

    if !root.options.is_empty() {
        lines.push(paint.heading("Global options"));
        lines.extend(format_options(&root.options));
        lines.push(String::new());
    }
    lines.push(format!(
        "  {}Show help",
        paint.cyan(&pad_end("--help, -h", 17))
    ));
    lines.push(format!(
        "  {}Show version",
        paint.cyan(&pad_end("--version, -v", 17))
    ));
    lines.push(String::new());
    lines.push(format!("  {}  {}", paint.dim("Docs"), paint.cyan(DOCS_URL)));
    lines.push(format!("  {}   {TIP}", paint.dim("Tip")));
    lines.join("\n")
}

/// `generateGroupHelp`.
pub fn group(name: &str, path: &[&str], node: &Cmd, globals: &[Opt]) -> String {
    let mut lines = vec![
        format!("Usage: {name} {} <command> [options]", path.join(" ")),
        String::new(),
    ];
    if let Some(description) = node.description.filter(|d| !d.is_empty()) {
        lines.push(description.to_owned());
        lines.push(String::new());
    }
    // shortcut: byte order stands in for localeCompare, which agree on lowercase kebab names.
    let mut listed: Vec<&Cmd> = node.children.iter().filter(|c| !c.hidden).collect();
    listed.sort_by(|a, b| a.name.cmp(b.name));
    if !listed.is_empty() {
        lines.push("Commands:".into());
        let max = listed.iter().map(|c| width(c.name)).max().unwrap_or(0);
        for child in listed {
            lines.push(format!(
                "  {}{}",
                pad_end(child.name, max + 2),
                child.description.unwrap_or_default()
            ));
        }
        lines.push(String::new());
    }
    push_globals(&mut lines, globals);
    lines.join("\n")
}

/// `generateCommandHelp`.
pub fn command(name: &str, path: &[&str], node: &Cmd, globals: &[Opt]) -> String {
    let mut usage = format!("Usage: {name} {}", path.join(" "));
    for arg in &node.args {
        let dots = if arg.variadic { "..." } else { "" };
        if arg.required {
            usage.push_str(&format!(" <{}{dots}>", arg.name));
        } else {
            usage.push_str(&format!(" [{}{dots}]", arg.name));
        }
    }
    // Hidden options count here, as `Object.keys(node.options)` counts them.
    if !node.options.is_empty() {
        usage.push_str(" [options]");
    }
    let mut lines = vec![usage, String::new()];
    if let Some(description) = node.description.filter(|d| !d.is_empty()) {
        lines.push(description.to_owned());
        lines.push(String::new());
    }
    if !node.args.is_empty() {
        lines.push("Arguments:".into());
        let max = node.args.iter().map(|a| width(a.name)).max().unwrap_or(0);
        for arg in &node.args {
            let mut parts = vec![arg.description.unwrap_or_default()];
            if arg.required {
                parts.push("(required)");
            }
            if arg.variadic {
                parts.push("(variadic)");
            }
            lines.push(format!(
                "  {}{}",
                pad_end(arg.name, max + 2),
                parts.join(" ")
            ));
        }
        lines.push(String::new());
    }
    if !node.options.is_empty() {
        lines.push("Options:".into());
        lines.extend(format_options(&node.options));
        lines.push(String::new());
    }
    push_globals(&mut lines, globals);
    lines.join("\n")
}

fn push_globals(lines: &mut Vec<String>, globals: &[Opt]) {
    if !globals.is_empty() {
        lines.push("Global options:".into());
        lines.extend(format_options(globals));
        lines.push(String::new());
    }
    lines.push("  --help, -h       Show help".into());
}

/// `String(value)` for an option's default.
fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(_) => match crate::output::js_number(value.as_f64().unwrap_or_default()) {
            Value::Number(n) => n.to_string(),
            other => other.to_string(),
        },
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                other => js_string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// `formatOptions`: one aligned line per visible option.
fn format_options(options: &[Opt]) -> Vec<String> {
    let formatted: Vec<(String, String)> = options
        .iter()
        .filter(|o| !o.hidden)
        .map(|o| {
            let flag = if o.name.starts_with('-') {
                o.name.to_owned()
            } else {
                format!("--{}", o.name)
            };
            let aliases = if o.aliases.is_empty() {
                String::new()
            } else {
                let each: Vec<String> = o.aliases.iter().map(|a| Opt::flag(a)).collect();
                format!("{}, ", each.join(", "))
            };
            let hint = match (o.kind, &o.enum_vals) {
                (Kind::String, Some(values)) => format!(" <{}>", values.join("|")),
                (Kind::String, None) => " <string>".into(),
                (Kind::Number, _) => " <number>".into(),
                (Kind::Boolean, _) => String::new(),
            };
            let mut parts = Vec::new();
            if let Some(description) = o.description.filter(|d| !d.is_empty()) {
                parts.push(description.to_owned());
            }
            if let Some(default) = &o.default {
                parts.push(format!("(default: {})", js_string(default)));
            }
            if let Some(var) = o.env {
                parts.push(format!("[${var}]"));
            }
            (format!("{aliases}{flag}{hint}"), parts.join(" "))
        })
        .collect();
    let max = formatted.iter().map(|(l, _)| width(l)).max().unwrap_or(0);
    formatted
        .into_iter()
        .map(|(label, desc)| format!("  {}{desc}", pad_end(&label, max + 2)))
        .collect()
}

#[cfg(test)]
mod tests {
    //! Every help golden of the TS CLI, rendered from the schema golden's tree. The schema sorts
    //! options, so each command's options are put back in the order its golden lists them.

    use super::*;
    use crate::spec::Arg;

    fn leak(text: &str) -> &'static str {
        Box::leak(text.to_owned().into_boxed_str())
    }

    fn strs(value: &Value) -> Vec<&'static str> {
        value
            .as_array()
            .map(|items| items.iter().filter_map(Value::as_str).map(leak).collect())
            .unwrap_or_default()
    }

    fn option(value: &Value) -> Opt {
        let kind = match value["type"].as_str() {
            Some("boolean") => Kind::Boolean,
            Some("number") => Kind::Number,
            _ => Kind::String,
        };
        let mut o = match kind {
            Kind::Boolean => Opt::boolean(leak(value["name"].as_str().unwrap())),
            Kind::Number => Opt::number(leak(value["name"].as_str().unwrap())),
            Kind::String => Opt::string(leak(value["name"].as_str().unwrap())),
        };
        o.aliases = strs(&value["aliases"]);
        o.description = value["description"].as_str().map(leak);
        o.default = value.get("default").cloned();
        o.env = value["env"].as_str().map(leak);
        o.enum_vals = value.get("enum").map(strs);
        o
    }

    fn node(value: &Value) -> Cmd {
        let path = value["path"].as_array().unwrap();
        let mut cmd = Cmd::command(leak(path.last().unwrap().as_str().unwrap()), "");
        cmd.description = value["description"].as_str().map(leak);
        cmd.aliases = strs(&value["aliases"]);
        cmd.options = value["options"]
            .as_array()
            .unwrap()
            .iter()
            .map(option)
            .collect();
        cmd.args = value["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| Arg {
                name: leak(a["name"].as_str().unwrap()),
                description: a["description"].as_str().map(leak),
                required: a["required"].as_bool().unwrap_or(false),
                enum_vals: a.get("enum").map(strs),
                variadic: a["variadic"].as_bool().unwrap_or(false),
            })
            .collect();
        cmd.children = value["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(node)
            .collect();
        cmd.runnable = cmd.children.is_empty();
        cmd
    }

    /// The option names a command golden lists, in its order, or `None` with no `Options:`.
    fn listed_options(golden: &str) -> Option<Vec<String>> {
        let section = golden.split("\nOptions:\n").nth(1)?;
        let names = section
            .lines()
            .take_while(|line| !line.is_empty())
            .filter_map(|line| {
                let flag = line.split_whitespace().find(|t| t.starts_with("--"))?;
                Some(flag.trim_start_matches("--").to_owned())
            })
            .collect();
        Some(names)
    }

    fn walk<'a>(
        node: &'a Cmd,
        path: Vec<&'static str>,
        out: &mut Vec<(Vec<&'static str>, &'a Cmd)>,
    ) {
        for child in &node.children {
            let mut path = path.clone();
            path.push(child.name);
            out.push((path.clone(), child));
            walk(child, path, out);
        }
    }

    #[test]
    fn every_help_golden_renders_byte_for_byte() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../app/packages/cli/test/golden");
        let schema: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("schema.json")).unwrap())
                .unwrap();
        let globals = crate::commands::tree().options;
        let mut root = Cmd::command(crate::NAME, "");
        root.runnable = false;
        root.options = globals.clone();
        root.children = schema["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(node)
            .collect();

        let read = |name: &str| std::fs::read_to_string(dir.join("help").join(name)).unwrap();
        let mut checked = 1;
        assert_eq!(
            format!("{}\n", super::root(crate::NAME, "2.0.9", &root, false)),
            read("organon.txt")
        );
        let mut nodes = Vec::new();
        walk(&root, Vec::new(), &mut nodes);
        for (path, cmd) in nodes {
            let file = format!("{}.txt", path.join("."));
            let golden = read(&file);
            let text = if cmd.runnable {
                let mut cmd = cmd.clone();
                match listed_options(&golden) {
                    Some(order) => {
                        cmd.options
                            .sort_by_key(|o| order.iter().position(|n| n == o.name));
                        // Only hidden options: the golden still has `[options]` and `Options:`.
                        if cmd.options.is_empty() {
                            let mut hidden = Opt::boolean("hidden");
                            hidden.hidden = true;
                            cmd.options.push(hidden);
                        }
                    }
                    None => assert!(cmd.options.is_empty(), "{file}"),
                }
                command(crate::NAME, &path, &cmd, &globals)
            } else {
                group(crate::NAME, &path, cmd, &globals)
            };
            assert_eq!(format!("{text}\n"), golden, "{file}");
            checked += 1;
        }
        let files = std::fs::read_dir(dir.join("help")).unwrap().count();
        assert_eq!(checked, files, "every help golden is checked");
    }

    #[test]
    fn color_only_on_a_terminal() {
        let root = crate::commands::tree();
        let plain = super::root(crate::NAME, crate::VERSION, &root, false);
        let colored = super::root(crate::NAME, crate::VERSION, &root, true);
        assert!(!plain.contains('\x1b'));
        assert!(colored.starts_with("\x1b[1m\x1b[36morganon\x1b[0m\x1b[0m \x1b[2mv"));
        assert!(colored.contains("\n  \x1b[36m--help, -h       \x1b[0mShow help\n"));
    }
}
