use super::{Layout, MergeRequest, Review, flow, operation, settings};

pub(in crate::merge_view) fn review(base: &str, left: &str, right: &str) -> Review {
    let dir = tempfile::tempdir().unwrap();
    let [base, left, right] =
        [("base", base), ("left", left), ("right", right)].map(|(name, text)| {
            let file = dir.path().join(format!("{name}.txt"));
            std::fs::write(&file, text).unwrap();
            file
        });
    Review::compute(&MergeRequest::files(base, left, right), &operation()).unwrap()
}

fn check(m: &Review, flow: &flow::Flow<3>, layout: &Layout<3>) {
    let mut last = [0.; 3];
    for track in 0..layout.count() {
        let (s, aligned) = layout.at(track);
        let row = flow.locate(aligned);
        assert!(m.input_row(row.line).2[s].is_some());
        assert_eq!(layout.target(s, aligned), track);
        let tops = layout.tops(track as f64, 10.);
        for s in 0..3 {
            assert!(tops[s] >= last[s] && tops[s] <= last[s] + 1.00001);
            assert!(tops[s] <= layout.height(s).saturating_sub(10) as f64);
        }
        last = tops;
    }
    for s in 0..3 {
        let mut lines = Vec::new();
        for row in 0..layout.height(s) {
            let at = layout.aligned(s, row);
            assert_eq!(layout.compact(s, at), row);
            let visual = flow.locate(at);
            let line = m.input_row(visual.line).2[s].expect("phantom source row");
            assert!(visual.part < flow.parts(visual.line, s));
            if visual.part == 0 {
                lines.push(line);
            }
        }
        assert_eq!(lines, (0..m.docs()[s].line_count()).collect::<Vec<_>>());
    }
    let mut start = 0;
    for block in m.blocks() {
        let mark = layout.mark(flow.first(block.rows.start)..flow.first(block.rows.end));
        assert_eq!(mark.start, start);
        start = mark.end;
    }
    assert_eq!(start, layout.count());
}

#[test]
fn empty_sources_and_blank_lines_remain_distinct() {
    for (base, left, right) in [
        ("", "", ""),
        ("", "new\n\n", "other\n"),
        ("gone\n", "", ""),
        ("\n\n", "\n", "\n\n\n"),
        ("A\nB\n", "A\n", "B\n"),
    ] {
        let m = review(base, left, right);
        let flow = flow::Flow::default();
        let layout = Layout::for_merge(&m, &flow);
        check(&m, &flow, &layout);
    }
}

#[test]
fn one_sided_insert_holds_both_other_sources_still() {
    let prefix = "before\n".repeat(20);
    let suffix = "after\n".repeat(20);
    let small = format!("{prefix}{suffix}");
    let large = format!("{prefix}{}{suffix}", "inserted\n".repeat(500));
    for (left, right, moving) in [(&small, &large, 2), (&large, &small, 1)] {
        let m = review(&small, left, right);
        let flow = flow::Flow::default();
        let layout = Layout::for_merge(&m, &flow);
        check(&m, &flow, &layout);
        assert_eq!(layout.count(), 540);
        for at in [15., 123.25, 515.] {
            let tops = layout.tops(at, 10.);
            assert_eq!(tops[0], 15.);
            assert_eq!(tops[3 - moving], 15.);
            assert_eq!(tops[moving], at);
        }
    }
}

#[test]
fn nearby_sections_keep_their_own_boundaries_and_actions() {
    let mut m = Review::compute(&crate::cart::inputs(), &operation()).unwrap();
    let flow = flow::Flow::default();
    let layout = Layout::for_merge(&m, &flow);
    check(&m, &flow, &layout);
    let conflict = m
        .conflicts()
        .iter()
        .find(|c| c.kind == crabwise_core::merge::ConflictKind::Nearby)
        .unwrap();
    let block = m.block_for_conflict(conflict.id).unwrap();
    let mut last = None;
    for section in &m.sections()[conflict.sections.clone()] {
        let mark = layout.mark(section.rows.clone());
        assert!(!mark.is_empty());
        if let Some(end) = last {
            assert_eq!(mark.start, end);
        }
        assert_eq!(m.input_row(section.rows.start).0, block);
        last = Some(mark.end);
    }
    m.choose_block(block, super::Choice::Pick(super::Resolution::Combine))
        .unwrap();
    check(&m, &flow, &layout);
    assert_eq!(m.undo(), Some(block));
    check(&m, &flow, &layout);
}

#[test]
fn wrapped_fragments_are_addressable_in_each_pane() {
    let text = "first\nabcdefghijabcdefghij\n\nend\n";
    let m = review(text, "first\nabcdef\nextra\n\nend\n", "first\n\nend\n");
    let mut flow = flow::Flow::default();
    let saved = settings::CURRENT.get();
    if !settings::word_wrap() {
        settings::toggle_wrap();
    }
    flow.extent.include(20, 4);
    flow.rebuild(m.input_rows(), [4, 3, 7], 0, |row| {
        let lines = m.input_row(row).2;
        [0, 1, 2].map(|s| {
            (
                lines[s].map_or("", |line| {
                    m.docs()[s].slice(line..line + 1).trim_end_matches('\n')
                }),
                false,
            )
        })
    });
    settings::CURRENT.set(saved);
    let layout = Layout::for_merge(&m, &flow);
    check(&m, &flow, &layout);
    assert_eq!(layout.height(2), 3);
    assert_eq!(layout.height(0), 9);
    assert!(layout.height(1) > m.docs()[1].line_count());
}
