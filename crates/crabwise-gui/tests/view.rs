#[path = "support/orders.rs"]
mod orders;

use crabwise_core::{Class, EditKind, Operation, Stage, Stop};
use crabwise_gui::{Diff, Jobs, Position, Request, Selection, TextWindow};
use std::sync::mpsc;

fn compare_orders() -> Diff {
    Diff::compute(&orders::pair(), &Operation::default()).unwrap()
}

#[test]
fn unicode_hit_testing_expands_tabs_without_splitting_graphemes() {
    let raw = "a\t👩‍💻e\u{301}雪";
    let w = TextWindow::new(raw, 0, 50);
    assert_eq!(w.text, "a   👩‍💻e\u{301}雪");
    assert_eq!(w.original(2), 1);
    assert_eq!(w.original(3), 2);
    let emoji = 2.."a\t👩‍💻".len();
    let glyph = w.display(emoji.clone());
    assert_eq!(&w.text[glyph.clone()], "👩‍💻");
    for i in glyph {
        assert!([emoji.start, emoji.end].contains(&w.original(i)));
    }
    let scrolled = TextWindow::new(raw, 4, 2);
    assert_eq!(scrolled.text, "👩‍💻");
    assert_eq!(scrolled.original(0), 2);
    assert_eq!(scrolled.original(usize::MAX), emoji.end);
    assert!(!scrolled.end);
    assert_eq!(TextWindow::new(raw, 100, 10).original(0), raw.len());
}

#[test]
fn clicking_either_gap_selects_its_counterpart_even_with_hidden_context() {
    for changes_only in [false, true] {
        let request = Request {
            changes_only,
            ..orders::pair()
        };
        let m = Diff::compute(&request, &Operation::default()).unwrap();
        for side in 0..2 {
            let other = 1 - side;
            let gap = (0..m.shown.len())
                .find(|&row| {
                    m.row(row).line(side).is_none()
                        && m.row(row)
                            .line(other)
                            .is_some_and(|line| !m.text(other, line).is_empty())
                })
                .unwrap();
            let selected = Selection::line(&m, gap, side).unwrap();
            assert_eq!(selected.side, other);
            assert_eq!(selected.anchor, Position { row: gap, byte: 0 });
            assert_eq!(Some(selected), Selection::line(&m, gap, other));
            assert_eq!(
                selected.copy(&m),
                m.text(other, m.row(gap).line(other).unwrap())
            );
        }
        assert!(Selection::line(&m, m.shown.len(), 0).is_none());
    }
}

#[test]
fn numbered_blank_lines_stay_on_the_clicked_side() {
    let m = compare_orders();
    for side in 0..2 {
        let row = (0..m.shown.len())
            .find(|&i| {
                m.row(i)
                    .line(side)
                    .is_some_and(|n| m.text(side, n).is_empty())
            })
            .unwrap();
        let selection = Selection::line(&m, row, side).unwrap();
        assert_eq!(selection.side, side);
        assert_eq!(selection.anchor, Position { row, byte: 0 });
        assert_eq!(selection.head, selection.anchor);
        assert!(selection.copy(&m).is_empty());
    }
}

#[test]
fn gaps_never_add_bytes_and_reverse_selection_preserves_the_original() {
    let m = compare_orders();
    for side in 0..2 {
        let selection = Selection::all(&m, side).unwrap();
        let original = m.docs[side].as_str();
        assert_eq!(selection.copy(&m), original);
        assert_eq!(
            Selection {
                anchor: selection.head,
                head: selection.anchor,
                ..selection
            }
            .copy(&m),
            original
        );
        let gap = m
            .shown
            .iter()
            .position(|&i| m.rows[i].line(side).is_none())
            .unwrap();
        assert!(
            Selection {
                side,
                anchor: Position { row: gap, byte: 0 },
                head: Position {
                    row: gap,
                    byte: usize::MAX
                }
            }
            .copy(&m)
            .is_empty()
        );
    }
    let row = m
        .shown
        .iter()
        .position(|&i| {
            m.rows[i]
                .line(0)
                .is_some_and(|l| m.text(0, l).contains("Café"))
        })
        .unwrap();
    let text = m.text(0, m.row(row).line(0).unwrap());
    let byte = text.find("Café").unwrap();
    let sel = Selection {
        side: 0,
        head: Position { row, byte },
        anchor: Position {
            row,
            byte: byte + "Café".len(),
        },
    };
    assert_eq!(sel.copy(&m), "Café");
}

#[test]
fn collapsed_rows_keep_group_boundaries_and_original_coordinates() {
    let original = compare_orders();
    let mut req = orders::pair();
    req.changes_only = true;
    let m = Diff::compute(&req, &Operation::default()).unwrap();
    assert_eq!(original.groups, m.groups);
    assert_eq!(original.counts, m.counts);
    assert!(m.shown.len() < m.rows.len());
    assert_eq!(
        m.shown.len(),
        m.counts.added + m.counts.removed + m.counts.replaced
    );
    assert_eq!(m.starts.len(), m.groups.len());
    for (i, &start) in m.starts.iter().enumerate() {
        assert_eq!(m.group(start), Some(i));
        assert_eq!(m.shown[start], m.groups[i].start);
        let next = m.navigate(start, true).unwrap();
        assert_eq!(m.navigate(next, false), Some(start));
        let end = start + m.groups[i].len() - 1;
        assert_eq!(m.navigate(end, true), Some(next));
        assert_eq!(m.navigate(end, false), m.navigate(start, false));
    }
    req.ignore_unimportant = true;
    let filtered = Diff::compute(&req, &Operation::default()).unwrap();
    assert!(filtered.counts.minor > 0);
    assert_eq!(filtered.shown.len() + filtered.counts.minor, m.shown.len());
    assert!((0..filtered.shown.len()).all(|i| filtered.edit(i).class == Class::Important));
    let copied = Selection::all(&filtered, 0).unwrap().copy(&filtered);
    assert!(!copied.contains("Standard shipping"));
    assert!(!copied.contains("from decimal"));
    assert!(copied.contains("TAX_RATE"));
}

#[test]
fn swapping_and_replacing_one_input_preserves_the_other() {
    let mut request = orders::pair();
    request.paths.swap(0, 1);
    let m = Diff::compute(&request, &Operation::default()).unwrap();
    assert_eq!(m.docs[1].as_str(), compare_orders().docs[0].as_str());
    assert_eq!(m.edit(m.starts[0]).edit.kind, EditKind::Insert);
    request.open(1, "right.c".into());
    assert!(request.ready());
    assert_eq!(request.paths[0], orders::pair().paths[1]);
    request.open(0, "left.c".into());
    assert!(request.ready());
}

#[test]
fn empty_and_filtered_views_do_not_fabricate_rows() {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/d01-empty.txt");
    let r = Request::files(p.clone(), p);
    let m = Diff::compute(&r, &Operation::default()).unwrap();
    assert!(Selection::all(&m, 0).is_none());
    assert_eq!(m.navigate(0, true), None);
    assert_eq!(m.group(0), None);
    assert!(m.rows.is_empty() && m.overview.is_empty());
    let mut same = orders::pair();
    same.paths[0] = same.paths[1].clone();
    same.changes_only = true;
    let m = Diff::compute(&same, &Operation::default()).unwrap();
    assert!(m.shown.is_empty() && !m.rows.is_empty());
    assert!(m.starts.is_empty());
}

#[test]
fn superseded_and_cancelled_jobs_cannot_publish_or_clear_another_job() {
    let mut jobs = Jobs::default();
    let first = Operation::default();
    let old = jobs.begin(&first);
    let done = Diff::compute(&orders::pair(), &first).unwrap();
    let second = Operation::default();
    let current = jobs.begin(&second);
    assert_eq!(first.check(), Err(Stop::Cancelled));
    // A successful result can already be queued on the UI thread.
    assert!(!done.shown.is_empty() && !jobs.accept(old) && jobs.busy());
    jobs.cancel();
    assert_eq!(second.check(), Err(Stop::Cancelled));
    assert!(!jobs.accept(current) && !jobs.busy());
    let last = jobs.begin(&Operation::default());
    assert!(jobs.accept(last));
    assert!(!jobs.accept(last));
}

#[test]
fn changing_rules_during_background_comparison_then_cancelling() {
    // A barrier makes the interleaving deterministic even on fast machines.
    let mut jobs = Jobs::default();
    let (ready, rx) = mpsc::channel();
    let (resume, wait) = mpsc::channel();
    let op = Operation::default().with_progress(move |stage| {
        if stage == Stage::Preparing {
            ready.send(()).unwrap();
            wait.recv().unwrap();
        }
    });
    let old = jobs.begin(&op);
    let thread = std::thread::spawn(move || Diff::compute(&orders::pair(), &op));
    rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    let mut req = orders::pair();
    req.options.ignore_case = true;
    let new_op = Operation::default();
    let next = jobs.begin(&new_op);
    jobs.cancel();
    resume.send(()).unwrap();
    assert_eq!(
        thread.join().unwrap().err().as_deref(),
        Some("operation cancelled")
    );
    assert_eq!(
        Diff::compute(&req, &new_op).err().as_deref(),
        Some("operation cancelled")
    );
    assert!(!jobs.accept(old) && !jobs.accept(next));
    assert!(Diff::compute(&req, &Operation::default()).is_ok());
}

#[test]
fn input_and_view_respect_the_operation_budget() {
    let req = orders::pair();
    let result = Diff::compute(&req, &Operation::new(1, 100_000));
    assert!(result.err().unwrap().contains("memory"));
    let mut bad = req;
    bad.profile = "unknown-lang".into();
    assert!(
        Diff::compute(&bad, &Operation::default())
            .err()
            .unwrap()
            .contains("unknown profile")
    );
}
