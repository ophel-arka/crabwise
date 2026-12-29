use crabwise_core::{
    Operation, Stop,
    binary::{
        Alignment::{self, Auto, Position},
        Kind, compare,
    },
};

fn verify(a: &[u8], b: &[u8], mode: Alignment) {
    let result = compare(a, b, mode, &Operation::default()).unwrap();
    let mut cursor = [0; 2];
    let mut prev = None;
    for col in 0..result.columns {
        let cell = result.cell(col).unwrap();
        let [x, y] = cell.offsets;
        assert!(x.is_some() || y.is_some());
        assert_eq!(cell.change.is_some(), x.map(|p| a[p]) != y.map(|p| b[p]));
        if let Some(i) = cell.change {
            let change = &result.changes[i];
            assert!((change.column..change.column + change.width()).contains(&col));
            assert!(prev.is_none_or(|p| p == i));
            assert_eq!(
                change.kind,
                if change.left.is_empty() {
                    Kind::Insert
                } else if change.right.is_empty() {
                    Kind::Delete
                } else {
                    Kind::Replace
                }
            );
        }
        prev = cell.change;
        for (s, at) in cell.offsets.into_iter().enumerate() {
            if let Some(pos) = at {
                assert_eq!(pos, cursor[s]);
                if mode == Position {
                    assert_eq!(pos, col);
                }
                assert_eq!(result.column_for(s, pos), Some(col));
                cursor[s] += 1;
            }
        }
    }
    assert_eq!(cursor, [a.len(), b.len()]);
    assert_eq!(result.cell(result.columns), None);
    assert_eq!(result.column_for(0, a.len()), None);
    assert_eq!(result.column_for(1, b.len()), None);
    assert_eq!(result.changes.is_empty(), a == b);
}

#[test]
fn short_sequences_cover_each_byte_exactly_once() {
    let sequences = (1..64usize)
        .map(|k| {
            (0..k.ilog2())
                .map(|i| ((k >> i) & 1) as u8)
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    for a in &sequences {
        for b in &sequences {
            for mode in [Auto, Position] {
                verify(a, b, mode);
            }
        }
    }
}

#[test]
fn addresses_survive_several_shifts_across_io_blocks() {
    let mut seed = 97531u32;
    let a: Vec<_> = (0..140_000)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 24) as u8
        })
        .collect();
    let mut b = a.clone();
    b.drain(131071..131075);
    b.splice(65536..65536, [0, 1, 2, 0]);
    b[8191] ^= 0xFF;
    let c = compare(&a, &b, Auto, &Operation::default()).unwrap();
    assert_eq!(c.changes.len(), 3);
    assert_eq!(c.positional_fallbacks, 0);
    assert_eq!(c.changes[1].left, 65536..65536);
    assert_eq!(c.changes[1].right, 65536..65540);
    assert_eq!(c.changes[2].left, 131071..131075);
    for mode in [Auto, Position] {
        verify(&a, &b, mode);
        verify(&b, &a, mode);
    }
}

#[test]
fn repeats_prefer_contiguous_matches_and_keep_the_prefix() {
    let c = compare(b"abcdaaaaap", b"a!bcdaaap", Auto, &Operation::default()).unwrap();
    assert_eq!(c.changes.len(), 2);
    assert_eq!(c.changes[0].right, 1..2);
    assert_eq!(c.changes[1].left, 7..9);
    assert_eq!(c.changes[1].right, 8..8);
}

#[test]
fn dense_alignment_matches_an_independent_lcs_across_word_boundaries() {
    let mut state = 0x39263u32;
    let mut data = |n: usize| {
        (0..n)
            .map(|_| {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                (state >> 28) as u8
            })
            .collect::<Vec<_>>()
    };
    for len in [63, 64, 65, 127, 128, 129, 513, 2510] {
        let a = data(2345);
        let b = data(len);
        let mut lengths = vec![0usize; b.len() + 1];
        for &x in &a {
            let mut diagonal = 0;
            for (j, &y) in b.iter().enumerate() {
                let prev = lengths[j + 1];
                lengths[j + 1] = if x == y {
                    diagonal + 1
                } else {
                    prev.max(lengths[j])
                };
                diagonal = prev;
            }
        }
        for (x, y) in [(&a, &b), (&b, &a)] {
            let c = compare(x, y, Auto, &Operation::default()).unwrap();
            assert_eq!(c.positional_fallbacks, 0);
            assert_eq!(
                x.len() - c.changes.iter().map(|d| d.left.len()).sum::<usize>(),
                lengths[len]
            );
            verify(x, y, Auto);
        }
    }
}

#[test]
fn unrelated_regions_fall_back_without_losing_matches() {
    let a = vec![0; 32000];
    let mut b = vec![255; 33000];
    b[9000] = 0;
    let c = compare(&a, &b, Auto, &Operation::default()).unwrap();
    assert_eq!(c.positional_fallbacks, 1);
    assert_eq!(c.changes.len(), 2);
    verify(&a, &b, Auto);
    let mut repeated = vec![0; 12000];
    repeated[0] = 1;
    repeated[11999] = 2;
    verify(&a, &repeated, Auto);
}

#[test]
fn cancellation_and_limits_never_publish_a_partial_alignment() {
    let op = Operation::default();
    op.cancellation().cancel();
    assert!(matches!(compare(&[], &[], Auto, &op), Err(Stop::Cancelled)));
    assert!(matches!(
        compare(&[1], &[2], Auto, &Operation::new(1, 100)),
        Err(Stop::Memory)
    ));
    assert!(matches!(
        compare(&[1; 50], &[2; 50], Auto, &Operation::new(100_000, 1)),
        Err(Stop::MyersWork)
    ));
}
