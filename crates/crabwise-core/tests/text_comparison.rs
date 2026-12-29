use crabwise_core::{
    Class, Document, EditKind, Element, Encoding, Ending, Options, Outcome, Pairing, Priority,
    Profile, Rules, TextError, View, crc32, inline_diff,
};
use unicode_segmentation::UnicodeSegmentation;

fn doc(text: &str) -> Document {
    Document::decode(text.as_bytes().to_vec()).unwrap()
}

fn rust() -> Options {
    Options {
        profile: Profile::Rust,
        ..Options::default()
    }
}

fn outcome(options: Options, x: &str, y: &str) -> Outcome {
    Rules::new(options)
        .unwrap()
        .compare(&doc(x), &doc(y), View::default())
        .outcome
}

fn encoded(text: &str, enc: Encoding) -> Vec<u8> {
    let mut bytes = enc.bom().to_vec();
    match enc {
        Encoding::Utf16Le => bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes)),
        Encoding::Utf16Be => bytes.extend(text.encode_utf16().flat_map(u16::to_be_bytes)),
        _ => bytes.extend(text.as_bytes()),
    }
    bytes
}

#[test]
fn d06_all_encodings_and_endings_round_trip_in_every_profile() {
    let text = "sauté\t🙂\r\n\nA\rB\nlast";
    for enc in [
        Encoding::Utf8,
        Encoding::Utf8Bom,
        Encoding::Utf16Le,
        Encoding::Utf16Be,
    ] {
        for input in [text, "", "\r", "\n\r\n\r", "🦀\n"] {
            let raw = encoded(input, enc);
            let d = Document::decode(raw.clone()).unwrap();
            assert_eq!(d.encoding(), enc);
            assert_eq!(d.to_bytes(), raw);
            assert_eq!(d.as_str(), input);
            assert_eq!(d.has_bom(), enc != Encoding::Utf8);
            for profile in [
                Profile::Plain,
                Profile::Java,
                Profile::Python,
                Profile::Rust,
                Profile::JavaScript,
            ] {
                let rules = Rules::new(Options {
                    profile,
                    ignore_case: true,
                    ignore_inner_space: true,
                    ..Default::default()
                })
                .unwrap();
                let p = rules.prepare(&d);
                let mut pos = enc.bom().len();
                for line in p.lines {
                    let bytes = encoded(&format!("{}{}", line.text, line.ending.as_str()), enc);
                    assert_eq!(line.source_bytes.start, pos);
                    assert_eq!(&raw[line.source_bytes.clone()], &bytes[enc.bom().len()..]);
                    pos = line.source_bytes.end;
                }
                assert_eq!(pos, raw.len());
            }
        }
        let other = Document::decode(encoded(text, enc)).unwrap();
        assert_eq!(
            (0..other.line_count())
                .map(|i| other.ending(i))
                .collect::<Vec<_>>(),
            [
                Ending::CrLf,
                Ending::Lf,
                Ending::Cr,
                Ending::Lf,
                Ending::Missing
            ]
        );
        let rules = Rules::new(Options::default()).unwrap();
        let plain = doc(text);
        let report = rules.compare(&plain, &other, View::default());
        assert_eq!(report.encoding_changed, enc != Encoding::Utf8);
        assert_eq!(report.edits.len(), 1);
        assert_eq!(report.edits[0].class, Class::Equal);
        assert_eq!(report.different(), enc != Encoding::Utf8);
        assert!(
            !rules
                .compare(
                    &plain,
                    &other,
                    View {
                        ignore_unimportant: true,
                        ..Default::default()
                    }
                )
                .different()
        );
    }
    assert_eq!(doc("\u{feff}\u{feff}x").as_str(), "\u{feff}x");
}

#[test]
fn d07_rejects_malformed_text_with_byte_offsets() {
    for (bytes, expected) in [
        (vec![0xff, 0xfe, 65], TextError::InvalidUtf16(2)),
        (vec![0xff, 0xfe, 65, 0, 0, 0xd8], TextError::InvalidUtf16(4)),
        (vec![0xfe, 0xff, 0xdc, 0], TextError::InvalidUtf16(2)),
        (vec![0xff, 0xfe, 0, 0xd8, 66, 0], TextError::InvalidUtf16(2)),
        (
            vec![0xfe, 0xff, 0xd8, 0x3d, 0xde, 0x42, 0, 0],
            TextError::Nul(6),
        ),
        (vec![0xef, 0xbb, 0xbf, 0], TextError::Nul(3)),
        (vec![1, 0xc0, 0xaf], TextError::InvalidUtf8(1)),
    ] {
        assert_eq!(Document::decode(bytes).unwrap_err(), expected);
    }
}

#[test]
fn d08_graphemes_are_indivisible_and_offsets_are_utf8() {
    let (a, b) = ("sauté\t👩‍💻🙂", "saute\u{301}\t👩‍🔬🙂");
    assert_eq!(outcome(Options::default(), a, b), Outcome::Different);
    let mut last = (0, 0);
    for e in inline_diff(a, b) {
        assert_eq!(last, (e.left.start, e.right.start));
        last = (e.left.end, e.right.end);
        for (text, end) in [(a, last.0), (b, last.1)] {
            assert!(end == text.len() || text.grapheme_indices(true).any(|(i, _)| i == end));
        }
        if e.kind == EditKind::Equal {
            assert_eq!(&a[e.left], &b[e.right]);
        }
    }
    assert_eq!(last, (a.len(), b.len()));
    let big = "🦀".repeat(5000);
    let spans = inline_diff(&big, "x");
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0].left, 0..big.len());
}

#[test]
fn d09_only_hidden_changes_may_clear_the_exit_code() {
    let (a, b) = (doc("A \nB\r\n"), doc("A\nB\n"));
    let rules = Rules::new(Options {
        ignore_trailing_space: true,
        ..Default::default()
    })
    .unwrap();
    let view = View {
        ignore_unimportant: true,
        inline: true,
        ..Default::default()
    };
    let c = rules.compare(&a, &b, view);
    assert!(c.different());
    assert!(!c.edits[0].visible && c.edits[0].inline.is_some());
    assert!(c.edits[1].visible);
    assert_eq!(c.left.lines[0].text, "A ");
    let rules = Rules::new(Options {
        ignore_trailing_space: true,
        ignore_eol: true,
        ..Default::default()
    })
    .unwrap();
    assert!(rules.compare(&a, &b, View::default()).different());
    assert!(!rules.compare(&a, &b, view).different());
}

#[test]
fn p01_crc_vectors_and_a_true_collision() {
    for (s, value) in [
        ("", 0xffffffff),
        ("A", 0x57449344),
        ("a", 0xc2c0b7e6),
        ("é", 0x319aa5a5),
        ("🙂", 0xfc44b643),
    ] {
        assert_eq!(crc32(s), value);
    }
    let (x, y) = ("e77079cd671a", "4b8cec43926f");
    assert_eq!(crc32(x), 0xa0302162);
    assert_eq!(crc32(x), crc32(y));
    let (a, b) = (doc(x), doc(y));
    let rules = Rules::new(Options::default()).unwrap();
    let c = rules.compare(
        &a,
        &b,
        View {
            pairing: Pairing::Separate,
            ..Default::default()
        },
    );
    assert_eq!(c.edits.len(), 2);
    assert_eq!(c.edits[0].edit.kind, EditKind::Delete);
}

#[test]
fn p02_p03_empty_ignored_significant_and_first_matching_weight() {
    let d = doc("\n// ignored\ncode\nfn run() {}\npub struct T;\n");
    let weights = |options| {
        Rules::new(options)
            .unwrap()
            .prepare(&d)
            .lines
            .into_iter()
            .map(|l| l.weight)
            .collect::<Vec<_>>()
    };
    assert_eq!(weights(rust()), [2, 31, 70, 250, 1050]);
    let mut options = Options {
        weights: vec![
            (Priority::Wp2, "ignored|code".into()),
            (Priority::Wp5, "code".into()),
        ],
        ..rust()
    };
    assert_eq!(weights(options.clone()), [2, 130, 250, 250, 1050]);
    options.weights.reverse();
    assert_eq!(weights(options)[2], 10050);
}

#[test]
fn p04_fallback_keys_and_classification_are_independent() {
    let (a, b) = (doc("// one"), doc("// two"));
    let rules = Rules::new(rust()).unwrap();
    let c = rules.compare(&a, &b, View::default());
    let first = &c.left.lines[0];
    assert!(!first.significant);
    assert_eq!(first.similarity_text(), "// one");
    assert_ne!(first.key, c.right.lines[0].key);
    assert_eq!(c.edits[0].class, Class::Unimportant);
    assert_eq!(
        outcome(
            Options {
                keep_comments: true,
                ..rust()
            },
            "// one",
            "// two"
        ),
        Outcome::Different
    );
}

#[test]
fn p05_case_folding_keeps_similarity_text_and_protects_strings() {
    let options = Options {
        ignore_case: true,
        ..rust()
    };
    let rules = Rules::new(options.clone()).unwrap();
    let a = doc("Foo café");
    let p = rules.prepare(&a);
    assert_eq!(p.lines[0].similarity_text(), "Foo café");
    assert_eq!(p.lines[0].key, "FOO CAFÉ");
    assert_eq!(
        outcome(options.clone(), "Foo café", "foo CAFÉ"),
        Outcome::Equivalent
    );
    assert_eq!(
        outcome(options.clone(), "Straße", "STRASSE"),
        Outcome::Equivalent
    );
    assert_eq!(outcome(options, "\"Foo\"", "\"foo\""), Outcome::Different);
}

#[test]
fn p06_spaces_and_orphans_are_independent() {
    for (i, (a, b)) in [("\ta", "a"), ("a b", "ab"), ("a\t", "a")]
        .into_iter()
        .enumerate()
    {
        for j in 0..3 {
            let options = Options {
                ignore_leading_space: j == 0,
                ignore_inner_space: j == 1,
                ignore_trailing_space: j == 2,
                ..Default::default()
            };
            assert_eq!(
                outcome(options, a, b),
                if i == j {
                    Outcome::Equivalent
                } else {
                    Outcome::Different
                }
            );
        }
    }
    let mut options = Options {
        ignore_leading_space: true,
        ..rust()
    };
    assert_eq!(outcome(options.clone(), "", " \t\n"), Outcome::Different);
    options.ignore_unimportant_orphans = true;
    for text in [" \t\n", "// note\n"] {
        assert_eq!(outcome(options.clone(), "", text), Outcome::Equivalent);
    }
    assert_eq!(outcome(options, "", "code\n"), Outcome::Different);
    assert_eq!(
        outcome(
            Options {
                ignore_blank_lines: true,
                ..Default::default()
            },
            "",
            "\n"
        ),
        Outcome::Equivalent
    );
}

#[test]
fn p07_substitutions_keep_original_spans_and_skip_ignored_comments() {
    let (a, b) = (doc("id=12 // 34"), doc("id=N // 56"));
    let options = Options {
        substitutions: vec![
            (r"\d+ //".into(), "X".into()),
            (r"\d+".into(), "N".into()),
            ("12".into(), "Z".into()),
        ],
        ..rust()
    };
    let rules = Rules::new(options).unwrap();
    let c = rules.compare(&a, &b, View::default());
    assert_eq!(c.edits[0].class, Class::Substitution);
    let line = &c.left.lines[0];
    assert_eq!(line.substitutions.len(), 1);
    assert_eq!(line.substitutions[0].rule, 1);
    assert_eq!(line.substitutions[0].range, 3..5);
    assert_eq!(line.key, "id=12 ");
    assert_eq!(line.effective(), "id=N ");
    assert_eq!(line.text, "id=12 // 34");
    for pattern in [r"(x)\1", "(?=x)", "a*"] {
        assert!(
            Rules::new(Options {
                substitutions: vec![(pattern.into(), "x".into())],
                ..Default::default()
            })
            .is_err()
        );
    }
}

#[test]
fn p07_lexer_preserves_nested_comments_raw_strings_and_lifetimes() {
    let d = doc("let s = \"//\"; /* a\n/* b */ c\n*/ f::<'a>(); // d\nr#\"/* //\"# + 1");
    let rules = Rules::new(rust()).unwrap();
    let lines = rules.prepare(&d).lines;
    assert_eq!(lines[0].key, "let s = \"//\"; ");
    assert!(!lines[1].significant);
    assert_eq!(lines[2].key, " f::<'a>(); ");
    assert_eq!(lines[3].key, "r#\"/* //\"# + 1");
    assert_eq!(lines[3].spans[0].element, Element::String);
    for l in lines {
        let mut i = 0;
        for span in l.spans {
            assert_eq!(span.range.start, i);
            assert!(l.text.is_char_boundary(span.range.end));
            i = span.range.end;
        }
        assert_eq!(i, l.text.len());
    }
}

#[test]
fn logical_orphans_follow_the_paired_part() {
    let (a, b) = (doc("A\nB\n"), doc("C\n"));
    let rules = Rules::new(Options::default()).unwrap();
    let c = rules.compare(
        &a,
        &b,
        View {
            pairing: Pairing::Separate,
            ..Default::default()
        },
    );
    assert_eq!(
        c.edits.iter().map(|r| r.edit.kind).collect::<Vec<_>>(),
        [EditKind::Delete, EditKind::Insert, EditKind::Delete]
    );
    assert_eq!(c.edits[2].edit.left, 1..2);
    assert_eq!(c.edits[2].edit.right, 1..1);
}

#[test]
fn python_absorbs_spaces_before_comments_but_java_and_js_do_not() {
    for (profile, marker, expected) in [
        (Profile::Python, "#", Outcome::Equivalent),
        (Profile::Java, "//", Outcome::Different),
        (Profile::JavaScript, "//", Outcome::Different),
    ] {
        let options = Options {
            profile,
            ..Default::default()
        };
        assert_eq!(
            outcome(options.clone(), "x", &format!("x  {marker} new")),
            expected
        );
        assert_eq!(
            outcome(
                options.clone(),
                &format!("\"{marker} a\""),
                &format!("\"{marker} b\"")
            ),
            Outcome::Different
        );
        let a = doc(&format!("x {marker} old\na\n"));
        let b = doc(&format!("b\nx {marker} old\nx {marker} new\nc\n"));
        let rules = Rules::new(options).unwrap();
        let c = rules.compare(
            &a,
            &b,
            View {
                pairing: Pairing::Separate,
                ..Default::default()
            },
        );
        assert!(c.edits.iter().any(|e| e.class == Class::Unimportant
            && e.edit.left == (0..1)
            && e.edit.right == (2..3)));
    }
}
