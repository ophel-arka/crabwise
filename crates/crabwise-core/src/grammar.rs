//! Declarative grammars. Built-ins and user definitions use the same schema.
mod rust;
mod scanner;

use crate::Priority;
pub(crate) use scanner::{CompiledGrammar, Lexer};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    #[default]
    Plain,
    Rust,
    Bash,
    Cpp,
    CSharp,
    Css,
    Cobol,
    Dfm,
    Pascal,
    Html,
    Java,
    JavaScript,
    TypeScript,
    Perl,
    Python,
    Reg,
    Sql,
    Vb,
    Xml,
    #[serde(untagged)]
    Custom(String),
}

impl Profile {
    pub fn name(&self) -> &str {
        match self {
            Self::Plain => "plain",
            Self::Rust => "rust",
            Self::Bash => "bash",
            Self::Cpp => "cpp",
            Self::CSharp => "csharp",
            Self::Css => "css",
            Self::Cobol => "cobol",
            Self::Dfm => "dfm",
            Self::Pascal => "pascal",
            Self::Html => "html",
            Self::Java => "java",
            Self::JavaScript => "javascript",
            Self::TypeScript => "typescript",
            Self::Perl => "perl",
            Self::Python => "python",
            Self::Reg => "reg",
            Self::Sql => "sql",
            Self::Vb => "vb",
            Self::Xml => "xml",
            Self::Custom(name) => name,
        }
    }

    fn from_name(name: &str) -> Self {
        [
            Self::Plain,
            Self::Rust,
            Self::Bash,
            Self::Cpp,
            Self::CSharp,
            Self::Css,
            Self::Cobol,
            Self::Dfm,
            Self::Pascal,
            Self::Html,
            Self::Java,
            Self::JavaScript,
            Self::TypeScript,
            Self::Perl,
            Self::Python,
            Self::Reg,
            Self::Sql,
            Self::Vb,
            Self::Xml,
        ]
        .into_iter()
        .find(|p| p.name() == name)
        .unwrap_or_else(|| Self::Custom(name.into()))
    }

    pub fn for_extension(extension: &str) -> Self {
        GrammarRegistry::default().for_extension(extension)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Element {
    Text,
    Keyword,
    Identifier,
    Attribute,
    Lifetime,
    Number,
    String,
    Comment,
    Directive,
    Operator,
    EnvironmentVar,
    LineNumber,
    Indent,
    LeadingSpace,
    InnerSpace,
    TrailingSpace,
    BlankSpace,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum GrammarRule {
    Token {
        element: Element,
        pattern: String,
    },
    Region {
        element: Element,
        start: String,
        end: String,
        #[serde(default)]
        multiline: bool,
        #[serde(default)]
        escape: Option<char>,
        #[serde(default)]
        doubled: bool,
        /// Match the length of the trailing run of this character on both delimiters.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fence: Option<char>,
    },
    Words {
        element: Element,
        /// Match a complete lexeme before dictionary lookup, including e.g.
        /// the hyphen in COBOL names. Other matches are identifiers.
        pattern: String,
        words: Vec<String>,
        #[serde(default)]
        insensitive: bool,
    },
    /// One-based, inclusive Unicode scalar positions.
    Columns {
        element: Element,
        first: usize,
        last: usize,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grammar {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extends: Option<String>,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub rules: Vec<GrammarRule>,
    /// Interpret tag names, attributes and quoted values using XML context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xml_markup: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignore: Option<Vec<Element>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fold_case: Option<Vec<Element>>,
    #[serde(default)]
    pub weights: Vec<(Priority, String)>,
}

impl Grammar {
    pub(crate) fn ignored(&self) -> &[Element] {
        self.ignore.as_deref().unwrap_or(&[Element::Comment])
    }
}

static BUILTINS: LazyLock<Vec<Grammar>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("grammar/profiles.json")).expect("invalid embedded grammar")
});

/// No implicit configuration files or global overrides. A registry is local to a caller.
#[derive(Clone, Debug, Default)]
pub struct GrammarRegistry {
    custom: Vec<Grammar>,
    replacements: Vec<Grammar>,
}

impl GrammarRegistry {
    /// Factory definitions remain available even if a local file cannot be read.
    pub fn originals() -> &'static [Grammar] {
        &BUILTINS
    }

    fn originals_in_use(&self) -> impl Iterator<Item = &Grammar> {
        BUILTINS.iter().map(|builtin| {
            self.replacements
                .iter()
                .find(|g| g.name == builtin.name)
                .unwrap_or(builtin)
        })
    }

    pub fn iter(&self) -> impl Iterator<Item = &Grammar> {
        self.custom.iter().chain(self.originals_in_use())
    }

    /// The caller supplies the reserved name from the installed filename.
    /// Keeping its identity also preserves any native lexer attached to it.
    pub fn replace_original(&mut self, name: &str, data: &str) -> Result<(), String> {
        if !BUILTINS.iter().any(|g| g.name == name) {
            return Err(format!("unknown original grammar '{name}'"));
        }
        let mut spec: Grammar =
            serde_json::from_str(data).map_err(|e| format!("invalid grammar JSON: {e}"))?;
        if spec.name != name || spec.extends.is_some() {
            return Err(format!("expected the standalone original profile '{name}'"));
        }
        Self::validate(
            &mut spec,
            self.originals_in_use().filter(|g| g.name != name),
        )?;
        self.replacements.retain(|g| g.name != name);
        self.replacements.push(spec);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Result<&Grammar, String> {
        let name = match name {
            "c" | "c++" => "cpp",
            "cs" | "c#" => "csharp",
            "rs" => "rust",
            "ts" | "tsx" => "typescript",
            "pas" => "pascal",
            "js" => "javascript",
            name => name,
        };
        self.iter()
            .find(|g| g.name == name)
            .ok_or_else(|| format!("unknown profile '{name}'"))
    }

    pub fn profile(&self, name: &str) -> Result<Profile, String> {
        Ok(Profile::from_name(&self.get(name)?.name))
    }

    pub fn for_extension(&self, extension: &str) -> Profile {
        let ext = extension.trim_start_matches('.').to_ascii_lowercase();
        self.iter()
            .find(|g| {
                g.extensions.iter().any(|e| {
                    e.strip_suffix('*')
                        .map_or(e == &ext, |p| ext.starts_with(p))
                })
            })
            .map_or(Profile::Plain, |g| Profile::from_name(&g.name))
    }

    pub fn parse_json(data: &str) -> Result<Vec<Grammar>, String> {
        let invalid = |e| format!("invalid grammar JSON: {e}");
        if !data.trim_start().starts_with('[') {
            return Ok(vec![serde_json::from_str(data).map_err(invalid)?]);
        }
        let specs: Vec<Grammar> = serde_json::from_str(data).map_err(invalid)?;
        if specs.is_empty() {
            return Err("empty grammar bundle".into());
        }
        Ok(specs)
    }

    pub fn add_json(&mut self, data: &str) -> Result<(), String> {
        self.add_bundle(Self::parse_json(data)?)
    }

    /// A partially usable file must not affect later files or profile detection.
    pub fn add_bundle(&mut self, specs: Vec<Grammar>) -> Result<(), String> {
        let start = self.custom.len();
        for (i, spec) in specs.into_iter().enumerate() {
            if let Err(e) = self.add(spec) {
                self.custom.truncate(start);
                return Err(if i == 0 {
                    e
                } else {
                    format!("grammar {}: {e}", i + 1)
                });
            }
        }
        Ok(())
    }

    /// Extend a previously registered grammar. More specific rules run first.
    pub fn add(&mut self, mut spec: Grammar) -> Result<(), String> {
        let name = &spec.name;
        if name.is_empty()
            || name.len() > 64
            || !name.starts_with(|c: char| c.is_ascii_lowercase())
            || !name
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_'))
            || name == "auto"
            || self.get(name).is_ok()
        {
            return Err(format!("invalid or duplicate profile name '{name}'"));
        }
        if let Some(base) = spec.extends.take() {
            let parent = self.get(&base)?;
            if parent.name == "rust" {
                return Err("rust uses a dedicated lexer and cannot be extended".into());
            }
            spec.rules.extend_from_slice(&parent.rules);
            spec.xml_markup = spec.xml_markup.or(parent.xml_markup);
            spec.weights.extend_from_slice(&parent.weights);
            spec.ignore = spec.ignore.or_else(|| parent.ignore.clone());
            spec.fold_case = spec.fold_case.or_else(|| parent.fold_case.clone());
        }
        Self::validate(&mut spec, self.custom.iter())?;
        self.custom.push(spec);
        Ok(())
    }

    fn validate<'a>(
        spec: &mut Grammar,
        peers: impl Iterator<Item = &'a Grammar>,
    ) -> Result<(), String> {
        let mut routes: Vec<_> = peers.flat_map(|g| &g.extensions).collect();
        for ext in &mut spec.extensions {
            ext.make_ascii_lowercase();
            let prefix = ext.strip_suffix('*').unwrap_or(ext);
            if prefix.is_empty()
                || !prefix
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'_'))
            {
                return Err(format!("invalid extension '{ext}'"));
            }
            if routes.iter().any(|&e| {
                e == ext
                    || e.strip_suffix('*').is_some_and(|p| ext.starts_with(p))
                    || ext.strip_suffix('*').is_some_and(|p| e.starts_with(p))
            }) {
                return Err(format!("ambiguous custom extension '{ext}'"));
            }
            routes.push(ext);
        }
        if spec.rules.len() > 256 || spec.weights.len() > 128 {
            return Err("at most 256 lexical rules and 128 weights per grammar".into());
        }
        CompiledGrammar::new(spec)?;
        for (_, pattern) in &spec.weights {
            regex::Regex::new(pattern).map_err(|e| format!("invalid weight: {e}"))?;
        }
        Ok(())
    }
}
