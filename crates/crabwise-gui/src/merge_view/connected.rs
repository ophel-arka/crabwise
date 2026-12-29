//! Three compact inputs. Each action still addresses a single Review block.
mod trace;
use trace::Trace;
#[cfg(test)]
pub(super) mod tests;
use super::*;
use crate::connected::{Band, Host, Layout, Ribbon, WIDTH, viewport};
use crabwise_core::merge::Origin;
use std::ops::Range;

pub(super) fn enabled() -> bool {
    settings::merge_mode() == ViewMode::Connected
}

pub(super) fn width() -> f32 {
    if enabled() { WIDTH } else { 0. }
}

impl Layout<3> {
    pub(super) fn for_merge(m: &Review, flow: &flow::Flow<3>) -> Self {
        let mut layout = Self::default();
        for section in m.sections() {
            let r = &section.ranges;
            let lengths = [r.base.len(), r.left.len(), r.right.len()];
            let rows = section.rows.clone().map(|row| {
                let offset = row - section.rows.start;
                [0, 1, 2].map(|s| {
                    if offset < lengths[s] {
                        flow.parts(row, s)
                    } else {
                        0
                    }
                })
            });
            // Keep unchanged lines synchronized individually, including when
            // wrapping differs between columns. Nearby conflicts may include
            // multiple independent changes and unchanged context.
            if section.origin == Origin::Base {
                for heights in rows {
                    layout.segment([heights]);
                }
            } else {
                layout.segment(rows);
            }
        }
        debug_assert_eq!(layout.aligned_count(), flow.count(m.input_rows()));
        layout
    }
}

struct Anchor {
    visual: flow::Row,
    side: usize,
    y: f64,
}

#[derive(Default)]
pub(super) struct State {
    pub layout: Layout<3>,
    hover: [Option<usize>; 2],
    reveal: Option<(usize, ScrollStrategy)>,
    anchor: Option<Anchor>,
}

impl State {
    fn capture(
        &self,
        m: &Review,
        flow: &flow::Flow<3>,
        scroll: &UniformListScrollHandle,
        active: Option<usize>,
    ) -> Option<Anchor> {
        let (top, visible) = viewport(scroll);
        if visible <= 0. || m.input_rows() == 0 {
            return None;
        }
        let middle = (top + visible / 2.) as usize;
        if enabled() {
            if self.layout.count() == 0 {
                return None;
            }
            let starts = self.layout.tops(top, visible);
            let track = active
                .map(|row| self.layout.boundary(flow.first(row)))
                .filter(|&p| (top..top + visible).contains(&(p as f64)))
                .unwrap_or(middle);
            let (side, aligned) = self.layout.at(track);
            return Some(Anchor {
                visual: flow.locate(aligned),
                side,
                y: self.layout.compact(side, aligned) as f64 - starts[side],
            });
        }
        let aligned = active
            .map(|row| flow.first(row))
            .filter(|&p| (top..top + visible).contains(&(p as f64)))
            .unwrap_or(middle.min(flow.count(m.input_rows()) - 1));
        let visual = flow.locate(aligned);
        // Padding can be hundreds of aligned rows tall. Pin a real fragment
        // or switching to Connected could jump to the end of an insertion.
        let lines = m.input_row(visual.line).2;
        let side = (0..3)
            .filter(|&s| lines[s].is_some())
            .max_by_key(|&s| flow.parts(visual.line, s))?;
        Some(Anchor {
            visual,
            side,
            y: aligned as f64 - top,
        })
    }

    pub fn navigate(
        &mut self,
        scroll: &UniformListScrollHandle,
        flow: &flow::Flow<3>,
        row: usize,
        strategy: ScrollStrategy,
    ) {
        if enabled() {
            self.reveal = Some((row, strategy));
        } else {
            scroll.scroll_to_item(flow.first(row), strategy);
        }
    }

    pub fn reflow<'a>(
        &mut self,
        m: &Review,
        flow: &mut flow::Flow<3>,
        scroll: &UniformListScrollHandle,
        widths: [usize; 3],
        reserve: usize,
        text: impl Fn(usize) -> [(&'a str, bool); 3],
    ) {
        if enabled() {
            if !flow.is_current(m.input_rows(), widths, 0) {
                if self.anchor.is_none() && self.reveal.is_none() {
                    self.anchor = self.capture(m, flow, scroll, None);
                }
                flow.rebuild(m.input_rows(), widths, 0, text);
                self.layout = Layout::for_merge(m, flow);
                self.hover = [None; 2];
            }
        } else {
            flow.reflow(m.input_rows(), widths, reserve, scroll, text);
        }
        if let Some((row, strategy)) = self.reveal.take() {
            self.anchor = None;
            scroll.scroll_to_item(self.layout.boundary(flow.first(row)), strategy);
        } else if let Some(Anchor { visual, side, y }) = self.anchor.take() {
            let row = visual.line.min(m.input_rows().saturating_sub(1));
            if m.input_rows() == 0 {
                return;
            }
            let aligned = flow.first(row) + visual.part.min(flow.parts(row, side) - 1);
            let top = if enabled() {
                let (_, visible) = viewport(scroll);
                let top = self.layout.compact(side, aligned) as f64 - y;
                self.layout.top_for(side, top, visible)
            } else {
                (aligned as f64 - y).max(0.)
            };
            let mut list = scroll.0.borrow_mut();
            list.deferred_scroll_to_item = None;
            list.base_handle.set_offset(point(
                px(0.),
                px(-(top * settings::row_height() as f64) as f32),
            ));
        }
    }
}

impl MergeView {
    pub(super) fn switch_layout(&mut self, mode: ViewMode) {
        if settings::merge_mode() == mode {
            return;
        }
        let active = self
            .review
            .as_ref()
            .and_then(|m| m.blocks().get(self.active))
            .filter(|b| !b.rows.is_empty())
            .map(|b| b.rows.start);
        let anchor = self.review.as_ref().and_then(|m| {
            self.connected
                .capture(m, &self.sources, &self.source, active)
        });
        self.connected = State {
            anchor,
            ..State::default()
        };
        self.sources.invalidate();
        self.linked.drive(false);
        self.panning = None;
        self.autoscroll = None;
        self.input.release();
        settings::set_merge_mode(mode);
    }

    pub(super) fn compact_list(&self, cx: &mut Context<Self>) -> UniformList {
        let h = px(settings::row_height());
        uniform_list(
            ("merge-connected", self.revision),
            self.connected.layout.count(),
            move |range, _, _| range.map(|_| div().w_full().h(h)).collect(),
        )
        .with_decoration(Panes(cx.weak_entity()))
    }

    pub(super) fn compact_hit(&self, m: &Review, at: Point<Pixels>, w: &Window) -> Option<usize> {
        let bounds = self.source.0.borrow().base_handle.bounds();
        if !bounds.contains(&at) {
            return None;
        }
        let (top, visible) = viewport(&self.source);
        let layout = &self.connected.layout;
        let tops = layout.tops(top, visible);
        let h = settings::row_height();
        let widths = source_widths(w);
        let mut x = bounds.left();
        for (col, side) in ORDER.into_iter().enumerate() {
            x += px(widths[col]);
            if at.x < x {
                let y = tops[side] + f32::from(at.y - bounds.top()) as f64 / h as f64;
                let row = y.floor() as usize;
                if row >= layout.height(side) {
                    return None;
                }
                let visual = self.sources.locate(layout.aligned(side, row));
                return Some(m.input_row(visual.line).0);
            }
            if col < 2 && at.x < x + px(WIDTH) {
                let height = f32::from(bounds.size.height);
                let band = Band {
                    origin: point(x, bounds.top()),
                    height,
                    row_height: h,
                    ribbons: Trace::visible(m, &self.sources, layout, tops, h, height)
                        .iter()
                        .filter_map(|t| t.ribbon(col, height))
                        .collect(),
                };
                let actions = band.actions(self.connected.hover[col], &self.selected());
                let section = band.pick(at, actions)?;
                return Some(m.input_row(m.sections()[section].rows.start).0);
            }
            x += px(WIDTH);
        }
        None
    }
}

pub(super) fn source_changed(origin: Origin, side: usize) -> bool {
    match side {
        0 => origin != Origin::Base,
        1 => !matches!(origin, Origin::Base | Origin::Right),
        _ => !matches!(origin, Origin::Base | Origin::Left),
    }
}

impl Host for MergeView {
    fn hovered(&mut self, index: usize) -> &mut Option<usize> {
        &mut self.connected.hover[index]
    }

    fn selected(&self) -> Range<usize> {
        self.review
            .as_ref()
            .and_then(|m| m.blocks().get(self.active))
            .map_or(0..0, |b| b.sections.clone())
    }

    fn select_ribbon(&mut self, section: usize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(s) = self.review.as_ref().and_then(|m| m.sections().get(section)) {
            self.input.clear();
            self.select_input(s.rows.start, w, cx);
        }
    }

    fn ribbon_buttons(&self, index: usize, section: usize, cx: &mut Context<Self>) -> Div {
        let m = self.review.as_ref().unwrap();
        let block = m.input_row(m.sections()[section].rows.start).0;
        div()
            .flex()
            .h_full()
            .items_center()
            .child(self.quick_choice(block, ORDER[index], cx))
            .child(self.quick_choice(block, ORDER[index + 1], cx))
    }
}

struct Panes(WeakEntity<MergeView>);

impl UniformListDecoration for Panes {
    fn compute(
        &self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        scroll_offset: Point<Pixels>,
        line_height: Pixels,
        _: usize,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        self.0
            .update(cx, |v, cx| {
                let frame = div().relative().size_full();
                let Some(m) = &v.review else {
                    return frame.into_any_element();
                };
                let h = f32::from(line_height);
                let height = f32::from(bounds.size.height);
                let visible = height as f64 / h as f64;
                let top = -f32::from(scroll_offset.y) as f64 / h as f64;
                let layout = &v.connected.layout;
                let tops = layout.tops(top, visible);
                let widths = source_widths(window);
                let starts = [0., widths[0] + WIDTH, widths[0] + widths[1] + 2. * WIDTH];
                let mut viewport = div()
                    .absolute()
                    .left_0()
                    .top(-scroll_offset.y)
                    .size_full()
                    .overflow_hidden();
                for (col, side) in ORDER.into_iter().enumerate() {
                    let start = tops[side];
                    let end = ((start + visible).ceil() as usize).min(layout.height(side));
                    for row in start.floor() as usize..end {
                        let visual = v.sources.locate(layout.aligned(side, row));
                        let y = ((row as f64 - start) * h as f64) as f32;
                        viewport = viewport.child(
                            div()
                                .absolute()
                                .left(px(starts[col]))
                                .top(px(y))
                                .w(px(widths[col]))
                                .h(line_height)
                                .child(v.input_cell(m, visual, side, window, cx)),
                        );
                    }
                }
                let traces = Trace::visible(m, &v.sources, layout, tops, h, height);
                let bands = [0, 1].map(|i| Band {
                    origin: bounds.origin - scroll_offset
                        + point(px(starts[i] + widths[i]), px(0.)),
                    height,
                    row_height: h,
                    ribbons: traces.iter().filter_map(|t| t.ribbon(i, height)).collect(),
                });
                for (i, band) in bands.into_iter().enumerate() {
                    viewport = viewport.children(band.layers(
                        i,
                        starts[i],
                        [widths[i], widths[i + 1]],
                        v,
                        window,
                        cx,
                    ));
                }
                let selected = v.selected();
                let hover = v.connected.hover;
                let guides = canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        for trace in &traces {
                            let strong = selected.contains(&trace.section)
                                || hover.contains(&Some(trace.section));
                            trace.paint(bounds, starts, widths, strong, w);
                        }
                    },
                )
                .absolute()
                .inset_0();
                frame.child(viewport.child(guides)).into_any_element()
            })
            .unwrap_or_else(|_| div().into_any_element())
    }
}
