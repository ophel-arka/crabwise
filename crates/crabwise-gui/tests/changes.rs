use crabwise_core::{Algorithm, Operation};
use crabwise_gui::{Changes, Diff, Request};
use std::sync::Arc;

fn request() -> Request {
    let mut req = Request::files("left.txt".into(), "right.txt".into());
    req.alignment.algorithm = Algorithm::Myers;
    req
}

fn diff(req: &Request, a: &[u8], b: &[u8]) -> Diff {
    Diff::compute_bytes(req, &[Arc::from(a), Arc::from(b)], &Operation::default()).unwrap()
}

#[test]
fn transfer_in_both_directions_restores_exact_lines() {
    for (left, right) in [
        ("a\nold\nz\n", "a\nnew\nz\n"),
        ("a\nold\nz\n", "a\nz\n"),
        ("a\nz\n", "a\nnew\nz\n"),
        ("", "only without ending"),
        ("a\r\nold", "a\r\nnew\r\nmore"),
    ] {
        for source in 0..2 {
            let req = request();
            let model = diff(&req, left.as_bytes(), right.as_bytes());
            assert_eq!(model.groups.len(), 1, "{left:?}, {right:?}");
            let mut changes = Changes::new(&model);
            let before = changes.bytes();
            assert!(changes.transfer(&model, 0, source).unwrap());
            assert!(changes.dirty(1 - source));
            assert!(!changes.dirty(source));
            assert_eq!(changes.bytes()[1 - source], before[source]);
            let after = Diff::compute_bytes(&req, &changes.bytes(), &Operation::default()).unwrap();
            assert!(after.groups.is_empty());
            assert!(changes.undo());
            assert_eq!(changes.bytes(), before);
            assert!(!changes.dirty(1 - source));
            assert!(changes.redo());
            assert_eq!(changes.bytes()[1 - source], before[source]);
            changes.mark_saved(1 - source);
            assert!(!changes.dirty(1 - source));
            assert!(changes.undo());
            assert!(changes.dirty(1 - source));
        }
    }
}

#[test]
fn hidden_minor_change_is_not_copied_and_separate_rows_are_grouped() {
    let mut req = request();
    req.separate = true;
    req.changes_only = true;
    req.ignore_unimportant = true;
    req.options.ignore_case = true;
    let model = diff(&req, b"old\nKeep\na\n", b"NEW\nkeep\nb\n");
    assert_eq!(model.groups.len(), 2);
    assert_eq!(model.starts.len(), 2);
    let mut changes = Changes::new(&model);
    assert!(changes.transfer(&model, 1, 1).unwrap());
    assert_eq!(changes.bytes()[0].as_ref(), b"old\nKeep\nb\n");
    req.changes_only = false;
    let model = Diff::compute_bytes(&req, &changes.bytes(), &Operation::default()).unwrap();
    assert_eq!(model.groups.len(), 1);
    assert!(changes.transfer(&model, 0, 0).unwrap());
    assert_eq!(changes.bytes()[1].as_ref(), b"old\nkeep\nb\n");
    changes.swap();
    assert!(changes.dirty(0));
    assert!(changes.undo());
    assert!(!changes.dirty(0));
    assert!(changes.dirty(1));
}

#[test]
fn target_encoding_and_source_endings_are_preserved() {
    let req = request();
    let encode = |s: &str| {
        let mut bytes = vec![0xff, 0xfe];
        bytes.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
        bytes
    };
    let left = encode("unchanged\r\nold\r\nend");
    let source = "unchanged\r\nnew 🌱\nend";
    let model = diff(&req, &left, source.as_bytes());
    let mut changes = Changes::new(&model);
    assert!(changes.transfer(&model, 0, 1).unwrap());
    assert_eq!(changes.bytes()[0].as_ref(), encode(source));
    assert_eq!(changes.bytes()[1].as_ref(), source.as_bytes());
}
#[test]
fn one_row_of_a_group_can_be_copied_without_touching_its_neighbours() {
    let mut req = request();
    req.changes_only = true;
    let left = b"before\nold A\nold B\nold C\nafter";
    let right = b"before\nnew A\nnew B\nnew C\nafter";
    let model = diff(&req, left, right);
    assert_eq!(model.shown.len(), 3);
    assert_eq!(model.display_row_for_line(0, 0), None);
    assert_eq!(model.display_row_for_line(0, 2), Some(1));
    assert_eq!(model.groups.len(), 1);
    for source in 0..2 {
        let mut changes = Changes::new(&model);
        let before = changes.bytes();
        assert!(changes.transfer_line(&model, 1, source).unwrap());
        let expected = if source == 0 {
            b"before\nnew A\nold B\nnew C\nafter"
        } else {
            b"before\nold A\nnew B\nold C\nafter"
        };
        assert_eq!(&*changes.bytes()[1 - source], expected);
        assert_eq!(changes.bytes()[source], before[source]);
        assert!(changes.undo());
        assert_eq!(changes.bytes(), before);
        assert!(changes.redo());
        assert_eq!(&*changes.bytes()[1 - source], expected);
    }
}

#[test]
fn single_row_gaps_insert_or_delete_only_that_line() {
    for reversed in [false, true] {
        let mut inputs: [&[u8]; 2] = [b"a\r\nX\r\nY\r\nZ\r\nb", b"a\r\nb"];
        if reversed {
            inputs.reverse();
        }
        let model = diff(&request(), inputs[0], inputs[1]);
        let src = usize::from(reversed);
        assert_eq!(model.display_row_for_line(1 - src, 1), Some(4));
        assert_eq!(model.display_row_for_line(src, 2), Some(2));
        let mut changes = Changes::new(&model);
        assert!(!changes.transfer_line(&model, 0, src).unwrap());
        assert!(!changes.transfer_line(&model, usize::MAX, src).unwrap());
        assert!(changes.transfer_line(&model, 2, src).unwrap());
        assert_eq!(&*changes.bytes()[1 - src], b"a\r\nY\r\nb");
        assert!(changes.undo());
        assert!(changes.transfer_line(&model, 2, 1 - src).unwrap());
        assert_eq!(&*changes.bytes()[src], b"a\r\nX\r\nZ\r\nb");
    }
}

#[test]
fn rejected_transfer_and_conversion_preserve_history_and_byte_snapshots() {
    use crabwise_core::Encoding::*;
    let mut req = request();
    req.encodings = [Some(Windows1252), None];
    let model = diff(&req, b"first\r\n\x80", "first\r\n🦀".as_bytes());
    let mut changes = Changes::new(&model);
    let initial = changes.bytes();
    assert!(
        changes
            .transfer(&model, 0, 1)
            .unwrap_err()
            .contains("U+1F980")
    );
    assert!(changes.transfer_line(&model, 1, 1).is_err());
    assert!(changes.convert(&model, 0, Latin1).is_err());
    assert_eq!(changes.bytes(), initial);
    assert!(!changes.dirty(0) && !changes.can_undo());
    assert!(changes.convert(&model, 0, Utf16LeNoBom).unwrap());
    assert_eq!(
        &*changes.bytes()[0],
        Utf16LeNoBom.encode("first\r\n€").unwrap()
    );
    req.encodings = changes.encodings().map(Some);
    let converted = Diff::compute_bytes(&req, &changes.bytes(), &Operation::default()).unwrap();
    assert!(changes.transfer_line(&converted, 1, 1).unwrap());
    let final_bytes = changes.bytes();
    assert_eq!(
        &*final_bytes[0],
        Utf16LeNoBom.encode("first\r\n🦀").unwrap()
    );
    changes.mark_saved(0);
    assert!(changes.undo() && changes.undo());
    assert_eq!(changes.encodings(), [Windows1252, Utf8]);
    assert_eq!(changes.bytes(), initial);
    assert!(changes.dirty(0));
    assert!(changes.transfer(&model, 0, 1).is_err());
    changes.swap();
    assert!(changes.redo() && changes.redo());
    assert_eq!(changes.encodings(), [Utf8, Utf16LeNoBom]);
    assert_eq!(changes.bytes()[1], final_bytes[0]);
    assert!(!changes.dirty(1));
}

#[test]
fn a_new_encoding_can_govern_future_transfers_even_if_ascii_bytes_match() {
    use crabwise_core::Encoding::*;
    let mut req = request();
    let model = diff(&req, b"old", "€".as_bytes());
    let mut c = Changes::new(&model);
    assert!(c.convert(&model, 0, Windows1252).unwrap());
    assert!(!c.dirty(0));
    req.encodings = c.encodings().map(Some);
    let model = Diff::compute_bytes(&req, &c.bytes(), &Operation::default()).unwrap();
    assert!(c.transfer(&model, 0, 1).unwrap());
    assert_eq!(&*c.bytes()[0], b"\x80");
}
