//! Compact diff panes, driven by one virtual scrollbar. The list decoration
//! is laid out after GPUI applies wheel and deferred navigation requests.
mod layout;
use super::*;
use crate::connected::{Band, Host, Layout, Ribbon, WIDTH, viewport};
use std::ops::Range;

pub(crate) fn width() -> f32 {
    if settings::mode() == ViewMode::Connected {
        WIDTH
    } else {
        0.
    }
}

#[derive(Default)]
pub(crate) struct State {
    pub layout: Layout<2>,
    hover: Option<usize>,
    pending: Option<Seek>,
}

enum Seek {
    Reveal {
        slot: usize,
        side: usize,
        strategy: ScrollStrategy,
    },
    Pin {
        slot: usize,
        side: usize,
        part: usize,
        offset: f64,
    },
}

impl State {
    pub fn reveal(&mut self, slot: usize, side: usize, strategy: ScrollStrategy) {
        self.pending = Some(Seek::Reveal {
            slot,
            side,
            strategy,
        });
    }

    pub fn pin(&mut self, slot: usize, side: usize, part: usize, offset: f64) {
        self.pending = Some(Seek::Pin {
            slot,
            side,
            part,
            offset,
        });
    }

    pub fn anchor(
        &self,
        flow: &flow::Flow<2>,
        list: &UniformListScrollHandle,
        side: usize,
    ) -> Option<(flow::Row, f64)> {
        let (top, visible) = viewport(list);
        let rows = self.layout.height(side);
        if rows == 0 || visible <= 0. {
            return None;
        }
        let start = self.layout.tops(top, visible)[side];
        let anchor = ((start + visible / 2.) as usize).min(rows - 1);
        Some((
            flow.locate(self.layout.aligned(side, anchor)),
            anchor as f64 - start,
        ))
    }

    pub fn screen_y(&self, list: &UniformListScrollHandle, side: usize, aligned: usize) -> f64 {
        let (top, visible) = viewport(list);
        self.layout.compact(side, aligned) as f64 - self.layout.tops(top, visible)[side]
    }

    pub(super) fn reflow<'a>(
        &mut self,
        m: &Diff,
        flow: &mut flow::Flow<2>,
        list: &UniformListScrollHandle,
        widths: [usize; 2],
        text: impl Fn(usize) -> [(&'a str, bool); 2],
    ) {
        let view = m.view(ViewMode::Connected);
        let (top, visible) = viewport(list);
        if !flow.is_current(view.list_len(), widths, 0) {
            if self.pending.is_none() && self.layout.count() > 0 && visible > 0. {
                let (side, aligned) = self.layout.at((top + visible / 2.) as usize);
                let old = flow.locate(aligned);
                let offset = self.screen_y(list, side, aligned);
                self.pin(old.line, side, old.part, offset);
            }
            flow.rebuild(view.list_len(), widths, 0, text);
            self.layout = Layout::new(m, flow);
            self.hover = None;
        }
    }

    /// The new wrap table is needed both on entry and when returning to
    /// either of the other views. A logical line can span many screen rows.
    pub(super) fn apply_seek(
        &mut self,
        m: &Diff,
        flow: &flow::Flow<2>,
        list: &UniformListScrollHandle,
    ) {
        let Some(seek) = self.pending.take() else {
            return;
        };
        let view = m.view(settings::mode());
        match seek {
            Seek::Reveal {
                slot,
                side,
                strategy,
            } => {
                // Home, End and F7 address the shared track. In a one-to-many
                // change the first source row's center may be pages past its start.
                let target = match strategy {
                    ScrollStrategy::Top => 0,
                    ScrollStrategy::Bottom => self.layout.count().saturating_sub(1),
                    ScrollStrategy::Center
                        if view
                            .item_at(slot)
                            .is_some_and(|item| m.starts.binary_search(&item).is_ok()) =>
                    {
                        self.layout.boundary(flow.first(slot))
                    }
                    _ => self.layout.target(side, flow.first(slot)),
                };
                list.scroll_to_item(target, strategy);
            }
            Seek::Pin {
                slot,
                side,
                part,
                offset,
            } => {
                let aligned = flow.first(slot) + part.min(flow.parts(slot, side) - 1);
                let top = if view.mode == ViewMode::Connected {
                    let top = self.layout.compact(side, aligned) as f64 - offset;
                    let (_, visible) = viewport(list);
                    self.layout.top_for(side, top, visible)
                } else {
                    (aligned as f64 - offset).max(0.)
                };
                let mut state = list.0.borrow_mut();
                state.deferred_scroll_to_item = None;
                state.base_handle.set_offset(point(
                    px(0.),
                    px(-(top * settings::row_height() as f64) as f32),
                ));
            }
        }
    }

    pub(super) fn hit(
        &self,
        flow: &flow::Flow<2>,
        list: &UniformListScrollHandle,
        left: f32,
        at: Point<Pixels>,
        side: usize,
    ) -> Option<usize> {
        let bounds = list.0.borrow().base_handle.bounds();
        if !bounds.contains(&at) || (left..left + WIDTH).contains(&f32::from(at.x - bounds.left()))
        {
            return None;
        }
        let (top, visible) = viewport(list);
        let y = self.layout.tops(top, visible)[side]
            + f32::from(at.y - bounds.top()) as f64 / settings::row_height() as f64;
        let row = y.floor() as usize;
        (row < self.layout.height(side)).then(|| flow.locate(self.layout.aligned(side, row)).line)
    }
}

struct Panes(WeakEntity<DiffView>);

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
            .update(cx, |this, cx| {
                let frame = div().relative().size_full();
                let Some(m) = this.model.as_ref() else {
                    return frame.into_any_element();
                };
                let h = f32::from(line_height);
                let visible = f32::from(bounds.size.height) as f64 / h as f64;
                let top = -f32::from(scroll_offset.y) as f64 / h as f64;
                let tops = this.connected.layout.tops(top, visible);
                let widths = panel_widths(window);
                let view = m.view(ViewMode::Connected);
                // Decorations use the scrolled origin. Restore the viewport origin
                // once, then position every fragment in small local coordinates.
                let mut viewport = div()
                    .absolute()
                    .left_0()
                    .top(-scroll_offset.y)
                    .size_full()
                    .overflow_hidden();
                for side in 0..2 {
                    let x = if side == 0 { 0. } else { widths[0] + WIDTH };
                    let start = tops[side];
                    let end =
                        ((start + visible).ceil() as usize).min(this.connected.layout.height(side));
                    for row in start.floor() as usize..end {
                        let visual = this.flow.locate(this.connected.layout.aligned(side, row));
                        let y = ((row as f64 - start) * h as f64) as f32;
                        let content = match view.list_row(visual.line) {
                            Some(ListRow::Text(item)) => {
                                let at = view.row(item).expect("connected text row");
                                this.cell(m, (item, visual), at, side, window, cx)
                            }
                            Some(ListRow::Separator { hidden, .. }) => separator([hidden[side]; 2]),
                            None => continue,
                        };
                        viewport = viewport.child(
                            div()
                                .absolute()
                                .left(px(x))
                                .top(px(y))
                                .w(px(widths[side]))
                                .h(line_height)
                                .child(content),
                        );
                    }
                }
                let band = Band {
                    origin: bounds.origin - scroll_offset + point(px(widths[0]), px(0.)),
                    height: f32::from(bounds.size.height),
                    row_height: h,
                    ribbons: this.ribbons(m, tops, h, f32::from(bounds.size.height)),
                };
                frame
                    .child(viewport.children(band.layers(0, 0., widths, this, window, cx)))
                    .into_any_element()
            })
            .unwrap_or_else(|_| div().into_any_element())
    }
}

impl DiffView {
    pub(super) fn connected_list(&self, cx: &mut Context<Self>) -> UniformList {
        let h = px(self.row_height());
        uniform_list(
            ("connected", self.revision as usize),
            self.connected.layout.count(),
            move |range, _, _| range.map(|_| div().h(h).w_full()).collect(),
        )
        .with_decoration(Panes(cx.weak_entity()))
    }
}

impl DiffView {
    fn ribbons(&self, m: &Diff, tops: [f64; 2], h: f32, height: f32) -> Vec<Ribbon> {
        let view = m.view(ViewMode::Connected);
        let layout = &self.connected.layout;
        let edge = |slot: usize| {
            let at = self.flow.first(slot);
            [0, 1].map(|s| ((layout.compact(s, at) as f64 - tops[s]) * h as f64) as f32)
        };
        let end = |g: usize| view.list_index(m.starts[g]) + m.groups[g].len();
        let mut low = 0;
        let mut high = m.starts.len();
        while low < high {
            let mid = (low + high) / 2;
            if edge(end(mid)).iter().all(|&y| y < -1.) {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        let mut result = Vec::new();
        for group in low..m.starts.len() {
            let top = edge(view.list_index(m.starts[group]));
            if top.iter().all(|&y| y > height + 1.) {
                break;
            }
            let bottom = edge(end(group));
            let ink = if m.edit(m.starts[group]).class != Class::Important {
                palette().change
            } else if top[0] == bottom[0] {
                palette().plus
            } else if top[1] == bottom[1] {
                palette().minus
            } else {
                palette().muted
            };
            result.push(Ribbon::new(group, top, bottom, ink, height));
        }
        result
    }
}

impl Host for DiffView {
    fn hovered(&mut self, _: usize) -> &mut Option<usize> {
        &mut self.connected.hover
    }

    fn selected(&self) -> Range<usize> {
        self.model
            .as_ref()
            .and_then(|m| m.group(self.active))
            .map_or(0..0, |g| g..g + 1)
    }

    fn select_ribbon(&mut self, group: usize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(&row) = self.model.as_ref().and_then(|m| m.starts.get(group)) {
            self.focus.focus(w, cx);
            self.activate(row, self.side);
        }
    }

    fn ribbon_buttons(&self, _: usize, group: usize, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .h_full()
            .child(self.transfer_cell(Some(group), 1, cx))
            .child(self.transfer_cell(Some(group), 0, cx))
    }
}

impl State {
    pub fn after_transfer(
        &mut self,
        old: &Diff,
        new: &Diff,
        source: usize,
        flow: &flow::Flow<2>,
        scroll: &UniformListScrollHandle,
    ) {
        let Some((at, offset)) = self.anchor(flow, scroll, source) else {
            return;
        };
        let view = old.view(ViewMode::Connected);
        let Some(ListRow::Text(item)) = view.list_row(at.line) else {
            return;
        };
        let Some(line) = old.row(item).line(source) else {
            return;
        };
        if let Some(row) = new.display_row_for_line(source, line) {
            self.pin(
                new.view(ViewMode::Connected).list_index(row),
                source,
                at.part,
                offset,
            );
        }
    }
}

impl DiffView {
    /// Scroll the same source line into the same screen position without
    /// recomputing the diff or changing a selection into a different file.
    pub(crate) fn switch_connected(&mut self, old: ViewMode, new: ViewMode) {
        let mut next = State::default();
        if let Some(m) = self.model.as_ref().filter(|m| !m.shown.is_empty()) {
            let from = m.view(old);
            let to = m.view(new);
            let (top, visible) = viewport(&self.scroll);
            let current = from.list_index(self.active_item());
            let y = if old == ViewMode::Connected {
                self.connected
                    .screen_y(&self.scroll, self.side, self.flow.first(current))
            } else {
                self.flow.first(current) as f64 - top
            };
            let (row, side, offset) = if visible == 0. || (0. ..visible).contains(&y) {
                (
                    flow::Row {
                        line: current,
                        part: 0,
                    },
                    self.side,
                    y.max(0.),
                )
            } else if old == ViewMode::Connected {
                let (s, at) = self.connected.layout.at((top + visible / 2.) as usize);
                (
                    self.flow.locate(at),
                    s,
                    self.connected.screen_y(&self.scroll, s, at),
                )
            } else {
                let at = (top + visible / 2.) as usize;
                (self.flow.locate(at), self.side, at as f64 - top)
            };
            if let Some(item) = from.item_at(row.line)
                && let Some(at) = from.row(item)
            {
                let mut side = at.source.unwrap_or(side);
                if m.row(at.aligned).line(side).is_none() {
                    side = 1 - side;
                }
                let target = to.list_index(to.index(at.aligned, side));
                next.pin(target, side, row.part, offset);
            }
            self.selection = self.selection.and_then(|s| s.remap(from, to));
            if m.row(self.active).line(self.side).is_none() {
                self.side = 1 - self.side;
            }
        }
        self.connected = next;
        self.flow = flow::Flow::default();
    }

    /// The next line on this side may be many logical alignment rows away.
    pub(crate) fn connected_step(&mut self, down: bool) {
        let Some(m) = &self.model else { return };
        let view = m.view(ViewMode::Connected);
        let slot = view.list_index(self.active);
        let layout = &self.connected.layout;
        let mut p = layout.compact(self.side, self.flow.first(slot + usize::from(down)));
        loop {
            if !down {
                let Some(prev) = p.checked_sub(1) else { return };
                p = prev;
            }
            if p >= layout.height(self.side) {
                return;
            }
            let row = self.flow.locate(layout.aligned(self.side, p));
            if let Some(ListRow::Text(item)) = view.list_row(row.line) {
                self.select_item(item, ScrollStrategy::Nearest);
                return;
            }
            if down {
                p += 1;
            }
        }
    }
}
