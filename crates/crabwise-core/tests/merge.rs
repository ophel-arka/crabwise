use crabwise_core::merge::{
    Cause, ConflictKind, ConflictPolicy, Merge, MergeOptions, Origin, RenderOptions, Resolution,
};
use crabwise_core::{
    Algorithm, AlignmentOptions, Class, Document, Encoding, Options, Pairing, Profile, Rules,
};

fn doc(s: &str) -> Document {
    Document::from_utf8(s.as_bytes().to_vec()).unwrap()
}
fn lines(s: &str) -> Document {
    doc(&s.chars().flat_map(|ch| [ch, '\n']).collect::<String>())
}
fn direct() -> MergeOptions {
    MergeOptions {
        conflicts: ConflictPolicy::Direct,
        ..Default::default()
    }
}
fn render(m: &Merge<'_>) -> String {
    String::from_utf8(m.render(RenderOptions::default()).unwrap()).unwrap()
}
fn plain() -> Rules {
    Rules::new(Options::default()).unwrap()
}

fn check_map(m: &Merge<'_>) {
    let mut cursor = [0; 3];
    let mut aligned = 0;
    let docs = m.inputs();
    let mut rebuilt: [String; 3] = Default::default();
    for s in m.sections() {
        assert_eq!(s.rows.start, aligned);
        assert!(!s.rows.is_empty());
        aligned = s.rows.end;
        for (i, r) in [&s.ranges.base, &s.ranges.left, &s.ranges.right]
            .into_iter()
            .enumerate()
        {
            assert_eq!(r.start, cursor[i]);
            assert!(r.is_empty() || r.len() == s.rows.len());
            rebuilt[i].push_str(docs[i].slice(r.clone()));
            cursor[i] = r.end;
        }
        if s.origin == Origin::Conflict {
            assert!(s.conflict.is_some());
        }
    }
    assert_eq!(aligned, m.stats().rows);
    for i in 0..3 {
        assert_eq!(cursor[i], docs[i].line_count());
        assert_eq!(rebuilt[i], docs[i].as_str());
    }
    for (n, c) in m.conflicts().iter().enumerate() {
        assert_eq!(c.id, n + 1);
        assert!(
            m.sections()[c.sections.clone()]
                .iter()
                .all(|s| s.conflict == Some(c.id))
        );
    }
}

#[test]
fn m01_m02_m03_agreement_has_exact_provenance() {
    let rules = plain();
    let (b, x) = (lines("ab"), lines("aX"));
    for (a, r, expected, origin) in [
        (&b, &b, &b, Origin::Base),
        (&x, &b, &x, Origin::Left),
        (&b, &x, &x, Origin::Right),
        (&x, &x, &x, Origin::Both),
    ] {
        let m = rules.merge(&b, a, r, direct()).unwrap();
        check_map(&m);
        assert_eq!(m.unresolved(), 0);
        assert_eq!(m.sections().last().unwrap().origin, origin);
        assert_eq!(render(&m), expected.as_str());
    }
}

#[test]
fn m04_direct_decisions_are_local_reversible_and_never_implicit() {
    let rules = plain();
    let [base, left, right] = ["abc", "XbY", "UbV"].map(lines);
    let mut m = rules.merge(&base, &left, &right, direct()).unwrap();
    check_map(&m);
    assert_eq!(m.unresolved(), 2);
    assert_eq!(m.conflicts()[0].kind, ConflictKind::Direct);
    assert_eq!(m.conflicts()[0].ranges.base, 0..1);
    assert_eq!(m.conflicts()[1].ranges.right, 2..3);
    assert!(m.resolve(0, Some(Resolution::Right)).is_err());
    assert!(m.resolve(1, Some(Resolution::Combine)).is_err());
    m.resolve(1, Some(Resolution::Left)).unwrap();
    assert!(m.render(RenderOptions::default()).is_err());
    m.resolve(2, Some(Resolution::Right)).unwrap();
    assert_eq!(render(&m), "X\nb\nV\n");
    assert!(m.undo());
    assert_eq!(m.unresolved(), 1);
    assert!(m.redo());
    assert_eq!(render(&m), "X\nb\nV\n");
    assert!(m.undo());
    m.resolve(2, Some(Resolution::Base)).unwrap();
    assert!(!m.redo());
    assert_eq!(render(&m), "X\nb\nc\n");
    m.resolve(1, Some(Resolution::Both)).unwrap();
    assert_eq!(render(&m), "X\nU\nb\nc\n");
    m.resolve(1, None).unwrap();
    assert_eq!(m.unresolved(), 1);
}

#[test]
fn m05_through_m07_distance_counts_intervening_rows_and_chains() {
    let rules = plain();
    for gap in 0..=3 {
        let filler = "b".repeat(gap);
        let b = lines(&format!("a{filler}c"));
        let l = lines(&format!("X{filler}c"));
        let r = lines(&format!("a{filler}Y"));
        let expected = lines(&format!("X{filler}Y"));
        assert_eq!(
            render(&rules.merge(&b, &l, &r, direct()).unwrap()),
            expected.as_str()
        );
        for ctx in 0..=3 {
            let mut m = rules
                .merge(
                    &b,
                    &l,
                    &r,
                    MergeOptions {
                        conflicts: ConflictPolicy::Nearby(ctx),
                        ..Default::default()
                    },
                )
                .unwrap();
            check_map(&m);
            if ctx >= gap {
                assert_eq!(m.unresolved(), 1);
                assert_eq!(m.conflicts()[0].kind, ConflictKind::Nearby);
                m.resolve(1, Some(Resolution::Combine)).unwrap();
            } else {
                assert_eq!(m.unresolved(), 0);
            }
            assert_eq!(render(&m), expected.as_str());
        }
    }
    let [b, l, r] = ["abcde", "AbcdE", "abCde"].map(lines);
    let m = rules.merge(&b, &l, &r, MergeOptions::default()).unwrap();
    assert_eq!(m.conflicts()[0].ranges.base, 0..5);
}

#[test]
fn m08_m09_realign_insertions_retain_shared_content_and_lexical_context() {
    let rules = plain();
    let b = lines("ac");
    for alg in [Algorithm::Standard, Algorithm::Patience, Algorithm::Myers] {
        let opts = MergeOptions {
            alignment: AlignmentOptions {
                algorithm: alg,
                ..Default::default()
            },
            ..direct()
        };
        let [l, r] = ["aXZc", "aXWc"].map(lines);
        let mut m = rules.merge(&b, &l, &r, opts).unwrap();
        check_map(&m);
        assert_eq!(m.stats().insertion_alignments, 1);
        assert_eq!(m.conflicts().len(), 1);
        let c = &m.conflicts()[0];
        assert_eq!(c.ranges.base, 1..1);
        assert_eq!(c.ranges.left, 2..3);
        assert_eq!(c.ranges.right, 2..3);
        m.resolve(1, Some(Resolution::Both)).unwrap();
        assert_eq!(render(&m), "a\nX\nZ\nW\nc\n");
    }
    let rules = Rules::new(Options {
        profile: Profile::Cpp,
        ..Default::default()
    })
    .unwrap();
    let [b, l, r] = ["/*\n*/\n", "/*\nold\n*/\n", "/*\nnew\n*/\n"].map(doc);
    let m = rules.merge(&b, &l, &r, direct()).unwrap();
    assert_eq!(m.unresolved(), 1);
    let s = &m.sections()[m.conflicts()[0].sections.start];
    assert_eq!(s.differences.left_right, Class::Unimportant);
    assert_eq!(s.cause, Some(Cause::EquivalentChanges));
}

#[test]
fn m10_delete_modify_and_shared_deletion() {
    let rules = plain();
    let [b, l, r] = ["abc", "ac", "aYc"].map(lines);
    for pairing in [Pairing::ByPosition, Pairing::Separate] {
        let options = MergeOptions {
            pairing,
            ..direct()
        };
        assert_eq!(render(&rules.merge(&b, &l, &l, options).unwrap()), "a\nc\n");
        let m = rules.merge(&b, &l, &r, options).unwrap();
        check_map(&m);
        assert_eq!(m.unresolved(), 1);
        assert_eq!(m.conflicts()[0].ranges.left, 1..1);
        assert_eq!(m.sections()[1].cause, Some(Cause::DeleteModify));
    }
}

#[test]
fn m11_equivalent_changes_require_a_choice_even_with_substitutions() {
    for (opt, src) in [
        (
            Options {
                ignore_trailing_space: true,
                ..Default::default()
            },
            ["a\n", "a \n", "a\t\n"],
        ),
        (
            Options {
                substitutions: vec![("[0-9]+".into(), "N".into())],
                ..Default::default()
            },
            ["id:0", "id:1", "id:2"],
        ),
        (
            Options {
                ignore_eol: true,
                ..Default::default()
            },
            ["a\n", "a\r", "a\r\n"],
        ),
    ] {
        let rules = Rules::new(opt).unwrap();
        let [b, l, r] = src.map(doc);
        let mut m = rules.merge(&b, &l, &r, direct()).unwrap();
        assert_eq!(m.unresolved(), 1);
        m.resolve(1, Some(Resolution::Left)).unwrap();
        assert_eq!(render(&m), l.as_str());
        assert_eq!(
            render(&rules.merge(&b, &b, &r, direct()).unwrap()),
            r.as_str()
        );
    }
}

#[test]
fn m12_markers_preserve_empty_sides_eof_and_unaffected_regions() {
    let rules = plain();
    let [b, l, r] = ["a", "a\nX", "a\nY"].map(doc);
    let mut m = rules.merge(&b, &l, &r, direct()).unwrap();
    let bytes = m
        .render(RenderOptions {
            markers: true,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(bytes, b"a\n<<<<<<< LEFT\nX\n=======\nY\n>>>>>>> RIGHT\n");
    assert_eq!(m.unresolved(), 1);
    m.resolve(1, Some(Resolution::Right)).unwrap();
    assert_eq!(render(&m), "a\nY");
    let empty = doc("");
    assert_eq!(
        render(&rules.merge(&empty, &l, &l, direct()).unwrap()),
        "a\nX"
    );
    let m = rules.merge(&empty, &l, &r, direct()).unwrap();
    assert_eq!(m.conflicts()[0].ranges.base, 0..0);
    assert!(
        m.render(RenderOptions {
            markers: true,
            left_label: "bad\nlabel",
            ..Default::default()
        })
        .is_err()
    );
}

#[test]
fn s03_work_and_render_limits_are_cumulative() {
    let rules = plain();
    let b = lines("abcd");
    let options = MergeOptions {
        alignment: AlignmentOptions {
            max_work: 6,
            ..Default::default()
        },
        ..direct()
    };
    assert!(
        rules
            .merge(&b, &b, &b, options)
            .unwrap_err()
            .contains("work limit")
    );
    let m = rules
        .merge(
            &b,
            &b,
            &b,
            MergeOptions {
                encoding: Some(Encoding::Utf16Be),
                ..direct()
            },
        )
        .unwrap();
    for limit in [0, 1, 16, 17] {
        assert!(
            m.render(RenderOptions {
                max_bytes: Some(limit),
                ..Default::default()
            })
            .is_err()
        );
    }
    assert_eq!(
        m.render(RenderOptions {
            max_bytes: Some(18),
            ..Default::default()
        })
        .unwrap()
        .len(),
        18
    );
}

#[test]
fn s04_encoding_consensus_nonlossy_conversion_and_mixed_endings() {
    let rules = plain();
    let [b, l, r] = ["a\nb\nc\n", "A\r\nb\nc\n", "a\nb\n🦀\r"].map(doc);
    let m = rules.merge(&b, &l, &r, direct()).unwrap();
    assert_eq!(render(&m), "A\r\nb\n🦀\r");
    for encoding in [
        Encoding::Utf16Le,
        Encoding::Utf16Be,
        Encoding::Utf8Bom,
        Encoding::Utf8,
    ] {
        let opts = MergeOptions {
            encoding: Some(encoding),
            ..direct()
        };
        let converted = Document::decode(
            rules
                .merge(&b, &l, &r, opts)
                .unwrap()
                .render(RenderOptions::default())
                .unwrap(),
        )
        .unwrap();
        assert_eq!(converted.encoding(), encoding);
        assert_eq!(converted.as_str(), "A\r\nb\n🦀\r");
        for (x, y) in [(&converted, &b), (&b, &converted), (&converted, &converted)] {
            let actual = rules
                .merge(&b, x, y, direct())
                .unwrap()
                .render(RenderOptions::default())
                .unwrap();
            assert_eq!(actual, converted.to_bytes());
        }
    }
    let bom = doc("\u{feff}a\n");
    let utf16 = Document::decode(vec![0xff, 0xfe, b'a', 0]).unwrap();
    assert!(
        rules
            .merge(&b, &bom, &utf16, direct())
            .unwrap_err()
            .contains("encoding")
    );
}

#[test]
fn every_short_three_way_map_replays_all_inputs_without_duplicates() {
    let rules = plain();
    let docs = ["", "a", "b", "aa", "ab", "ba", "aba", "abb", "aab", "baa"].map(lines);
    for algorithm in [
        Algorithm::Standard,
        Algorithm::Myers,
        Algorithm::Patience,
        Algorithm::Position,
    ] {
        for b in &docs {
            for l in &docs {
                for r in &docs {
                    let opts = MergeOptions {
                        alignment: AlignmentOptions {
                            algorithm,
                            ..Default::default()
                        },
                        ..direct()
                    };
                    let m = rules.merge(b, l, r, opts).unwrap();
                    check_map(&m);
                    if b.as_str() == l.as_str() {
                        assert_eq!(render(&m), r.as_str());
                    }
                    if b.as_str() == r.as_str() || l.as_str() == r.as_str() {
                        assert_eq!(render(&m), l.as_str());
                    }
                    if m.unresolved() != 0 {
                        assert!(m.render(RenderOptions::default()).is_err());
                    }
                }
            }
        }
    }
}

#[test]
fn removing_a_comment_opener_changes_the_context_of_unchanged_bytes() {
    let rules = Rules::new(Options {
        profile: Profile::Java,
        ..Default::default()
    })
    .unwrap();
    let [base, left, right] = ["/*\n * \n*/\n", "/*\n *\n*/\n", " * \n*/\n"].map(doc);
    let merge = rules.merge(&base, &left, &right, direct()).unwrap();
    check_map(&merge);
    assert_eq!(merge.unresolved(), 1);
    let c = &merge.conflicts()[0];
    assert_eq!(c.kind, ConflictKind::Direct);
    assert_eq!(c.ranges.base, 1..2);
    let section = &merge.sections()[c.sections.start];
    assert_eq!(section.differences.base_right, Class::Important);
    let text = plain();
    let other = text.merge(&base, &left, &right, direct()).unwrap();
    assert_eq!(other.unresolved(), 0);
}
