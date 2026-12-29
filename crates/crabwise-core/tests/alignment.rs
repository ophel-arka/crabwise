use crabwise_core::{Document, Edit, EditKind, Ending, Pairing, TextError, diff};
use similar::{
    Algorithm, DiffTag,
    algorithms::{Capture, diff_slices},
};

fn document(text: &str) -> Document {
    Document::from_utf8(text.as_bytes().to_vec()).unwrap()
}

fn edit(kind: EditKind, left: std::ops::Range<usize>, right: std::ops::Range<usize>) -> Edit {
    Edit { kind, left, right }
}

/// Replay in both directions. An Equal consumes only the source bytes.
fn verify(left: &Document, right: &Document, script: &[Edit]) -> usize {
    let (mut i, mut j, mut cost) = (0, 0, 0);
    let (mut forward, mut backward) = (String::new(), String::new());
    for e in script {
        assert_eq!((e.left.start, e.right.start), (i, j));
        assert!(e.left.start <= e.left.end && e.right.start <= e.right.end);
        assert!(!e.left.is_empty() || !e.right.is_empty());
        let a = left.slice(e.left.clone());
        let b = right.slice(e.right.clone());
        if e.kind == EditKind::Equal {
            assert_eq!(a, b);
            assert_eq!(e.left.len(), e.right.len());
            forward.push_str(a);
            backward.push_str(b);
        } else {
            match e.kind {
                EditKind::Delete => assert!(e.right.is_empty()),
                EditKind::Insert => assert!(e.left.is_empty()),
                EditKind::Replace => assert_eq!(e.left.len(), e.right.len()),
                EditKind::Equal => unreachable!(),
            }
            cost += e.left.len() + e.right.len();
            forward.push_str(b);
            backward.push_str(a);
        }
        (i, j) = (e.left.end, e.right.end);
    }
    assert_eq!((i, j), (left.line_count(), right.line_count()));
    assert_eq!(forward, right.as_str());
    assert_eq!(backward, left.as_str());
    cost
}

#[test]
fn d01_empty_file_and_blank_line_are_distinct() {
    let empty = document("");
    let blank = document("\n");
    assert_eq!((empty.line_count(), blank.line_count()), (0, 1));
    assert!(diff(&empty, &empty, Pairing::ByPosition).is_empty());
    assert_eq!(
        diff(&empty, &blank, Pairing::ByPosition),
        [edit(EditKind::Insert, 0..0, 0..1)]
    );
}

#[test]
fn d02_both_ends_allow_zero_width_ranges() {
    use EditKind::*;
    let a = document("body\n");
    let b = document("head\nbody\ntail\n");
    let forward = diff(&a, &b, Pairing::ByPosition);
    let reverse = diff(&b, &a, Pairing::ByPosition);
    assert_eq!(
        forward,
        [
            edit(Insert, 0..0, 0..1),
            edit(Equal, 0..1, 1..2),
            edit(Insert, 1..1, 2..3)
        ]
    );
    assert_eq!(
        reverse,
        [
            edit(Delete, 0..1, 0..0),
            edit(Equal, 1..2, 0..1),
            edit(Delete, 2..3, 1..1)
        ]
    );
    assert_eq!(verify(&a, &b, &forward), 2);
    assert_eq!(verify(&b, &a, &reverse), 2);
}

#[test]
fn d03_mixed_endings_are_lossless() {
    let a = document("a\r\nb\nc");
    let b = document("a\nb\nc\n");
    assert_eq!(
        [a.ending(0), a.ending(1), a.ending(2)],
        [Ending::CrLf, Ending::Lf, Ending::Missing]
    );
    let changes = diff(&a, &b, Pairing::ByPosition);
    assert_eq!(changes[1], edit(EditKind::Equal, 1..2, 1..2));
    assert_eq!(verify(&a, &b, &changes), 4);
}

#[test]
fn d05_prefix_wins_when_deleting_a_duplicate() {
    let a = document("go\ngo\ngo\n");
    let b = document("go\ngo\n");
    for _ in 0..16 {
        assert_eq!(
            diff(&a, &b, Pairing::ByPosition),
            [
                edit(EditKind::Equal, 0..2, 0..2),
                edit(EditKind::Delete, 2..3, 2..2)
            ]
        );
    }
}

#[test]
fn q01_unmatched_lines_can_be_paired_or_kept_apart() {
    use EditKind::*;
    let a = document("A\nB\nC\n");
    let b = document("A\nX\nC\n");
    let paired = diff(&a, &b, Pairing::ByPosition);
    let separate = diff(&a, &b, Pairing::Separate);
    assert_eq!(
        paired,
        [
            edit(Equal, 0..1, 0..1),
            edit(Replace, 1..2, 1..2),
            edit(Equal, 2..3, 2..3)
        ]
    );
    assert_eq!(
        separate,
        [
            edit(Equal, 0..1, 0..1),
            edit(Delete, 1..2, 1..1),
            edit(Insert, 2..2, 1..2),
            edit(Equal, 2..3, 2..3)
        ]
    );
    assert_eq!(verify(&a, &b, &paired), 2);
    assert_eq!(verify(&a, &b, &separate), 2);
}

#[test]
fn utf8_bytes_are_preserved_or_rejected_explicitly() {
    let a = document("\u{feff}sauté\t🙂\r\nend\r");
    let b = document("saute\u{301}\t🙂\r\nend\r");
    assert!(a.has_bom());
    assert_eq!(a.ending(1), Ending::Cr);
    assert_eq!(verify(&a, &b, &diff(&a, &b, Pairing::ByPosition)), 2);
    for (bytes, why) in [
        (vec![0xff, 0xfe, 0x41, 0], TextError::Utf16),
        (vec![0xfe, 0xff], TextError::Utf16),
        (vec![b'a', 0x80], TextError::InvalidUtf8(1)),
        (vec![0], TextError::Nul(0)),
    ] {
        assert_eq!(Document::from_utf8(bytes).unwrap_err(), why);
    }
}

// Independent dynamic program, deliberately operating on the original symbols.
fn lcs(a: &[u8], b: &[u8]) -> usize {
    let mut row = vec![0; b.len() + 1];
    for x in a {
        let mut diagonal = 0;
        for (j, y) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = if x == y {
                diagonal + 1
            } else {
                row[j].max(above)
            };
            diagonal = above;
        }
    }
    row[b.len()]
}

fn sequence(input: &[u8]) -> Document {
    Document::from_utf8(input.iter().flat_map(|x| [*x, b'\n']).collect()).unwrap()
}

#[test]
fn q02_ties_keep_the_order_of_global_diagonals() {
    for (a, b, expected) in [
        ("A", "BAAB", edit(EditKind::Equal, 0..1, 2..3)),
        ("ABA", "BAB", edit(EditKind::Equal, 0..2, 1..3)),
        ("AA", "BAB", edit(EditKind::Equal, 0..1, 1..2)),
    ] {
        let left = sequence(a.as_bytes());
        let right = sequence(b.as_bytes());
        for policy in [Pairing::ByPosition, Pairing::Separate] {
            let script = diff(&left, &right, policy);
            let common: Vec<_> = script
                .iter()
                .filter(|e| e.kind == EditKind::Equal)
                .collect();
            assert_eq!(common, [&expected], "{a} -> {b}");
        }
    }
}

#[test]
fn q02_all_pairs_through_length_five() {
    let mut corpus = Vec::new();
    for len in 0..=5 {
        for mut number in 0..3_usize.pow(len) {
            let word: Vec<_> = (0..len)
                .map(|_| {
                    let letter = b'A' + (number % 3) as u8;
                    number /= 3;
                    letter
                })
                .collect();
            corpus.push((sequence(&word), word));
        }
    }
    let (mut pairs, mut ties) = (0, 0);
    for (left, a) in &corpus {
        for (right, b) in &corpus {
            let expected = a.len() + b.len() - 2 * lcs(a, b);
            let script = diff(left, right, Pairing::ByPosition);
            assert_eq!(
                verify(left, right, &script),
                expected,
                "{a:?} -> {b:?}: {script:?}"
            );

            // Direct capture avoids postprocessing by Compact and Replace.
            let mut capture = Capture::new();
            diff_slices(Algorithm::RawMyers, &mut capture, a, b).unwrap();
            let reference = capture.into_ops();
            let reference_cost: usize = reference
                .iter()
                .filter(|op| op.tag() != DiffTag::Equal)
                .map(|op| op.old_range().len() + op.new_range().len())
                .sum();
            assert_eq!(reference_cost, expected, "RawMyers: {a:?} -> {b:?}");
            let actual = script
                .iter()
                .filter(|e| e.kind == EditKind::Equal)
                .flat_map(|e| e.left.clone().zip(e.right.clone()));
            let common = reference.iter().filter(|op| op.tag() == DiffTag::Equal);
            for op in common.clone() {
                assert_eq!(a[op.old_range()], b[op.new_range()]);
            }
            let other = common.flat_map(|op| op.old_range().zip(op.new_range()));
            if !actual.eq(other) {
                ties += 1;
            }
            pairs += 1;
        }
    }
    assert_eq!(pairs, 132_496);
    println!("{pairs} optimal scripts, {ties} different match maps vs similar RawMyers");
}

#[test]
fn longer_and_asymmetric_inputs_match_dynamic_programming() {
    let mut state = 0x7465_7374_u32;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as usize
    };
    for _ in 0..1_000 {
        let letters = 2 + next() % 20;
        let mut word = || {
            (0..next() % 96)
                .map(|_| b'A' + (next() % letters) as u8)
                .collect::<Vec<_>>()
        };
        let (a, b) = (word(), word());
        let (left, right) = (sequence(&a), sequence(&b));
        let script = diff(&left, &right, Pairing::Separate);
        assert_eq!(
            verify(&left, &right, &script),
            a.len() + b.len() - 2 * lcs(&a, &b),
            "{a:?} -> {b:?}: {script:?}"
        );
    }
}
