//! `organon schema` (cli-framework `schema.ts`): the command tree as JSON for tooling that must
//! not parse `--help`. Children and options are sorted and absent fields omitted, so two builds
//! of the same CLI diff cleanly.

use serde_json::{Map, Value, json};

use crate::output::js_number;
use crate::spec::{Arg, Cmd, Opt};

pub fn generate(name: &str, version: &str, root: &Cmd) -> Value {
    json!({
        "name": name,
        "version": version,
        "globalOptions": options(&root.options),
        "commands": root
            .visible_children()
            .into_iter()
            .map(|child| command(vec![child.name], child))
            .collect::<Vec<_>>(),
    })
}

fn options(options: &[Opt]) -> Vec<Value> {
    let mut visible: Vec<&Opt> = options.iter().filter(|o| !o.hidden).collect();
    visible.sort_by(|a, b| a.name.cmp(b.name));
    visible.into_iter().map(option).collect()
}

fn option(o: &Opt) -> Value {
    let mut out = Map::new();
    out.insert("name".into(), json!(o.name));
    out.insert("aliases".into(), json!(o.aliases));
    out.insert("type".into(), json!(o.kind.name()));
    out.insert("required".into(), json!(o.required));
    let mut put = |key: &str, value: Option<Value>| {
        if let Some(value) = value {
            out.insert(key.into(), value);
        }
    };
    put("description", o.description.map(Value::from));
    put("default", o.default.clone());
    put("enum", o.enum_vals.as_ref().map(|v| json!(v)));
    put("variadic", o.variadic.then_some(json!(true)));
    put("int", o.int.then_some(json!(true)));
    put("min", o.min.map(js_number));
    put("max", o.max.map(js_number));
    put("env", o.env.map(Value::from));
    put(
        "conflicts",
        (!o.conflicts.is_empty()).then(|| json!(o.conflicts)),
    );
    Value::Object(out)
}

fn arg(a: &Arg) -> Value {
    let mut out = Map::new();
    out.insert("name".into(), json!(a.name));
    out.insert("required".into(), json!(a.required));
    if let Some(description) = a.description {
        out.insert("description".into(), json!(description));
    }
    if let Some(values) = &a.enum_vals {
        out.insert("enum".into(), json!(values));
    }
    if a.variadic {
        out.insert("variadic".into(), json!(true));
    }
    Value::Object(out)
}

fn command(path: Vec<&str>, node: &Cmd) -> Value {
    let mut out = Map::new();
    out.insert("path".into(), json!(path));
    if let Some(description) = node.description {
        out.insert("description".into(), json!(description));
    }
    if !node.aliases.is_empty() {
        out.insert("aliases".into(), json!(node.aliases));
    }
    out.insert("options".into(), json!(options(&node.options)));
    out.insert(
        "args".into(),
        Value::Array(node.args.iter().map(arg).collect()),
    );
    let children = node
        .visible_children()
        .into_iter()
        .map(|child| {
            let mut path = path.clone();
            path.push(child.name);
            command(path, child)
        })
        .collect();
    out.insert("commands".into(), Value::Array(children));
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::Kind;

    #[test]
    fn sorted_with_absent_fields_omitted() {
        let mut limit = Opt::number("limit").desc("Max results");
        limit.int = true;
        limit.min = Some(1.0);
        limit.max = Some(500.0);
        limit.default = Some(json!(50));
        let mut format = Opt::string("format");
        format.enum_vals = Some(vec!["a", "b"]);
        format.conflicts = vec!["limit"];
        format.aliases = vec!["f"];
        let mut secret = Opt::boolean("secret");
        secret.hidden = true;
        let mut list = Cmd::command("list", "List")
            .opt(limit)
            .opt(format)
            .opt(secret);
        list.args.push(Arg {
            name: "ids",
            description: None,
            required: false,
            enum_vals: None,
            variadic: true,
        });
        let mut hidden = Cmd::command("internal", "Hidden");
        hidden.hidden = true;
        let mut empty_group = Cmd::command("empty", "No children");
        empty_group.runnable = false;
        let mut group = Cmd::command("tasks", "Tasks");
        group.runnable = false;
        group.aliases = vec!["t"];
        group.children = vec![list];
        let mut root = Cmd::command("organon", "");
        root.options = vec![Opt::boolean("quiet"), Opt::boolean("json").desc("JSON")];
        root.children = vec![group, hidden, empty_group, Cmd::command("a", "First")];
        let schema = generate("organon", "1.2.3", &root);
        assert_eq!(
            schema,
            json!({
                "name": "organon", "version": "1.2.3",
                "globalOptions": [
                    { "name": "json", "aliases": [], "type": "boolean", "required": false, "description": "JSON" },
                    { "name": "quiet", "aliases": [], "type": "boolean", "required": false },
                ],
                "commands": [
                    { "path": ["a"], "description": "First", "options": [], "args": [], "commands": [] },
                    { "path": ["tasks"], "description": "Tasks", "aliases": ["t"], "options": [], "args": [], "commands": [
                        { "path": ["tasks", "list"], "description": "List", "options": [
                            { "name": "format", "aliases": ["f"], "type": "string", "required": false, "enum": ["a", "b"], "conflicts": ["limit"] },
                            { "name": "limit", "aliases": [], "type": "number", "required": false, "description": "Max results",
                              "default": 50, "int": true, "min": 1, "max": 500 },
                        ], "args": [{ "name": "ids", "required": false, "variadic": true }], "commands": [] },
                    ] },
                ],
            })
        );
        assert_eq!(Kind::Number.name(), "number");
    }
}
