use super::{Diff, Layout, ListRow, ViewMode, flow};

impl Layout<2> {
    pub fn new(m: &Diff, flow: &flow::Flow<2>) -> Self {
        let mut layout = Self::default();
        let view = m.view(ViewMode::Connected);
        let mut next = 0;
        let mut slot = 0;
        // A whole change is one segment, including a delete followed by
        // a separate insert. Fold separators occupy one row on each side.
        while slot < view.list_len() {
            let block = next < m.starts.len() && view.list_index(m.starts[next]) == slot;
            let count = if block {
                next += 1;
                m.groups[next - 1].len()
            } else {
                1
            };
            layout.segment((slot..slot + count).map(|slot| match view.list_row(slot) {
                Some(ListRow::Text(item)) => [0, 1].map(|s| {
                    if m.row(item).line(s).is_some() {
                        flow.parts(slot, s)
                    } else {
                        0
                    }
                }),
                _ => [1, 1],
            }));
            slot += count;
        }
        debug_assert_eq!(layout.aligned_count(), flow.count(view.list_len()));
        layout
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings;
    use crabwise_core::{Algorithm, Operation};
    use crabwise_gui::Request;
    use std::sync::Arc;

    fn diff(left: &str, right: &str, separate: bool, changes_only: bool) -> Diff {
        let mut req = Request::files("a.txt".into(), "b.txt".into());
        req.alignment.algorithm = Algorithm::Myers;
        req.separate = separate;
        req.changes_only = changes_only;
        Diff::compute_bytes(
            &req,
            &[Arc::from(left.as_bytes()), Arc::from(right.as_bytes())],
            &Operation::default(),
        )
        .unwrap()
    }

    fn check_positions(layout: &Layout<2>) {
        for s in 0..2 {
            for row in 0..layout.height(s) {
                let aligned = layout.aligned(s, row);
                assert_eq!(layout.compact(s, aligned), row);
                assert_eq!(layout.compact(s, aligned + 1), row + 1);
            }
        }
        let mut prev = [0.; 2];
        for i in 0..layout.count() {
            let (s, at) = layout.at(i);
            assert!(layout.compact(s, at) < layout.height(s));
            assert_eq!(layout.target(s, at), i);
            let tops = layout.tops(i as f64, 10.);
            for s in 0..2 {
                assert!((prev[s]..=prev[s] + 1.00001).contains(&tops[s]));
                assert!(tops[s] <= layout.height(s).saturating_sub(10) as f64);
            }
            prev = tops;
        }
    }

    #[test]
    fn proportional_replacement_uses_the_larger_height_even_for_separate_edits() {
        let head = "top\n".repeat(20);
        let tail = "end\n".repeat(20);
        let a = format!("{head}red\nblue\n{tail}");
        let b = format!("{head}{}{tail}", "abc\n".repeat(80));
        for separate in [false, true] {
            let model = diff(&a, &b, separate, false);
            let layout = Layout::new(&model, &flow::Flow::default());
            assert_eq!(
                [layout.height(0), layout.height(1), layout.count()],
                [42, 120, 120]
            );
            assert_eq!(layout.boundary(20), 20);
            assert_eq!(layout.target(0, 20), 40);
            assert_eq!(layout.tops(55., 10.), [16., 55.]);
            assert_eq!(layout.top_for(0, 16., 10.), 55.);
            assert_eq!(layout.tops(95., 10.), [17., 95.]);
            assert_eq!(layout.mark(20..model.shown.len() - 20), 20..100);
            check_positions(&layout);
        }
    }

    #[test]
    fn long_insertions_and_deletions_hold_the_opposite_pane_still() {
        let a = format!("{}{}", "head\n".repeat(20), "tail\n".repeat(20));
        let b = format!(
            "{}{}{}",
            "head\n".repeat(20),
            "insert\n".repeat(500),
            "tail\n".repeat(20)
        );
        for (left, right, small) in [(&a, &b, 0), (&b, &a, 1)] {
            let model = diff(left, right, false, false);
            let layout = Layout::new(&model, &flow::Flow::default());
            for top in [15., 200.25, 515.] {
                let tops = layout.tops(top, 10.);
                assert_eq!(tops[small], 15.);
                assert_eq!(tops[1 - small], top);
            }
            assert_eq!(layout.aligned(small, 20), 520);
            assert_eq!(layout.mark(20..520), 20..520);
            check_positions(&layout);
        }
    }

    #[test]
    fn empty_documents_and_real_blank_lines_keep_distinct_positions() {
        for (a, b, heights) in [
            ("", "", [0, 0, 0]),
            ("", "\n\n", [0, 2, 2]),
            ("\n", "", [1, 0, 1]),
            ("\n", "\n", [1, 1, 1]),
        ] {
            let model = diff(a, b, false, false);
            let layout = Layout::new(&model, &flow::Flow::default());
            assert_eq!(
                [layout.height(0), layout.height(1), layout.count()],
                heights
            );
            assert_eq!(layout.tops(0., 20.), [0., 0.]);
            check_positions(&layout);
        }
    }

    #[test]
    fn folded_gap_occupies_one_row_and_overview_bins_span_both_changes() {
        let m = diff(
            "top\nremoved\nsame\nend\n",
            "top\nsame\nadded\nadded\nend\n",
            false,
            true,
        );
        let layout = Layout::new(&m, &flow::Flow::default());
        assert_eq!(
            [layout.height(0), layout.height(1), layout.count()],
            [2, 3, 4]
        );
        for s in 0..2 {
            let slot = layout.aligned(s, 1 - s);
            assert!(matches!(
                m.view(ViewMode::Connected).list_row(slot),
                Some(ListRow::Separator { hidden: [1, 1], .. })
            ));
        }
        assert_eq!(layout.mark(0..1), 0..1);
        assert_eq!(layout.mark(2..4), 2..4);
        assert_eq!(layout.mark(0..4), 0..4);
        check_positions(&layout);
    }

    #[test]
    fn wrapping_compacts_even_an_unchanged_line_in_unequal_panes() {
        let source = "0123456789abcdef\nx\n";
        let m = diff(source, source, false, false);
        let mut flow = flow::Flow::default();
        flow.extent.include(16, 4);
        let saved = settings::CURRENT.get();
        if !settings::word_wrap() {
            settings::toggle_wrap();
        }
        flow.rebuild(2, [4, 8], 0, |row| [(m.text(0, row), false); 2]);
        settings::CURRENT.set(saved);
        let layout = Layout::new(&m, &flow);
        assert_eq!(
            [layout.height(0), layout.height(1), layout.count()],
            [5, 3, 5]
        );
        assert_eq!(flow.locate(layout.aligned(1, 2)).line, 1);
        check_positions(&layout);
    }
}
