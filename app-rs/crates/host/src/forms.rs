//! Questions an agent asks with a form, ACP's `elicitation/create`, as Node's `AcpAdapter`
//! shows and answers them.

use serde_json::{Map, Value, json};

/// A form is a few questions; this bounds what one request may put in the journal.
const MAX_FIELDS: usize = 64;
const MAX_FORM: usize = 256 * 1024;

/// `acpCreateElicitationParamsSchema` and `formField`. `None` for what is not a form we can show.
pub(crate) fn parse(params: &Value) -> Option<Value> {
    let message = params["message"].as_str()?;
    if params["mode"].as_str().unwrap_or("form") != "form" {
        return None;
    }
    let schema = &params["requestedSchema"];
    let required: Vec<&str> = schema["required"]
        .as_array()
        .map(|ids| ids.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let none = Map::new();
    let properties = schema["properties"].as_object().unwrap_or(&none);
    if properties.len() > MAX_FIELDS {
        return None;
    }
    let fields = properties
        .iter()
        .map(|(id, property)| field(id, property, required.contains(&id.as_str())))
        .collect::<Option<Vec<_>>>()?;
    let form = json!({"message":message,"fields":fields});
    (form.to_string().len() <= MAX_FORM).then_some(form)
}

fn field(id: &str, property: &Value, required: bool) -> Option<Value> {
    if id.is_empty() || !property.is_object() {
        return None;
    }
    let mut field = json!({"id":id});
    for key in ["title", "description"] {
        if let Some(text) = property[key].as_str().filter(|text| !text.is_empty()) {
            field[key] = json!(text);
        }
    }
    if required {
        field["required"] = json!(true);
    }
    let kind = property["type"].as_str().unwrap_or_default();
    let many = kind == "array";
    let choices = if kind == "boolean" {
        None
    } else if many {
        let items = &property["items"];
        titled(&items["anyOf"]).or_else(|| named(&items["enum"], &Value::Null))
    } else {
        titled(&property["oneOf"]).or_else(|| named(&property["enum"], &property["enumNames"]))
    };
    field["input"] = json!(match (&choices, kind) {
        (Some(_), _) => {
            if many { "multi" } else { "single" }
        }
        (None, "boolean" | "integer" | "number") => kind,
        (None, _) => "text",
    });
    if let Some(choices) = choices {
        field["options"] = json!(choices);
    }
    Some(field)
}

/// `AcpEnumOption[]`: a value with its own title and description.
fn titled(options: &Value) -> Option<Vec<Value>> {
    let options = options.as_array()?.iter().filter_map(|option| {
        let value = option["const"].as_str()?;
        let mut shown = json!({"value":value,"label":option["title"].as_str().unwrap_or(value)});
        if let Some(text) = option["description"].as_str().filter(|t| !t.is_empty()) {
            shown["description"] = json!(text);
        }
        Some(shown)
    });
    Some(options.collect())
}

fn named(values: &Value, names: &Value) -> Option<Vec<Value>> {
    let values = values.as_array()?.iter().enumerate();
    let options = values.filter_map(|(at, value)| {
        let value = value.as_str()?;
        Some(json!({"value":value,"label":names[at].as_str().unwrap_or(value)}))
    });
    Some(options.collect())
}

/// `approvalOutcome` for a form: what the agent is told. `None` when a required answer is missing
/// or a number is not one, so the question stays open.
pub(crate) fn outcome(form: &Value, decision: &Value) -> Option<Value> {
    match decision["type"].as_str() {
        Some("form") => {}
        Some("cancel") => return Some(json!({"action":"cancel"})),
        _ => return Some(json!({"action":"decline"})),
    }
    let mut content = Map::new();
    for field in form["fields"].as_array().into_iter().flatten() {
        let id = field["id"].as_str().unwrap_or_default();
        let value = &decision["values"][id];
        let empty = match value {
            Value::String(text) => text.trim().is_empty(),
            Value::Array(picked) => picked.is_empty(),
            _ => true,
        };
        if empty && field["required"] == true {
            return None;
        }
        let answer = match (value, field["input"].as_str()) {
            (Value::Null, _) => continue,
            (Value::String(_), Some("number" | "integer")) if empty => continue,
            (Value::String(text), Some("number" | "integer")) => {
                number(text.trim(), field["input"] == "integer")?
            }
            (Value::String(text), Some("boolean")) => json!(text == "true"),
            (Value::String(_), _) => value.clone(),
            (Value::Array(picked), Some("multi")) if picked.iter().all(Value::is_string) => {
                value.clone()
            }
            _ => return None,
        };
        content.insert(id.to_owned(), answer);
    }
    Some(json!({"action":"accept","content":content}))
}

fn number(text: &str, whole: bool) -> Option<Value> {
    if let Ok(number) = text.parse::<i64>() {
        return Some(json!(number));
    }
    let number = text
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())?;
    (!whole || number.fract() == 0.0).then(|| json!(number))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked() -> Value {
        parse(&json!({"sessionId":"s","mode":"form","message":"Two questions","requestedSchema":{
            "required":["color","count"],
            "properties":{
                "color":{"type":"string","title":"Color","oneOf":[{"const":"r","title":"Red","description":"warm"},{"const":"b"}]},
                "tags":{"type":"array","items":{"enum":["x","y"]}},
                "size":{"type":"string","enum":["s","m"],"enumNames":["Small"]},
                "count":{"type":"integer"},
                "sure":{"type":"boolean"},
                "note":{"type":"string","description":"Anything else"}
            }}}))
        .unwrap()
    }

    #[test]
    fn a_form_is_shown_with_nodes_inputs() {
        let form = asked();
        let field = |id: &str| {
            form["fields"]
                .as_array()
                .unwrap()
                .iter()
                .find(|field| field["id"] == id)
                .unwrap()
                .clone()
        };
        assert_eq!(
            field("color"),
            json!({"id":"color","title":"Color","required":true,"input":"single","options":[
                {"value":"r","label":"Red","description":"warm"},{"value":"b","label":"b"}]})
        );
        assert_eq!(field("tags")["input"], "multi");
        assert_eq!(field("size")["options"][0]["label"], "Small");
        assert_eq!(field("size")["options"][1]["label"], "m");
        assert_eq!(field("count")["input"], "integer");
        assert_eq!(field("sure")["input"], "boolean");
        assert_eq!(
            field("note"),
            json!({"id":"note","description":"Anything else","input":"text"})
        );
        assert!(parse(&json!({"mode":"url","message":"Open this"})).is_none());
        assert!(parse(&json!({"requestedSchema":{}})).is_none());
    }

    #[test]
    fn answers_take_the_fields_types_and_a_bad_one_is_not_sent() {
        let form = asked();
        let answer = |values: Value| outcome(&form, &json!({"type":"form","values":values}));
        assert_eq!(
            answer(
                json!({"color":"r","tags":["x"],"count":" 3 ","sure":"true","note":"","other":"?"})
            ),
            Some(
                json!({"action":"accept","content":{"color":"r","tags":["x"],"count":3,"sure":true,"note":""}})
            )
        );
        assert_eq!(answer(json!({"color":"r"})), None);
        assert_eq!(answer(json!({"color":" ","count":"1"})), None);
        assert_eq!(answer(json!({"color":"r","count":"1.5"})), None);
        assert_eq!(answer(json!({"color":"r","count":"many"})), None);
        assert_eq!(
            outcome(&form, &json!({"type":"decline"})),
            Some(json!({"action":"decline"}))
        );
        assert_eq!(
            outcome(&form, &json!({"type":"cancel"})),
            Some(json!({"action":"cancel"}))
        );
    }
}
