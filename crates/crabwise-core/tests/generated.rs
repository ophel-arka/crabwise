use crabwise_core::merge::{ConflictPolicy, MergeOptions, RenderOptions};
use crabwise_core::{
    Algorithm, AlignmentOptions, Class, Document, Edit, EditKind, Options, Pairing, Profile, Rules,
    View,
};
use std::ops::Range;

const ALGORITHMS: [Algorithm; 4] = [
    Algorithm::Standard,
    Algorithm::Myers,
    Algorithm::Patience,
    Algorithm::Position,
];

fn document(text: &str) -> Document {
    Document::decode(text.as_bytes().to_vec()).unwrap()
}

// A fixed seed and wrapping arithmetic make each failed case reproducible.
fn samples() -> impl Iterator<Item = (String, String, String)> {
    let mut state = 0x6ab2_1903u32;
    let mut next = move || {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        state >> 16
    };
    (0..48).map(move |case| {
        let lines = [
            "",
            "repeat",
            "sauté 🦀",
            "e\u{301}",
            "repeat",
            "\tFoo ",
            "// old",
            "# note",
        ];
        let endings = ["\n", "\r\n", "\r"];
        let mut parts = Vec::new();
        for _ in 0..case % 9 {
            parts.push(format!(
                "{}{}",
                lines[next() as usize % lines.len()],
                endings[next() as usize % endings.len()]
            ));
        }
        let base = parts.concat();
        let mut changed = parts.clone();
        let position = next() as usize % (changed.len() + 1);
        changed.insert(position, "// new\r\n".into());
        if changed.len() > 2 {
            changed.remove(next() as usize % changed.len());
        }
        if case % 2 == 0 {
            changed.push("tail 🦀".into());
        }
        let filtered = base.replace("Foo ", "foo\t").replace("// old", "// new");
        (base, changed.concat(), filtered)
    })
}

fn profiles() -> [Options; 3] {
    [
        Options::default(),
        Options {
            profile: Profile::Rust,
            ignore_case: true,
            ignore_trailing_space: true,
            ignore_eol: true,
            ..Default::default()
        },
        Options {
            profile: Profile::Python,
            ignore_blank_lines: true,
            ignore_leading_space: true,
            ignore_inner_space: true,
            ignore_unimportant_orphans: true,
            ..Default::default()
        },
    ]
}

fn advance(range: &Range<usize>, cursor: &mut usize, limit: usize) {
    assert_eq!(range.start, *cursor);
    assert!(range.start <= range.end && range.end <= limit);
    *cursor = range.end;
}

// Apply the changed hunks against the untouched source, symmetrically in both directions.
fn apply_patch(source: &Document, target: &Document, edits: &[Edit], reverse: bool) -> String {
    let mut result = String::new();
    let mut cursor = 0;
    for edit in edits.iter().filter(|edit| edit.kind != EditKind::Equal) {
        let (old, new) = if reverse {
            (&edit.right, &edit.left)
        } else {
            (&edit.left, &edit.right)
        };
        result.push_str(source.slice(cursor..old.start));
        result.push_str(target.slice(new.clone()));
        cursor = old.end;
    }
    result.push_str(source.slice(cursor..source.line_count()));
    result
}

#[test]
fn generated_comparisons_cover_and_reconstruct_both_originals() {
    for (number, (base, changed, filtered)) in samples().enumerate() {
        let a = document(&base);
        for b in [document(&changed), document(&filtered)] {
            for options in profiles() {
                let rules = Rules::new(options).unwrap();
                for algorithm in ALGORITHMS {
                    let settings = AlignmentOptions {
                        algorithm,
                        ..Default::default()
                    };
                    for pairing in [Pairing::ByPosition, Pairing::Separate] {
                        let view = View {
                            pairing,
                            ignore_unimportant: true,
                            inline: true,
                        };
                        let compare = || rules.compare_with(&a, &b, view, settings).unwrap();
                        let result = compare();
                        assert_eq!(
                            serde_json::to_value(&result).unwrap(),
                            serde_json::to_value(compare()).unwrap(),
                            "case {number}, {algorithm:?}"
                        );
                        let mut cursor = [0, 0];
                        for row in &result.edits {
                            let edit = &row.edit;
                            advance(&edit.left, &mut cursor[0], a.line_count());
                            advance(&edit.right, &mut cursor[1], b.line_count());
                            assert!(!edit.left.is_empty() || !edit.right.is_empty());
                            if row.class == Class::Equal {
                                assert_eq!(a.slice(edit.left.clone()), b.slice(edit.right.clone()));
                            }
                        }
                        assert_eq!(cursor, [a.line_count(), b.line_count()]);
                        let edits: Vec<_> = result.edits.into_iter().map(|row| row.edit).collect();
                        assert_eq!(
                            apply_patch(&a, &b, &edits, false),
                            b.as_str(),
                            "case {number}, {algorithm:?}"
                        );
                        assert_eq!(
                            apply_patch(&b, &a, &edits, true),
                            a.as_str(),
                            "case {number}, {algorithm:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn generated_merges_preserve_exact_agreement_and_input_ranges() {
    for (number, (base, changed, filtered)) in samples().enumerate() {
        let base = document(&base);
        for revision in [document(&changed), document(&filtered)] {
            for options in profiles() {
                let rules = Rules::new(options).unwrap();
                for algorithm in ALGORITHMS {
                    let settings = MergeOptions {
                        alignment: AlignmentOptions {
                            algorithm,
                            ..Default::default()
                        },
                        conflicts: ConflictPolicy::Direct,
                        ..Default::default()
                    };
                    for (left, right) in [
                        (&base, &revision),
                        (&revision, &base),
                        (&revision, &revision),
                    ] {
                        let merge = || rules.merge(&base, left, right, settings).unwrap();
                        let result = merge();
                        assert_eq!(result.unresolved(), 0, "case {number}, {algorithm:?}");
                        assert_eq!(
                            result.render(RenderOptions::default()).unwrap(),
                            revision.to_bytes(),
                            "case {number}, {algorithm:?}"
                        );
                        assert_eq!(
                            serde_json::to_value(&result).unwrap(),
                            serde_json::to_value(merge()).unwrap()
                        );
                        let docs = [&base, left, right];
                        let mut cursor = [0; 3];
                        let mut rows = 0;
                        let mut rebuilt: [String; 3] = Default::default();
                        for section in result.sections() {
                            advance(&section.rows, &mut rows, result.stats().rows);
                            assert!(!section.rows.is_empty());
                            for (i, range) in [
                                &section.ranges.base,
                                &section.ranges.left,
                                &section.ranges.right,
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                advance(range, &mut cursor[i], docs[i].line_count());
                                assert!(range.is_empty() || range.len() == section.rows.len());
                                rebuilt[i].push_str(docs[i].slice(range.clone()));
                            }
                        }
                        assert_eq!(rows, result.stats().rows);
                        for (i, doc) in docs.into_iter().enumerate() {
                            assert_eq!(cursor[i], doc.line_count());
                            assert_eq!(rebuilt[i], doc.as_str());
                        }
                    }
                }
            }
        }
    }
}
