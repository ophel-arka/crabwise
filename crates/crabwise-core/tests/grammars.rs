use crabwise_core::{
    Algorithm, AlignmentOptions, Class, Document, Element, GrammarRegistry, Options, Priority,
    Profile, Rules, View,
};

fn doc(text: &str) -> Document {
    Document::decode(text.as_bytes().to_vec()).unwrap()
}

fn builtin(name: &str) -> Rules {
    let registry = GrammarRegistry::default();
    Rules::new(Options {
        profile: registry.profile(name).unwrap(),
        ..Default::default()
    })
    .unwrap()
}

fn class(rules: &Rules, a: &str, b: &str) -> Class {
    let (a, b) = (doc(a), doc(b));
    let comparison = rules
        .compare_with(
            &a,
            &b,
            View::default(),
            AlignmentOptions {
                algorithm: Algorithm::Position,
                ..Default::default()
            },
        )
        .unwrap();
    comparison.edits[0].class
}

#[test]
fn routes_all_builtins_and_preserves_plain_fallback() {
    let reg = GrammarRegistry::default();
    assert_eq!(reg.iter().count(), 19);
    for grammar in reg.iter() {
        let p = reg.profile(&grammar.name).unwrap();
        assert_eq!(serde_json::to_value(&p).unwrap(), grammar.name);
        for ext in &grammar.extensions {
            let ext = ext.replace('*', "book").to_ascii_uppercase();
            assert_eq!(Profile::for_extension(&ext), p, "{ext}");
        }
    }
    for ext in ["go", "jsx", "scss", "xyz", "cp", ""] {
        assert_eq!(Profile::for_extension(ext), Profile::Plain);
    }
    assert_eq!(Profile::for_extension(".Cs"), Profile::CSharp);
    assert_eq!(Profile::for_extension(".RS"), Profile::Rust);
    assert_eq!(reg.profile("rs").unwrap(), Profile::Rust);
    assert_eq!(Profile::for_extension("tsx"), Profile::TypeScript);
    assert_eq!(Profile::for_extension(".CSS"), Profile::Css);
    for alias in ["cs", "c#"] {
        assert_eq!(reg.profile(alias).unwrap(), Profile::CSharp);
    }
    for alias in ["ts", "tsx"] {
        assert_eq!(reg.profile(alias).unwrap(), Profile::TypeScript);
    }
    assert_eq!(reg.profile("c++").unwrap(), Profile::Cpp);
    assert!(reg.profile("unknown").is_err());
}

#[test]
fn lexical_roles_are_reported_for_every_format() {
    use Element::*;
    for (profile, text, expected) in [
        ("bash", "$HOME", EnvironmentVar),
        ("cpp", "#include", Directive),
        ("csharp", "#nullable", Directive),
        ("csharp", "record", Keyword),
        ("csharp", "@class", Identifier),
        ("csharp", "0b1000_0110u", Number),
        ("typescript", "satisfies", Keyword),
        ("typescript", r"/[/*]test\/path/gi", String),
        ("typescript", "@core.Component", Directive),
        ("typescript", "123_456n", Number),
        ("css", "@media", Directive),
        ("css", "--theme-accent", EnvironmentVar),
        ("css", "background-color", Keyword),
        ("css", "#ff4488cc", Number),
        ("css", "1.25rem", Number),
        ("cobol", "000123", LineNumber),
        ("dfm", "'it''s'", String),
        ("pascal", "{$IFDEF DEBUG}", Directive),
        ("html", "&amp;", Keyword),
        ("java", "class", Keyword),
        ("javascript", "/test/gi", String),
        ("perl", "q{#}", String),
        ("python", "  ", Comment),
        ("reg", "dword", Keyword),
        ("sql", "@@id", Identifier),
        ("vb", "&HDEAD", Number),
        ("xml", "<!-- x -->", Comment),
        ("xml", "<ns:résumé", Keyword),
        ("xml", "</ns:résumé", Keyword),
        ("xml", "&amp;", Directive),
        ("rust", "fn", Keyword),
        ("rust", "usize", Keyword),
        ("rust", "r#match", Identifier),
        ("rust", "'a", Lifetime),
        ("rust", "'è'", String),
        ("rust", "println!", Directive),
        ("rust", "0xff_u8", Number),
        ("rust", "->", Operator),
    ] {
        let d = doc(text);
        let rules = builtin(profile);
        let p = rules.prepare(&d);
        assert_eq!(p.lines[0].spans.len(), 1, "{profile}");
        assert_eq!(p.lines[0].spans[0].element, expected, "{profile}");
    }
}

#[test]
fn grammar_importance_is_separate_from_strings_and_file_bytes() {
    for (name, marker) in [
        ("cpp", "//"),
        ("csharp", "//"),
        ("typescript", "//"),
        ("css", "/*"),
        ("java", "//"),
        ("javascript", "//"),
        ("python", "#"),
        ("perl", "#"),
        ("reg", ";"),
        ("sql", "--"),
        ("vb", "'"),
        ("pascal", "//"),
        ("xml", "<!--"),
        ("rust", "//"),
        ("html", "<!--"),
        ("cobol", "000100*"),
    ] {
        let (a, b) = (format!("{marker} left"), format!("{marker} right"));
        assert_eq!(class(&builtin(name), &a, &b), Class::Unimportant, "{name}");
        let opt = Options {
            profile: GrammarRegistry::default().profile(name).unwrap(),
            keep_comments: true,
            ..Default::default()
        };
        assert_eq!(
            class(&Rules::new(opt).unwrap(), &a, &b),
            Class::Important,
            "{name}"
        );
    }
    assert_eq!(class(&builtin("bash"), "# abc", "# def"), Class::Important);
    assert_eq!(
        class(&builtin("cpp"), "\"//abc\"", "\"//def\""),
        Class::Important
    );
    assert_eq!(
        class(&builtin("sql"), "select abc", "SELECT ABC"),
        Class::Unimportant
    );
    assert_eq!(
        class(&builtin("sql"), "select 'abc'", "SELECT 'ABC'"),
        Class::Important
    );
    assert_eq!(class(&builtin("python"), "if", "IF"), Class::Important);
}

#[test]
fn builtins_never_drop_utf8_bytes_or_reuse_a_documents_state() {
    let text = "  àm /* hello\t世界\r\n🚀\n\n\"a\\\"b\"#h\r'α'  <!-- 🦀 -->\n(*\n*/\t";
    let doc1 = doc(text);
    for spec in GrammarRegistry::default().iter() {
        let rules = builtin(&spec.name);
        let prepared = rules.prepare(&doc1);
        for line in &prepared.lines {
            let mut end = 0;
            for span in &line.spans {
                assert_eq!(span.range.start, end);
                assert!(
                    span.range.end > span.range.start && line.text.is_char_boundary(span.range.end)
                );
                end = span.range.end;
            }
            assert_eq!(end, line.text.len());
        }
        let again = rules.prepare(&doc1);
        assert_eq!(
            serde_json::to_value(&prepared).unwrap(),
            serde_json::to_value(&again).unwrap()
        );
    }
}

#[test]
fn comment_delimiters_inside_literals_keep_their_significance() {
    for (profile, source, comment) in [
        (
            "csharp",
            "var s = $@\"naïve \"\"α\"\"\n// old\"; // note",
            "// note",
        ),
        (
            "csharp",
            "var s = \"\"\"\n/* old */\n\"\"\"; /* note */",
            "/* note */",
        ),
        (
            "csharp",
            r#"var s = $""""
""" // old
""""; // note"#,
            "// note",
        ),
        (
            "typescript",
            "const s = `a\\`\n// old ${n}`; // note",
            "// note",
        ),
        (
            "css",
            "a { background: url(\"https://cdn/a/*old*/\"); } /* note */",
            "/* note */",
        ),
    ] {
        let rules = builtin(profile);
        let document = doc(source);
        let prepared = rules.prepare(&document);
        let mut comments = Vec::new();
        let mut found = false;
        for line in &prepared.lines {
            for span in &line.spans {
                let text = &line.text[span.range.clone()];
                if text.contains("old") {
                    assert_eq!(span.element, Element::String, "{profile}: {text}");
                    found = true;
                }
                if span.element == Element::Comment {
                    comments.push(text);
                }
            }
        }
        assert!(found, "{profile}: {source}");
        assert_eq!(comments, [comment], "{profile}: {source}");
    }
    for (profile, source) in [
        ("csharp", r#"var s = $"// old";"#),
        ("typescript", "const s = `/* old */`;"),
        ("css", r#"a { content: "/* old */"; }"#),
    ] {
        assert_eq!(
            class(&builtin(profile), source, &source.replace("old", "new")),
            Class::Important
        );
    }
    assert_eq!(
        class(&builtin("css"), "--Theme: red", "--theme: red"),
        Class::Important
    );
    for text in ["a / b // old", "a/b// old", "a/b/* old */"] {
        assert_eq!(
            class(&builtin("typescript"), text, &text.replace("old", "new")),
            Class::Unimportant,
            "{text}"
        );
    }
}

#[test]
fn xml_tags_attributes_and_prose_keep_their_context_across_lines() {
    let rules = builtin("xml");
    let d = doc(
        "<?xml version=\"1.0\"?>\n<ns:item\n  xml:lang='en' title=\"a > b\"\n  data-id='a > b'>water's edge &amp; salt</ns:item>\n<!-- <fake/> -->",
    );
    let p = rules.prepare(&d);
    let tokens = |element| {
        p.lines
            .iter()
            .flat_map(|line| {
                line.spans
                    .iter()
                    .filter(move |s| s.element == element)
                    .map(|s| &line.text[s.range.clone()])
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(tokens(Element::Keyword), ["<ns:item", "</ns:item"]);
    assert_eq!(
        tokens(Element::Attribute),
        ["version", "xml:lang", "title", "data-id"]
    );
    assert_eq!(tokens(Element::Directive), ["<?xml", "&amp;"]);
    assert_eq!(
        tokens(Element::String).concat(),
        "\"1.0\"'en'\"a > b\"'a > b'"
    );
    assert_eq!(tokens(Element::Comment), ["<!-- <fake/> -->"]);
    assert!(tokens(Element::Text).contains(&"water"));
}

#[test]
fn extended_xml_keeps_attributes_quoted_and_cdata_literal() {
    let mut registry = GrammarRegistry::default();
    registry
        .add_json(r#"{"name":"layout","extends":"xml","extensions":["layout"]}"#)
        .unwrap();
    let rules = Rules::with_registry(
        Options {
            profile: registry.profile("layout").unwrap(),
            ..Default::default()
        },
        &registry,
    )
    .unwrap();
    let d =
        doc("<a inches='12\"' title=\"it's\nfine\"><![CDATA[<fake k='x'/>\n<ignored/>]]><b/></a>");
    let p = rules.prepare(&d);
    let spans = p
        .lines
        .iter()
        .flat_map(|line| {
            line.spans
                .iter()
                .map(|s| (&line.text[s.range.clone()], s.element))
        })
        .collect::<Vec<_>>();
    for pair in [
        ("inches", Element::Attribute),
        ("title", Element::Attribute),
        ("fine", Element::String),
        ("<fake", Element::Text),
        ("<ignored", Element::Text),
        ("<b", Element::Keyword),
        ("</a", Element::Keyword),
    ] {
        assert!(spans.contains(&pair), "{pair:?}: {spans:?}");
    }
}

#[test]
fn rust_keywords_do_not_escape_raw_strings_or_nested_comments() {
    let r = builtin("rust");
    let d = doc("pub fn f<'a>() {\nlet x = r##\"/*\nfn //\"##;\n/* fn /* let */ pub */ return;\n}");
    let p = r.prepare(&d);
    let keywords = p
        .lines
        .iter()
        .flat_map(|line| {
            line.spans
                .iter()
                .filter(|s| s.element == Element::Keyword)
                .map(|s| &line.text[s.range.clone()])
        })
        .collect::<Vec<_>>();
    assert_eq!(keywords, ["pub", "fn", "let", "return"]);
    assert_eq!(p.lines[2].spans[0].element, Element::String);
    assert_eq!(p.lines[3].spans[0].element, Element::Comment);
}

#[test]
fn fixed_columns_follow_characters_and_keyword_lookup_uses_the_whole_name() {
    let r = builtin("cobol");
    let prefix = "ü".repeat(72);
    assert_eq!(
        class(
            &r,
            &format!("{prefix}12345678"),
            &format!("{prefix}ABCDEFGH")
        ),
        Class::Unimportant
    );
    assert_eq!(
        class(&r, &format!("{prefix}12345678"), &prefix),
        Class::Important
    );
    assert_eq!(
        class(&r, "000001 MOVE A", "000002 MOVE A"),
        Class::Unimportant
    );
    assert_eq!(class(&r, "MOVE", "move"), Class::Important);
    assert_eq!(class(&r, "TEST-DATA", "test-data"), Class::Unimportant);
}

#[test]
fn ordered_priorities_are_attached_to_the_original_text() {
    for (profile, text, expected) in [
        (Profile::Dfm, "  object MyForm: TForm", 2050),
        (Profile::Pascal, "TChild = class(TBase)", 2050),
        (Profile::Pascal, "  procedure Execute;", 1050),
        (Profile::Pascal, "begin", 60),
        (Profile::Pascal, "end;", 60),
        (Profile::Vb, "Private Static Sub (a)", 1050),
    ] {
        let opts = Options {
            profile,
            ..Default::default()
        };
        let d = doc(text);
        assert_eq!(
            Rules::new(opts.clone()).unwrap().prepare(&d).lines[0].weight,
            expected
        );
        let rules = Rules::new(Options {
            weights: vec![(Priority::Wp5, ".".into())],
            ..opts
        })
        .unwrap();
        assert_eq!(rules.prepare(&d).lines[0].weight, 10050);
    }
}

#[test]
fn bundles_extend_and_override_only_the_local_registry() {
    let mut reg = GrammarRegistry::default();
    reg.add_json(
        r#"[
        {"name":"demo","extends":"cpp","extensions":["c","src*"],
         "rules":[{"kind":"region","element":"comment","start":"«","end":"»","multiline":true}],
         "weights":[["wp3","^unit"]]},
        {"name":"strict","extends":"demo","ignore":[],"fold_case":["identifier"]}]"#,
    )
    .unwrap();
    assert_eq!(reg.for_extension("src2").name(), "demo");
    assert_eq!(reg.for_extension("C").name(), "demo");
    assert_eq!(Profile::for_extension("c"), Profile::Cpp);
    let load = |name| {
        Rules::with_registry(
            Options {
                profile: reg.profile(name).unwrap(),
                ..Default::default()
            },
            &reg,
        )
        .unwrap()
    };
    let d = doc("unit «abc\n世界»\n// next");
    let r = load("demo");
    let p = r.prepare(&d);
    assert_eq!(p.lines[0].canonical(), "unit ");
    assert_eq!(p.lines[0].weight, 1050);
    assert!(!p.lines[1].significant && !p.lines[2].significant);
    let strict = load("strict");
    assert!(strict.prepare(&d).lines[1].significant);
    assert_eq!(class(&strict, "value", "Value"), Class::Unimportant);
    assert_eq!(class(&strict, "// old", "// new"), Class::Important);
}

#[test]
fn validation_rejects_nonprogress_ambiguous_routes_and_invalid_bundles() {
    let mut registry = GrammarRegistry::default();
    for spec in [
        r#"{"name":"bad","rules":[{"kind":"region","element":"string","start":"x","end":"$"}]}"#,
        r#"{"name":"bad","rules":[{"kind":"token","element":"comment","pattern":"\\b"}]}"#,
        r#"{"name":"bad","rules":[{"kind":"token","element":"comment","pattern":"["}]}"#,
        r#"{"name":"bad","rules":[{"kind":"columns","element":"text","first":0,"last":7}]}"#,
        r#"{"name":"bad","rules":[{"kind":"words","element":"keyword","pattern":"x","words":[]}]}"#,
        r#"{"name":"bad","rules":[{"kind":"token","element":"text","pattern":"x","typo":1}]}"#,
        r#"{"name":"bad","weights":[["wp6","x"]]}"#,
        r#"{"name":"cpp"}"#,
        r#"{"name":"bad","extends":"missing"}"#,
        r#"{"name":"bad","extensions":["*.x"]}"#,
        r#"[{"name":"good","extensions":["bar*"]},{"name":"bad","extensions":["bar1"]}]"#,
        r#"[{"name":"good"},{"name":"good"}]"#,
        "[]",
    ] {
        assert!(registry.add_json(spec).is_err(), "{spec}");
        assert_eq!(registry.iter().count(), 19);
    }
}
