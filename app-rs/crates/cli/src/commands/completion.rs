//! `organon completion <shell>` (commands/completion) and cli-framework's `completion.ts`: bash and
//! zsh scripts generated from the command tree. Both share one shape: lookup functions keyed by
//! the space-joined command path so far (`""` at the root), and a main function that walks the
//! words before the cursor down the tree, skipping flags and their values.

use crate::output::Outcome;
use crate::parse::Invocation;
use crate::spec::{Arg, Cmd, Kind, Opt};

pub fn spec() -> Cmd {
    Cmd::command(
        "completion",
        "Print a shell completion script; load it with: source <(organon completion zsh)",
    )
    .arg(
        Arg::positional("shell", "Shell to generate the script for")
            .one_of(&["bash", "zsh"])
            .required(),
    )
}

/// `CLI_BIN_ALIASES`: the names installed next to `bin/organon`.
const BIN_ALIASES: [&str; 1] = ["organon"];

pub fn run(invocation: &Invocation<'_>) -> Outcome {
    let root = super::tree();
    let aliases: Vec<&str> = BIN_ALIASES.to_vec();
    Outcome::Raw(if invocation.arg("shell") == Some("zsh") {
        zsh(crate::NAME, &aliases, &root)
    } else {
        bash(crate::NAME, &aliases, &root)
    })
}

struct Flag {
    tokens: Vec<String>,
    description: String,
    takes_value: bool,
    enum_vals: Vec<String>,
}

struct Sub {
    name: String,
    aliases: Vec<String>,
    description: String,
}

struct Positional {
    enum_vals: Vec<String>,
    variadic: bool,
}

struct Spec {
    path: Vec<String>,
    subcommands: Vec<Sub>,
    flags: Vec<Flag>,
    args: Vec<Positional>,
}

/// `SAFE_WORD`: anything else would need quoting in word lists and `case` patterns.
fn safe(word: &str) -> bool {
    !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "@%+=:,./_-".contains(c))
}

fn one_line(text: Option<&str>) -> String {
    text.unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn help_flag() -> Flag {
    Flag {
        tokens: vec!["--help".into(), "-h".into()],
        description: "Show help".into(),
        takes_value: false,
        enum_vals: Vec::new(),
    }
}

fn own_flags(node: &Cmd) -> Vec<Flag> {
    node.options
        .iter()
        .filter(|o| !o.hidden)
        .map(|o| Flag {
            tokens: std::iter::once(o.name)
                .chain(o.aliases.iter().copied())
                .map(Opt::flag)
                .collect(),
            description: one_line(o.description),
            takes_value: o.kind != Kind::Boolean,
            enum_vals: o
                .enum_vals
                .iter()
                .flatten()
                .map(|v| (*v).to_owned())
                .collect(),
        })
        .collect()
}

fn dedupe(flags: Vec<Flag>) -> Vec<Flag> {
    let mut seen = std::collections::HashSet::new();
    flags
        .into_iter()
        .filter_map(|mut flag| {
            flag.tokens
                .retain(|t| !seen.contains(t) && safe(t) && seen.insert(t.clone()));
            (!flag.tokens.is_empty()).then_some(flag)
        })
        .collect()
}

fn collect(root: &Cmd) -> Vec<Spec> {
    fn visit(path: Vec<String>, node: &Cmd, globals: &dyn Fn() -> Vec<Flag>, out: &mut Vec<Spec>) {
        let mut flags = own_flags(node);
        if path.is_empty() {
            flags.push(help_flag());
            flags.push(Flag {
                tokens: vec!["--version".into(), "-v".into()],
                description: "Show version".into(),
                takes_value: false,
                enum_vals: Vec::new(),
            });
        } else {
            flags.extend(globals());
            flags.push(help_flag());
        }
        let children = node.visible_children();
        out.push(Spec {
            path: path.clone(),
            subcommands: children
                .iter()
                .filter(|c| safe(c.name))
                .map(|c| Sub {
                    name: c.name.into(),
                    aliases: c
                        .aliases
                        .iter()
                        .filter(|a| safe(a))
                        .map(|a| (*a).to_owned())
                        .collect(),
                    description: one_line(c.description),
                })
                .collect(),
            flags: dedupe(flags),
            args: node
                .args
                .iter()
                .map(|a| Positional {
                    enum_vals: a
                        .enum_vals
                        .iter()
                        .flatten()
                        .map(|v| (*v).to_owned())
                        .collect(),
                    variadic: a.variadic,
                })
                .collect(),
        });
        for child in children {
            let mut next = path.clone();
            next.push(child.name.into());
            visit(next, child, globals, out);
        }
    }
    let mut out = Vec::new();
    visit(Vec::new(), root, &|| own_flags(root), &mut out);
    out
}

fn safe_values(values: &[String]) -> Vec<String> {
    values.iter().filter(|v| safe(v)).cloned().collect()
}

fn shell_identifier(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Single-quote for sh/zsh.
fn sq(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

struct Arm {
    pattern: String,
    body: Vec<String>,
}

fn case_lines(subject: &str, arms: &[Arm], indent: &str) -> Vec<String> {
    let mut lines = vec![format!("{indent}case \"{subject}\" in")];
    for arm in arms {
        if let [only] = &arm.body[..] {
            lines.push(format!("{indent}\t{}) {only} ;;", arm.pattern));
        } else {
            lines.push(format!("{indent}\t{})", arm.pattern));
            lines.extend(arm.body.iter().map(|l| format!("{indent}\t\t{l}")));
            lines.push(format!("{indent}\t\t;;"));
        }
    }
    lines.push(format!("{indent}esac"));
    lines
}

fn function(name: &str, body: Vec<String>) -> Vec<String> {
    let mut lines = vec![format!("{name}() {{")];
    lines.extend(body.into_iter().map(|l| format!("\t{l}")));
    lines.push("}".into());
    lines.push(String::new());
    lines
}

fn path_pattern(spec: &Spec) -> String {
    sq(&spec.path.join(" "))
}

fn nested(specs: &[Spec], inner: impl Fn(&Spec) -> Vec<Arm>) -> Vec<Arm> {
    specs
        .iter()
        .filter_map(|spec| {
            let arms = inner(spec);
            (!arms.is_empty()).then(|| Arm {
                pattern: path_pattern(spec),
                body: case_lines("$2", &arms, ""),
            })
        })
        .collect()
}

fn resolve_arms(specs: &[Spec]) -> Vec<Arm> {
    nested(specs, |spec| {
        spec.subcommands
            .iter()
            .map(|sub| Arm {
                pattern: std::iter::once(&sub.name)
                    .chain(&sub.aliases)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("|"),
                body: vec![format!("echo {}", sq(&sub.name))],
            })
            .collect()
    })
}

type Render<'a> = &'a dyn Fn(&[String]) -> String;

fn flag_value_arms(spec: &Spec, render: Render<'_>) -> Vec<Arm> {
    spec.flags
        .iter()
        .filter_map(|flag| {
            let values = safe_values(&flag.enum_vals);
            (!values.is_empty()).then(|| Arm {
                pattern: flag.tokens.join("|"),
                body: vec![render(&values)],
            })
        })
        .collect()
}

fn arg_value_arms(spec: &Spec, render: Render<'_>) -> Vec<Arm> {
    spec.args
        .iter()
        .enumerate()
        .filter_map(|(i, arg)| {
            let values = safe_values(&arg.enum_vals);
            // A variadic positional is always last, so it owns every later slot.
            (!values.is_empty()).then(|| Arm {
                pattern: if arg.variadic {
                    "*".into()
                } else {
                    i.to_string()
                },
                body: vec![render(&values)],
            })
        })
        .collect()
}

fn tokens(spec: &Spec, value: bool) -> Vec<String> {
    spec.flags
        .iter()
        .filter(|f| f.takes_value == value)
        .flat_map(|f| f.tokens.clone())
        .collect()
}

fn token_arms(specs: &[Spec], value: bool, render: Render<'_>) -> Vec<Arm> {
    specs
        .iter()
        .filter(|spec| !tokens(spec, value).is_empty())
        .map(|spec| Arm {
            pattern: path_pattern(spec),
            body: vec![render(&tokens(spec, value))],
        })
        .collect()
}

/// The shared walk over the words before the cursor.
fn walk_lines(f: &str, first_word: usize, cursor: &str) -> Vec<String> {
    [
        format!("for ((i = {first_word}; i < {cursor}; i++)); do"),
        "\tword=\"${words[i]}\"".into(),
        "\tif [[ $dashdash -eq 1 ]]; then npos=$((npos + 1)); continue; fi".into(),
        "\tcase \"$word\" in".into(),
        "\t\t--) dashdash=1; descending=0; continue ;;".into(),
        "\t\t--*=*) continue ;;".into(),
        "\t\t-*)".into(),
        format!("\t\t\tif {f}__takes_value \"$cmdpath\" \"$word\"; then"),
        "\t\t\t\tif [[ \"${words[i + 1]}\" == \"=\" ]]; then i=$((i + 2)); else i=$((i + 1)); fi".into(),
        format!("\t\t\telif {f}__is_bool \"$cmdpath\" \"$word\" && (( i + 1 < {cursor} )); then"),
        "\t\t\t\tif [[ \"${words[i + 1]}\" == \"=\" ]]; then".into(),
        "\t\t\t\t\ti=$((i + 2))".into(),
        "\t\t\t\telse".into(),
        "\t\t\t\t\tcase \"${words[i + 1]}\" in [Tt][Rr][Uu][Ee]|[Ff][Aa][Ll][Ss][Ee]|1|0) i=$((i + 1)) ;; esac".into(),
        "\t\t\t\tfi".into(),
        "\t\t\tfi".into(),
        "\t\t\tcontinue".into(),
        "\t\t\t;;".into(),
        "\tesac".into(),
        "\tif [[ $descending -eq 1 ]]; then".into(),
        format!("\t\tresolved=\"$({f}__resolve \"$cmdpath\" \"$word\")\""),
        "\t\tif [[ -n \"$resolved\" ]]; then".into(),
        "\t\t\tcmdpath=\"${cmdpath:+$cmdpath }$resolved\"".into(),
        "\t\t\tcontinue".into(),
        "\t\tfi".into(),
        "\t\tdescending=0".into(),
        "\tfi".into(),
        "\tnpos=$((npos + 1))".into(),
        "done".into(),
    ]
    .into()
}

fn prev_takes_value(f: &str) -> String {
    format!(
        "if [[ \"$prev\" == -* && \"$prev\" != --*=* && \"$prev\" != -- ]] && {f}__takes_value \"$cmdpath\" \"$prev\"; then"
    )
}

fn lines(items: &[&str]) -> Vec<String> {
    items.iter().map(|l| (*l).to_owned()).collect()
}

/// `generateBashCompletion`.
pub fn bash(name: &str, bin_aliases: &[&str], root: &Cmd) -> String {
    let specs = collect(root);
    let names = std::iter::once(name)
        .chain(bin_aliases.iter().copied())
        .collect::<Vec<_>>()
        .join(" ");
    let f = format!("_{}", shell_identifier(name));
    let echo = |words: &[String]| format!("echo {}", sq(&words.join(" ")));
    let mut out = vec![
        format!("# {name} bash completion, generated by `{name} completion bash`."),
        format!("# Load with: source <({name} completion bash)"),
        String::new(),
    ];
    let subcommands: Vec<Arm> = specs
        .iter()
        .filter(|s| !s.subcommands.is_empty())
        .map(|s| Arm {
            pattern: path_pattern(s),
            body: vec![echo(
                &s.subcommands
                    .iter()
                    .map(|sub| sub.name.clone())
                    .collect::<Vec<_>>(),
            )],
        })
        .collect();
    out.extend(function(
        &format!("{f}__subcommands"),
        case_lines("$1", &subcommands, ""),
    ));
    out.extend(function(
        &format!("{f}__resolve"),
        case_lines("$1", &resolve_arms(&specs), ""),
    ));
    let flags: Vec<Arm> = specs
        .iter()
        .map(|s| Arm {
            pattern: path_pattern(s),
            body: vec![echo(
                &s.flags
                    .iter()
                    .flat_map(|fl| fl.tokens.clone())
                    .collect::<Vec<_>>(),
            )],
        })
        .collect();
    out.extend(function(
        &format!("{f}__flags"),
        case_lines("$1", &flags, ""),
    ));
    out.extend(function(
        &format!("{f}__value_flags"),
        case_lines("$1", &token_arms(&specs, true, &echo), ""),
    ));
    out.extend(function(
        &format!("{f}__bool_flags"),
        case_lines("$1", &token_arms(&specs, false, &echo), ""),
    ));
    out.extend(function(
        &format!("{f}__flag_values"),
        case_lines("$1", &nested(&specs, |s| flag_value_arms(s, &echo)), ""),
    ));
    out.extend(function(
        &format!("{f}__arg_values"),
        case_lines("$1", &nested(&specs, |s| arg_value_arms(s, &echo)), ""),
    ));
    for (member, list) in [("takes_value", "value_flags"), ("is_bool", "bool_flags")] {
        out.extend(function(
            &format!("{f}__{member}"),
            vec![
                "local f".into(),
                format!("for f in $({f}__{list} \"$1\"); do"),
                "\t[[ \"$f\" == \"$2\" ]] && return 0".into(),
                "done".into(),
                "return 1".into(),
            ],
        ));
    }
    let mut body = lines(&[
        "local cur prev word flag eqprefix candidates cmdpath='' npos=0 descending=1 dashdash=0 resolved i",
        "local -a words=(\"${COMP_WORDS[@]}\")",
        "COMPREPLY=()",
        "cur=\"${COMP_WORDS[COMP_CWORD]}\"",
    ]);
    body.extend(walk_lines(&f, 1, "COMP_CWORD"));
    body.extend([
        "prev=''".into(),
        "if [[ $COMP_CWORD -gt 0 ]]; then prev=\"${COMP_WORDS[COMP_CWORD - 1]}\"; fi".into(),
        "# After --, every word is positional.".into(),
        "if [[ $dashdash -eq 1 ]]; then".into(),
        format!("\tcandidates=\"$({f}__arg_values \"$cmdpath\" \"$npos\")\""),
        "\tif [[ -z \"$candidates\" ]]; then".into(),
        "\t\ttype compopt >/dev/null 2>&1 && compopt -o default 2>/dev/null".into(),
        "\t\treturn 0".into(),
        "\tfi".into(),
        "\tCOMPREPLY=($(compgen -W \"$candidates\" -- \"$cur\"))".into(),
        "\treturn 0".into(),
        "fi".into(),
        "if [[ \"$cur\" == --*=* ]]; then".into(),
        "\tflag=\"${cur%%=*}\"".into(),
        "\t# bash 3 hands over the unsplit word while readline still replaces only".into(),
        "\t# the part after \"=\" when \"=\" is a word break; newer bash with \"=\" removed".into(),
        "\t# from COMP_WORDBREAKS replaces the whole word.".into(),
        "\teqprefix=\"$flag=\"".into(),
        "\t[[ \"$COMP_WORDBREAKS\" == *=* ]] && eqprefix=''".into(),
        format!("\tif {f}__is_bool \"$cmdpath\" \"$flag\"; then"),
        "\t\tCOMPREPLY=($(compgen -W 'false true' -P \"$eqprefix\" -- \"${cur#*=}\"))".into(),
        format!("\telif {f}__takes_value \"$cmdpath\" \"$flag\"; then"),
        format!("\t\tcandidates=\"$({f}__flag_values \"$cmdpath\" \"$flag\")\""),
        "\t\tif [[ -n \"$candidates\" ]]; then".into(),
        "\t\t\tCOMPREPLY=($(compgen -W \"$candidates\" -P \"$eqprefix\" -- \"${cur#*=}\"))".into(),
        "\t\telif [[ -n \"$eqprefix\" ]]; then".into(),
        "\t\t\tCOMPREPLY=($(compgen -f -P \"$eqprefix\" -- \"${cur#*=}\"))".into(),
        "\t\tfi".into(),
        "\t\t# Otherwise readline's own filename completion of the text after".into(),
        "\t\t# \"=\" takes over (see the registration below).".into(),
        "\tfi".into(),
        "\treturn 0".into(),
        "fi".into(),
        "# Readline splits --flag=value at \"=\" (COMP_WORDBREAKS), so the flag sits".into(),
        "# one or two words back.".into(),
        "if [[ \"$cur\" == \"=\" && \"$prev\" == --* ]]; then".into(),
        "\tflag=\"$prev\"".into(),
        "elif [[ \"$prev\" == \"=\" && $COMP_CWORD -ge 2 && \"${COMP_WORDS[COMP_CWORD - 2]}\" == --* ]]; then".into(),
        "\tflag=\"${COMP_WORDS[COMP_CWORD - 2]}\"".into(),
        "else".into(),
        "\tflag=''".into(),
        "fi".into(),
        "if [[ -n \"$flag\" ]]; then".into(),
        "\t[[ \"$cur\" == \"=\" ]] && cur=''".into(),
        format!("\tif {f}__is_bool \"$cmdpath\" \"$flag\"; then"),
        "\t\tCOMPREPLY=($(compgen -W 'false true' -- \"$cur\"))".into(),
        format!("\telif {f}__takes_value \"$cmdpath\" \"$flag\"; then"),
        format!("\t\tcandidates=\"$({f}__flag_values \"$cmdpath\" \"$flag\")\""),
        "\t\tif [[ -z \"$candidates\" ]]; then".into(),
        "\t\t\ttype compopt >/dev/null 2>&1 && compopt -o default 2>/dev/null".into(),
        "\t\t\treturn 0".into(),
        "\t\tfi".into(),
        "\t\tCOMPREPLY=($(compgen -W \"$candidates\" -- \"$cur\"))".into(),
        "\tfi".into(),
        "\treturn 0".into(),
        "fi".into(),
        prev_takes_value(&f),
        format!("\tcandidates=\"$({f}__flag_values \"$cmdpath\" \"$prev\")\""),
        "\tif [[ -z \"$candidates\" ]]; then".into(),
        "\t\t# Free-form value: let readline offer filenames.".into(),
        "\t\ttype compopt >/dev/null 2>&1 && compopt -o default 2>/dev/null".into(),
        "\t\treturn 0".into(),
        "\tfi".into(),
        "elif [[ \"$cur\" == -* ]]; then".into(),
        format!("\tcandidates=\"$({f}__flags \"$cmdpath\")\""),
        "else".into(),
        format!("\tcandidates=\"$({f}__subcommands \"$cmdpath\")\""),
        "\tif [[ -z \"$candidates\" ]]; then".into(),
        format!("\t\tcandidates=\"$({f}__arg_values \"$cmdpath\" \"$npos\")\""),
        "\tfi".into(),
        "fi".into(),
        "COMPREPLY=($(compgen -W \"$candidates\" -- \"$cur\"))".into(),
    ]);
    out.extend(function(&f, body));
    out.extend([
        "# Without compopt (bash 3), -o default lets readline complete filenames,".into(),
        "# with its own quoting and trailing slashes, whenever nothing was offered.".into(),
        "if type compopt >/dev/null 2>&1; then".into(),
        format!("\tcomplete -F {f} {names}"),
        "else".into(),
        format!("\tcomplete -o default -F {f} {names}"),
        "fi".into(),
        String::new(),
    ]);
    out.join("\n")
}

/// `_describe` splits each entry on its first unescaped colon.
fn entry(word: &str, description: &str) -> String {
    let word = word.replace(':', "\\:");
    if description.is_empty() {
        sq(&word)
    } else {
        sq(&format!("{word}:{}", description.replace(':', "\\:")))
    }
}

fn reply(entries: &[String]) -> String {
    format!("reply=({})", entries.join(" "))
}

/// `generateZshCompletion`.
pub fn zsh(name: &str, bin_aliases: &[&str], root: &Cmd) -> String {
    let specs = collect(root);
    let names = std::iter::once(name)
        .chain(bin_aliases.iter().copied())
        .collect::<Vec<_>>()
        .join(" ");
    let f = format!("_{}", shell_identifier(name));
    let plain = |values: &[String]| reply(&values.iter().map(|v| entry(v, "")).collect::<Vec<_>>());
    let reply_function = |name: String, arms: &[Arm]| {
        let mut body = vec!["reply=()".to_owned()];
        body.extend(case_lines("$1", arms, ""));
        function(&name, body)
    };
    let mut out = vec![
        format!("#compdef {names}"),
        format!("# {name} zsh completion, generated by `{name} completion zsh`."),
        format!("# Load with: source <({name} completion zsh)"),
        format!("# Or install it on your fpath as _{name} and run compinit."),
        String::new(),
    ];
    let subcommands: Vec<Arm> = specs
        .iter()
        .filter(|s| !s.subcommands.is_empty())
        .map(|s| Arm {
            pattern: path_pattern(s),
            body: vec![reply(
                &s.subcommands
                    .iter()
                    .map(|sub| entry(&sub.name, &sub.description))
                    .collect::<Vec<_>>(),
            )],
        })
        .collect();
    out.extend(reply_function(format!("{f}__subcommands"), &subcommands));
    out.extend(function(
        &format!("{f}__resolve"),
        case_lines("$1", &resolve_arms(&specs), ""),
    ));
    let flags: Vec<Arm> = specs
        .iter()
        .map(|s| Arm {
            pattern: path_pattern(s),
            body: vec![reply(
                &s.flags
                    .iter()
                    .flat_map(|fl| fl.tokens.iter().map(|t| entry(t, &fl.description)))
                    .collect::<Vec<_>>(),
            )],
        })
        .collect();
    out.extend(reply_function(format!("{f}__flags"), &flags));
    out.extend(reply_function(
        format!("{f}__value_flags"),
        &token_arms(&specs, true, &plain),
    ));
    out.extend(reply_function(
        format!("{f}__bool_flags"),
        &token_arms(&specs, false, &plain),
    ));
    out.extend(reply_function(
        format!("{f}__flag_values"),
        &nested(&specs, |s| flag_value_arms(s, &plain)),
    ));
    out.extend(reply_function(
        format!("{f}__arg_values"),
        &nested(&specs, |s| arg_value_arms(s, &plain)),
    ));
    for (member, list) in [("takes_value", "value_flags"), ("is_bool", "bool_flags")] {
        out.extend(function(
            &format!("{f}__{member}"),
            vec![
                format!("{f}__{list} \"$1\""),
                "(( ${reply[(Ie)$2]} ))".into(),
            ],
        ));
    }
    let mut body = lines(&[
        "local cur prev word flag cmdpath='' npos=0 descending=1 dashdash=0 resolved i",
        "local -a reply",
        "cur=\"${words[CURRENT]}\"",
    ]);
    body.extend(walk_lines(&f, 2, "CURRENT"));
    body.extend([
        "prev=''".into(),
        "(( CURRENT > 1 )) && prev=\"${words[CURRENT - 1]}\"".into(),
        "# After --, every word is positional.".into(),
        "if (( dashdash )); then".into(),
        format!("\t{f}__arg_values \"$cmdpath\" \"$npos\""),
        "\tif (( ${#reply} )); then _describe -t values 'value' reply; else _files; fi".into(),
        "\treturn".into(),
        "fi".into(),
        "if [[ \"$cur\" == --*=* ]]; then".into(),
        "\tflag=\"${cur%%=*}\"".into(),
        "\tcompset -P '*='".into(),
        format!("\tif {f}__is_bool \"$cmdpath\" \"$flag\"; then"),
        "\t\treply=('false' 'true')".into(),
        "\t\t_describe -t values 'value' reply".into(),
        format!("\telif {f}__takes_value \"$cmdpath\" \"$flag\"; then"),
        format!("\t\t{f}__flag_values \"$cmdpath\" \"$flag\""),
        "\t\tif (( ${#reply} )); then _describe -t values 'value' reply; else _files; fi".into(),
        "\tfi".into(),
        "\treturn".into(),
        "fi".into(),
        prev_takes_value(&f),
        format!("\t{f}__flag_values \"$cmdpath\" \"$prev\""),
        "\tif (( ${#reply} )); then".into(),
        "\t\t_describe -t values 'value' reply".into(),
        "\telse".into(),
        "\t\t_files".into(),
        "\tfi".into(),
        "elif [[ \"$cur\" == -* ]]; then".into(),
        format!("\t{f}__flags \"$cmdpath\""),
        "\t_describe -t options 'option' reply".into(),
        "else".into(),
        format!("\t{f}__subcommands \"$cmdpath\""),
        "\tif (( ${#reply} )); then".into(),
        "\t\t_describe -t commands 'command' reply".into(),
        "\telse".into(),
        format!("\t\t{f}__arg_values \"$cmdpath\" \"$npos\""),
        "\t\t(( ${#reply} )) && _describe -t values 'value' reply".into(),
        "\tfi".into(),
        "fi".into(),
    ]);
    out.extend(function(&f, body));
    out.extend([
        "if (( ! $+functions[compdef] )); then".into(),
        "\tautoload -Uz compinit && compinit".into(),
        "fi".into(),
        format!("compdef {f} {names}"),
        String::new(),
        format!("# Autoloaded from $fpath, this file is the {f} function body itself, so"),
        "# run it; when sourced, only define it.".into(),
        format!("if [[ \"${{funcstack[1]}}\" == \"{f}\" ]]; then"),
        format!("\t{f} \"$@\""),
        "fi".into(),
        String::new(),
    ]);
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::Opt;

    /// The tree `tests/fixtures/completion-mini.*` was generated from with cli-framework's
    /// `completion.ts` (see the fixture README line in the test below).
    fn mini() -> Cmd {
        let mut root = Cmd::command("", "");
        root.description = None;
        root.runnable = false;
        root.options = vec![
            Opt::boolean("json").desc("Output as JSON"),
            Opt::string("api-key").desc("Use an API key"),
        ];
        let mut secret = Opt::string("secret");
        secret.hidden = true;
        let read = Cmd::command("read", "Read a terminal's output: the screen")
            .opt(
                Opt::string("workspace")
                    .alias("w")
                    .desc("Workspace  id\n or name"),
            )
            .opt(Opt::string("format").one_of(&["a", "b"]).desc("Format"))
            .opt(Opt::boolean("follow"))
            .opt(secret);
        let mut hidden = Cmd::command("hiddencmd", "Hidden");
        hidden.hidden = true;
        root.children = vec![
            Cmd::group(
                "terminals",
                "Manage terminals",
                vec![read, Cmd::command("list", "List terminals")],
            )
            .alias("term"),
            Cmd::command("completion", "Print it")
                .arg(crate::spec::Arg::positional("shell", "").one_of(&["bash", "zsh"])),
            Cmd::command("many", "Many args")
                .arg(crate::spec::Arg::positional("a", ""))
                .arg(
                    crate::spec::Arg::positional("rest", "")
                        .one_of(&["x", "y z"])
                        .variadic(),
                ),
            Cmd::command("bad name", "Dropped"),
            hidden,
            Cmd::group("empty", "Empty group", Vec::new()),
        ];
        root
    }

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(name),
        )
        .unwrap()
    }

    #[test]
    fn scripts_are_what_cli_framework_generates() {
        assert_eq!(
            bash("organon", &["organon"], &mini()),
            fixture("completion-mini.bash")
        );
        assert_eq!(
            zsh("organon", &["organon"], &mini()),
            fixture("completion-mini.zsh")
        );
    }
}
