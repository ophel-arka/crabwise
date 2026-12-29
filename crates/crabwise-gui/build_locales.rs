//! Build-time Fluent validation and indexing. Plain labels borrow static text.
//! Only patterns with arguments need the runtime Fluent resolver.
use fluent_syntax::{ast, parser, serializer};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    fs,
    path::Path,
};
use unic_langid::LanguageIdentifier;

#[derive(Debug)]
struct Message {
    args: BTreeSet<String>,
    text: String,
}

type Catalog = BTreeMap<String, Message>;

fn variables(pattern: &ast::Pattern<&str>, args: &mut BTreeSet<String>) -> Result<(), String> {
    use ast::{Expression, InlineExpression::VariableReference, PatternElement, VariantKey};
    for element in &pattern.elements {
        let PatternElement::Placeable { expression } = element else {
            continue;
        };
        match expression {
            Expression::Inline(VariableReference { id }) => {
                args.insert(id.name.to_owned());
            }
            Expression::Select {
                selector: VariableReference { id },
                variants,
            } => {
                args.insert(id.name.to_owned());
                let mut keys = BTreeSet::new();
                for variant in variants {
                    let key = match variant.key {
                        VariantKey::Identifier { name } => name,
                        VariantKey::NumberLiteral { value } => value,
                    };
                    if !keys.insert(key) {
                        return Err(format!("duplicate variant [{key}]"));
                    }
                    variables(&variant.value, args)?;
                }
            }
            _ => return Err("use named variables and select expressions only".into()),
        }
    }
    Ok(())
}

fn read_ftl(catalog: &mut Catalog, data: &str) -> Result<(), String> {
    let source = data.trim_start_matches('\u{feff}');
    let parsed = parser::parse(source).map_err(|(_, errors)| {
        let first = &errors[0];
        let line = source.as_bytes()[..first.pos.start.min(source.len())]
            .iter()
            .filter(|&&b| b == b'\n')
            .count()
            + 1;
        format!("line {line}, {:?}", first.kind)
    })?;
    for entry in parsed.body {
        let msg = match entry {
            ast::Entry::Message(m) => m,
            ast::Entry::Comment(_)
            | ast::Entry::GroupComment(_)
            | ast::Entry::ResourceComment(_) => continue,
            _ => return Err("expected a message or comment".into()),
        };
        let key = msg.id.name;
        if !msg.attributes.is_empty() || catalog.contains_key(key) {
            return Err(format!("{key} has attributes or is defined twice"));
        }
        let value = msg
            .value
            .as_ref()
            .ok_or_else(|| format!("{key} has no value"))?;
        let mut args = BTreeSet::new();
        variables(value, &mut args).map_err(|e| format!("{key}: {e}"))?;
        let text = if args.is_empty() {
            let ast::PatternElement::TextElement { value } = &value.elements[0] else {
                unreachable!()
            };
            value.to_string()
        } else {
            serializer::serialize(&ast::Resource {
                body: vec![ast::Entry::Message(msg)],
            })
        };
        catalog.insert(key.into(), Message { args, text });
    }
    Ok(())
}

fn load(dir: &Path) -> Result<(String, Catalog), String> {
    let mut catalog = Catalog::new();
    for file in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let path = file.map_err(|e| e.to_string())?.path();
        if path.extension().is_some_and(|e| e == "ftl") {
            let data = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            read_ftl(&mut catalog, &data).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    let code = dir.file_name().unwrap().to_string_lossy();
    if code.parse::<LanguageIdentifier>().is_err() {
        return Err(format!("invalid locale directory {code}"));
    }
    let mut meta = |key| {
        catalog
            .remove(key)
            .filter(|m| m.args.is_empty())
            .map(|m| m.text)
            .ok_or_else(|| format!("{code}: missing literal {key}"))
    };
    if meta("locale-code")? != code {
        return Err(format!("locale-code must match {code}"));
    }
    Ok((meta("locale-name")?, catalog))
}

fn check(code: &str, catalog: &Catalog, en: &Catalog) -> Result<Vec<String>, String> {
    for (key, m) in catalog {
        let template = en
            .get(key)
            .ok_or_else(|| format!("{code}: unknown message {key}"))?;
        if template.args != m.args {
            return Err(format!(
                "{code}: {key} expects {:?}, found {:?}",
                template.args, m.args
            ));
        }
    }
    Ok(en
        .keys()
        .filter(|k| !catalog.contains_key(*k))
        .cloned()
        .collect())
}

pub fn generate(root: &Path, out: &Path) -> Result<(), String> {
    let mut locales = BTreeMap::new();
    // A test fixture is validated like a real locale but omitted from release binaries.
    let samples = root.with_file_name("tests").join("locales");
    for (dir, test_only) in [(root, false), (samples.as_path(), true)] {
        if test_only && !dir.is_dir() {
            continue;
        }
        for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if !path.is_dir() || path.file_name().unwrap().to_string_lossy().starts_with('.') {
                continue;
            }
            let code = path.file_name().unwrap().to_string_lossy().into_owned();
            let key = code.to_ascii_lowercase();
            if locales.contains_key(&key) {
                if test_only {
                    continue;
                }
                return Err(format!("duplicate locale {code}"));
            }
            let (name, catalog) = load(&path)?;
            locales.insert(key, (code, name, catalog, test_only));
        }
    }
    let (_, _, en, false) = locales
        .get("en")
        .filter(|(code, _, _, _)| code == "en")
        .ok_or("missing locales/en")?
    else {
        return Err("English must be a production locale".into());
    };
    if en.is_empty() {
        return Err("empty English catalogue".into());
    }
    let mut output = String::from("pub(crate) static LANGUAGES:&[Language]=&[\n");
    for (code, name, catalog, test_only) in locales.values() {
        let missing = check(code, catalog, en)?;
        if *test_only {
            output.push_str("#[cfg(test)]\n");
        } else if !missing.is_empty() {
            let report = out.with_file_name(format!("{code}-missing.txt"));
            fs::write(&report, missing.join("\n")).map_err(|e| e.to_string())?;
            println!(
                "cargo:warning={code}: {} missing messages will use English. Full list: {}",
                missing.len(),
                report.display()
            );
        }
        writeln!(output, "Language{{code:{code:?},name:{name:?},labels:&[").unwrap();
        let mut patterns = String::new();
        for (key, m) in catalog {
            if m.args.is_empty() {
                writeln!(output, "({key:?},{:?}),", m.text).unwrap();
            } else {
                patterns.push_str(&m.text);
                patterns.push('\n');
            }
        }
        writeln!(output, "],patterns:{patterns:?}}},").unwrap();
    }
    output.push_str("];\n");
    // Make wrong argument names and incomplete calls compilation errors.
    for (key, m) in en {
        if m.args.is_empty() {
            continue;
        }
        let field = key.replace('-', "_");
        writeln!(
            output,
            "#[allow(non_camel_case_types)] pub(crate) struct {field}<'a>{{"
        )
        .unwrap();
        for name in &m.args {
            writeln!(output, "pub {name}: fluent_bundle::FluentValue<'a>,").unwrap();
        }
        writeln!(output,"}} impl {field}<'_>{{ pub(crate) fn render(self)->String{{let mut args=fluent_bundle::FluentArgs::new();").unwrap();
        for name in &m.args {
            writeln!(output, "args.set({name:?},self.{name});").unwrap();
        }
        writeln!(output, "format_message({key:?},&args) }} }}").unwrap();
    }
    fs::write(out, output).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_duplicates_bad_syntax_and_wrong_arguments_but_allows_partial_coverage() {
        let mut en = Catalog::new();
        read_ftl(&mut en, "title = Document\nchanges = { $count } changes\n").unwrap();
        assert!(read_ftl(&mut en, "title = Other").is_err());
        assert!(read_ftl(&mut en, "invalid = {").is_err());
        let mut other = Catalog::new();
        read_ftl(&mut other, "changes = { $total } edits").unwrap();
        assert!(check("it", &other, &en).unwrap_err().contains("count"));
        other.clear();
        read_ftl(&mut other, "title = File").unwrap();
        assert_eq!(check("it", &other, &en).unwrap(), ["changes"]);
    }

    #[test]
    fn discovers_an_extra_folder_without_a_rust_registration() {
        let dir = tempfile::tempdir().unwrap();
        for (code, name) in [("en", "English"), ("fr", "French")] {
            let path = dir.path().join(code);
            fs::create_dir(&path).unwrap();
            fs::write(
                path.join("app.ftl"),
                format!("locale-code = {code}\nlocale-name = {name}\nhello = Hello\n"),
            )
            .unwrap();
        }
        let out = dir.path().join("generated.rs");
        generate(dir.path(), &out).unwrap();
        assert!(fs::read_to_string(out).unwrap().contains("French"));
    }
}
