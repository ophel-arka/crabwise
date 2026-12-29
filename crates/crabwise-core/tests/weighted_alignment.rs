use crabwise_core::{
    Algorithm, AlignmentOptions, Class, Diagnostics, Document, EditKind, Options, Pairing, Rules,
    View, line_score,
};

fn doc(s: &str) -> Document {
    Document::from_utf8(s.as_bytes().to_vec()).unwrap()
}
fn score(a: &str, b: &str, sim: bool, pair: Pairing) -> i64 {
    let rules = Rules::new(Options {
        ignore_case: true,
        ignore_trailing_space: true,
        ..Default::default()
    })
    .unwrap();
    let (a, b) = (doc(&format!("{a}\n")), doc(&format!("{b}\n")));
    line_score(
        &rules.prepare(&a).lines[0],
        &rules.prepare(&b).lines[0],
        sim,
        pair,
    )
}

fn config(algorithm: Algorithm) -> AlignmentOptions {
    AlignmentOptions {
        algorithm,
        diagnostics: true,
        ..Default::default()
    }
}

fn verify(left: &str, right: &str, options: AlignmentOptions, pairing: Pairing) -> Diagnostics {
    let (a, b) = (doc(left), doc(right));
    let rules = Rules::new(Options::default()).unwrap();
    let c = rules
        .compare_with(
            &a,
            &b,
            View {
                pairing,
                ..Default::default()
            },
            options,
        )
        .unwrap();
    let mut pos = (0, 0);
    let mut from_a = String::new();
    let mut from_b = String::new();
    for row in &c.edits {
        let e = &row.edit;
        assert_eq!((e.left.start, e.right.start), pos);
        pos = (e.left.end, e.right.end);
        let x = a.slice(e.left.clone());
        let y = b.slice(e.right.clone());
        assert!(!e.left.is_empty() || !e.right.is_empty());
        match e.kind {
            EditKind::Equal => {
                assert_eq!(x, y);
                assert_eq!(row.class, Class::Equal);
            }
            EditKind::Replace => {
                assert_eq!(e.left.len(), e.right.len());
                assert_ne!(x, y);
            }
            EditKind::Delete => assert!(e.right.is_empty()),
            EditKind::Insert => assert!(e.left.is_empty()),
        }
        from_a.push_str(if row.class == Class::Equal { x } else { y });
        from_b.push_str(if row.class == Class::Equal { y } else { x });
    }
    assert_eq!(pos, (a.line_count(), b.line_count()));
    assert_eq!(from_a, right);
    assert_eq!(from_b, left);
    c.diagnostics.unwrap()
}

#[test]
fn a01_equal_keys_use_weight_and_original_utf8_lengths() {
    assert_eq!(score("A", "a", true, Pairing::ByPosition), 280);
    assert_eq!(score("a", "a ", true, Pairing::ByPosition), 279);
    assert_eq!(score("", "", true, Pairing::ByPosition), -10);
}

#[test]
fn a02_a03_utf8_histogram_does_not_decide_equality() {
    for (a, b, expected) in [
        ("ab", "ba", 25),
        ("é", "è", -5),
        ("a", "z", -9),
        ("aab", "abb", -1),
    ] {
        assert_eq!(score(a, b, true, Pairing::ByPosition), expected);
    }
    let rules = Rules::new(Options::default()).unwrap();
    let (a, b) = (doc("ab\n"), doc("ba\n"));
    let c = rules
        .compare_with(&a, &b, View::default(), config(Algorithm::Standard))
        .unwrap();
    assert_eq!(c.edits[0].class, Class::Important);
}

#[test]
fn a04_tie_prefers_diagonal_then_left() {
    assert_eq!(score("", "x", true, Pairing::ByPosition), -11);
    assert_eq!(score("aaaaa", "zzzzz", true, Pairing::ByPosition), -40);
    let rules = Rules::new(Options::default()).unwrap();
    let (a, b) = (doc("aaaaa"), doc("zzzzz"));
    for (pairing, kind) in [
        (Pairing::ByPosition, EditKind::Replace),
        (Pairing::Separate, EditKind::Delete),
    ] {
        let c = rules
            .compare_with(
                &a,
                &b,
                View {
                    pairing,
                    ..Default::default()
                },
                config(Algorithm::Standard),
            )
            .unwrap();
        assert_eq!(c.edits[0].edit.kind, kind);
    }
}

#[test]
fn a05_no_similarity_has_two_direct_patience_paths() {
    for (pairing, value, step) in [
        (Pairing::ByPosition, -18, "position"),
        (Pairing::Separate, -5000, "unpaired"),
    ] {
        assert_eq!(score("a", "b", false, pairing), value);
        let t = verify(
            "a\nb\n",
            "x\n",
            AlignmentOptions {
                similarity: Some(false),
                ..config(Algorithm::Patience)
            },
            pairing,
        );
        assert_eq!(t.dp_cells, 0);
        assert_eq!(t.steps[0].kind, step);
    }
}

#[test]
fn a06_lis_is_ordered_with_minimal_source_tail() {
    let t = verify(
        "a\nb\nend\n",
        "b\na\nend\n",
        config(Algorithm::Patience),
        Pairing::ByPosition,
    );
    let anchor = t.steps.iter().find(|s| s.kind == "unique").unwrap();
    assert_eq!((&anchor.left, &anchor.right), (&(0..1), &(1..2)));
    let t = verify(
        "r\nr\n\nx\nend\n",
        "x\n\nr\nr\nend\n",
        config(Algorithm::Patience),
        Pairing::ByPosition,
    );
    assert_eq!(t.patience_anchors, 1);
    let anchor = t.steps.iter().find(|s| s.kind == "unique").unwrap();
    assert_eq!(anchor.left, 3..4);
    let t = verify(
        "x\ny\n",
        "z\nx\nx\n",
        config(Algorithm::Patience),
        Pairing::ByPosition,
    );
    assert_eq!(t.patience_anchors, 0);
}

#[test]
fn a07_a08_source_duplicates_and_inclusive_bounds() {
    let run = |x: &str, y: &str| verify(x, y, config(Algorithm::Patience), Pairing::ByPosition);
    for n in [1001, 1002] {
        let text = "a\n".repeat(n);
        let t = run(&text, "z\n");
        assert_eq!(t.standard_fallbacks, usize::from(n == 1002));
        if n == 1002 {
            assert_eq!(t.steps[0].kind, "standard_duplicates");
        }
        assert_eq!(run("z\n", &text).standard_fallbacks, 0);
    }
    for n in [5000, 5001, 5002] {
        let text = (0..n).map(|k| format!("{k}\n")).collect::<String>();
        for t in [run(&text, "z\n"), run("z\n", &text)] {
            assert_eq!(t.standard_fallbacks, usize::from(n == 5002));
            if n == 5002 {
                assert_eq!(t.steps[0].kind, "standard_length");
            } else {
                assert_eq!(t.dp_cells, n as u64);
            }
        }
    }
}

#[test]
fn a09_early_stop_and_crossing_sequences() {
    let a = "A\n".repeat(12);
    let b = "B\n".repeat(15);
    let t = verify(
        &format!("{a}{b}"),
        &format!("{b}{a}"),
        config(Algorithm::Standard),
        Pairing::ByPosition,
    );
    let chosen = t.steps.iter().find(|s| s.kind == "sequence").unwrap();
    assert_eq!(chosen.weight, Some(1050));
    assert_eq!(chosen.left, 12..27);
    let text = "A\n".repeat(90);
    let t = verify(
        &format!("x\n{text}"),
        &format!("y\n{text}"),
        config(Algorithm::Standard),
        Pairing::ByPosition,
    );
    assert!(t.early_stops > 0);
}

#[test]
fn a10_collision_large_insert_and_disjoint_windows() {
    let text = format!("start\n{}end\n", "extra\n".repeat(2300));
    for algo in [
        Algorithm::Standard,
        Algorithm::Patience,
        Algorithm::Position,
        Algorithm::Myers,
    ] {
        verify(
            "e77079cd671a\n",
            "4b8cec43926f\n",
            config(algo),
            Pairing::Separate,
        );
        verify("start\nend\n", &text, config(algo), Pairing::ByPosition);
    }
    let opts = AlignmentOptions {
        skew_tolerance: 7,
        ..config(Algorithm::Standard)
    };
    let t = verify(
        &"l\n".repeat(200),
        &"r\n".repeat(180),
        opts,
        Pairing::ByPosition,
    );
    assert!(t.windows >= 25);
    assert!(t.dp_cells <= 200 * 7);
}

#[test]
fn work_limit_stops_without_a_partial_comparison() {
    let rules = Rules::new(Options::default()).unwrap();
    let (a, b) = (doc("a\nb\n"), doc("x\ny\n"));
    for algorithm in [Algorithm::Standard, Algorithm::Patience] {
        let error = rules
            .compare_with(
                &a,
                &b,
                View::default(),
                AlignmentOptions {
                    max_work: 2,
                    ..config(algorithm)
                },
            )
            .unwrap_err();
        assert!(error.contains("limit"));
    }
}

#[test]
fn short_sequences_replay_both_originals_in_every_mode() {
    let words = (0..40)
        .map(|mut n| {
            let mut s = String::new();
            while n > 0 {
                n -= 1;
                s.push_str(["a\n", "b\n", "\n"][n % 3]);
                n /= 3;
            }
            s
        })
        .collect::<Vec<_>>();
    for left in &words {
        for right in &words {
            for algo in [
                Algorithm::Standard,
                Algorithm::Patience,
                Algorithm::Position,
            ] {
                for pairing in [Pairing::ByPosition, Pairing::Separate] {
                    verify(
                        left,
                        right,
                        AlignmentOptions {
                            skew_tolerance: 2,
                            ..config(algo)
                        },
                        pairing,
                    );
                }
            }
        }
    }
}

/// Independent enumeration of all paths, including both orders of the gaps.
/// Inputs have distinct first lines, so no common prefix is fixed in advance.
#[test]
fn standard_small_blocks_reach_the_best_score() {
    fn best(grid: &[Vec<i64>], i: usize, j: usize) -> i64 {
        let n = grid.len();
        let m = grid[0].len();
        if i == n || j == m {
            return -20 * ((n - i) + (m - j)) as i64;
        }
        (grid[i][j] + best(grid, i + 1, j + 1))
            .max(best(grid, i + 1, j) - 20)
            .max(best(grid, i, j + 1) - 20)
    }
    let rules = Rules::new(Options::default()).unwrap();
    let tails = ["", "a\n", "b\n", "\n", "a\nb\n", "b\na\n", "a\na\n", "\n\n"];
    for x in tails {
        for y in tails {
            let (a, b) = (doc(&format!("alpha\n{x}")), doc(&format!("phala\n{y}")));
            for (pairing, similarity) in [
                (Pairing::ByPosition, true),
                (Pairing::ByPosition, false),
                (Pairing::Separate, false),
            ] {
                let opts = AlignmentOptions {
                    similarity: Some(similarity),
                    ..config(Algorithm::Standard)
                };
                let c = rules
                    .compare_with(
                        &a,
                        &b,
                        View {
                            pairing,
                            ..Default::default()
                        },
                        opts,
                    )
                    .unwrap();
                let grid: Vec<Vec<_>> = c
                    .left
                    .lines
                    .iter()
                    .map(|l| {
                        c.right
                            .lines
                            .iter()
                            .map(|r| line_score(l, r, similarity, pairing))
                            .collect()
                    })
                    .collect();
                let total: i64 = c
                    .edits
                    .iter()
                    .map(|row| {
                        let e = &row.edit;
                        if e.left.is_empty() || e.right.is_empty() {
                            return -20 * (e.left.len() + e.right.len()) as i64;
                        }
                        e.left
                            .clone()
                            .zip(e.right.clone())
                            .map(|(i, j)| grid[i][j])
                            .sum()
                    })
                    .sum();
                assert_eq!(total, best(&grid, 0, 0), "{x:?}, {y:?}, {pairing:?}");
            }
        }
    }
}

#[test]
fn early_stop_keeps_the_rest_of_a_diagonal() {
    let prefix = (0..90).map(|k| format!("line{k}\n")).collect::<String>();
    let suffix = (90..200).map(|k| format!("line{k}\n")).collect::<String>();
    let a = doc(&format!("L\n{prefix}}}\n\n{suffix}"));
    let b = doc(&format!("R\n{prefix}}}\n\nX\n}}\n\n{suffix}"));
    let c = Rules::new(Options::default()).unwrap();
    let result = c
        .compare_with(&a, &b, View::default(), config(Algorithm::Standard))
        .unwrap();
    let gap = result
        .edits
        .iter()
        .find(|r| r.edit.kind == EditKind::Insert)
        .unwrap();
    assert_eq!(gap.edit.right, 93..96);
}

#[test]
fn python_trailing_spaces_and_multiline_context() {
    let rules = Rules::new(Options {
        profile: crabwise_core::Profile::Python,
        ..Default::default()
    })
    .unwrap();
    let (a, b) = (
        doc("x  \ntext\n    \"\"\"\n"),
        doc("x\n\"\"\"text\n    \"\"\"\n"),
    );
    let c = rules
        .compare_with(&a, &b, View::default(), config(Algorithm::Position))
        .unwrap();
    assert_eq!(c.edits[0].class, Class::Unimportant);
    assert_eq!(c.edits.last().unwrap().class, Class::Important);
    assert_eq!(c.edits.last().unwrap().edit.left.end, 3);
    let java = Rules::new(Options {
        profile: crabwise_core::Profile::Java,
        ..Default::default()
    })
    .unwrap();
    let c = java
        .compare_with(&a, &b, View::default(), config(Algorithm::Position))
        .unwrap();
    assert_eq!(c.edits.last().unwrap().class, Class::Equal);
    let valid = doc("\"\"\"  \n// inside\n\"\"\"\n");
    // The default Java grammar handles quotes one line at a time.
    assert!(!java.prepare(&valid).lines[1].significant);
    let mut registry = crabwise_core::GrammarRegistry::default();
    registry
        .add_json(include_str!(
            "../../../examples/grammars/java-text-blocks.json"
        ))
        .unwrap();
    let modern = Rules::with_registry(
        Options {
            profile: registry.profile("java-modern").unwrap(),
            ..Options::default()
        },
        &registry,
    )
    .unwrap();
    assert!(modern.prepare(&valid).lines[1].significant);
}

#[test]
fn position_keeps_indices_and_patience_reports_fallback() {
    let rules = Rules::new(Options::default()).unwrap();
    let (a, b) = (doc("A\nB\n"), doc("X\nA\nB\n"));
    let c = rules
        .compare_with(&a, &b, View::default(), config(Algorithm::Position))
        .unwrap();
    assert_eq!(c.edits[0].edit.kind, EditKind::Replace);
    assert_eq!(c.edits[0].edit.left, 0..2);
    assert_eq!(c.edits[1].edit.kind, EditKind::Insert);
    assert_eq!(c.edits[1].edit.right, 2..3);
    let fallback = verify(
        &"X\n".repeat(1002),
        "y\n",
        config(Algorithm::Patience),
        Pairing::ByPosition,
    );
    assert_eq!(fallback.standard_fallbacks, 1);
    assert!(fallback.windows > 0);
}

#[test]
fn a09_last_pair_before_long_sequence_is_available_to_dp() {
    // Two diagonals overlap on the closing braces. The second weighs 844
    // versus 842 before its boundary is trimmed at the long common tail.
    let first = (0..11)
        .map(|k| {
            if k == 8 {
                "\n".into()
            } else {
                format!("first{k}\n")
            }
        })
        .collect::<String>();
    let middle = (0..12)
        .map(|k| {
            if k == 1 || k == 10 {
                "\n".into()
            } else {
                format!("mid{k}\n")
            }
        })
        .collect::<String>();
    let tail = (0..100).map(|k| format!("tail{k}\n")).collect::<String>();
    let a = doc(&format!("L\n{first}}}\n}}\n{middle}{tail}"));
    let b = doc(&format!(
        "R\n{first}}}\n}}\nmore\n}}\n}}\n{middle}extra\n{tail}"
    ));
    let rules = Rules::new(Options::default()).unwrap();
    let result = rules
        .compare_with(&a, &b, View::default(), config(Algorithm::Standard))
        .unwrap();
    let gap = result
        .edits
        .iter()
        .find(|row| row.edit.kind == EditKind::Insert)
        .unwrap();
    assert_eq!(gap.edit.right, 14..17);
    assert!(result.diagnostics.unwrap().trimmed > 0);
}
