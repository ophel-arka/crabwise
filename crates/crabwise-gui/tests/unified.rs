#[path = "support/orders.rs"]
mod orders;

use crabwise_core::{Algorithm, Class, Operation};
use crabwise_gui::{
    Changes, Diff, ListRow, Position, Request, Selection,
    ViewMode::{Connected, SideBySide, Unified},
};
use std::sync::Arc;

fn compare(left: &str, right: &str) -> Diff {
    let mut req = Request::files("left.txt".into(), "right.txt".into());
    req.alignment.algorithm = Algorithm::Myers;
    Diff::compute_bytes(
        &req,
        &[Arc::from(left.as_bytes()), Arc::from(right.as_bytes())],
        &Operation::default(),
    )
    .unwrap()
}

fn check_projection(m: &Diff) {
    let view = m.view(Unified);
    assert_eq!(view.starts.len(), m.groups.len());
    assert_eq!(view.row(view.len), None);
    let mut expected = Vec::new();
    let mut at = 0;
    while at < m.shown.len() {
        if let Some(i) = m.group(at) {
            assert_eq!(view.starts[i], expected.len());
            let end = at + m.groups[i].len();
            for side in 0..2 {
                for aligned in at..end {
                    if m.row(aligned).line(side).is_some() {
                        expected.push((aligned, Some(side)));
                    }
                }
            }
            at = end;
        } else {
            assert_eq!(m.edit(at).class, Class::Equal);
            expected.push((at, None));
            at += 1;
        }
    }
    assert_eq!(expected.len(), view.len);
    for (item, (aligned, source)) in expected.into_iter().enumerate() {
        let row = view.row(item).expect("missing projected row");
        assert_eq!((row.aligned, row.source), (aligned, source));
        for side in 0..2 {
            if source.is_none_or(|s| s == side) || m.row(aligned).line(side).is_none() {
                assert_eq!(view.index(aligned, side), item);
            }
        }
        let line = Selection::line_in(view, item, 0).unwrap();
        let side = source.unwrap_or(0);
        assert_eq!(line.side, side);
        assert_eq!(
            line.copy_in(view),
            m.text(side, m.row(aligned).line(side).unwrap())
        );
        let paired = line.remap(view, m.view(SideBySide)).unwrap();
        assert_eq!(paired.copy(m), line.copy_in(view));
        assert_eq!(paired.remap(m.view(SideBySide), view), Some(line));
    }
}

#[test]
fn shared_context_then_all_removals_before_all_additions() {
    let m = compare("a\nold\nwas\nz\n", "a\nnew\nnow\nmore\nz\n");
    check_projection(&m);
    let view = m.view(Unified);
    assert_eq!(view.starts, [1]);
    assert_eq!(
        Selection::all_in(view, 1).unwrap().copy_in(view),
        "a\nold\nwas\nnew\nnow\nmore\nz\n"
    );
    assert_eq!(view.row(6).unwrap().source, None);
    let shared = m.row(view.row(6).unwrap().aligned);
    assert_eq!([shared.line(0), shared.line(1)], [Some(3), Some(4)]);
}

fn check_list(m: &Diff, folded: bool) {
    for mode in [SideBySide, Unified, Connected] {
        let view = m.view(mode);
        let mut slot = 0;
        for item in 0..view.len {
            if folded
                && let Ok(i) = view.starts.binary_search(&item)
                && i > 0
            {
                let omitted = &m.rows[m.groups[i - 1].end..m.groups[i].start];
                let hidden = [0, 1].map(|s| omitted.iter().filter(|r| r.line(s).is_some()).count());
                assert_eq!(
                    view.list_row(slot),
                    Some(ListRow::Separator {
                        next_group: i,
                        hidden
                    })
                );
                assert_eq!(view.item_at(slot), Some(item));
                slot += 1;
            }
            assert_eq!(view.list_row(slot), Some(ListRow::Text(item)));
            assert_eq!(view.item_at(slot), Some(item));
            assert_eq!(view.list_index(item), slot);
            slot += 1;
        }
        assert_eq!(view.list_len(), slot);
        assert_eq!(view.list_row(slot), None);
        let mut bins: Vec<_> = view
            .starts
            .iter()
            .map(|&i| view.list_index(i) * 1024 / slot)
            .collect();
        bins.dedup();
        assert_eq!(view.overview.iter().map(|t| t.0).collect::<Vec<_>>(), bins);
    }
}

#[test]
fn filtered_separators_count_real_lines_on_each_side_and_stay_out_of_copies() {
    let mut req = Request::files("left.txt".into(), "right.txt".into());
    req.alignment.algorithm = Algorithm::Myers;
    req.changes_only = true;
    req.ignore_unimportant = true;
    req.options.ignore_blank_lines = true;
    let docs: [Arc<[u8]>; 2] = [
        Arc::from(b"start\na\nonly one\nb\nmiddle\n\nmore\nc\nend\n".as_slice()),
        Arc::from(b"start\nx\nonly one\ny\nmiddle\nmore\nz\nend\n".as_slice()),
    ];
    let m = Diff::compute_bytes(&req, &docs, &Operation::default()).unwrap();
    check_list(&m, true);
    for mode in [SideBySide, Unified, Connected] {
        let view = m.view(mode);
        let counts: Vec<_> = (0..view.list_len())
            .filter_map(|s| match view.list_row(s)? {
                ListRow::Text(_) => None,
                ListRow::Separator { hidden, .. } => Some(hidden),
            })
            .collect();
        assert_eq!(counts, [[1, 1], [3, 2]]);
        let expected = if mode != Unified {
            "a\nb\nc\n"
        } else {
            "a\nx\nb\ny\nc\nz\n"
        };
        assert_eq!(Selection::all_in(view, 0).unwrap().copy_in(view), expected);
    }
    let mut changes = Changes::new(&m);
    assert!(changes.transfer(&m, 1, 1).unwrap());
    let after = Diff::compute_bytes(&req, &changes.bytes(), &Operation::default()).unwrap();
    check_list(&after, true);
    assert_eq!(
        after.view(SideBySide).list_row(1),
        Some(ListRow::Separator {
            next_group: 1,
            hidden: [5, 4]
        })
    );
    let identical = Diff::compute_bytes(
        &req,
        &[docs[0].clone(), docs[0].clone()],
        &Operation::default(),
    )
    .unwrap();
    check_list(&identical, true);
}

#[test]
fn positions_round_trip_with_filters_and_separate_edits() {
    for changes_only in [false, true] {
        for ignore_unimportant in [false, true] {
            for separate in [false, true] {
                for algorithm in [
                    Algorithm::Standard,
                    Algorithm::Patience,
                    Algorithm::Position,
                    Algorithm::Myers,
                ] {
                    let req = Request {
                        changes_only,
                        ignore_unimportant,
                        separate,
                        alignment: crabwise_core::AlignmentOptions {
                            algorithm,
                            ..Default::default()
                        },
                        ..orders::pair()
                    };
                    let diff = Diff::compute(&req, &Operation::default()).unwrap();
                    check_projection(&diff);
                    check_list(&diff, changes_only);
                }
            }
        }
    }
    for (a, b) in [
        ("", ""),
        ("", "a\n\n"),
        ("a\n", ""),
        ("\n", "\n"),
        ("a\nb\nc", "d"),
        ("a\n", "a\r\n"),
    ] {
        check_projection(&compare(a, b));
    }
}

#[test]
fn reverse_selection_copies_visible_text_across_sources_including_final_lines() {
    let m = compare("a\r\nold\t🌻", "a\r\nnew雪");
    let view = m.view(Unified);
    let s = Selection {
        side: 1,
        anchor: Position { row: 2, byte: 3 },
        head: Position { row: 1, byte: 1 },
    };
    assert_eq!(s.copy_in(view), "ld\t🌻\nnew");
    assert!(s.remap(view, m.view(SideBySide)).is_none());
    assert_eq!(
        Selection::all_in(view, 0).unwrap().copy_in(view),
        "a\r\nold\t🌻\nnew雪"
    );
}

#[test]
fn remap_never_changes_what_gets_copied_when_endpoints_are_shared() {
    let m = compare("a\nz\n", "a\nadded\nz\n");
    let unified = m.view(Unified);
    let split = m.view(SideBySide);
    let both = Selection::all_in(unified, 0).unwrap();
    assert!(both.remap(unified, split).is_none());
    let right = Selection::all_in(split, 1).unwrap();
    assert_eq!(
        right.remap(split, unified).unwrap().copy_in(unified),
        right.copy(&m)
    );
    let left = Selection::all_in(split, 0).unwrap();
    assert!(left.remap(split, unified).is_none());
}

#[test]
fn transfer_from_expanded_replacement_uses_the_paired_row() {
    let m = compare("x\nold1\nold2\nz\n", "x\nnew1\nnew2\nz\n");
    let view = m.view(Unified);
    let mut changes = Changes::new(&m);
    let at = view.row(4).unwrap();
    assert_eq!(at.source, Some(1));
    assert!(changes.transfer_line(&m, at.aligned, 1).unwrap());
    assert_eq!(&*changes.bytes()[0], b"x\nold1\nnew2\nz\n");
    assert!(changes.undo());
    assert!(
        changes
            .transfer(&m, m.group(at.aligned).unwrap(), 0)
            .unwrap()
    );
    assert_eq!(changes.bytes()[1], changes.bytes()[0]);
}
