//! Match the source track and the editor by their actual merge blocks.
//! Both axes count visual rows, so a partially scrolled line stays fractional.
use super::*;
use crate::connected::{Layout, viewport};
use crabwise_gui::review::Block;
use std::ops::Range;

pub(super) struct Map<'a> {
    review: &'a Review,
    sources: &'a flow::Flow<3>,
    compact: Option<&'a Layout<3>>,
    output: &'a flow::Flow<1>,
}

impl<'a> Map<'a> {
    pub fn new(view: &'a MergeView, review: &'a Review) -> Self {
        Self {
            review,
            sources: &view.sources,
            compact: connected::enabled().then_some(&view.connected.layout),
            output: &view.output,
        }
    }

    pub fn source(&self, row: usize) -> usize {
        let at = self.sources.first(row);
        self.compact.map_or(at, |layout| layout.boundary(at))
    }

    fn end(&self, b: &Block) -> [usize; 2] {
        [
            self.source(b.rows.end),
            self.output.first(b.output_start() + b.output_rows()),
        ]
    }

    // A one-sided pick preserves that document's line order. Combine also
    // preserves section order, including decisions contributing zero lines.
    // Map those sections separately rather than stretching one short output
    // over a long deletion at the other end of the conflict.
    fn span(&self, b: &Block, from: usize, pos: f64) -> [Range<usize>; 2] {
        let all = [
            b.rows.clone(),
            b.output_start()..b.output_start() + b.output_rows(),
        ];
        let sections = &self.review.sections()[b.sections.clone()];
        if sections.len() <= 1 || b.text().is_empty() {
            return all;
        }
        let Choice::Pick(pick) = b.choice() else {
            return all;
        };
        if pick == Resolution::Both {
            return all;
        }
        let part = |n: usize| {
            let range = |i: usize| {
                let ranges = &sections[i].ranges;
                match pick {
                    Resolution::Base => &ranges.base,
                    Resolution::Left => &ranges.left,
                    Resolution::Right => &ranges.right,
                    _ => unreachable!(),
                }
            };
            if pick == Resolution::Combine {
                return b
                    .source_parts()
                    .nth(n)
                    .expect("one fragment per combined section")
                    .rows;
            }
            let start = range(0).start + usize::from(b.joined_lf());
            let row = |r: usize| b.output_start() + r.saturating_sub(start).min(b.output_rows());
            row(range(n).start)..row(range(n).end)
        };
        let mut lo = 0;
        let mut hi = sections.len();
        while lo < hi {
            let n = (lo + hi) / 2;
            let end = if from == 0 {
                self.source(sections[n].rows.end)
            } else {
                self.output.first(part(n).end)
            };
            if end as f64 <= pos {
                lo = n + 1;
            } else {
                hi = n;
            }
        }
        if lo == sections.len() {
            return all;
        }
        [sections[lo].rows.clone(), part(lo)]
    }

    pub fn translate(&self, from: usize, pos: f64) -> f64 {
        let to = 1 - from;
        let blocks = self.review.blocks();
        let i = blocks.partition_point(|b| self.end(b)[from] as f64 <= pos);
        let Some(block) = blocks.get(i) else {
            return self.end(blocks.last().unwrap())[to] as f64;
        };
        let [source, result] = self.span(block, from, pos);
        let mut start = [self.source(source.start), self.output.first(result.start)];
        let mut end = [self.source(source.end), self.output.first(result.end)];
        // Long unchanged stretches are a single block. Match each logical
        // line there, even when only one pane wraps. Reordered, edited or
        // pending blocks have no bijection, so interpolate between their ends.
        if matches!(
            block.choice(),
            Choice::Automatic
                | Choice::Pick(
                    Resolution::Base | Resolution::Left | Resolution::Right | Resolution::Combine
                )
        ) && source.len() == result.len()
            && !source.is_empty()
            && (self.compact.is_none()
                || self.review.input_row(source.start).1.origin
                    == crabwise_core::merge::Origin::Base)
        {
            let at = pos.floor() as usize;
            let offset = if from == 0 {
                let aligned = self.compact.map_or(at, |l| l.at(at).1);
                self.sources
                    .locate(aligned)
                    .line
                    .saturating_sub(source.start)
            } else {
                self.output.locate(at).line.saturating_sub(result.start)
            }
            .min(source.len() - 1);
            let line = |offset| {
                [
                    self.source(source.start + offset),
                    self.output.first(result.start + offset),
                ]
            };
            start = line(offset);
            end = line(offset + 1);
        }
        let fraction =
            ((pos - start[from] as f64) / (end[from] - start[from]).max(1) as f64).clamp(0., 1.);
        start[to] as f64 + fraction * (end[to] - start[to]) as f64
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Frame {
    top: f64,
    visible: f64,
    count: usize,
}

impl Frame {
    fn max(self) -> f64 {
        (self.count as f64 - self.visible).max(0.)
    }

    // Center corresponding text except near the ends, where both panes
    // should reach the first/last row together even at different heights.
    // These functions are inverses and monotone, including for short files.
    fn anchor(self) -> f64 {
        let edge = (self.max() / 2.).min(self.visible);
        if edge <= 0. {
            return 0.;
        }
        let top = self.top.clamp(0., self.max());
        top + self.visible / 2.
            * (1. + ((top - self.max() + edge).max(0.) - (edge - top).max(0.)) / edge)
    }

    fn top_at(self, anchor: f64) -> f64 {
        let edge = (self.max() / 2.).min(self.visible);
        let limit = edge + self.visible / 2.;
        if edge <= 0. {
            return 0.;
        }
        let bottom = self.count as f64 - anchor;
        if anchor < limit {
            anchor.max(0.) * edge / limit
        } else if bottom < limit {
            self.max() - bottom.max(0.) * edge / limit
        } else {
            anchor - self.visible / 2.
        }
    }
}

#[derive(Default)]
pub(super) struct Link {
    last: Option<[Frame; 2]>,
    driver: usize,
    pending: Option<usize>,
}

impl Link {
    /// Explicit navigation (a search hit, a choice, an editor reveal) can
    /// queue *both* GPUI lists. Keep the originating pane in control.
    pub fn drive(&mut self, output: bool) {
        self.pending = Some(usize::from(output));
    }

    fn update(&mut self, frames: [Frame; 2], map: &Map<'_>) -> Option<(usize, f64)> {
        let previous = self.last.replace(frames);
        let forced = self.pending.take();
        if let Some(from) = forced {
            self.driver = from;
        } else if let Some(last) = previous {
            if frames == last {
                return None;
            }
            // Read native wheel, thumb, track and middle-button movement
            // from the same handles. Ignore updates triggered by this write.
            let moved = [0, 1].map(|s| (frames[s].top - last[s].top).abs() > 0.001);
            if moved[0] != moved[1] {
                self.driver = usize::from(moved[1]);
            }
        }
        let from = self.driver;
        let to = 1 - from;
        if frames[from].max() == 0. {
            return None;
        }
        // The editor can have one extra caret stop after the final newline.
        let target = if frames[from].top <= 0. {
            0.
        } else if frames[from].top >= frames[from].max() - 0.001 {
            frames[to].max()
        } else {
            frames[to].top_at(map.translate(from, frames[from].anchor()))
        };
        ((target - frames[to].top).abs() > 0.001).then_some((to, target))
    }
}

impl MergeView {
    pub(super) fn sync_scroll(&mut self, w: &Window) {
        if !settings::link_result_scroll() {
            return;
        }
        let Some(m) = self.review.as_ref() else {
            return;
        };
        let map = Map {
            review: m,
            sources: &self.sources,
            compact: connected::enabled().then_some(&self.connected.layout),
            output: &self.output,
        };
        let counts = [
            map.source(m.input_rows()),
            self.output.count(self.editor.rows()),
        ];
        let handles = [&self.source, &self.result];
        let frames = [0, 1].map(|i| {
            let (top, visible) = viewport(handles[i]);
            Frame {
                top,
                visible,
                count: counts[i],
            }
        });
        // Deferred scroll requests and first layout are applied in prepaint.
        // Observe their actual clamped positions on the following frame.
        if handles
            .iter()
            .any(|h| h.0.borrow().deferred_scroll_to_item.is_some())
        {
            w.request_animation_frame();
            return;
        }
        if frames.iter().any(|f| f.visible <= 0.) {
            return;
        }
        if let Some((to, target)) = self.linked.update(frames, &map) {
            let base = &handles[to].0.borrow().base_handle;
            base.set_offset(point(
                base.offset().x,
                px(-(target * settings::row_height() as f64) as f32),
            ));
            let last = self.linked.last.as_mut().unwrap();
            last[to].top = -f32::from(base.offset().y) as f64 / settings::row_height() as f64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Choice, Frame, Layout, Link, Map, Resolution, flow, settings};
    use crate::merge_view::connected::tests::review;

    #[test]
    fn scroll_anchors_round_trip_and_reach_both_ends() {
        for visible in [1., 4.25, 59.5, 96.125] {
            let mut frame = Frame {
                top: 0.,
                visible,
                count: 100,
            };
            let mut last = -1.;
            for step in 0..=400 {
                frame.top = frame.max() * step as f64 / 400.;
                let at = frame.anchor();
                assert!(at > last);
                assert!((frame.top_at(at) - frame.top).abs() < 1e-8);
                last = at;
            }
            assert_eq!(last, 100.);
        }
    }

    #[test]
    fn either_handle_can_drive_the_other_without_drift_at_the_editor_tail() {
        let text = "line\n".repeat(80);
        let m = review(&text, &text, &text);
        let sources = flow::Flow::default();
        let output = flow::Flow::default();
        let map = Map {
            review: &m,
            sources: &sources,
            compact: None,
            output: &output,
        };
        let mut frames = [
            Frame {
                top: 0.,
                visible: 14.5,
                count: 80,
            },
            Frame {
                top: 0.,
                visible: 9.,
                count: 81,
            },
        ];
        let mut link = Link::default();
        assert_eq!(link.update(frames, &map), None);
        frames[0].top = frames[0].max();
        assert_eq!(link.update(frames, &map), Some((1, frames[1].max())));
        frames[1].top = frames[1].max();
        assert_eq!(link.update(frames, &map), None);
        frames[1].top = 21.75;
        assert_eq!(link.update(frames, &map), Some((0, 19.)));
        frames[0].top = 19.;
        assert_eq!(link.update(frames, &map), None);
    }

    #[test]
    fn missing_pending_and_manual_content_follow_each_block_in_both_layouts() {
        let begin = "prefix\n".repeat(90);
        let end = "suffix\n".repeat(90);
        let mut m = review(
            &format!("{begin}old\n{end}"),
            &format!("{begin}{}{end}", "left\n".repeat(250)),
            &format!("{begin}right\n{end}"),
        );
        let sources = flow::Flow::default();
        let output = flow::Flow::default();
        let layout = Layout::for_merge(&m, &sources);
        let block = m.block_for_conflict(1).unwrap();
        for choice in [
            Choice::Pending,
            Choice::Pick(Resolution::Both),
            Choice::Manual,
        ] {
            match choice {
                Choice::Manual => m.edit(block, "typed\n".repeat(40)).unwrap(),
                _ => m.choose_block(block, choice).unwrap(),
            }
            for compact in [None, Some(&layout)] {
                let map = Map {
                    review: &m,
                    sources: &sources,
                    compact,
                    output: &output,
                };
                let b = &m.blocks()[block];
                let (s, r) = (map.source(b.rows.start), output.first(b.output_start()));
                let [se, re] = map.end(b);
                let mid = (s + se) as f64 / 2.;
                assert_eq!(map.translate(0, mid), (r + re) as f64 / 2.);
                assert_eq!(map.translate(1, re as f64 + 0.75), se as f64 + 0.75);
                for n in 0..m.input_rows() {
                    let pos = n as f64 + 0.35;
                    let other = map.translate(0, pos);
                    assert!((map.translate(1, other) - pos).abs() < 1e-8);
                }
            }
        }
    }

    #[test]
    fn combine_holds_the_result_during_a_deletion_then_tracks_the_surviving_text() {
        let mut m = review(
            "A\nold\nold\nold\nM\nB\n",
            "A\nM\nB\n",
            "A\nold\nold\nold\nM\nnew\nB\n",
        );
        let block = m.block_for_conflict(1).unwrap();
        let sources = flow::Flow::default();
        let output = flow::Flow::default();
        let layout = Layout::for_merge(&m, &sources);
        for choice in [Resolution::Combine, Resolution::Left] {
            m.choose_block(block, Choice::Pick(choice)).unwrap();
            for compact in [None, Some(&layout)] {
                let map = Map {
                    review: &m,
                    sources: &sources,
                    compact,
                    output: &output,
                };
                assert_eq!(map.translate(0, 2.75), 1.);
                assert_eq!(map.translate(0, 4.5), 1.5);
                assert_eq!(map.translate(1, 1.5), 4.5);
            }
        }
    }

    #[test]
    fn wrapping_is_mapped_per_unchanged_line_instead_of_by_file_percentage() {
        let text = "start\nabcdefghijklmnopqrst\nend\n";
        let m = review(text, text, text);
        let mut sources = flow::Flow::default();
        let output = flow::Flow::default();
        let saved = settings::CURRENT.get();
        if !settings::word_wrap() {
            settings::toggle_wrap();
        }
        sources.extent.include(20, 5);
        sources.rebuild(3, [5, 10, 30], 0, |row| {
            [(text.lines().nth(row).unwrap(), false); 3]
        });
        settings::CURRENT.set(saved);
        let layout = Layout::for_merge(&m, &sources);
        for compact in [None, Some(&layout)] {
            let map = Map {
                review: &m,
                sources: &sources,
                compact,
                output: &output,
            };
            assert_eq!(map.translate(0, 3.), 1.5);
            assert_eq!(map.translate(1, 2.), 5.);
            assert_eq!(map.translate(0, 5.25), 2.25);
        }
    }
}
