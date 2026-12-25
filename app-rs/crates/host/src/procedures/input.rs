//! A call's input as zod sees it, from superjson's `{"json", "meta"}`.

use serde_json::{Map, Value, json};

use crate::trpc::Call;

/// Keys superjson refuses in an annotation path ("... is not allowed as a property").
const PROTOTYPE_KEYS: [&str; 3] = ["__proto__", "constructor", "prototype"];

/// The input for procedures that read its keys themselves, with superjson's `undefined`
/// annotations applied as `object` applies them: `Ok(None)` when there is no input, `Err` when
/// the meta is the original's to read.
pub(super) fn plain(call: &Call) -> Result<Option<Value>, ()> {
    let Some(meta) = call.input.as_ref().and_then(|i| i.get("meta")) else {
        return Ok(call.input_json().cloned());
    };
    // `query()` with no argument: tRPC still sends it, and superjson writes the `undefined`
    // as `null` with a root annotation.
    if call.input_json() == Some(&Value::Null)
        && meta.get("values") == Some(&json!(["undefined"]))
        && meta
            .as_object()
            .is_some_and(|m| m.keys().all(|k| k == "values" || k == "v"))
    {
        return Ok(None);
    }
    object(call).map(|map| Some(Value::Object(map))).ok_or(())
}

/// The input object, or `None` for the original to answer.
///
/// superjson's `undefined` annotations (`{"values": {"a.b": ["undefined"]}, "v": 1}`) make
/// their key absent, whatever the JSON holds there: `mutate({ path: undefined })` arrives as
/// `{"path": null}` with one. Other meta goes to the original: a `Date` sent where a string is
/// expected reads as a string here, and zod refuses it there. So does an annotation on an array
/// element (zod sees `undefined` there, not a missing key), an escaped path, or one through a
/// prototype key. A path may go through an array by index: `agents.0.model`.
pub(super) fn object(call: &Call) -> Option<Map<String, Value>> {
    object_with_records(call, &[])
}

/// As `object`, for input that holds `z.record` fields at the dotted paths in `records`. An
/// `undefined` annotation on a key inside a record goes to the original: superjson writes the
/// key back with `undefined`, and the record refuses that value; removing the key would accept
/// it.
pub(super) fn object_with_records(call: &Call, records: &[&str]) -> Option<Map<String, Value>> {
    let mut value = call.input_json()?.clone();
    value.as_object()?;
    if let Some(meta) = call.input.as_ref().and_then(|i| i.get("meta")) {
        let meta = meta.as_object()?;
        if meta.keys().any(|k| k != "values" && k != "v") {
            return None;
        }
        for (path, kind) in meta.get("values")?.as_object()? {
            if *kind != json!(["undefined"]) || path.contains('\\') {
                return None;
            }
            let parts: Vec<&str> = path.split('.').collect();
            if parts
                .iter()
                .any(|p| p.is_empty() || PROTOTYPE_KEYS.contains(p))
            {
                return None;
            }
            let (last, parents) = parts.split_last()?;
            if records.contains(&parents.join(".").as_str()) {
                return None;
            }
            let mut at = &mut value;
            for part in parents {
                at = match at {
                    Value::Object(map) => map.get_mut(*part)?,
                    Value::Array(items) => items.get_mut(array_index(part)?)?,
                    _ => return None,
                };
            }
            at.as_object_mut()?.remove(*last);
        }
    }
    match value {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

/// An array index as superjson writes it in a path: `String(index)`.
fn array_index(part: &str) -> Option<usize> {
    part.parse::<usize>()
        .ok()
        .filter(|index| index.to_string() == part)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_input_applies_undefined_and_hands_back_other_meta() {
        let marked = call(json!({
            "json": {"workspaceId": "w", "offset": null},
            "meta": {"values": {"offset": ["undefined"]}, "v": 1}
        }));
        assert_eq!(plain(&marked), Ok(Some(json!({"workspaceId": "w"}))));
        let date = call(json!({
            "json": {"since": "2026-01-01T00:00:00.000Z"},
            "meta": {"values": {"since": ["Date"]}, "v": 1}
        }));
        assert_eq!(plain(&date), Err(()));
        assert_eq!(plain(&call(json!({"json": [1]}))), Ok(Some(json!([1]))));
        let missing = Call {
            path: "p".into(),
            input: None,
        };
        assert_eq!(plain(&missing), Ok(None));
        // As superjson 2.2.6 writes `client.workspace.list.query()`.
        let no_argument = call(json!({"json": null, "meta": {"values": ["undefined"], "v": 1}}));
        assert_eq!(plain(&no_argument), Ok(None));
    }

    fn call(input: Value) -> Call {
        Call {
            path: "settings.agentConfigs.update".into(),
            input: Some(input),
        }
    }

    #[test]
    fn undefined_annotations_make_their_key_absent() {
        assert!(object(&call(json!({ "json": { "text": "x" } }))).is_some());
        let top = call(json!({
            "json": { "mode": "none", "customPrefix": "abc" },
            "meta": { "values": { "customPrefix": ["undefined"] }, "v": 1 },
        }));
        assert_eq!(object(&top), json!({ "mode": "none" }).as_object().cloned());
        // As superjson 2.2.6 writes `{ id: "x", patch: { label: undefined, iconId: "y" } }`.
        let nested = call(json!({
            "json": { "id": "x", "patch": { "label": null, "iconId": "y" } },
            "meta": { "values": { "patch.label": ["undefined"] }, "v": 1 },
        }));
        assert_eq!(
            object(&nested),
            json!({ "id": "x", "patch": { "iconId": "y" } })
                .as_object()
                .cloned()
        );
    }

    #[test]
    fn an_undefined_key_inside_an_array_item_is_absent() {
        // As superjson 2.2.6 writes the new-workspace form's `createLocalEnqueued` input, with an
        // agent whose optional fields are `undefined`.
        let create = call(json!({
            "json": {
                "id": "w", "projectId": "p", "name": null,
                "agents": [{
                    "agent": "claude", "prompt": "hi", "attachmentIds": null,
                    "model": null, "effort": null, "mode": null,
                }],
            },
            "meta": { "values": {
                "name": ["undefined"],
                "agents.0.attachmentIds": ["undefined"],
                "agents.0.model": ["undefined"],
                "agents.0.effort": ["undefined"],
                "agents.0.mode": ["undefined"],
            }, "v": 1 },
        }));
        assert_eq!(
            object(&create),
            json!({
                "id": "w", "projectId": "p",
                "agents": [{ "agent": "claude", "prompt": "hi" }],
            })
            .as_object()
            .cloned()
        );
        for path in [
            "agents.1.model",
            "agents.01.model",
            "agents.00.model",
            "agents.+0.model",
            "agents.-1.model",
            "agents.x.model",
        ] {
            let odd = call(json!({
                "json": { "agents": [{ "model": null }] },
                "meta": { "values": { path: ["undefined"] }, "v": 1 },
            }));
            assert!(object(&odd).is_none(), "{path:?}");
        }
    }

    #[test]
    fn an_undefined_key_inside_a_record_goes_to_the_original() {
        // As superjson 2.2.6 writes `{ env: { A: undefined, B: "x" } }`.
        let record = call(json!({
            "json": { "env": { "A": null, "B": "x" }, "patch": { "env": { "A": null } } },
            "meta": { "values": { "env.A": ["undefined"] }, "v": 1 },
        }));
        assert!(object(&record).is_some());
        assert!(object_with_records(&record, &["env", "patch.env"]).is_none());
        let nested = call(json!({
            "json": { "patch": { "env": { "A": null } } },
            "meta": { "values": { "patch.env.A": ["undefined"] }, "v": 1 },
        }));
        assert!(object_with_records(&nested, &["env", "patch.env"]).is_none());
        let beside = call(json!({
            "json": { "label": null, "env": {} },
            "meta": { "values": { "label": ["undefined"] }, "v": 1 },
        }));
        assert!(object_with_records(&beside, &["env"]).is_some());
    }

    #[test]
    fn other_meta_goes_to_the_original() {
        for path in [
            "constructor",
            "__proto__",
            "patch.prototype",
            "",
            "a..b",
            "patch.a\\.b",
            "ids.1",
            "missing.key",
        ] {
            let odd = call(json!({
                "json": { "mode": "none", "patch": {}, "ids": ["a", null] },
                "meta": { "values": { path: ["undefined"] }, "v": 1 },
            }));
            assert!(object(&odd).is_none(), "{path:?}");
        }
        let root = call(json!({ "json": null, "meta": { "values": ["undefined"], "v": 1 } }));
        assert!(object(&root).is_none());
        let date = call(json!({
            "json": { "text": "2026-11-23T00:00:00.000Z" },
            "meta": { "values": { "text": ["Date"] }, "v": 1 },
        }));
        assert!(object(&date).is_none());
        let shared = call(json!({
            "json": { "a": {}, "b": {} },
            "meta": { "referentialEqualities": { "a": ["b"] }, "v": 1 },
        }));
        assert!(object(&shared).is_none());
        assert!(object(&call(json!({ "json": "text" }))).is_none());
    }
}
