//! A call's input as zod sees it, from superjson's `{"json", "meta"}`.

use serde_json::{Map, Value, json};

use crate::trpc::Call;

/// Keys superjson refuses in an annotation path ("... is not allowed as a property").
const PROTOTYPE_KEYS: [&str; 3] = ["__proto__", "constructor", "prototype"];

/// The input object, or `None` for the original to answer.
///
/// superjson's `undefined` annotations (`{"values": {"a.b": ["undefined"]}, "v": 1}`) make
/// their key absent, whatever the JSON holds there: `mutate({ path: undefined })` arrives as
/// `{"path": null}` with one. Other meta goes to the original: a `Date` sent where a string is
/// expected reads as a string here, and zod refuses it there. So does an annotation path into
/// an array, an escaped one, or one through a prototype key.
pub(super) fn object(call: &Call) -> Option<Map<String, Value>> {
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
            let mut at = &mut value;
            for part in parents {
                at = at.as_object_mut()?.get_mut(*part)?;
            }
            at.as_object_mut()?.remove(*last);
        }
    }
    match value {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
