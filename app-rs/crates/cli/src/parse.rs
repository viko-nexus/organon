//! argv to a command and its values, as cli-framework's runner routes it and `parseArgv` reads
//! it: the same order of checks and the same messages.

use organon_host_client::CliError;
use serde_json::{Map, Value};

use crate::spec::{Cmd, Kind, Opt};
use crate::{Env, help};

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

    /// A variadic option's values; `None` when it is not given.
    pub fn strings(&self, name: &str) -> Option<Vec<&str>> {
        let values = self.options.get(name)?.as_array()?;
        Some(values.iter().filter_map(Value::as_str).collect())
    }

    /// A positional argument.
    pub fn arg(&self, name: &str) -> Option<&str> {
        self.args.get(name).and_then(Value::as_str)
    }
}

/// `splitArgsForRouting`: the command segments, and the tokens for the leaf's parser (the global
/// flags with their values, then everything from the first other flag on).
fn split_for_routing<'t>(args: &[&'t str], globals: &[Opt]) -> (Vec<&'t str>, Vec<&'t str>) {
    let (mut segments, mut passthrough) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < args.len() {
        let arg = args[i];
        if !arg.starts_with('-') {
            segments.push(arg);
            i += 1;
            continue;
        }
        let eq = if arg.starts_with("--") {
            arg.find('=')
        } else {
            None
        };
        let name = match (arg.strip_prefix("--"), eq) {
            (Some(_), Some(eq)) => &arg[2..eq],
            (Some(rest), None) => rest,
            (None, _) => &arg[1..],
        };
        let Some(global) = globals
            .iter()
            .find(|o| o.name == name || o.aliases.contains(&name))
        else {
            passthrough.extend_from_slice(&args[i..]);
            break;
        };
        passthrough.push(arg);
        if global.kind != Kind::Boolean && eq.is_none() && i + 1 < args.len() {
            passthrough.push(args[i + 1]);
            i += 1;
        }
        i += 1;
    }
    (segments, passthrough)
}

/// `routeCommand`: the command path the segments name, and the segments left over. At the root,
/// an unknown name is matched against `root_names` (the TS CLI's whole list) for the suggestion.
fn route<'a, 't>(
    root: &'a Cmd,
    segments: &[&'t str],
    root_names: &[&str],
) -> Result<(Vec<&'static str>, &'a Cmd, Vec<&'t str>), CliError> {
    let (mut path, mut node) = (Vec::new(), root);
    let mut i = 0;
    while i < segments.len() {
        let segment = segments[i];
        if segment.starts_with('-') {
            break;
        }
        let matched = node
            .children
            .iter()
            .find(|c| c.name == segment)
            .or_else(|| node.children.iter().find(|c| c.aliases.contains(&segment)));
        let Some(matched) = matched else {
            if node.children.is_empty() {
                break;
            }
            let candidates: Vec<&str> = if path.is_empty() && !root_names.is_empty() {
                root_names.to_vec()
            } else {
                let names = node.children.iter().map(|c| c.name);
                names
                    .chain(node.children.iter().flat_map(|c| c.aliases.iter().copied()))
                    .collect()
            };
            let hint = suggest(segment, &candidates).map(|s| format!("Did you mean \"{s}\"?"));
            return Err(CliError::new(
                format!("Unknown command: {segment}"),
                hint.as_deref(),
            ));
        };
        path.push(matched.name);
        node = matched;
        i += 1;
    }
    Ok((path, node, segments[i..].to_vec()))
}

/// `FLAG_LIKE` (`/^(?:-[a-zA-Z]|--[^\s-])[^\s=]*(?:=|$)/`): a token that reads as a flag.
fn flag_like(token: &str) -> bool {
    let mut chars = token.chars();
    let rest = match (chars.next(), chars.next(), chars.next()) {
        (Some('-'), Some('-'), Some(c)) if !c.is_whitespace() && c != '-' => chars.as_str(),
        (Some('-'), Some(c), _) if c.is_ascii_alphabetic() => &token[2..],
        _ => return false,
    };
    !matches!(rest.chars().find(|c| c.is_whitespace() || *c == '='), Some(c) if c != '=')
}

/// `parseArgv`: the options by name, and the positionals.
fn parse_argv(
    args: &[&str],
    all: &[&Opt],
    env: &Env,
) -> Result<(Map<String, Value>, Vec<String>), CliError> {
    let by_flag = |flag: &str| {
        all.iter()
            .copied()
            .find(|o| Opt::flag(o.name) == flag || o.aliases.iter().any(|a| Opt::flag(a) == flag))
    };
    let mut options = Map::new();
    let mut positionals = Vec::new();
    let put = |options: &mut Map<String, Value>, o: &Opt, value: Value| {
        if o.variadic {
            let list = options
                .entry(o.name)
                .or_insert_with(|| Value::Array(Vec::new()));
            if let Value::Array(items) = list {
                items.push(value);
            }
        } else {
            options.insert(o.name.into(), value);
        }
    };
    let mut dashdash = false;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i];
        i += 1;
        if arg == "--" {
            dashdash = true;
            continue;
        }
        if dashdash {
            positionals.push(arg.to_owned());
            continue;
        }
        // The help and version shortcuts: the runner has handled both already.
        if matches!(arg, "--help" | "-h") && by_flag("--help").is_none()
            || matches!(arg, "--version" | "-v") && by_flag("--version").is_none()
        {
            continue;
        }
        if let Some(positive) = arg.strip_prefix("--no-")
            && let Some(o) = by_flag(&format!("--{positive}")).filter(|o| o.kind == Kind::Boolean)
        {
            options.insert(o.name.into(), Value::Bool(false));
            continue;
        }
        if arg.starts_with('-')
            && let Some((flag, value)) = arg.split_once('=')
        {
            let Some(o) = by_flag(flag) else {
                return Err(CliError::new(format!("Unknown option: {flag}"), None));
            };
            let value = coerce(o, value, flag)?;
            put(&mut options, o, value);
            continue;
        }
        if arg.starts_with('-') {
            let Some(o) = by_flag(arg) else {
                return Err(CliError::new(format!("Unknown option: {arg}"), None));
            };
            if o.kind == Kind::Boolean {
                // `--flag true|false|1|0` takes the next token; any other is left alone.
                let next = args.get(i).map(|n| n.to_lowercase());
                let value = match next.as_deref() {
                    Some("true" | "1") => Some(true),
                    Some("false" | "0") => Some(false),
                    _ => None,
                };
                if value.is_some() {
                    i += 1;
                }
                options.insert(o.name.into(), Value::Bool(value.unwrap_or(true)));
                continue;
            }
            let next = args
                .get(i)
                .copied()
                .filter(|n| *n != "--" && !flag_like(n))
                .filter(|n| by_flag(n.split('=').next().unwrap_or_default()).is_none());
            let Some(next) = next else {
                let hint = o
                    .enum_vals
                    .as_ref()
                    .map(|v| format!("Valid values: {}", v.join(", ")));
                return Err(CliError::new(
                    format!("Option {arg} requires a value"),
                    hint.as_deref(),
                ));
            };
            let value = coerce(o, next, arg)?;
            put(&mut options, o, value);
            i += 1;
            continue;
        }
        positionals.push(arg.to_owned());
    }
    for o in all {
        if options.contains_key(o.name) {
            continue;
        }
        if let Some((var, value)) = o.env.and_then(|var| Some((var, env.get(var)?))) {
            options.insert(o.name.into(), coerce(o, value, &format!("${var}"))?);
        }
    }
    for o in all {
        if !options.contains_key(o.name)
            && let Some(default) = &o.default
        {
            options.insert(o.name.into(), default.clone());
        }
    }
    for o in all {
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
    for o in all {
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
    Ok((options, positionals))
}

/// The runner's positional step: each argument in turn, a variadic one taking the rest.
fn positional_args(node: &Cmd, positionals: &[String]) -> Result<Map<String, Value>, CliError> {
    let mut args = Map::new();
    // A command that declares no arguments ignores extra words, as `if (cmd.args)` does.
    if node.args.is_empty() {
        return Ok(args);
    }
    let invalid = |label: &str, value: &str, allowed: &[&str]| {
        CliError::new(
            format!("<{label}>: invalid value \"{value}\""),
            Some(&format!("Valid values: {}", allowed.join(", "))),
        )
    };
    let mut index = 0;
    for a in &node.args {
        if a.variadic {
            let label = format!("{}...", a.name);
            let values = &positionals[index.min(positionals.len())..];
            if let Some(allowed) = &a.enum_vals
                && let Some(bad) = values.iter().find(|v| !allowed.contains(&v.as_str()))
            {
                return Err(invalid(&label, bad, allowed));
            }
            args.insert(a.name.into(), Value::from(values.to_vec()));
            if a.required && values.is_empty() {
                return Err(CliError::new(
                    format!("Missing required argument: <{label}>"),
                    None,
                ));
            }
            return Ok(args);
        }
        let value = positionals.get(index);
        match value {
            None if a.required => {
                return Err(CliError::new(
                    format!("Missing required argument: <{}>", a.name),
                    None,
                ));
            }
            Some(value) => {
                if let Some(allowed) = &a.enum_vals
                    && !allowed.contains(&value.as_str())
                {
                    return Err(invalid(a.name, value, allowed));
                }
                args.insert(a.name.into(), Value::from(value.as_str()));
            }
            None => {}
        }
        index += 1;
    }
    if let Some(extra) = positionals.get(index) {
        return Err(CliError::new(format!("Unexpected argument: {extra}"), None));
    }
    Ok(args)
}

/// The runner's `execute` up to the command: help, the version, routing and option values.
/// `root_names` is the TS CLI's list of top-level names and aliases, for suggestions.
pub fn parse<'a>(
    root: &'a Cmd,
    argv: &[String],
    env: &Env,
    root_names: &[&str],
) -> Result<Parsed<'a>, CliError> {
    let args: Vec<&str> = argv.iter().skip(1).map(String::as_str).collect();
    let color = env.stdout_tty && env.get("NO_COLOR").is_none();
    let globals = &root.options;
    let help_for = |path: &[&str], node: &Cmd| {
        if path.is_empty() {
            help::root(crate::NAME, crate::VERSION, root, color)
        } else if node.runnable {
            help::command(crate::NAME, path, node, globals)
        } else {
            help::group(crate::NAME, path, node, globals)
        }
    };
    // shortcut: a bare `organon` on a terminal prints the static help; the TS CLI's interactive
    // browser there is an experiment, not ported.
    if args.is_empty() || args.iter().any(|a| matches!(*a, "--help" | "-h")) {
        let clean: Vec<&str> = args
            .iter()
            .copied()
            .filter(|a| !matches!(*a, "--help" | "-h"))
            .collect();
        let (segments, _) = split_for_routing(&clean, globals);
        let (path, node, _) = route(root, &segments, root_names)?;
        return Ok(Parsed::Print(help_for(&path, node)));
    }
    let (segments, passthrough) = split_for_routing(&args, globals);
    let (path, node, mut rest) = route(root, &segments, root_names)?;
    rest.extend(passthrough);
    if path.is_empty() {
        if args.iter().any(|a| matches!(*a, "--version" | "-v")) {
            return Ok(Parsed::Print(crate::VERSION.to_owned()));
        }
        return Ok(Parsed::Print(help_for(&path, node)));
    }
    if !node.runnable {
        return Ok(Parsed::Print(help_for(&path, node)));
    }
    let all: Vec<&Opt> = globals.iter().chain(&node.options).collect();
    let (options, positionals) = parse_argv(&rest, &all, env)?;
    let args = positional_args(node, &positionals)?;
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
pub(crate) fn js_number_literal(text: &str) -> Option<f64> {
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

/// `suggestSimilar`: the first candidate within 3 edits, the closest first.
fn suggest<'c>(input: &str, candidates: &[&'c str]) -> Option<&'c str> {
    let mut best: Option<(usize, &str)> = None;
    for candidate in candidates {
        let distance = damerau_levenshtein(input, candidate);
        if distance <= 3 && best.is_none_or(|(d, _)| distance < d) {
            best = Some((distance, candidate));
        }
    }
    best.map(|(_, c)| c)
}

/// Optimal string alignment distance over UTF-16 code units, as errors.ts counts it.
fn damerau_levenshtein(a: &str, b: &str) -> usize {
    let (a, b): (Vec<u16>, Vec<u16>) = (a.encode_utf16().collect(), b.encode_utf16().collect());
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut value = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                value = value.min(d[i - 2][j - 2] + cost);
            }
            d[i][j] = value;
        }
    }
    d[a.len()][b.len()]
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
        match parse(root, &argv(args), env, &[]) {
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
        // A boolean takes a following true/false/1/0, and leaves any other word alone.
        let (_, options, args) = run(&["run", "--daemon", "false", "y"], &env).unwrap();
        assert_eq!(
            (options["daemon"].clone(), args),
            (json!(false), json!({ "target": "y" }))
        );
        let (_, options, _) = run(&["run", "--daemon", "1"], &env).unwrap();
        assert_eq!(options["daemon"], json!(true));
        // A global before the command is routed past, not read as the command.
        let (path, options, _) = run(&["--json", "hosts", "list"], &env).unwrap();
        assert_eq!(
            (path, options["json"].clone()),
            (vec!["hosts", "list"], json!(true))
        );
        // After the command, `--json false` as the TS runner reads it: `false` is a routing
        // segment, so it is not the flag's value.
        let (_, options, _) = run(&["hosts", "list", "--json", "false"], &env).unwrap();
        assert_eq!(options["json"], json!(true));
        // A command with no arguments ignores extra words, as the TS runner does.
        assert!(run(&["hosts", "list", "extra"], &env).is_ok());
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
            error(&["run", "--org", "--port=2"]),
            "Option --org requires a value|"
        );
        assert_eq!(
            error(&["run", "--format", "-x"]),
            "Option --format requires a value|Valid values: a, b"
        );
        assert_eq!(error(&["run", "--no-port"]), "Unknown option: --no-port|");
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
                .starts_with("print:Usage: organon hosts <command> [options]\n\nHosts\n")
        );
        assert!(
            run(&["run", "--help"], &env)
                .unwrap_err()
                .starts_with("print:Usage: organon run [target] [options]\n\nRun\n")
        );
        assert_eq!(
            run(&["--json", "-h", "run"], &env).unwrap_err(),
            run(&["run", "--help"], &env).unwrap_err()
        );
        assert!(run(&[], &env).unwrap_err().starts_with("print:organon v"));
        assert_eq!(
            run(&["--json"], &env).unwrap_err(),
            run(&[], &env).unwrap_err()
        );
        // With a command, -v is not the version.
        assert!(run(&["run", "-v"], &env).is_ok());
    }
}
