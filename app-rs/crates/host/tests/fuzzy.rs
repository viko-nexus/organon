//! `fuzzy.rs` against vectors the TypeScript original wrote (`app-rs/scripts/fuzzy-vectors.ts`).

use std::sync::LazyLock;

use organon_next_host::fuzzy::{
    FuzzyScorerCache, Item, ItemScore, Match, PreparedQueryPiece, compare_item_scores,
    compare_items_by_fuzzy_score, prepare_query, score_fuzzy, score_item_fuzzy,
};
use organon_next_host::js::locale_compare;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Vectors {
    items: Vec<(String, Option<String>, String)>,
    prepare: Vec<PrepareCase>,
    fuzzy: Vec<(String, String, String, bool, i64, Vec<usize>)>,
    queries: Vec<QueryCase>,
    lowercase: Vec<(String, String)>,
    locale_order: Vec<String>,
}

#[derive(Deserialize)]
struct PrepareCase {
    query: String,
    prepared: Prepared,
}

#[derive(Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Piece {
    original: String,
    original_lowercase: String,
    path_normalized: String,
    normalized: String,
    normalized_lowercase: String,
    expect_contiguous_match: bool,
}

#[derive(Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Prepared {
    #[serde(flatten)]
    piece: Piece,
    contains_path_separator: bool,
    values: Option<Vec<Piece>>,
}

/// Match ranges as `[start, end, start, end, ...]`; `None` is `undefined`.
type Flat = Option<Vec<usize>>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueryCase {
    query: String,
    allow: bool,
    scores: Vec<i64>,
    matches: Vec<(usize, Flat, Flat)>,
    order: Vec<usize>,
    order_scores: Vec<i64>,
    order_uncached: Vec<usize>,
}

static VECTORS: LazyLock<Vectors> = LazyLock::new(|| {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fuzzy_vectors.json");
    let text = std::fs::read_to_string(path).expect("read fuzzy_vectors.json");
    serde_json::from_str(&text).expect("parse fuzzy_vectors.json")
});

fn items() -> Vec<Item> {
    VECTORS
        .items
        .iter()
        .map(|(label, description, path)| Item {
            label: label.clone(),
            description: description.clone(),
            path: path.clone(),
        })
        .collect()
}

fn flat(matches: &Option<Vec<Match>>) -> Flat {
    matches
        .as_ref()
        .map(|m| m.iter().flat_map(|m| [m.start, m.end]).collect())
}

fn piece(p: &PreparedQueryPiece) -> Piece {
    Piece {
        original: p.original.clone(),
        original_lowercase: p.original_lowercase.clone(),
        path_normalized: p.path_normalized.clone(),
        normalized: p.normalized.clone(),
        normalized_lowercase: p.normalized_lowercase.clone(),
        expect_contiguous_match: p.expect_contiguous_match,
    }
}

/// Fails with every mismatch listed (the first 20), not only the first.
fn report(what: &str, checked: usize, failures: &[String]) {
    assert!(checked > 0, "{what}: no vectors");
    assert!(
        failures.is_empty(),
        "{what}: {} of {checked} differ from TypeScript:\n{}",
        failures.len(),
        failures
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    println!("{what}: {checked} cases match TypeScript");
}

#[test]
fn prepare_query_matches_typescript() {
    let mut failures = Vec::new();
    for case in &VECTORS.prepare {
        let q = prepare_query(&case.query);
        let got = Prepared {
            piece: piece(&q),
            contains_path_separator: q.contains_path_separator,
            values: q.values.as_ref().map(|v| v.iter().map(piece).collect()),
        };
        if got != case.prepared {
            failures.push(format!(
                "{:?}: got {got:?}, want {:?}",
                case.query, case.prepared
            ));
        }
    }
    report("prepareQuery", VECTORS.prepare.len(), &failures);
}

#[test]
fn score_fuzzy_matches_typescript() {
    let mut failures = Vec::new();
    for (target, query, query_lower, allow, score, positions) in &VECTORS.fuzzy {
        let got = score_fuzzy(target, query, query_lower, *allow);
        if got.0 != *score || got.1 != *positions {
            failures.push(format!(
                "scoreFuzzy({target:?}, {query:?}, {query_lower:?}, {allow}): got {got:?}, want ({score}, {positions:?})"
            ));
        }
    }
    report("scoreFuzzy", VECTORS.fuzzy.len(), &failures);
}

#[test]
fn score_item_fuzzy_matches_typescript() {
    let items = items();
    let mut failures = Vec::new();
    let mut checked = 0;
    for case in &VECTORS.queries {
        let query = prepare_query(&case.query);
        assert_eq!(case.scores.len(), items.len());
        let mut matches = case.matches.iter().peekable();
        for (index, item) in items.iter().enumerate() {
            let got = score_item_fuzzy(item, &query, case.allow);
            // TypeScript returns no match lists for a score of 0 (the generator checks it).
            let (label, description) = match matches.peek() {
                Some((i, l, d)) if *i == index => {
                    matches.next();
                    (l.clone(), d.clone())
                }
                _ => (None, None),
            };
            let want = (case.scores[index], label, description);
            let got = (
                got.score,
                flat(&got.label_match),
                flat(&got.description_match),
            );
            if got != want {
                failures.push(format!(
                    "{:?} allow={} item {:?}: got {got:?}, want {want:?}",
                    case.query, case.allow, VECTORS.items[index]
                ));
            }
            checked += 1;
        }
        assert!(
            matches.next().is_none(),
            "unread matches for {:?}",
            case.query
        );
    }
    report("scoreItemFuzzy", checked, &failures);
}

/// `searchFiles`: one cache, every item scored in index order, score > 0 kept, then sorted.
#[test]
fn search_order_matches_typescript() {
    let items = items();
    let mut failures = Vec::new();
    for case in &VECTORS.queries {
        let query = prepare_query(&case.query);
        let mut cache = FuzzyScorerCache::default();
        let mut scored: Vec<(usize, ItemScore)> = items
            .iter()
            .enumerate()
            .map(|(index, item)| (index, cache.score(item, &query, case.allow)))
            .filter(|(_, score)| score.score > 0)
            .collect();
        scored.sort_by(|(a, score_a), (b, score_b)| {
            compare_item_scores(&items[*a], score_a, &items[*b], score_b, &query)
        });
        let order: Vec<usize> = scored.iter().map(|(index, _)| *index).collect();
        let order_scores: Vec<i64> = scored.iter().map(|(_, s)| s.score).collect();
        if order != case.order || order_scores != case.order_scores {
            failures.push(format!(
                "{:?} allow={}: got {order:?} {order_scores:?}, want {:?} {:?}",
                case.query, case.allow, case.order, case.order_scores
            ));
        }
    }
    report("searchFiles order", VECTORS.queries.len(), &failures);
}

/// `compareItemsByFuzzyScore` with a fresh cache on every call.
#[test]
fn uncached_order_matches_typescript() {
    let items = items();
    let mut failures = Vec::new();
    for case in &VECTORS.queries {
        let query = prepare_query(&case.query);
        let mut order: Vec<usize> = (0..items.len())
            .filter(|&i| score_item_fuzzy(&items[i], &query, case.allow).score > 0)
            .collect();
        order.sort_by(|&a, &b| {
            compare_items_by_fuzzy_score(&items[a], &items[b], &query, case.allow)
        });
        if order != case.order_uncached {
            failures.push(format!(
                "{:?} allow={}: got {order:?}, want {:?}",
                case.query, case.allow, case.order_uncached
            ));
        }
    }
    report("uncached order", VECTORS.queries.len(), &failures);
}

/// What the port assumes of Rust: `to_lowercase` is `toLowerCase`, `locale_compare` is
/// `localeCompare`.
#[test]
fn javascript_string_behaviour_holds() {
    let mut failures = Vec::new();
    for (input, want) in &VECTORS.lowercase {
        let got = input.to_lowercase();
        if &got != want {
            failures.push(format!(
                "{input:?}.toLowerCase(): got {got:?}, want {want:?}"
            ));
        }
    }
    report("toLowerCase", VECTORS.lowercase.len(), &failures);

    let mut sorted = VECTORS.locale_order.clone();
    sorted.reverse();
    sorted.sort_by(|a, b| locale_compare(a, b));
    assert_eq!(sorted, VECTORS.locale_order, "localeCompare order");
}
