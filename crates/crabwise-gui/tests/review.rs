#[path = "support/cart.rs"]
mod cart;

use crabwise_core::{
    Algorithm, Document, Encoding,
    merge::{ConflictPolicy, Resolution},
};
use crabwise_gui::review::{Choice, MergeRequest, Review, operation};
use std::fs;

fn files(data: [&str; 3]) -> (tempfile::TempDir, MergeRequest) {
    let dir = tempfile::tempdir().unwrap();
    let [base, left, right] = ["base.txt", "left.txt", "right.txt"].map(|s| dir.path().join(s));
    let req = MergeRequest::files(base, left, right);
    for (path, text) in req.paths().into_iter().zip(data) {
        fs::write(path, text).unwrap();
    }
    (dir, req)
}

fn preview(m: &Review) -> Vec<String> {
    let mut lines = Vec::new();
    for row in 0..m.output_rows() {
        let (_, number, text) = m.output_row(row);
        if let Some(i) = number {
            assert_eq!(i, lines.len());
            lines.push(text.to_string());
        }
    }
    lines
}

#[test]
fn u04_m04_and_m09_restore_exact_block_and_pending_state() {
    for (data, base, expected) in [
        (
            ["a\nb\n", "a\nX\n", "a\nY\n"],
            "b\n",
            ["a\nX\n", "a\nb\n", "a\nY\n"],
        ),
        (
            ["a\nc\n", "a\nX\nZ\nc\n", "a\nX\nW\nc\n"],
            "",
            ["a\nX\nZ\nc\n", "a\nX\nc\n", "a\nX\nW\nc\n"],
        ),
    ] {
        let (_dir, req) = files(data);
        let mut m = Review::compute(&req, &operation()).unwrap();
        let block = m.block_for_conflict(1).unwrap();
        assert_eq!(m.block_for_conflict(0), None);
        assert_eq!(m.edit_text(block), base);
        assert!(m.choose(1, Choice::Pick(Resolution::Combine)).is_err());
        assert!(!m.can_undo() && !m.dirty() && m.needs_confirmation());
        for (choice, wanted) in [Resolution::Left, Resolution::Base, Resolution::Right]
            .into_iter()
            .zip(expected)
        {
            m.choose(1, Choice::Pick(choice)).unwrap();
            assert_eq!(m.unresolved(), 0);
            assert_eq!(m.bytes(false, &operation()).unwrap(), wanted.as_bytes());
            assert_eq!(preview(&m), wanted.lines().collect::<Vec<_>>());
            assert_eq!(m.undo(), Some(block));
            assert_eq!(m.unresolved(), 1);
            assert_eq!(m.blocks()[block].choice(), Choice::Pending);
            assert!(m.snapshot(false).is_err());
            assert_eq!(m.redo(), Some(block));
            assert_eq!(m.bytes(false, &operation()).unwrap(), wanted.as_bytes());
            assert_eq!(m.undo(), Some(block));
        }
        assert!(!m.dirty() && !m.can_undo());
    }
}

#[test]
fn u05_distinct_conflicts_preserve_other_choices_and_unterminated_eof() {
    let (_dir, mut req) = files(["a\nb\nc", "X\nb\nY", "U\nb\nV"]);
    req.policy = ConflictPolicy::Direct;
    let mut m = Review::compute(&req, &operation()).unwrap();
    let [first, last] = [1, 2].map(|i| m.block_for_conflict(i).unwrap());
    assert_eq!(m.navigate(first, false, true), Some(last));
    assert_eq!(m.navigate(last, true, true), Some(first));
    m.choose(2, Choice::RightThenLeft).unwrap();
    assert_eq!(m.navigate(first, true, true), Some(first));
    m.choose(1, Choice::Pick(Resolution::Both)).unwrap();
    assert_eq!(m.navigate(first, true, true), None);
    assert_eq!(m.navigate(first, true, false), Some(last));
    assert_eq!(m.bytes(false, &operation()).unwrap(), b"X\nU\nb\nV\nY");
    let before = m.snapshot(false).unwrap();
    m.edit(first, "Ω\t🦀\n雪".into()).unwrap();
    assert_eq!(m.max_columns(), 6);
    assert_eq!(m.blocks()[last].choice(), Choice::RightThenLeft);
    assert_eq!(preview(&m), ["Ω\t🦀", "雪", "b", "V", "Y"]);
    assert_eq!(
        m.bytes(false, &operation()).unwrap(),
        "Ω\t🦀\n雪\nb\nV\nY".as_bytes()
    );
    assert_eq!(before.bytes(&operation()).unwrap(), b"X\nU\nb\nV\nY");
    m.edit(first + 1, String::new()).unwrap();
    assert_eq!(preview(&m), ["Ω\t🦀", "雪", "V", "Y"]);
    assert_eq!(m.undo(), Some(first + 1));
    m.choose(1, Choice::Pending).unwrap();
    assert!(!m.can_redo());
    assert_eq!(m.unresolved(), 1);
    assert_eq!(m.undo(), Some(first));
    assert_eq!(m.blocks()[first].choice(), Choice::Manual);
    assert_eq!(m.blocks()[last].text(), "V\nY");
}

#[test]
fn joined_crlf_across_decisions_counts_as_one_terminator() {
    let (_dir, mut req) = files(["a\nb\nc", "X\nb\nY", "U\nb\nV"]);
    req.policy = ConflictPolicy::Direct;
    let mut m = Review::compute(&req, &operation()).unwrap();
    let [first, last] = [1, 2].map(|i| m.block_for_conflict(i).unwrap());
    m.edit(first, "X\r".into()).unwrap();
    m.edit(last, "\nY".into()).unwrap();
    assert_eq!(preview(&m), ["X", "b", "", "Y"]);
    m.edit(first + 1, String::new()).unwrap();
    assert_eq!(preview(&m), ["X", "Y"]);
    assert_eq!(m.bytes(false, &operation()).unwrap(), b"X\r\nY");
    m.undo();
    assert_eq!(preview(&m), ["X", "b", "", "Y"]);
}

#[test]
fn u06_explicit_markers_and_save_checkpoints_cover_edits_and_encoding() {
    let (dir, req) = files(["a\rb\r", "a\rX\r", "a\rY\r"]);
    let mut m = Review::compute(&req, &operation()).unwrap();
    assert!(m.bytes(false, &operation()).is_err());
    let marked = m.bytes(true, &operation()).unwrap();
    assert_eq!(
        marked,
        b"a\r<<<<<<< left.txt\rX\r=======\rY\r>>>>>>> right.txt\r"
    );
    assert!(m.needs_confirmation());
    let block = m.block_for_conflict(1).unwrap();
    m.edit(block, "one\r\n\rβ".into()).unwrap();
    assert_eq!(preview(&m), ["a", "one", "", "β"]);
    m.set_encoding(Encoding::Utf16Be);
    let path = dir.path().join("merged.txt");
    let save = m.snapshot(false).unwrap();
    let target = save.prepare(&path, &operation()).unwrap();
    let bytes = save.bytes(&operation()).unwrap();
    target.save(&bytes, &operation()).unwrap();
    m.mark_saved();
    assert!(!m.needs_confirmation());
    let saved = fs::read(&path).unwrap();
    assert!(saved.starts_with(&[0xfe, 0xff]));
    assert_eq!(Document::decode(saved).unwrap().as_str(), "a\rone\r\n\rβ");
    m.set_encoding(Encoding::Utf8);
    assert!(m.dirty());
    m.set_encoding(Encoding::Utf16Be);
    assert!(!m.dirty());
    assert_eq!(m.undo(), Some(block));
    assert!(m.needs_confirmation());
    assert_eq!(m.redo(), Some(block));
    assert!(!m.needs_confirmation());
    m.undo();
    m.choose(1, Choice::Pick(Resolution::Base)).unwrap();
    assert!(m.needs_confirmation() && !m.can_redo());
}

#[test]
fn no_input_or_externally_changed_output_can_be_replaced() {
    let (dir, req) = files(["a", "a", "b"]);
    let m = Review::compute(&req, &operation()).unwrap();
    let snapshot = m.snapshot(false).unwrap();
    for input in req.paths() {
        assert!(snapshot.prepare(input, &operation()).is_err());
    }
    let output = dir.path().join("out");
    for external in [b"new".as_slice(), b"old"] {
        let dest = snapshot.prepare(&output, &operation()).unwrap();
        fs::write(&output, external).unwrap();
        assert!(dest.save(b"b", &operation()).is_err());
        assert_eq!(fs::read(&output).unwrap(), external);
    }
    assert_eq!(fs::read(&req.base).unwrap(), b"a");
    let op = operation();
    op.cancellation().cancel();
    assert!(Review::compute(&req, &op).is_err());
    assert!(snapshot.bytes(&op).is_err());
}

#[test]
fn entirely_empty_result_still_accepts_an_edit() {
    let (_dir, req) = files([""; 3]);
    let mut m = Review::compute(&req, &operation()).unwrap();
    assert_eq!(m.input_rows(), 0);
    assert_eq!(m.output_row(0), (0, None, ""));
    assert_eq!(m.navigate(0, true, false), None);
    assert!(m.edit(0, "x\0".into()).is_err());
    assert!(!m.needs_confirmation());
    m.edit(0, "雪\r\n\r\n".into()).unwrap();
    assert_eq!(preview(&m), ["雪", ""]);
    assert_eq!(
        m.bytes(false, &operation()).unwrap(),
        "雪\r\n\r\n".as_bytes()
    );
    m.undo();
    assert!(m.bytes(false, &operation()).unwrap().is_empty());
}

#[test]
fn merge_keeps_diff_inputs_and_options_and_resets_the_destination() {
    let inputs = cart::inputs();
    let mut diff = inputs.diff.clone();
    diff.alignment.algorithm = Algorithm::Patience;
    let mut req = MergeRequest::from_diff(&diff);
    assert_eq!(req.diff.alignment.algorithm, Algorithm::Patience);
    assert!(!req.ready());
    req.open(0, inputs.base.clone());
    let mut m = Review::compute(&req, &operation()).unwrap();
    assert_eq!(m.profile(), "python");
    assert_eq!(m.unresolved(), 3);
    m.choose(3, Choice::Pick(Resolution::Combine)).unwrap();
    let receipt = m.blocks()[m.block_for_conflict(3).unwrap()].text();
    assert!(receipt.contains("Your order") && receipt.contains("Shipping"));
    assert_eq!(receipt.matches("Items").count(), 1);
    assert_eq!(m.unresolved(), 2);
    req.output = Some("old.txt".into());
    req.open(1, "left.txt".into());
    assert!(req.ready() && req.output.is_none());
    assert_eq!(req.base, inputs.base);
    assert_eq!(req.diff.paths[1], inputs.diff.paths[1]);
}

#[test]
fn agreed_and_one_sided_edits_can_be_overridden_and_restored() {
    use crabwise_core::merge::Origin;
    let (_dir, mut req) = files(["a\nb\nc\nd\ne\n", "a\nX\nc\nd\nZ\n", "a\nb\nc\nY\nZ\n"]);
    req.policy = ConflictPolicy::Direct;
    let mut m = Review::compute(&req, &operation()).unwrap();
    let auto: Vec<_> = (0..m.blocks().len())
        .filter(|&b| m.automatic_origin(b).is_some())
        .collect();
    assert_eq!(auto.len(), 3);
    let [l, r, both] = [auto[0], auto[1], auto[2]];
    assert_eq!(m.automatic_origin(l), Some(Origin::Left));
    assert_eq!(m.automatic_origin(r), Some(Origin::Right));
    assert_eq!(m.automatic_origin(both), Some(Origin::Both));
    assert_eq!(m.next_auto(l, true), Some(r));
    assert_eq!(m.next_auto(l, false), Some(both));
    let before = m.bytes(false, &operation()).unwrap();
    for b in auto {
        m.choose_block(b, Choice::Pick(Resolution::Base)).unwrap();
        assert_ne!(m.bytes(false, &operation()).unwrap(), before);
        assert!(m.dirty());
        assert_eq!(m.unresolved(), 0);
        m.choose_block(b, Choice::Automatic).unwrap();
        assert!(
            !m.dirty(),
            "restoring the original auto decision should be clean"
        );
        assert_eq!(m.bytes(false, &operation()).unwrap(), before);
        assert_eq!(m.undo(), Some(b));
        assert_eq!(m.blocks()[b].choice(), Choice::Pick(Resolution::Base));
        assert_eq!(m.redo(), Some(b));
        assert!(m.choose_block(b, Choice::Pending).is_err());
    }
}

#[test]
fn automatic_insertions_and_deletions_are_editable_even_with_no_result_line() {
    let (_dir, mut req) = files(["a\nb\nc\n", "a\nc\n", "a\nb\nc\nx\n"]);
    req.policy = ConflictPolicy::Direct;
    let mut m = Review::compute(&req, &operation()).unwrap();
    let deleted = m.next_auto(0, true).unwrap();
    let inserted = m.next_auto(deleted, true).unwrap();
    assert_eq!(m.blocks()[deleted].text(), "");
    assert_eq!(m.blocks()[inserted].text(), "x\n");
    m.choose_block(deleted, Choice::Pick(Resolution::Right))
        .unwrap();
    m.choose_block(inserted, Choice::Pick(Resolution::Left))
        .unwrap();
    assert_eq!(m.bytes(false, &operation()).unwrap(), b"a\nb\nc\n");
    m.choose_block(deleted, Choice::Automatic).unwrap();
    m.choose_block(inserted, Choice::Automatic).unwrap();
    assert_eq!(m.bytes(false, &operation()).unwrap(), b"a\nc\nx\n");
}
#[test]
fn ordered_results_keep_the_source_of_each_visible_line() {
    let (_dir, req) = files(["a\nbase\n", "a\nα\nβ\nγ", "a\nR"]);
    let mut m = Review::compute(&req, &operation()).unwrap();
    let b = m.block_for_conflict(1).unwrap();
    let left = Choice::Pick(Resolution::Left);
    let right = Choice::Pick(Resolution::Right);
    assert_eq!(m.ordered_sources(b), None);
    m.choose(1, Choice::Pick(Resolution::Both)).unwrap();
    assert_eq!(m.ordered_sources(b), Some([(1..4, left), (4..5, right)]));
    assert_eq!(preview(&m), ["a", "α", "β", "γ", "R"]);
    m.choose(1, Choice::RightThenLeft).unwrap();
    assert_eq!(m.ordered_sources(b), Some([(1..2, right), (2..5, left)]));
    assert_eq!(preview(&m), ["a", "R", "α", "β", "γ"]);
    m.edit(b, "manual".into()).unwrap();
    assert!(m.ordered_sources(b).is_none());
    m.undo();
    assert_eq!(m.ordered_sources(b), Some([(1..2, right), (2..5, left)]));

    let (_dir, req) = files(["base", "", "R1\nR2\n"]);
    let mut m = Review::compute(&req, &operation()).unwrap();
    m.choose(1, Choice::Pick(Resolution::Both)).unwrap();
    assert_eq!(m.ordered_sources(0), Some([(0..0, left), (0..2, right)]));
    m.choose(1, Choice::RightThenLeft).unwrap();
    assert_eq!(m.ordered_sources(0), Some([(0..2, right), (2..2, left)]));
}
#[test]
fn combine_tracks_each_source_through_context_edits_and_undo() {
    use Resolution::{Base, Combine, Left, Right};
    let (_dir, req) = files([
        "header\na\nb\nc\nd\ne",
        "header\n雪\nb\nc\nd\nβ",
        "header\na\nb\n🦀\nd\ne",
    ]);
    let mut m = Review::compute(&req, &operation()).unwrap();
    let b = m.block_for_conflict(1).unwrap();
    let sources = |m: &Review| {
        let block = &m.blocks()[b];
        (block.output_start()..block.output_start() + block.output_rows())
            .filter_map(|row| block.source_at(row).map(|p| p.choice))
            .collect::<Vec<_>>()
    };
    m.choose(1, Choice::Pick(Combine)).unwrap();
    let expected = [Left, Base, Right, Base, Left].map(Choice::Pick);
    assert_eq!(sources(&m), expected);
    assert_eq!(preview(&m), ["header", "雪", "b", "🦀", "d", "β"]);
    assert_eq!(
        m.bytes(false, &operation()).unwrap(),
        "header\n雪\nb\n🦀\nd\nβ".as_bytes()
    );
    assert_eq!(m.blocks()[b].source_at(3).unwrap().input_start, 3);
    assert!(m.blocks()[b].source_at(0).is_none());
    assert!(m.blocks()[b].source_at(6).is_none());
    m.edit(0, "heading\nextra\n".into()).unwrap();
    assert_eq!(sources(&m), expected);
    assert_eq!(m.blocks()[b].source_at(4).unwrap().input_start, 3);
    m.edit(b, "replacement".into()).unwrap();
    assert!(sources(&m).is_empty());
    m.undo();
    assert_eq!(sources(&m), expected);
    m.undo();
    m.undo();
    assert!(sources(&m).is_empty());
    m.redo();
    assert_eq!(sources(&m), expected);
}

#[test]
fn combine_skips_deletions_and_tracks_duplicate_lines_by_origin() {
    use Resolution::{Base, Combine, Left, Right};
    let (_dir, req) = files([
        "a\r\nb\r\nc\r\nd\r\ne\r\n",
        "b\r\nc\r\nd\r\nsame\r\n",
        "a\r\nb\r\nsame\r\nd\r\ne\r\n",
    ]);
    let mut m = Review::compute(&req, &operation()).unwrap();
    m.choose(1, Choice::Pick(Combine)).unwrap();
    assert_eq!(preview(&m), ["b", "same", "d", "same"]);
    let b = &m.blocks()[m.block_for_conflict(1).unwrap()];
    for (row, side) in [Base, Right, Base, Left].into_iter().enumerate() {
        let p = b.source_at(row).unwrap();
        assert_eq!(p.choice, Choice::Pick(side));
        assert_eq!(p.input_start, row + 1);
    }
    assert!(b.source_at(4).is_none());
}
#[test]
fn combine_uses_the_rendered_source_for_an_agreed_change() {
    use Resolution::{Combine, Left, Right};
    let (_dir, req) = files(["a\nb\nc", "X\nshared\nc", "a\nshared\nY"]);
    let mut m = Review::compute(&req, &operation()).unwrap();
    m.choose(1, Choice::Pick(Combine)).unwrap();
    assert_eq!(preview(&m), ["X", "shared", "Y"]);
    let block = &m.blocks()[m.block_for_conflict(1).unwrap()];
    // The automatic renderer takes the left copy when both sides agree.
    for (row, side) in [Left, Left, Right].into_iter().enumerate() {
        assert_eq!(block.source_at(row).unwrap().choice, Choice::Pick(side));
    }
}

#[test]
fn manual_merge_can_recover_from_an_unrepresentable_result_without_losing_edits() {
    let (dir, mut req) = files(["base", "left", "right"]);
    req.base_encoding = Some(Encoding::Utf16LeNoBom);
    req.diff.encodings = [Some(Encoding::Windows1252), Some(Encoding::ShiftJis)];
    for (path, raw) in req
        .paths()
        .into_iter()
        .zip([&b"b\0"[..], b"\x80", b"\x82\xa0"])
    {
        fs::write(path, raw).unwrap();
    }
    req.encoding = Some(Encoding::Windows1252);
    let mut review = Review::compute(&req, &operation()).unwrap();
    assert_eq!(review.docs().map(Document::as_str), ["b", "€", "あ"]);
    let block = review.block_for_conflict(1).unwrap();
    review.edit(block, "€\r\nend".into()).unwrap();
    let path = dir.path().join("saved");
    let good = review.snapshot(false).unwrap();
    let bytes = good.bytes(&operation()).unwrap();
    assert_eq!(bytes, b"\x80\r\nend");
    good.prepare(&path, &operation())
        .unwrap()
        .save(&bytes, &operation())
        .unwrap();
    review.mark_saved();
    review.edit(block, "€\r\nあ".into()).unwrap();
    let error = review.bytes(false, &operation()).unwrap_err();
    assert!(
        error.contains("U+3042") && error.contains("byte 5"),
        "{error}"
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(review.undo(), Some(block));
    assert!(!review.dirty());
    assert_eq!(review.bytes(false, &operation()).unwrap(), bytes);
    assert_eq!(review.redo(), Some(block));
    review.set_encoding(Encoding::Utf8Bom);
    assert_eq!(
        review.bytes(false, &operation()).unwrap(),
        "\u{feff}€\r\nあ".as_bytes()
    );
    assert_eq!(good.bytes(&operation()).unwrap(), bytes);
}
