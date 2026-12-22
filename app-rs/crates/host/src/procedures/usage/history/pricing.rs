//! `pricing.ts` and `model-provider.ts` (trpc/router/usage/history): API list rates per million
//! tokens, matched on the longest prefix of the lowercased model id, and the cost arithmetic in
//! the original's operation order so the f64 results are the same bits.

/// `PRICING_TABLE_UPDATED`.
pub(super) const PRICING_TABLE_UPDATED: &str = "2026-11-17";

const CACHE_READ_MULTIPLIER: f64 = 0.1;
const CACHE_WRITE_5M_MULTIPLIER: f64 = 1.25;
const CACHE_WRITE_1H_MULTIPLIER: f64 = 2.0;
const DEFAULT_LONG_CONTEXT_THRESHOLD: f64 = 200_000.0;

/// `ModelRate`.
#[derive(Debug, PartialEq)]
pub(super) struct Rate {
    pub input_per_m: f64,
    pub output_per_m: f64,
    pub cache_read_per_m: Option<f64>,
    pub long_context: Option<&'static Rate>,
    pub long_context_threshold: Option<f64>,
}

const fn rate(input_per_m: f64, output_per_m: f64) -> Rate {
    Rate {
        input_per_m,
        output_per_m,
        cache_read_per_m: None,
        long_context: None,
        long_context_threshold: None,
    }
}

const fn cached(input_per_m: f64, output_per_m: f64, cache_read_per_m: f64) -> Rate {
    Rate {
        cache_read_per_m: Some(cache_read_per_m),
        ..rate(input_per_m, output_per_m)
    }
}

type Table = &'static [(&'static str, Rate)];

/// The tables in the original's key order: a tie never decides a match, but the order picks the
/// cheapest fallback.
const CLAUDE_RATES: Table = &[
    ("claude-fable-5-2", cached(8.0, 40.0, 0.2)),
    ("claude-mythos-5-2", cached(8.0, 40.0, 0.2)),
    ("claude-fable-5-1", cached(10.0, 50.0, 0.25)),
    ("claude-mythos-5-1", cached(10.0, 50.0, 0.25)),
    ("claude-fable-5", rate(10.0, 50.0)),
    ("claude-mythos", rate(10.0, 50.0)),
    ("claude-opus-5-5", cached(4.0, 20.0, 0.2)),
    ("claude-opus-5", rate(5.0, 25.0)),
    ("claude-opus-4-8", rate(5.0, 25.0)),
    ("claude-opus-4-7", rate(5.0, 25.0)),
    ("claude-opus-4-6", rate(5.0, 25.0)),
    ("claude-opus-4-5", rate(5.0, 25.0)),
    ("claude-opus-4", rate(15.0, 75.0)),
    ("claude-sonnet-5", rate(2.0, 10.0)),
    ("claude-sonnet-4", rate(3.0, 15.0)),
    ("claude-haiku-4-5", rate(1.0, 5.0)),
    ("claude-3-5-haiku", rate(0.8, 4.0)),
];

const ASTRA_LONG: Rate = cached(16.0, 60.0, 0.8);
const SOL_LONG: Rate = cached(4.0, 15.0, 0.2);

const fn long(base: Rate, long_context: &'static Rate) -> Rate {
    Rate {
        long_context: Some(long_context),
        long_context_threshold: Some(272_000.0),
        ..base
    }
}

const CODEX_RATES: Table = &[
    ("gpt-6.2-astra", long(cached(8.0, 40.0, 0.4), &ASTRA_LONG)),
    ("gpt-6.2-sol", long(cached(2.0, 10.0, 0.1), &SOL_LONG)),
    ("gpt-6.1-sol", long(cached(2.0, 10.0, 0.1), &SOL_LONG)),
    ("gpt-6.1-terra", cached(1.0, 5.0, 0.05)),
    ("gpt-6-astra", rate(10.0, 50.0)),
    ("gpt-6-sol", rate(2.0, 10.0)),
    ("gpt-6-luna", rate(0.1, 0.5)),
    ("gpt-5.6-sol", rate(4.0, 20.0)),
    ("gpt-5.6-terra", rate(2.0, 12.0)),
    ("gpt-5.6-luna", rate(0.2, 1.2)),
    ("gpt-5.6", rate(4.0, 20.0)),
    ("gpt-5.3-codex", rate(1.75, 14.0)),
    ("gpt-5.3", rate(1.75, 14.0)),
    ("gpt-5-codex", rate(1.25, 10.0)),
    ("gpt-5", rate(1.25, 10.0)),
    ("gpt-4.1", rate(2.0, 8.0)),
    ("gpt-4o", rate(2.5, 10.0)),
];

const GROK_RATES: Table = &[
    ("grok-4.6", rate(2.0, 6.0)),
    ("grok-4.5", rate(2.0, 6.0)),
    ("grok-4-fast", rate(0.2, 0.5)),
    ("grok-4", rate(3.0, 15.0)),
    ("grok-code", rate(0.2, 1.5)),
    ("grok-3-mini", rate(0.3, 0.5)),
    ("grok-3", rate(3.0, 15.0)),
];

const GEMINI_31_PRO_LONG: Rate = rate(4.0, 18.0);
const GEMINI_25_PRO_LONG: Rate = rate(2.5, 15.0);

const GEMINI_RATES: Table = &[
    (
        "gemini-3.1-pro",
        Rate {
            long_context: Some(&GEMINI_31_PRO_LONG),
            ..rate(2.0, 12.0)
        },
    ),
    ("gemini-3-flash", rate(0.5, 3.0)),
    (
        "gemini-2.5-pro",
        Rate {
            long_context: Some(&GEMINI_25_PRO_LONG),
            ..rate(1.25, 10.0)
        },
    ),
    ("gemini-2.5-flash", rate(0.3, 2.5)),
];

const CURSOR_RATES: Table = &[("composer", rate(1.25, 10.0))];

const MUSE_RATES: Table = &[
    ("muse-spark-1.3-contributor", cached(0.1, 0.2, 0.002)),
    ("muse-spark-1.2-contributor", cached(0.1, 0.2, 0.002)),
    ("muse-spark", cached(1.25, 4.25, 0.15)),
];

/// `RATES_BY_AGENT`, a spread table as the tables it spreads, in order.
fn tables(agent: &str) -> Option<&'static [Table]> {
    const MULTI: &[Table] = &[CLAUDE_RATES, CODEX_RATES, GROK_RATES];
    Some(match agent {
        "claude" => &[CLAUDE_RATES],
        "codex" => &[CODEX_RATES],
        "grok" => &[GROK_RATES],
        "agy" => &[CLAUDE_RATES, CODEX_RATES, GEMINI_RATES],
        "cursor" => &[CURSOR_RATES],
        "muse" => &[MUSE_RATES],
        "opencode" | "copilot" | "pi" | "omp" | "fx" | "devin" | "hermes" => MULTI,
        _ => return None,
    })
}

fn entries(agent: &str) -> impl Iterator<Item = &'static (&'static str, Rate)> {
    tables(agent)
        .unwrap_or_default()
        .iter()
        .flat_map(|t| t.iter())
}

/// `cheapestRate`: the first rate with the lowest input plus output price.
fn cheapest_rate(agent: &str) -> Option<&'static Rate> {
    let mut cheapest: Option<&'static Rate> = None;
    for (_, rate) in entries(agent) {
        if cheapest
            .is_none_or(|c| rate.input_per_m + rate.output_per_m < c.input_per_m + c.output_per_m)
        {
            cheapest = Some(rate);
        }
    }
    cheapest
}

/// `MatchedRate`.
#[derive(Debug, PartialEq)]
pub(super) struct Matched {
    pub rate: &'static Rate,
    pub approximate: bool,
}

/// `matchModelRate(agent, model, promptTokens)`; `None` for an agent with no table, which the
/// original never passes.
pub(super) fn match_model_rate(agent: &str, model: &str, prompt_tokens: f64) -> Option<Matched> {
    tables(agent)?;
    let normalized = model.to_lowercase();
    let mut candidates = vec![normalized.as_str()];
    if let Some(slash) = normalized.rfind('/')
        && slash < normalized.len() - 1
    {
        candidates.push(&normalized[slash + 1..]);
    }
    let mut best: Option<&'static (&'static str, Rate)> = None;
    for candidate in candidates {
        for entry in entries(agent) {
            if candidate.starts_with(entry.0) && best.is_none_or(|b| entry.0.len() > b.0.len()) {
                best = Some(entry);
            }
        }
    }
    if let Some((_, rate)) = best {
        let threshold = rate
            .long_context_threshold
            .unwrap_or(DEFAULT_LONG_CONTEXT_THRESHOLD);
        let rate = match rate.long_context {
            Some(long) if prompt_tokens > threshold => long,
            _ => rate,
        };
        return Some(Matched {
            rate,
            approximate: false,
        });
    }
    Some(Matched {
        rate: cheapest_rate(agent)?,
        approximate: true,
    })
}

/// `TokenCounts`.
pub(super) struct Tokens {
    pub uncached_input: f64,
    pub cached_input: f64,
    pub cache_write_5m: f64,
    pub cache_write_1h: f64,
    pub output: f64,
}

fn cache_read_per_m(rate: &Rate) -> f64 {
    rate.cache_read_per_m
        .unwrap_or(rate.input_per_m * CACHE_READ_MULTIPLIER)
}

/// `costUsd`.
pub(super) fn cost_usd(rate: &Rate, t: &Tokens) -> f64 {
    (t.uncached_input / 1e6) * rate.input_per_m
        + (t.output / 1e6) * rate.output_per_m
        + (t.cached_input / 1e6) * cache_read_per_m(rate)
        + (t.cache_write_5m / 1e6) * rate.input_per_m * CACHE_WRITE_5M_MULTIPLIER
        + (t.cache_write_1h / 1e6) * rate.input_per_m * CACHE_WRITE_1H_MULTIPLIER
}

/// `cacheWriteUsd`.
pub(super) fn cache_write_usd(rate: &Rate, t: &Tokens) -> f64 {
    (t.cache_write_5m / 1e6) * rate.input_per_m * CACHE_WRITE_5M_MULTIPLIER
        + (t.cache_write_1h / 1e6) * rate.input_per_m * CACHE_WRITE_1H_MULTIPLIER
}

/// `cacheSavingsUsd`.
pub(super) fn cache_savings_usd(rate: &Rate, t: &Tokens) -> f64 {
    (t.cached_input / 1e6) * (rate.input_per_m - cache_read_per_m(rate))
}

/// `inferModelProvider` (model-provider.ts).
pub(super) fn infer_model_provider(agent: &str, model: &str) -> &'static str {
    let direct = match agent {
        "claude" => Some("anthropic"),
        "codex" => Some("openai"),
        "grok" => Some("xai"),
        "cursor" => Some("cursor"),
        "copilot" => Some("github"),
        "muse" => Some("meta"),
        _ => None,
    };
    if let Some(direct) = direct {
        return direct;
    }
    let m = model.to_lowercase();
    if m.contains("claude") || m.starts_with("anthropic/") {
        "anthropic"
    } else if m.contains("gpt") || m.contains("codex") || m.starts_with("openai/") {
        "openai"
    } else if m.contains("gemini") || m.starts_with("google/") {
        "google"
    } else if m.contains("grok") || m.starts_with("xai/") {
        "xai"
    } else if m.starts_with("swe-") {
        "cognition"
    } else {
        "other"
    }
}
