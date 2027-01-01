//! The command tree, declared as cli-framework's builders declare it (`option.ts`), so that
//! `schema` and `--help` print what the TS CLI prints; `parse.rs` reads argv against it.

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    String,
    Boolean,
    Number,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Boolean => "boolean",
            Self::Number => "number",
        }
    }
}

/// An option: `string()`, `boolean()` or `number()` with its modifiers.
#[derive(Debug, Clone)]
pub struct Opt {
    /// The flag name: `--<name>`, or `-<name>` for one letter.
    pub name: &'static str,
    pub kind: Kind,
    pub aliases: Vec<&'static str>,
    pub description: Option<&'static str>,
    pub default: Option<Value>,
    pub hidden: bool,
    pub required: bool,
    pub int: bool,
    pub variadic: bool,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub enum_vals: Option<Vec<&'static str>>,
    pub env: Option<&'static str>,
    /// Names of sibling options it cannot be combined with.
    pub conflicts: Vec<&'static str>,
}

impl Opt {
    fn new(name: &'static str, kind: Kind) -> Self {
        Self {
            name,
            kind,
            aliases: Vec::new(),
            description: None,
            default: None,
            hidden: false,
            required: false,
            int: false,
            variadic: false,
            min: None,
            max: None,
            enum_vals: None,
            env: None,
            conflicts: Vec::new(),
        }
    }

    pub fn string(name: &'static str) -> Self {
        Self::new(name, Kind::String)
    }

    pub fn boolean(name: &'static str) -> Self {
        Self::new(name, Kind::Boolean)
    }

    pub fn number(name: &'static str) -> Self {
        Self::new(name, Kind::Number)
    }

    pub fn desc(mut self, description: &'static str) -> Self {
        self.description = Some(description);
        self
    }

    pub fn env(mut self, var: &'static str) -> Self {
        self.env = Some(var);
        self
    }

    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }

    pub fn alias(mut self, alias: &'static str) -> Self {
        self.aliases.push(alias);
        self
    }

    pub fn int(mut self) -> Self {
        self.int = true;
        self
    }

    pub fn range(mut self, min: f64, max: f64) -> Self {
        self.min = Some(min);
        self.max = Some(max);
        self
    }

    pub fn min(mut self, min: f64) -> Self {
        self.min = Some(min);
        self
    }

    pub fn variadic(mut self) -> Self {
        self.variadic = true;
        self
    }

    pub fn one_of(mut self, values: &[&'static str]) -> Self {
        self.enum_vals = Some(values.to_vec());
        self
    }

    pub fn default(mut self, value: Value) -> Self {
        self.default = Some(value);
        self
    }

    /// The flag as typed: `-x` for a one-letter name, else `--name`.
    pub fn flag(name: &str) -> String {
        if name.starts_with('-') {
            name.to_owned()
        } else if name.chars().count() > 1 {
            format!("--{name}")
        } else {
            format!("-{name}")
        }
    }
}

/// A positional argument.
#[derive(Debug, Clone)]
pub struct Arg {
    pub name: &'static str,
    pub description: Option<&'static str>,
    pub required: bool,
    pub enum_vals: Option<Vec<&'static str>>,
    pub variadic: bool,
}

impl Arg {
    /// `positional(name)`.
    pub fn positional(name: &'static str, description: &'static str) -> Self {
        Self {
            name,
            description: Some(description),
            required: false,
            enum_vals: None,
            variadic: false,
        }
    }

    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }

    pub fn variadic(mut self) -> Self {
        self.variadic = true;
        self
    }

    pub fn one_of(mut self, values: &[&'static str]) -> Self {
        self.enum_vals = Some(values.to_vec());
        self
    }
}

/// A command (`command.ts` under `commands/<path>/`) or a group (`meta.ts`).
#[derive(Debug, Clone)]
pub struct Cmd {
    pub name: &'static str,
    pub description: Option<&'static str>,
    pub aliases: Vec<&'static str>,
    pub options: Vec<Opt>,
    pub args: Vec<Arg>,
    pub children: Vec<Cmd>,
    /// It has a `command.ts` of its own, not only children.
    pub runnable: bool,
    /// Runnable, but kept out of help, completion and the schema.
    pub hidden: bool,
}

impl Cmd {
    pub fn command(name: &'static str, description: &'static str) -> Self {
        Self {
            name,
            description: Some(description),
            aliases: Vec::new(),
            options: Vec::new(),
            args: Vec::new(),
            children: Vec::new(),
            runnable: true,
            hidden: false,
        }
    }

    /// A group (`meta.ts`) of `children`.
    pub fn group(name: &'static str, description: &'static str, children: Vec<Cmd>) -> Self {
        Self {
            runnable: false,
            children,
            ..Self::command(name, description)
        }
    }

    pub fn alias(mut self, alias: &'static str) -> Self {
        self.aliases.push(alias);
        self
    }

    pub fn opt(mut self, option: Opt) -> Self {
        self.options.push(option);
        self
    }

    pub fn arg(mut self, arg: Arg) -> Self {
        self.args.push(arg);
        self
    }

    /// `visibleChildren`: runnable commands and non-empty groups, in byte order of their names.
    pub fn visible_children(&self) -> Vec<&Cmd> {
        let mut children: Vec<&Cmd> = self
            .children
            .iter()
            .filter(|c| !c.hidden && (c.runnable || !c.children.is_empty()))
            .collect();
        children.sort_by(|a, b| a.name.cmp(b.name));
        children
    }

    pub fn find(&self, path: &[&str]) -> Option<&Cmd> {
        let Some((first, rest)) = path.split_first() else {
            return Some(self);
        };
        self.children
            .iter()
            .find(|c| c.name == *first)
            .and_then(|c| c.find(rest))
    }
}
