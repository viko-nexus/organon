//! argv to a command and its values. clap routes and tokenizes; values are then coerced and
//! checked in the order and with the messages of cli-framework's `parseArgv` and runner.

use clap::ArgAction;
use clap::error::{ContextKind, ContextValue, ErrorKind};
use organon_host_client::CliError;
use serde_json::{Map, Value};

use crate::Env;
use crate::spec::{Cmd, Kind, Opt};

const VERSION_ID: &str = "builtin:version";

/// What the command line asks for.
#[derive(Debug)]
pub enum Parsed<'a> {
    /// Help or the version: printed to stdout, exit 0.
    Print(String),
    Run(Invocation<'a>),
}

#[derive(Debug)]
pub struct Invocation<'a> {
    pub path: Vec<&'static str>,
    pub node: &'a Cmd,
    /// Option values by flag name; an option that is unset, with no env var and no default, is
    /// absent (`undefined`).
    pub options: Map<String, Value>,
    /// Positional values by name.
    pub args: Map<String, Value>,
}

impl Invocation<'_> {
    pub fn string(&self, name: &str) -> Option<&str> {
        self.options.get(name).and_then(Value::as_str)
    }

    pub fn boolean(&self, name: &str) -> Option<bool> {
        self.options.get(name).and_then(Value::as_bool)
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        self.options.get(name).and_then(Value::as_f64)
    }
}

fn opt_id(name: &str) -> String {
    format!("opt:{name}")
}

fn no_id(name: &str) -> String {
    format!("no:{name}")
}

fn arg_id(name: &str) -> String {
    format!("arg:{name}")
}

fn clap_command(node: &Cmd, global: bool) -> clap::Command {
    let mut cmd = clap::Command::new(node.name)
        .args_override_self(true)
        .visible_aliases(node.aliases.clone())
        .hide(node.hidden);
    if let Some(about) = node.description {
        cmd = cmd.about(about);
    }
    for o in &node.options {
        let mut arg = clap::Arg::new(opt_id(o.name))
            .value_name(o.name)
            .global(global)
            .hide(o.hidden);
        arg = if o.name.chars().count() == 1 {
            arg.short(o.name.chars().next().unwrap_or_default())
        } else {
            arg.long(o.name)
        };
        for alias in &o.aliases {
            arg = match alias.chars().collect::<Vec<_>>()[..] {
                [short] => arg.short_alias(short),
                _ => arg.alias(*alias),
            };
        }
        if let Some(help) = o.description {
            arg = arg.help(help);
        }
        arg = match (o.kind, o.variadic) {
            // `--flag` or `--flag=<bool>`; `--flag <next>` leaves `<next>` alone, as routing needs.
            (Kind::Boolean, _) => arg
                .action(ArgAction::Set)
                .num_args(0..=1)
                .require_equals(true)
                .default_missing_value("true"),
            (_, true) => arg.action(ArgAction::Append).num_args(1),
            (_, false) => arg.action(ArgAction::Set).num_args(1),
        };
        cmd = cmd.arg(arg);
        if o.kind == Kind::Boolean {
            cmd = cmd.arg(
                clap::Arg::new(no_id(o.name))
                    .long(format!("no-{}", o.name))
                    .action(ArgAction::SetTrue)
                    .global(global)
                    .hide(true)
                    .overrides_with(opt_id(o.name)),
            );
        }
    }
    for (index, a) in node.args.iter().enumerate() {
        let arg = clap::Arg::new(arg_id(a.name))
            .value_name(a.name)
            .index(index + 1);
        let mut arg = if a.variadic {
            arg.action(ArgAction::Append).num_args(0..)
        } else {
            arg.action(ArgAction::Set).num_args(1)
        };
        if let Some(help) = a.description {
            arg = arg.help(help);
        }
        cmd = cmd.arg(arg);
    }
    for child in &node.children {
        cmd = cmd.subcommand(clap_command(child, false));
    }
    cmd
}

/// The clap command for the whole tree, with the root's options as globals.
pub fn clap_root(root: &Cmd) -> clap::Command {
    clap_command(root, true)
        .disable_version_flag(true)
        .disable_help_subcommand(true)
        .arg(
            clap::Arg::new(VERSION_ID)
                .short('v')
                .long("version")
                .action(ArgAction::SetTrue)
                .global(true)
                .hide(true),
        )
}

pub fn parse<'a>(root: &'a Cmd, argv: &[String], env: &Env) -> Result<Parsed<'a>, CliError> {
    let mut clap_root = clap_root(root);
    let matches = match clap_root.try_get_matches_from_mut(argv) {
        Ok(matches) => matches,
        Err(error) if error.kind() == ErrorKind::DisplayHelp => {
            return Ok(Parsed::Print(
                error.render().to_string().trim_end().to_owned(),
            ));
        }
        Err(error) => return Err(clap_error(&error)),
    };
    let mut path = Vec::new();
    let mut node = root;
    let mut leaf = &matches;
    let mut help = clap_root.clone();
    while let Some((name, sub)) = leaf.subcommand() {
        let Some(child) = node.children.iter().find(|c| c.name == name) else {
            break;
        };
        help = help.find_subcommand(name).cloned().unwrap_or(help);
        path.push(child.name);
        node = child;
        leaf = sub;
    }
    if path.is_empty() && leaf.get_flag(VERSION_ID) {
        return Ok(Parsed::Print(crate::VERSION.to_owned()));
    }
    if !node.runnable || path.is_empty() {
        return Ok(Parsed::Print(
            help.render_help().to_string().trim_end().to_owned(),
        ));
    }
    let mut options = Map::new();
    let visible: Vec<&Opt> = root.options.iter().chain(&node.options).collect();
    for o in &visible {
        if leaf.try_get_one::<bool>(&no_id(o.name)).ok().flatten() == Some(&true) {
            options.insert(o.name.into(), Value::Bool(false));
            continue;
        }
        let Some(raw) = leaf.get_many::<String>(&opt_id(o.name)) else {
            continue;
        };
        let source = Opt::flag(o.name);
        let values = raw
            .map(|value| coerce(o, value, &source))
            .collect::<Result<Vec<_>, _>>()?;
        let value = if o.variadic {
            Value::Array(values)
        } else {
            values.into_iter().last().unwrap_or(Value::Null)
        };
        options.insert(o.name.into(), value);
    }
    for o in &visible {
        if options.contains_key(o.name) {
            continue;
        }
        if let Some((var, value)) = o.env.and_then(|var| Some((var, env.get(var)?))) {
            options.insert(o.name.into(), coerce(o, value, &format!("${var}"))?);
        } else if let Some(default) = &o.default {
            options.insert(o.name.into(), default.clone());
        }
    }
    for o in &visible {
        let missing = match options.get(o.name) {
            None => true,
            Some(Value::Array(items)) => o.variadic && items.is_empty(),
            Some(_) => false,
        };
        if o.required && missing {
            return Err(CliError::new(
                format!("Missing required option: {}", long(o.name)),
                None,
            ));
        }
    }
    for o in &visible {
        if !options.contains_key(o.name) {
            continue;
        }
        if let Some(other) = o.conflicts.iter().find(|c| options.contains_key(**c)) {
            return Err(CliError::new(
                format!(
                    "Options {} and {} cannot be used together",
                    long(o.name),
                    long(other)
                ),
                None,
            ));
        }
    }
    let mut args = Map::new();
    for a in &node.args {
        let values: Vec<String> = leaf
            .get_many::<String>(&arg_id(a.name))
            .map(|v| v.cloned().collect())
            .unwrap_or_default();
        let label = if a.variadic {
            format!("{}...", a.name)
        } else {
            a.name.to_owned()
        };
        if let Some(allowed) = &a.enum_vals
            && let Some(bad) = values.iter().find(|v| !allowed.contains(&v.as_str()))
        {
            return Err(CliError::new(
                format!("<{label}>: invalid value \"{bad}\""),
                Some(&format!("Valid values: {}", allowed.join(", "))),
            ));
        }
        if a.required && values.is_empty() {
            return Err(CliError::new(
                format!("Missing required argument: <{label}>"),
                None,
            ));
        }
        let value = if a.variadic {
            Value::Array(values.into_iter().map(Value::from).collect())
        } else {
            match values.into_iter().next() {
                Some(value) => Value::from(value),
                None => continue,
            }
        };
        args.insert(a.name.into(), value);
    }
    Ok(Parsed::Run(Invocation {
        path,
        node,
        options,
        args,
    }))
}

/// How the runner names an option in its messages: `--<name>` even for one letter.
fn long(name: &str) -> String {
    if name.starts_with('-') {
        name.to_owned()
    } else {
        format!("--{name}")
    }
}

/// `coerce`: a raw value to its option's type, with parser.ts's checks and messages.
fn coerce(o: &Opt, value: &str, source: &str) -> Result<Value, CliError> {
    match o.kind {
        Kind::Number => {
            let trimmed = value.trim();
            let number = if trimmed.is_empty() {
                Some(0.0)
            } else {
                js_number_literal(trimmed)
            };
            let Some(number) = number else {
                return Err(CliError::new(
                    format!("{source}: expected a number, got \"{value}\""),
                    None,
                ));
            };
            let shown = crate::output::js_number(number);
            if o.int && number.fract() != 0.0 {
                return Err(CliError::new(
                    format!("{source}: expected an integer, got \"{value}\""),
                    None,
                ));
            }
            if o.min.is_some_and(|min| number < min) {
                let min = crate::output::js_number(o.min.unwrap_or_default());
                return Err(CliError::new(
                    format!("{source}: value {shown} is below minimum {min}"),
                    None,
                ));
            }
            if o.max.is_some_and(|max| number > max) {
                let max = crate::output::js_number(o.max.unwrap_or_default());
                return Err(CliError::new(
                    format!("{source}: value {shown} is above maximum {max}"),
                    None,
                ));
            }
            Ok(shown)
        }
        Kind::Boolean => match value.to_lowercase().as_str() {
            "true" | "1" => Ok(Value::Bool(true)),
            "false" | "0" => Ok(Value::Bool(false)),
            _ => Err(CliError::new(
                format!("{source}: expected boolean, got \"{value}\""),
                None,
            )),
        },
        Kind::String => {
            if let Some(allowed) = &o.enum_vals
                && !allowed.contains(&value)
            {
                return Err(CliError::new(
                    format!("{source}: invalid value \"{value}\""),
                    Some(&format!("Valid values: {}", allowed.join(", "))),
                ));
            }
            Ok(Value::from(value))
        }
    }
}

/// `Number(value)` for a trimmed, non-empty string: decimal, `0x`/`0o`/`0b`, or `Infinity`.
fn js_number_literal(text: &str) -> Option<f64> {
    let radix =
        |digits: &str, radix: u32| u64::from_str_radix(digits, radix).ok().map(|n| n as f64);
    let lower = text.to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix("0x") {
        return radix(hex, 16);
    }
    if let Some(octal) = lower.strip_prefix("0o") {
        return radix(octal, 8);
    }
    if let Some(binary) = lower.strip_prefix("0b") {
        return radix(binary, 2);
    }
    match text {
        "Infinity" | "+Infinity" => return Some(f64::INFINITY),
        "-Infinity" => return Some(f64::NEG_INFINITY),
        _ => {}
    }
    // Rust accepts "inf" and "nan", JavaScript does not.
    if text
        .chars()
        .any(|c| c.is_ascii_alphabetic() && c != 'e' && c != 'E')
    {
        return None;
    }
    text.parse::<f64>().ok()
}

/// A clap refusal as the TS runner words it.
fn clap_error(error: &clap::Error) -> CliError {
    let context = |kind: ContextKind| match error.get(kind) {
        Some(ContextValue::String(value)) => Some(value.clone()),
        Some(ContextValue::Strings(values)) => values.first().cloned(),
        _ => None,
    };
    match error.kind() {
        ErrorKind::UnknownArgument => {
            let arg = context(ContextKind::InvalidArg).unwrap_or_default();
            if arg.starts_with('-') {
                let flag = arg.split('=').next().unwrap_or_default();
                CliError::new(format!("Unknown option: {flag}"), None)
            } else {
                CliError::new(format!("Unexpected argument: {arg}"), None)
            }
        }
        ErrorKind::InvalidSubcommand => {
            let name = context(ContextKind::InvalidSubcommand).unwrap_or_default();
            // clap lists its suggestions from the least to the most likely.
            let hint = match error.get(ContextKind::SuggestedSubcommand) {
                Some(ContextValue::Strings(values)) => values.last().cloned(),
                _ => None,
            }
            .map(|suggestion| format!("Did you mean \"{suggestion}\"?"));
            CliError::new(format!("Unknown command: {name}"), hint.as_deref())
        }
        ErrorKind::InvalidValue | ErrorKind::NoEquals => {
            let arg = context(ContextKind::InvalidArg).unwrap_or_default();
            let flag = arg.split([' ', '=']).next().unwrap_or_default();
            CliError::new(format!("Option {flag} requires a value"), None)
        }
        _ => {
            let text = error.render().to_string();
            let first = text.lines().next().unwrap_or_default();
            CliError::new(first.strip_prefix("error: ").unwrap_or(first), None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tree() -> Cmd {
        let mut port = Opt::number("port").desc("Port");
        port.int = true;
        port.min = Some(1.0);
        let mut format = Opt::string("format");
        format.enum_vals = Some(vec!["a", "b"]);
        format.conflicts = vec!["port"];
        let mut needed = Opt::string("needed");
        needed.required = true;
        let mut run = Cmd::command("run", "Run")
            .opt(Opt::boolean("daemon"))
            .opt(port)
            .opt(format)
            .opt(Opt::string("org").env("TEST_ORG"));
        run.args.push(crate::spec::Arg {
            name: "target",
            description: None,
            required: false,
            enum_vals: Some(vec!["x", "y"]),
            variadic: false,
        });
        let strict = Cmd::command("strict", "Strict").opt(needed);
        let mut group = Cmd::command("hosts", "Hosts");
        group.runnable = false;
        group.aliases = vec!["h"];
        group.children = vec![Cmd::command("list", "List")];
        let mut root = Cmd::command("organon", "root");
        root.runnable = false;
        root.options = vec![Opt::boolean("json"), Opt::boolean("quiet")];
        root.children = vec![run, strict, group];
        root
    }

    fn argv(args: &[&str]) -> Vec<String> {
        std::iter::once("organon")
            .chain(args.iter().copied())
            .map(str::to_owned)
            .collect()
    }

    fn run(args: &[&str], env: &Env) -> Result<(Vec<&'static str>, Value, Value), String> {
        let root = Box::leak(Box::new(tree()));
        match parse(root, &argv(args), env) {
            Ok(Parsed::Run(inv)) => Ok((
                inv.path,
                Value::Object(inv.options),
                Value::Object(inv.args),
            )),
            Ok(Parsed::Print(text)) => Err(format!("print:{text}")),
            Err(error) => Err(format!(
                "{}|{}",
                error.message,
                error.hint.unwrap_or_default()
            )),
        }
    }

    #[test]
    fn values_as_the_ts_parser_gives_them() {
        let env = Env::from([("TEST_ORG", "from-env")]);
        let (path, options, args) =
            run(&["--json", "run", "--daemon", "x", "--port", "0x10"], &env).unwrap();
        assert_eq!(path, ["run"]);
        assert_eq!(
            options,
            json!({ "json": true, "daemon": true, "port": 16, "org": "from-env" })
        );
        assert_eq!(args, json!({ "target": "x" }));
        let (_, options, _) =
            run(&["run", "--no-daemon", "--json=false", "--org", "o"], &env).unwrap();
        assert_eq!(
            options,
            json!({ "daemon": false, "json": false, "org": "o" })
        );
        let (path, _, _) = run(&["h", "list", "--quiet"], &Env::default()).unwrap();
        assert_eq!(path, ["hosts", "list"]);
    }

    #[test]
    fn refusals_are_worded_as_the_ts_runner_words_them() {
        let env = Env::default();
        let error = |args: &[&str]| run(args, &env).unwrap_err();
        assert_eq!(error(&["run", "--nope"]), "Unknown option: --nope|");
        assert_eq!(error(&["run", "x", "y"]), "Unexpected argument: y|");
        assert_eq!(
            error(&["run", "--port", "1.5"]),
            "--port: expected an integer, got \"1.5\"|"
        );
        assert_eq!(
            error(&["run", "--port", "0"]),
            "--port: value 0 is below minimum 1|"
        );
        assert_eq!(
            error(&["run", "--port", "abc"]),
            "--port: expected a number, got \"abc\"|"
        );
        assert_eq!(
            error(&["run", "--format", "c"]),
            "--format: invalid value \"c\"|Valid values: a, b"
        );
        assert_eq!(
            error(&["run", "--format", "a", "--port", "2"]),
            "Options --format and --port cannot be used together|"
        );
        assert_eq!(
            error(&["run", "z"]),
            "<target>: invalid value \"z\"|Valid values: x, y"
        );
        assert_eq!(error(&["strict"]), "Missing required option: --needed|");
        assert_eq!(error(&["run", "--org"]), "Option --org requires a value|");
        assert_eq!(
            error(&["hostz"]),
            "Unknown command: hostz|Did you mean \"hosts\"?"
        );
    }

    #[test]
    fn version_and_help_are_printed() {
        let env = Env::default();
        assert_eq!(
            run(&["--version"], &env).unwrap_err(),
            format!("print:{}", crate::VERSION)
        );
        assert_eq!(
            run(&["-v"], &env).unwrap_err(),
            format!("print:{}", crate::VERSION)
        );
        assert!(
            run(&["hosts"], &env)
                .unwrap_err()
                .starts_with("print:Hosts")
        );
        assert!(
            run(&["run", "--help"], &env)
                .unwrap_err()
                .starts_with("print:Run")
        );
        assert!(run(&[], &env).unwrap_err().starts_with("print:root"));
        // With a command, -v is not the version.
        assert!(run(&["run", "-v"], &env).is_ok());
    }
}
