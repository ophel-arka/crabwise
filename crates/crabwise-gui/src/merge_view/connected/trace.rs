//! A change has one outline across three columns. Both bands share its
//! base coordinates, including when a section has zero rows on two sides.
use super::*;

pub(super) struct Trace {
    pub section: usize,
    origin: Origin,
    top: [f32; 3],
    bottom: [f32; 3],
    edges: [bool; 2],
}

impl Trace {
    pub fn visible(
        m: &Review,
        flow: &flow::Flow<3>,
        layout: &Layout<3>,
        tops: [f64; 3],
        h: f32,
        height: f32,
    ) -> Vec<Self> {
        // Use visual column order throughout. The three frontiers are
        // monotonic, but can be very far apart on long one-sided inserts.
        let edge = |row| {
            let at = flow.first(row);
            ORDER.map(|s| ((layout.compact(s, at) as f64 - tops[s]) * h as f64) as f32)
        };
        let sections = m.sections();
        let first = sections.partition_point(|s| edge(s.rows.end).iter().all(|&y| y < -1.));
        let mut traces = Vec::new();
        for (i, section) in sections.iter().enumerate().skip(first) {
            let top = edge(section.rows.start);
            if top.iter().all(|&y| y > height + 1.) {
                break;
            }
            if section.origin == Origin::Base {
                continue;
            }
            // An insertion and its replacement can be distinct decisions.
            // Keep each hit area, but don't draw a seam inside a continuous
            // contour. Different origins or conflicts have one shared edge.
            let previous = i > 0 && sections[i - 1].origin != Origin::Base;
            let continues = sections
                .get(i + 1)
                .is_some_and(|s| s.origin == section.origin && s.conflict == section.conflict);
            traces.push(Self {
                section: i,
                origin: section.origin,
                top,
                bottom: edge(section.rows.end),
                edges: [!previous, !continues],
            });
        }
        traces
    }

    fn ink(&self, column: usize) -> u32 {
        match (column, self.origin) {
            (0, Origin::Right) | (2, Origin::Left) => palette().muted,
            (0, _) | (1, Origin::Left) => palette().left,
            (2, _) | (1, Origin::Right) => palette().right,
            (_, Origin::Conflict) => palette().warn,
            _ => palette().base,
        }
    }

    pub fn ribbon(&self, band: usize, height: f32) -> Option<Ribbon> {
        let pair = |edge: [f32; 3]| [edge[band], edge[band + 1]];
        let (top, bottom) = (pair(self.top), pair(self.bottom));
        if top.iter().all(|&y| y > height + 1.) || bottom.iter().all(|&y| y < -1.) {
            return None;
        }
        let changed = source_changed(self.origin, band + 1);
        let ink = self.ink(band * 2);
        Some(Ribbon::new(self.section, top, bottom, ink, height).for_merge(changed, self.edges))
    }

    pub fn paint(
        &self,
        bounds: Bounds<Pixels>,
        starts: [f32; 3],
        widths: [f32; 3],
        strong: bool,
        w: &mut Window,
    ) {
        for col in 0..3 {
            let collapsed = self.top[col] == self.bottom[col];
            let ink = self.ink(col);
            let x = bounds.left() + px(starts[col]);
            let end = x + px(widths[col]);
            let [top, bottom] = self.edges;
            if top || (collapsed && bottom) {
                super::super::guide(bounds, x..end, self.top[col], ink, collapsed, strong, w);
            }
            if bottom && !collapsed {
                super::super::guide(bounds, x..end, self.bottom[col], ink, false, strong, w);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::review;
    use super::{Layout, Trace, WIDTH, flow};

    #[test]
    fn both_bands_continue_across_deletions_insertions_and_concurrent_changes() {
        for (base, left, right, ends) in [
            ("old\nold\n", "", "old\nold\n", [0., 2., 2.]),
            ("", "", "new\nnew\n", [0., 0., 2.]),
            ("", "new\n", "", [1., 0., 0.]),
            ("", "a\n", "b\n", [1., 0., 1.]),
            ("x\n", "y\n", "z\n", [1., 1., 1.]),
        ] {
            let m = review(base, left, right);
            let flow = flow::Flow::default();
            let layout = Layout::for_merge(&m, &flow);
            let traces = Trace::visible(&m, &flow, &layout, [0.; 3], 1., 15.);
            assert_eq!(traces.first().unwrap().top, [0.; 3]);
            assert_eq!(traces.last().unwrap().bottom, ends);
            for t in traces {
                for band in [0, 1] {
                    let r = t.ribbon(band, 15.).unwrap();
                    assert!(r.hit(0., t.top[band]));
                    assert!(r.hit(WIDTH, t.bottom[band + 1]));
                    assert_eq!(r.group, t.section);
                }
            }
        }
    }

    #[test]
    fn neighboring_sections_keep_distinct_targets_without_double_strokes() {
        let m = review("A\nold\nC\n", "A\nold\nC\n", "A\nextra\nchanged\nC\n");
        let flow = flow::Flow::default();
        let layout = Layout::for_merge(&m, &flow);
        let traces = Trace::visible(&m, &flow, &layout, [0.; 3], 20., 200.);
        assert!(
            traces.len() > 1,
            "fixture should split the replacement from its insertion"
        );
        assert_eq!(traces.first().unwrap().top, [20.; 3]);
        assert_eq!(traces.last().unwrap().bottom, [40., 40., 60.]);
        for w in traces.windows(2) {
            assert_ne!(w[0].section, w[1].section);
            assert_eq!(w[0].bottom, w[1].top);
            assert!(!w[0].edges[1] && !w[1].edges[0]);
        }
    }
}
