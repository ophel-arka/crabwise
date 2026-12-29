//! Small, deterministic regressions for cases that can otherwise be hard to reproduce.
use crabwise_core::{
    Algorithm, AlignmentOptions, Document, Encoding, GrammarRegistry, Operation, Options, Profile,
    Rules, crc32,
    merge::{MergeOptions, RenderOptions, Resolution},
    table::{self, Config, Delimiter, Headers, Rows},
};
use std::borrow::Cow;

fn text(s: &str) -> Document {
    Document::decode(s.as_bytes().to_vec()).unwrap()
}

fn limited() -> Operation {
    Operation::new(4 << 20, 1_000_000)
}

#[test]
fn raw_keys_borrow_even_when_ignored_and_folded_keys_still_match() {
    // Every possible split through a four-byte scalar at a CRC chunk boundary.
    for cut in 0..=3 {
        let line = format!("{}🦀\t{}", "x".repeat(65536 - cut), "ò".repeat(35000));
        let doc = text(&line);
        let prepared = Rules::new(Options::default()).unwrap().prepare(&doc);
        let first = &prepared.lines[0];
        assert!(matches!(first.key, Cow::Borrowed(_)));
        assert_eq!(first.key, line);
        assert_eq!(first.crc, crc32(&line));
    }
    let rules = Rules::new(Options {
        profile: Profile::Rust,
        ignore_case: true,
        ..Default::default()
    })
    .unwrap();
    let doc = text("// 🦀\nß = \"Keep\"; // comment\n\n");
    let p = rules.prepare(&doc);
    assert!(matches!(p.lines[0].key, Cow::Borrowed("// 🦀")));
    assert_eq!(p.lines[0].canonical(), "");
    assert_eq!(p.lines[1].key, "SS = \"Keep\"; ");
    assert_eq!(p.lines[2].canonical(), "");
}

#[test]
fn expanded_case_key_is_charged_once() {
    // Greek iota with dialytika and tonos expands from two UTF-8 bytes to six.
    let doc = text("\u{390}");
    let raw = limited();
    Rules::new(Options::default())
        .unwrap()
        .prepare_in(&doc, &raw)
        .unwrap();
    let folded = limited();
    let rules = Rules::new(Options {
        ignore_case: true,
        ..Default::default()
    })
    .unwrap();
    let prepared = rules.prepare_in(&doc, &folded).unwrap();
    let key = &prepared.lines[0].key;
    assert_eq!(key, "Ι\u{308}\u{301}");
    assert_eq!(raw.remaining_bytes() - folded.remaining_bytes(), key.len());
}

#[test]
fn arbitrary_input_is_rejected_or_decodes_reversibly() {
    use Encoding::*;
    let encodings = [
        Utf8,
        Utf8Bom,
        Utf16Le,
        Utf16Be,
        Utf16LeNoBom,
        Utf16BeNoBom,
        Windows1252,
        Latin1,
        Latin9,
        Windows1250,
        Windows1251,
        Cp850,
        Cp437,
        ShiftJis,
        Gb18030,
    ];
    let mut state = 0x517cc1b7u32;
    for n in 0..256 {
        let mut bytes = vec![n as u8];
        for _ in 0..n % 51 {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            bytes.push((state >> 24) as u8);
        }
        for input in [&bytes[..1], &bytes] {
            for encoding in encodings {
                if let Ok(doc) = Document::decode_as_in(input.to_vec(), Some(encoding), &limited())
                {
                    assert_eq!(doc.to_bytes(), input, "{n}, {encoding:?}");
                    assert_eq!(doc.lines().collect::<String>(), doc.as_str());
                }
            }
        }
    }
    for bytes in [
        b"\xff\xfe\x00".as_slice(),
        b"\xfe\xff\xd8\x00",
        b"\xf0\x9f\xa6",
        b"x\0y",
    ] {
        assert!(Document::decode(bytes.to_vec()).is_err());
    }
}

#[test]
fn generated_csv_preserves_source_ranges_and_rejects_broken_quotes() {
    for sep in [',', '\t', ';', '|'] {
        let cfg = Config {
            delimiter: Delimiter::Char(sep),
            headers: Headers::No,
            rows: Rows::Position,
            ..Default::default()
        };
        for s in ["un\"quoted", "\"x\"z", "\"unterminated\n", "\"\"\""] {
            let doc = text(&format!("field{sep}{s}"));
            assert!(table::compare([&doc; 2], [false; 2], &cfg, &limited()).is_err());
        }
        for value in ["", "\"", "\n\r", "a,b|c;d\te", "a\r\n🦀\"中", "e\u{301}"] {
            let field = format!("\"{}\"", value.replace('"', "\"\""));
            for enc in [Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be] {
                let bytes = enc.encode(&format!("ò{sep}{field}{sep}\r\n")).unwrap();
                let doc = Document::decode(bytes.clone()).unwrap();
                let cmp = table::compare([&doc; 2], [false; 2], &cfg, &limited()).unwrap();
                assert!(!cmp.different());
                let cell = cmp.cell(0, 1, 0).unwrap();
                assert_eq!(cell.value, value);
                assert_eq!(
                    bytes[cell.source_bytes.clone()],
                    enc.encode(&field).unwrap()[enc.bom().len()..]
                );
                assert_eq!(cmp.cell(0, 2, 1).unwrap().value, "");
            }
        }
    }
}

#[test]
fn malformed_grammar_bundles_never_install_a_valid_prefix() {
    let mut registry = GrammarRegistry::default();
    let first = r#"{"name":"newgrammar","extensions":["xyz"]}"#;
    let valid = format!("[{first},{{\"name\":\"second\",\"extends\":\"newgrammar\"}}]");
    // Every incomplete UTF-8/JSON boundary, then invalid rules in a complete bundle.
    for n in 0..valid.len() {
        assert!(registry.add_json(&valid[..n]).is_err());
        assert!(registry.get("newgrammar").is_err());
    }
    for bad in ["(", ".*", "^", "x|", r"\b", "a{0,3}"] {
        let specs = format!(
            r#"[{first},{{"name":"broken","rules":[{{"kind":"token","element":"comment","pattern":{bad:?}}}]}}]"#
        );
        assert!(registry.add_json(&specs).is_err());
        assert!(registry.get("newgrammar").is_err());
    }
    registry.add_json(&valid).unwrap();
    assert!(registry.get("second").is_ok());
}

#[test]
fn independent_decisions_survive_undo_redo_and_block_partial_results() {
    let rules = Rules::new(Options::default()).unwrap();
    for eol in ["\n", "\r\n", "\r"] {
        let generate = |name| {
            (0..32)
                .map(|i| format!("{name}-{i}{eol}anchor-{i}{eol}same-{i}{eol}"))
                .collect::<String>()
        };
        let [base, left, right] = ["base", "ò", "🦀"].map(|s| text(&generate(s)));
        for algorithm in [
            Algorithm::Standard,
            Algorithm::Patience,
            Algorithm::Position,
            Algorithm::Myers,
        ] {
            let settings = MergeOptions {
                alignment: AlignmentOptions {
                    algorithm,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut merged = rules
                .merge_in(&base, &left, &right, settings, &limited())
                .unwrap();
            assert_eq!(merged.unresolved(), 32);
            for invalid in [0, 33, usize::MAX] {
                assert!(merged.resolve(invalid, Some(Resolution::Left)).is_err());
            }
            assert!(merged.resolve(1, Some(Resolution::Combine)).is_err());
            assert!(!merged.undo());
            let mut expected = String::new();
            for i in 0..32 {
                let (choice, name) = [
                    (Resolution::Base, "base"),
                    (Resolution::Left, "ò"),
                    (Resolution::Right, "🦀"),
                ][i % 3];
                expected.push_str(&format!("{name}-{i}{eol}anchor-{i}{eol}same-{i}{eol}"));
                merged.resolve(i + 1, Some(choice)).unwrap();
            }
            assert_eq!(
                merged.render(RenderOptions::default()).unwrap(),
                expected.as_bytes()
            );
            for n in 1..=32 {
                assert!(merged.undo());
                assert_eq!(merged.unresolved(), n);
                assert!(merged.render(RenderOptions::default()).is_err());
            }
            for _ in 0..32 {
                assert!(merged.redo());
            }
            assert_eq!(
                merged.render(RenderOptions::default()).unwrap(),
                expected.as_bytes()
            );
            assert!(!merged.redo());
        }
    }
}

#[test]
fn indexed_text_strips_only_its_own_ending() {
    let source = text("a\r\n\rβ\n🙂\r");
    assert_eq!(
        (0..source.line_count())
            .map(|i| source.line_text(i))
            .collect::<Vec<_>>(),
        ["a", "", "β", "🙂"]
    );
    let patch = source.into_patch_view();
    assert_eq!(patch.line_text(1), "\rβ");
    assert_eq!(text("no newline").line_text(0), "no newline");
}

#[test]
fn retaining_tokens_preserves_spans_and_honors_the_operation() {
    use crabwise_core::{Span, Stop};
    let op = Operation::bounded();
    assert_eq!(
        op.remaining_bytes(),
        Operation::DEFAULT_MEMORY_MIB * 1024 * 1024
    );
    let doc = text("/* comment\ncontinued */\nlet x = 1;\n");
    let rules = Rules::new(Options {
        profile: Profile::Rust,
        ..Default::default()
    })
    .unwrap();
    let charge = doc.line_count() * size_of::<Vec<Span>>();
    let exactly = Operation::new(charge, 10);
    let tokens = rules.prepare(&doc).into_spans(&exactly).unwrap();
    assert_eq!(
        tokens,
        rules
            .highlight_lines((0..doc.line_count()).map(|i| doc.line_text(i)), &op)
            .unwrap()
    );
    assert_eq!(exactly.remaining_bytes(), 0);
    assert_eq!(rules.prepare(&doc).into_spans(&exactly), Err(Stop::Memory));
    op.cancellation().cancel();
    assert_eq!(rules.prepare(&doc).into_spans(&op), Err(Stop::Cancelled));
}
