//! Node's `startOptionId`: the option an agent lists under another spelling of the wanted name.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

static CONTEXT: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\[[^\]]*\]").ok());
static VERSION: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"([0-9])-([0-9]{1,2})(?-u:\b)").ok());

fn words(value: &str) -> Vec<String> {
    let mut value = value.to_lowercase();
    if let (Some(context), Some(version)) = (&*CONTEXT, &*VERSION) {
        value = context.replace_all(&value, "").into_owned();
        value = version.replace_all(&value, "$1.$2").into_owned();
    }
    value
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.'))
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

fn variant(value: &str) -> String {
    let value = value.to_lowercase();
    CONTEXT
        .iter()
        .flat_map(|context| context.find_iter(&value))
        .map(|found| found.as_str())
        .collect()
}

fn vendor_or_date(word: &str) -> bool {
    word == "claude" || word.len() == 8 && word.bytes().all(|b| b.is_ascii_digit())
}

/// `choices` are the options' ids and labels. `None` when no option, or more than one model, fits.
pub(super) fn start_option_id<'a>(choices: &[(&'a str, &str)], wanted: &str) -> Option<&'a str> {
    if let Some((id, _)) = choices.iter().find(|(id, _)| *id == wanted) {
        return Some(id);
    }
    let want = words(wanted);
    let candidates = || {
        choices
            .iter()
            .filter(|(id, _)| variant(id) == variant(wanted))
    };
    let spelled = candidates()
        .filter(|(id, label)| words(id) == want || words(label) == want)
        .map(|(id, _)| *id)
        .min_by_key(|id| id.len());
    if spelled.is_some() || want.is_empty() {
        return spelled;
    }
    let mut family: HashMap<String, &str> = HashMap::new();
    for (id, label) in candidates() {
        let model = words(id);
        let label: HashSet<String> = words(label).into_iter().collect();
        let versioned = label.iter().any(|w| w.bytes().any(|b| b.is_ascii_digit()))
            && label
                .iter()
                .any(|w| w.bytes().any(|b| b.is_ascii_lowercase()));
        let named = want.iter().all(|w| model.contains(w) || label.contains(w))
            || versioned
                && label.iter().all(|w| want.contains(w))
                && want.iter().all(|w| label.contains(w) || vendor_or_date(w));
        if !named {
            continue;
        }
        let known = family.entry(model.join("-")).or_insert(id);
        if id.len() < known.len() {
            *known = id;
        }
    }
    let mut models = family.into_values();
    models.next().filter(|_| models.next().is_none())
}

#[cfg(test)]
mod tests {
    use super::start_option_id;

    /// The cases of `startOption.test.ts`.
    #[test]
    fn finds_the_option_nodes_start_option_finds() {
        let claude = [
            ("default", "Default (recommended)"),
            ("claude-opus-5-5", "Opus 5.5"),
            ("claude-opus-5-5[1m]", "Opus 5.5 (1M context)"),
            ("claude-haiku-4-5", "Haiku 4.5"),
        ];
        let reversed: Vec<_> = claude.iter().rev().copied().collect();
        let both = [&claude[..], &[("claude-opus-5", "Opus 5")]].concat();
        let acp = [
            ("default", "Default (recommended)"),
            ("opus", "Opus 5.5"),
            ("claude-fable-5-1", "Fable 5.1"),
            ("sonnet", "Sonnet 5.5"),
            ("haiku", "Haiku 4.5"),
            ("claude-sonnet-5", "Sonnet 5"),
            ("claude-opus-5", "Opus 5"),
            ("claude-opus-4-8", "Opus 4.8"),
            ("claude-sonnet-4-6", "Sonnet 4.6"),
        ];
        let fable = [&acp[..], &[("fable", "Fable 5.2")]].concat();
        let codex = [
            ("gpt-5.1-codex", "GPT-5.1-Codex"),
            ("gpt-5.1-codex-max", "GPT-5.1-Codex-Max"),
        ];
        let long = [
            ("default", "Default (recommended)"),
            ("opus", "Opus 5.5"),
            ("claude-opus-5-5[1m]", "Opus 5.5 (1M context)"),
        ];
        for (choices, wanted, found) in [
            (&claude[..], "claude-opus-5-5", Some("claude-opus-5-5")),
            (&claude, "haiku", Some("claude-haiku-4-5")),
            (&reversed, "claude-opus-5-5", Some("claude-opus-5-5")),
            (&claude, "Opus 5.5", Some("claude-opus-5-5")),
            (&claude, "opus", Some("claude-opus-5-5")),
            (&both, "opus", None),
            (&claude, "gpt-6-sol", None),
            (&claude, "", None),
            (&acp, "claude-opus-5-5", Some("opus")),
            (&acp, "claude-sonnet-5-5", Some("sonnet")),
            (&acp, "claude-haiku-4-5", Some("haiku")),
            (&fable, "claude-fable-5-2", Some("fable")),
            (&fable, "claude-fable-5-1", Some("claude-fable-5-1")),
            (&acp, "opus", Some("opus")),
            (
                &[("opus", "Opus"), ("claude-opus-5", "Opus 5")],
                "claude-opus-5-5",
                None,
            ),
            (
                &[("claude-opus-4", "Opus 4"), ("opus", "Opus 4.10")],
                "claude-opus-4-10",
                Some("opus"),
            ),
            (&[("claude-opus-5-5[1m]", "Opus")], "claude-opus-5", None),
            (&codex, "gpt-5.1-codex-mini", None),
            (&[("opus", "Opus 4.8")], "claude-opus-4-8-1", None),
            (
                &[("sonnet", "Sonnet 4.5")],
                "claude-sonnet-4-5-20250929",
                Some("sonnet"),
            ),
            (&long, "claude-opus-5-5", Some("opus")),
            (&long, "claude-opus-5-5[1m]", Some("claude-opus-5-5[1m]")),
            (&[("opus", "Opus 5.5")], "claude-opus-5-5[1m]", None),
            (&[("x", "5.5")], "claude-opus-5-5", None),
        ] {
            assert_eq!(start_option_id(choices, wanted), found, "{wanted}");
        }
    }
}
