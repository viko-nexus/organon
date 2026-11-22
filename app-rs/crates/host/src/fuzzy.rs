//! VS Code's fuzzy file scorer, as `packages/workspace-fs/src/fuzzy-scorer.ts` has it.
//!
//! Kept exact against the TypeScript: strings are measured and indexed in UTF-16 code units
//! (`length`, `charCodeAt`, match positions), lowercasing is `toLowerCase`, and the last
//! tie-break is `localeCompare`. Copyright (c) Microsoft Corporation, MIT licensed.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::ops::Deref;

use crate::js::locale_compare;

const SLASH: u16 = b'/' as u16;
const BACKSLASH: u16 = b'\\' as u16;

const NO_MATCH: i64 = 0;
const PATH_IDENTITY_SCORE: i64 = 1 << 18;
const LABEL_PREFIX_SCORE_THRESHOLD: i64 = 1 << 17;
const LABEL_SCORE_THRESHOLD: i64 = 1 << 16;

static NO_ITEM_SCORE: ItemScore = ItemScore {
    score: 0,
    label_match: None,
    description_match: None,
};

/// A `[start, end)` range in UTF-16 code units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    pub start: usize,
    pub end: usize,
}

/// `IItemScore`. `None` is the TypeScript `undefined`; it ranks the same as an empty list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemScore {
    pub score: i64,
    pub label_match: Option<Vec<Match>>,
    pub description_match: Option<Vec<Match>>,
}

/// What `IItemAccessor` gives for one item. For a search index entry (`searchEntryAccessor`
/// in search.ts): the file name, its parent directory (`None` at the root) and its relative
/// path. An empty string counts as missing, as it is falsy in TypeScript.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Item {
    pub label: String,
    pub description: Option<String>,
    pub path: String,
}

impl Item {
    fn description(&self) -> Option<&str> {
        self.description.as_deref().filter(|d| !d.is_empty())
    }

    fn path(&self) -> Option<&str> {
        Some(self.path.as_str()).filter(|p| !p.is_empty())
    }
}

/// `IPreparedQueryPiece`.
#[derive(Clone, Debug)]
pub struct PreparedQueryPiece {
    pub original: String,
    pub original_lowercase: String,
    pub path_normalized: String,
    pub normalized: String,
    pub normalized_lowercase: String,
    pub expect_contiguous_match: bool,
    normalized16: Vec<u16>,
    normalized_lowercase16: Vec<u16>,
}

/// `IPreparedQuery`: the whole query, plus its space-separated pieces when there are several.
#[derive(Clone, Debug)]
pub struct PreparedQuery {
    pub query: PreparedQueryPiece,
    pub values: Option<Vec<PreparedQueryPiece>>,
    pub contains_path_separator: bool,
}

impl Deref for PreparedQuery {
    type Target = PreparedQueryPiece;

    fn deref(&self) -> &PreparedQueryPiece {
        &self.query
    }
}

fn utf16(value: &str) -> Vec<u16> {
    value.encode_utf16().collect()
}

fn len16(value: &str) -> usize {
    value.encode_utf16().count()
}

/// `String#toLowerCase`: Unicode lowercasing with the Final_Sigma rule, no locale.
fn lower(value: &str) -> String {
    value.to_lowercase()
}

/// A length or offset as a JavaScript number would hold it.
fn int(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

fn non_empty(matches: &Option<Vec<Match>>) -> Option<&[Match]> {
    matches.as_deref().filter(|m| !m.is_empty())
}

// ---------------------------------------------------------------------------
// Fuzzy scorer
// ---------------------------------------------------------------------------

/// `scoreFuzzy`: the score of `query` in `target` and the UTF-16 offsets it matched.
pub fn score_fuzzy(
    target: &str,
    query: &str,
    query_lower: &str,
    allow_non_contiguous: bool,
) -> (i64, Vec<usize>) {
    score_fuzzy16(
        target,
        &utf16(query),
        &utf16(query_lower),
        allow_non_contiguous,
    )
}

fn score_fuzzy16(
    target: &str,
    query: &[u16],
    query_lower: &[u16],
    allow_non_contiguous: bool,
) -> (i64, Vec<usize>) {
    if target.is_empty() || query.is_empty() {
        return (NO_MATCH, Vec::new());
    }
    let target16 = utf16(target);
    if target16.len() < query.len() {
        return (NO_MATCH, Vec::new());
    }
    let target_lower = utf16(&lower(target));
    do_score_fuzzy(
        query,
        query_lower,
        &target16,
        &target_lower,
        allow_non_contiguous,
    )
}

fn do_score_fuzzy(
    query: &[u16],
    query_lower: &[u16],
    target: &[u16],
    target_lower: &[u16],
    allow_non_contiguous: bool,
) -> (i64, Vec<usize>) {
    let query_length = query.len();
    let target_length = target.len();
    let mut scores = vec![0i64; query_length * target_length];
    let mut matches = vec![0i64; query_length * target_length];

    for query_index in 0..query_length {
        let offset = query_index * target_length;
        let query_char = query.get(query_index).copied();
        // `queryLower[i]` is `undefined` past its end, and `undefined` equals only `undefined`.
        let query_lower_char = query_lower.get(query_index).copied();

        for target_index in 0..target_length {
            let current = offset + target_index;
            let left_score = if target_index > 0 {
                scores.get(current - 1).copied().unwrap_or(0)
            } else {
                0
            };
            let (diag_score, sequence_length) = if query_index > 0 && target_index > 0 {
                let diag = current - target_length - 1;
                (
                    scores.get(diag).copied().unwrap_or(0),
                    matches.get(diag).copied().unwrap_or(0),
                )
            } else {
                (0, 0)
            };

            let score = if diag_score == 0 && query_index > 0 {
                0
            } else {
                compute_char_score(
                    query_char,
                    query_lower_char,
                    target,
                    target_lower,
                    target_index,
                    sequence_length,
                )
            };

            let is_valid_score = score != 0 && diag_score + score >= left_score;
            let (next_match, next_score) = if is_valid_score
                && (allow_non_contiguous
                    || query_index > 0
                    || starts_with_at(target_lower, query_lower, target_index))
            {
                (sequence_length + 1, diag_score + score)
            } else {
                (NO_MATCH, left_score)
            };
            if let (Some(m), Some(s)) = (matches.get_mut(current), scores.get_mut(current)) {
                *m = next_match;
                *s = next_score;
            }
        }
    }

    let mut positions = Vec::new();
    let (mut query_index, mut target_index) = (query_length, target_length);
    while query_index > 0 && target_index > 0 {
        let current = (query_index - 1) * target_length + target_index - 1;
        if matches.get(current).copied().unwrap_or(NO_MATCH) == NO_MATCH {
            target_index -= 1;
        } else {
            positions.push(target_index - 1);
            query_index -= 1;
            target_index -= 1;
        }
    }
    positions.reverse();

    (scores.last().copied().unwrap_or(0), positions)
}

/// `haystack.startsWith(needle, position)` on UTF-16.
fn starts_with_at(haystack: &[u16], needle: &[u16], position: usize) -> bool {
    haystack
        .get(position.min(haystack.len())..)
        .is_some_and(|rest| rest.starts_with(needle))
}

fn compute_char_score(
    query_char: Option<u16>,
    query_lower_char: Option<u16>,
    target: &[u16],
    target_lower: &[u16],
    target_index: usize,
    sequence_length: i64,
) -> i64 {
    if !consider_as_equal(query_lower_char, target_lower.get(target_index).copied()) {
        return 0;
    }

    // Character match bonus
    let mut score = 1;

    // Consecutive match bonus
    if sequence_length > 0 {
        score += sequence_length.min(3) * 6 + (sequence_length - 3).max(0) * 3;
    }

    // Same case bonus
    if query_char == target.get(target_index).copied() {
        score += 1;
    }

    if target_index == 0 {
        // Start of word bonus
        score += 8;
    } else {
        let separator_bonus = target
            .get(target_index - 1)
            .map_or(0, |&c| score_separator_at_pos(c));
        if separator_bonus != 0 {
            score += separator_bonus;
        } else if target
            .get(target_index)
            .is_some_and(|&c| (65..=90).contains(&c))
            && sequence_length == 0
        {
            // camelCase bonus, only outside a contiguous sequence
            score += 2;
        }
    }

    score
}

fn consider_as_equal(a: Option<u16>, b: Option<u16>) -> bool {
    if a == b {
        return true;
    }
    if matches!(a, Some(SLASH | BACKSLASH)) {
        return matches!(b, Some(SLASH | BACKSLASH));
    }
    false
}

fn score_separator_at_pos(char_code: u16) -> i64 {
    match u8::try_from(char_code) {
        Ok(b'/' | b'\\') => 5,
        Ok(b'_' | b'-' | b'.' | b' ' | b'\'' | b'"' | b':') => 4,
        _ => 0,
    }
}

// ---------------------------------------------------------------------------
// Item (label, description, path) scorer
// ---------------------------------------------------------------------------

/// `scoreItemFuzzy` without the cache.
pub fn score_item_fuzzy(
    item: &Item,
    query: &PreparedQuery,
    allow_non_contiguous: bool,
) -> ItemScore {
    if query.normalized.is_empty() || item.label.is_empty() {
        return NO_ITEM_SCORE.clone();
    }
    do_score_item_fuzzy(item, query, allow_non_contiguous)
}

/// `FuzzyScorerCache`. Not only a cache: its key is
/// `` `${label}${description ?? ""}${allowNonContiguousMatches}${query.normalized}` ``, so two
/// items whose label and description concatenate to the same text (`src` + `foo`, `rc` +
/// `foos`) share the score of whichever was scored first. `searchFiles` relies on that.
#[derive(Debug, Default)]
pub struct FuzzyScorerCache {
    scores: HashMap<String, ItemScore>,
}

impl FuzzyScorerCache {
    /// `scoreItemFuzzy` with this cache.
    pub fn score(
        &mut self,
        item: &Item,
        query: &PreparedQuery,
        allow_non_contiguous: bool,
    ) -> ItemScore {
        if query.normalized.is_empty() || item.label.is_empty() {
            return NO_ITEM_SCORE.clone();
        }
        let key = format!(
            "{}{}{}{}",
            item.label,
            item.description.as_deref().unwrap_or(""),
            allow_non_contiguous,
            query.normalized
        );
        self.scores
            .entry(key)
            .or_insert_with(|| do_score_item_fuzzy(item, query, allow_non_contiguous))
            .clone()
    }
}

fn do_score_item_fuzzy(
    item: &Item,
    query: &PreparedQuery,
    allow_non_contiguous: bool,
) -> ItemScore {
    let label = item.label.as_str();
    let description = item.description();
    let path = item.path();
    let prefer_label_matches = path.is_none() || !query.contains_path_separator;

    // Treat identity matches on full path highest
    if path.is_some_and(|p| query.path_normalized == p) {
        return ItemScore {
            score: PATH_IDENTITY_SCORE,
            label_match: Some(vec![Match {
                start: 0,
                end: len16(label),
            }]),
            description_match: description.map(|d| {
                vec![Match {
                    start: 0,
                    end: len16(d),
                }]
            }),
        };
    }

    if let Some(values) = query.values.as_ref().filter(|v| v.len() > 1) {
        return do_score_item_fuzzy_multiple(
            label,
            description,
            path,
            values,
            prefer_label_matches,
            allow_non_contiguous,
        );
    }

    do_score_item_fuzzy_single(
        label,
        description,
        path,
        query,
        prefer_label_matches,
        allow_non_contiguous,
    )
}

fn do_score_item_fuzzy_multiple(
    label: &str,
    description: Option<&str>,
    path: Option<&str>,
    query: &[PreparedQueryPiece],
    prefer_label_matches: bool,
    allow_non_contiguous: bool,
) -> ItemScore {
    let mut total_score = 0;
    let mut total_label_matches = Vec::new();
    let mut total_description_matches = Vec::new();

    for piece in query {
        let score = do_score_item_fuzzy_single(
            label,
            description,
            path,
            piece,
            prefer_label_matches,
            allow_non_contiguous,
        );
        if score.score == NO_MATCH {
            return NO_ITEM_SCORE.clone();
        }
        total_score += score.score;
        total_label_matches.extend(score.label_match.unwrap_or_default());
        total_description_matches.extend(score.description_match.unwrap_or_default());
    }

    ItemScore {
        score: total_score,
        label_match: Some(normalize_matches(total_label_matches)),
        description_match: Some(normalize_matches(total_description_matches)),
    }
}

fn do_score_item_fuzzy_single(
    label: &str,
    description: Option<&str>,
    path: Option<&str>,
    query: &PreparedQueryPiece,
    prefer_label_matches: bool,
    allow_non_contiguous: bool,
) -> ItemScore {
    let allow = allow_non_contiguous && !query.expect_contiguous_match;

    // Prefer label matches if told so or we have no description
    if prefer_label_matches || description.is_none() {
        let (label_score, label_positions) = score_fuzzy16(
            label,
            &query.normalized16,
            &query.normalized_lowercase16,
            allow,
        );
        if label_score != 0 {
            let label_prefix_match = matches_prefix(&query.normalized, label);
            let base_score = if label_prefix_match.is_some() {
                // Boost short labels ("window.ts" over "windowActions.ts" for "window")
                let ratio = query.normalized16.len() as f64 / len16(label) as f64 * 100.0;
                // `Math.round`, which for a positive number is `f64::round`.
                LABEL_PREFIX_SCORE_THRESHOLD + ratio.round() as i64
            } else {
                LABEL_SCORE_THRESHOLD
            };
            return ItemScore {
                score: base_score + label_score,
                label_match: Some(
                    label_prefix_match.unwrap_or_else(|| create_matches(&label_positions)),
                ),
                description_match: None,
            };
        }
    }

    // Finally compute description + label scores if we have a description
    if let Some(description) = description {
        let description_prefix = if path.is_some() {
            format!("{description}/")
        } else {
            description.to_owned()
        };
        let prefix_length = len16(&description_prefix);
        let description_and_label = format!("{description_prefix}{label}");

        let (score, positions) = score_fuzzy16(
            &description_and_label,
            &query.normalized16,
            &query.normalized_lowercase16,
            allow,
        );
        if score != 0 {
            let mut label_match = Vec::new();
            let mut description_match = Vec::new();
            for h in create_matches(&positions) {
                if h.start < prefix_length && h.end > prefix_length {
                    label_match.push(Match {
                        start: 0,
                        end: h.end - prefix_length,
                    });
                    description_match.push(Match {
                        start: h.start,
                        end: prefix_length,
                    });
                } else if h.start >= prefix_length {
                    label_match.push(Match {
                        start: h.start - prefix_length,
                        end: h.end - prefix_length,
                    });
                } else {
                    description_match.push(h);
                }
            }
            return ItemScore {
                score,
                label_match: Some(label_match),
                description_match: Some(description_match),
            };
        }
    }

    NO_ITEM_SCORE.clone()
}

/// `matchesPrefix`: a case-insensitive prefix check.
fn matches_prefix(word: &str, word_to_match_against: &str) -> Option<Vec<Match>> {
    let word_length = len16(word);
    if word_to_match_against.is_empty() || len16(word_to_match_against) < word_length {
        return None;
    }
    // A prefix in UTF-8 is a prefix in UTF-16 too: both strings are well formed.
    if !lower(word_to_match_against).starts_with(&lower(word)) {
        return None;
    }
    Some(if word_length > 0 {
        vec![Match {
            start: 0,
            end: word_length,
        }]
    } else {
        Vec::new()
    })
}

fn create_matches(offsets: &[usize]) -> Vec<Match> {
    let mut matches: Vec<Match> = Vec::new();
    for &pos in offsets {
        match matches.last_mut() {
            Some(last) if last.end == pos => last.end += 1,
            _ => matches.push(Match {
                start: pos,
                end: pos + 1,
            }),
        }
    }
    matches
}

fn normalize_matches(mut matches: Vec<Match>) -> Vec<Match> {
    matches.sort_by_key(|m| m.start);
    let mut normalized: Vec<Match> = Vec::new();
    for m in matches {
        match normalized.last_mut() {
            Some(current) if match_overlaps(current, &m) => {
                current.start = current.start.min(m.start);
                current.end = current.end.max(m.end);
            }
            _ => normalized.push(m),
        }
    }
    normalized
}

fn match_overlaps(a: &Match, b: &Match) -> bool {
    !(a.end < b.start || b.end < a.start)
}

// ---------------------------------------------------------------------------
// Comparers
// ---------------------------------------------------------------------------

/// `compareItemsByFuzzyScore` without the cache.
pub fn compare_items_by_fuzzy_score(
    item_a: &Item,
    item_b: &Item,
    query: &PreparedQuery,
    allow_non_contiguous: bool,
) -> Ordering {
    let score_a = score_item_fuzzy(item_a, query, allow_non_contiguous);
    let score_b = score_item_fuzzy(item_b, query, allow_non_contiguous);
    compare_item_scores(item_a, &score_a, item_b, &score_b, query)
}

/// `compareItemsByFuzzyScore` once both items are scored: what it does after its two
/// `scoreItemFuzzy` calls. With scores from one [`FuzzyScorerCache`] it is the cached compare.
pub fn compare_item_scores(
    item_a: &Item,
    item_score_a: &ItemScore,
    item_b: &Item,
    item_score_b: &ItemScore,
    query: &PreparedQuery,
) -> Ordering {
    let score_a = item_score_a.score;
    let score_b = item_score_b.score;
    let by_score = || {
        if score_a > score_b {
            Ordering::Less
        } else {
            Ordering::Greater
        }
    };

    // 1.) identity matches have highest score
    if (score_a == PATH_IDENTITY_SCORE || score_b == PATH_IDENTITY_SCORE) && score_a != score_b {
        return if score_a == PATH_IDENTITY_SCORE {
            Ordering::Less
        } else {
            Ordering::Greater
        };
    }

    // 2.) matches on label are considered higher compared to label+description matches
    if score_a > LABEL_SCORE_THRESHOLD || score_b > LABEL_SCORE_THRESHOLD {
        if score_a != score_b {
            return by_score();
        }

        // prefer more compact matches over longer in label
        if score_a < LABEL_PREFIX_SCORE_THRESHOLD && score_b < LABEL_PREFIX_SCORE_THRESHOLD {
            let by_length =
                compare_by_match_length(&item_score_a.label_match, &item_score_b.label_match);
            if by_length != Ordering::Equal {
                return by_length;
            }
        }

        // prefer shorter labels over longer labels
        let label_a = len16(&item_a.label);
        let label_b = len16(&item_b.label);
        if label_a != label_b {
            return label_a.cmp(&label_b);
        }
    }

    // 3.) compare by score in label+description
    if score_a != score_b {
        return by_score();
    }

    // 4.) scores are identical: prefer matches in label over non-label matches
    let a_has_label_matches = non_empty(&item_score_a.label_match).is_some();
    let b_has_label_matches = non_empty(&item_score_b.label_match).is_some();
    if a_has_label_matches && !b_has_label_matches {
        return Ordering::Less;
    } else if b_has_label_matches && !a_has_label_matches {
        return Ordering::Greater;
    }

    // 5.) scores are identical: prefer more compact matches (label and description)
    let distance_a = label_and_description_match_distance(item_a, item_score_a);
    let distance_b = label_and_description_match_distance(item_b, item_score_b);
    if distance_a != 0 && distance_b != 0 && distance_a != distance_b {
        return if distance_b > distance_a {
            Ordering::Less
        } else {
            Ordering::Greater
        };
    }

    // 6.) scores are identical: start to use the fallback compare
    fallback_compare(item_a, item_b, query)
}

fn label_and_description_match_distance(item: &Item, score: &ItemScore) -> i64 {
    let description_match = non_empty(&score.description_match);
    let label_match = non_empty(&score.label_match);

    let match_start = match (description_match, label_match) {
        (Some(d), _) => d.first().map_or(-1, |m| int(m.start)),
        (None, Some(l)) => l.first().map_or(-1, |m| int(m.start)),
        (None, None) => -1,
    };

    let match_end = match (label_match, description_match) {
        (Some(l), d) => {
            let mut end = l.last().map_or(-1, |m| int(m.end));
            if d.is_some()
                && let Some(description) = item.description()
            {
                end += int(len16(description));
            }
            end
        }
        (None, Some(d)) => d.last().map_or(-1, |m| int(m.end)),
        (None, None) => -1,
    };

    match_end - match_start
}

fn compare_by_match_length(
    matches_a: &Option<Vec<Match>>,
    matches_b: &Option<Vec<Match>>,
) -> Ordering {
    let (a, b) = match (non_empty(matches_a), non_empty(matches_b)) {
        (None, None) => return Ordering::Equal,
        (_, None) => return Ordering::Less,
        (None, _) => return Ordering::Greater,
        (Some(a), Some(b)) => (a, b),
    };
    let length = |m: &[Match]| match (m.first(), m.last()) {
        (Some(first), Some(last)) => int(last.end) - int(first.start),
        _ => 0,
    };
    let (length_a, length_b) = (length(a), length(b));
    if length_a == length_b {
        Ordering::Equal
    } else if length_b < length_a {
        Ordering::Greater
    } else {
        Ordering::Less
    }
}

fn fallback_compare(item_a: &Item, item_b: &Item, query: &PreparedQuery) -> Ordering {
    let (label_a, label_b) = (item_a.label.as_str(), item_b.label.as_str());
    let (description_a, description_b) = (item_a.description(), item_b.description());

    let length_a = len16(label_a) + description_a.map_or(0, len16);
    let length_b = len16(label_b) + description_b.map_or(0, len16);
    if length_a != length_b {
        return length_a.cmp(&length_b);
    }

    let (path_a, path_b) = (item_a.path(), item_b.path());
    if let (Some(a), Some(b)) = (path_a, path_b) {
        let (a, b) = (len16(a), len16(b));
        if a != b {
            return a.cmp(&b);
        }
    }

    if label_a != label_b {
        return compare_anything(label_a, label_b, &query.normalized);
    }

    if let (Some(a), Some(b)) = (description_a, description_b)
        && a != b
    {
        return compare_anything(a, b, &query.normalized);
    }

    if let (Some(a), Some(b)) = (path_a, path_b)
        && a != b
    {
        return compare_anything(a, b, &query.normalized);
    }

    Ordering::Equal
}

/// `compareAnything` (comparers.ts). `look_for` is used as given, not lowercased, as there.
fn compare_anything(one: &str, other: &str, look_for: &str) -> Ordering {
    let a = lower(one);
    let b = lower(other);

    // compareByPrefix
    let (a_prefix, b_prefix) = (a.starts_with(look_for), b.starts_with(look_for));
    if a_prefix != b_prefix {
        return if a_prefix {
            Ordering::Less
        } else {
            Ordering::Greater
        };
    }
    if a_prefix && b_prefix {
        let by_length = len16(&a).cmp(&len16(&b));
        if by_length != Ordering::Equal {
            return by_length;
        }
    }

    let (a_suffix, b_suffix) = (a.ends_with(look_for), b.ends_with(look_for));
    if a_suffix != b_suffix {
        return if a_suffix {
            Ordering::Less
        } else {
            Ordering::Greater
        };
    }

    locale_compare(&a, &b)
}

// ---------------------------------------------------------------------------
// Query normalizer
// ---------------------------------------------------------------------------

/// `prepareQuery`.
pub fn prepare_query(original: &str) -> PreparedQuery {
    let query = prepare_piece(original);
    let contains_path_separator = query.path_normalized.contains('/');

    let mut values: Option<Vec<PreparedQueryPiece>> = None;
    if original.contains(' ') {
        for piece in original.split(' ') {
            let prepared = prepare_piece(piece);
            if !prepared.normalized.is_empty() {
                values.get_or_insert_with(Vec::new).push(prepared);
            }
        }
    }

    PreparedQuery {
        query,
        values,
        contains_path_separator,
    }
}

fn prepare_piece(original: &str) -> PreparedQueryPiece {
    // Backslashes become forward slashes.
    let path_normalized = original.replace('\\', "/");
    // Quotes, wildcards, whitespace and ellipsis go, then a trailing `#` after anything.
    let mut normalized: String = path_normalized
        .chars()
        .filter(|&c| !matches!(c, '*' | '\u{2026}' | '"') && !is_js_whitespace(c))
        .collect();
    if normalized.len() > 1 && normalized.ends_with('#') {
        normalized.pop();
    }
    let normalized_lowercase = lower(&normalized);
    PreparedQueryPiece {
        original: original.to_owned(),
        original_lowercase: lower(original),
        expect_contiguous_match: original.starts_with('"') && original.ends_with('"'),
        normalized16: utf16(&normalized),
        normalized_lowercase16: utf16(&normalized_lowercase),
        path_normalized,
        normalized,
        normalized_lowercase,
    }
}

/// `\s` in a JavaScript regular expression.
fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}
