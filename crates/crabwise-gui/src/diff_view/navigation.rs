//! Navigation across logical and visual rows, including view changes and scrolling.
use super::*;

impl DiffView {
    pub(crate) fn active_item(&self) -> usize {
        self.model
            .as_ref()
            .filter(|m| !m.shown.is_empty())
            .map_or(0, |m| {
                m.view(settings::mode()).index(self.active, self.side)
            })
    }

    /// The active row addresses the paired model. Text selection uses items
    /// in the current projection. Only the scroll handle counts separators.
    pub(crate) fn select_item(&mut self, item: usize, strategy: ScrollStrategy) {
        let Some(m) = self.model.as_ref() else { return };
        let view = m.view(settings::mode());
        let index = item.min(view.len.saturating_sub(1));
        let Some(at) = view.row(index) else { return };
        let slot = view.list_index(index);
        let connected = view.mode == ViewMode::Connected;
        self.activate(at.aligned, at.source.unwrap_or(self.side));
        if connected {
            self.connected.reveal(slot, self.side, strategy);
            return;
        }
        let visual = if matches!(strategy, ScrollStrategy::Bottom) {
            self.flow.first(slot + 1) - 1
        } else {
            self.flow.first(slot)
        };
        self.scroll.scroll_to_item(visual, strategy);
    }

    pub(super) fn page(&mut self, down: bool) {
        let Some(m) = self.model.as_ref() else { return };
        let view = m.view(settings::mode());
        let height = self.scroll.0.borrow().base_handle.bounds().size.height;
        let step = (f32::from(height) / self.row_height()).max(2.) as usize;
        if view.mode == ViewMode::Connected {
            let top = (-f32::from(self.scroll.0.borrow().base_handle.offset().y)
                / self.row_height()) as usize;
            let next = if down {
                (top + step - 1).min(self.connected.layout.count().saturating_sub(step))
            } else {
                top.saturating_sub(step - 1)
            };
            let (side, aligned) = self.connected.layout.at(next + step / 2);
            if let Some(item) = view.item_at(self.flow.locate(aligned).line) {
                self.activate(item, side);
                self.scroll.scroll_to_item_strict(next, ScrollStrategy::Top);
            }
            return;
        }
        if settings::word_wrap() {
            // A single logical line may occupy several pages.
            let top = (-f32::from(self.scroll.0.borrow().base_handle.offset().y)
                / self.row_height()) as usize;
            let last = self.flow.count(view.list_len()).saturating_sub(1);
            let next = if down {
                top.saturating_add(step - 1).min(last)
            } else {
                top.saturating_sub(step - 1)
            };
            if let Some(item) = view.item_at(self.flow.locate(next).line) {
                self.select_item(item, ScrollStrategy::Nearest);
                self.scroll.scroll_to_item_strict(next, ScrollStrategy::Top);
            }
            return;
        }
        let current = self.flow.first(view.list_index(self.active_item()));
        let slot = if down {
            current.saturating_add(step)
        } else {
            current.saturating_sub(step)
        };
        let target = view
            .item_at(self.flow.locate(slot).line)
            .unwrap_or(view.len);
        self.select_item(target, ScrollStrategy::Center);
    }

    /// Updating the details after a transfer must not also navigate the list.
    pub(crate) fn activate(&mut self, row: usize, side: usize) {
        let Some(m) = &self.model else { return };
        self.active = row.min(m.shown.len().saturating_sub(1));
        self.side = if !m.shown.is_empty() && m.row(self.active).line(side).is_none() {
            1 - side
        } else {
            side
        };
        self.selection = None;
        self.copied = false;
    }

    pub(crate) fn select(&mut self, row: usize, strategy: ScrollStrategy) {
        if let Some(m) = self.model.as_ref().filter(|m| !m.shown.is_empty()) {
            let item = m
                .view(settings::mode())
                .index(row.min(m.shown.len() - 1), self.side);
            self.select_item(item, strategy);
        }
    }

    pub(super) fn select_change(&mut self, row: usize) {
        if let Some(m) = &self.model
            && let Some(group) = m.group(row)
        {
            self.select_item(
                m.view(settings::mode()).starts[group],
                ScrollStrategy::Center,
            );
        } else {
            self.select(row, ScrollStrategy::Center);
        }
    }

    pub(super) fn switch_view(&mut self, mode: ViewMode) {
        let old = settings::mode();
        if old == mode {
            return;
        }
        self.dragging = false;
        self.autoscroll = None;
        self.panning = None;
        if old == ViewMode::Connected || mode == ViewMode::Connected {
            self.switch_connected(old, mode);
            settings::set_mode(mode);
            return;
        }
        if let Some(m) = self.model.as_ref().filter(|m| !m.shown.is_empty()) {
            let from = m.view(old);
            let to = m.view(mode);
            let (top, visible) = {
                let state = self.scroll.0.borrow();
                let h = self.row_height();
                let top = (-f32::from(state.base_handle.offset().y) / h) as usize;
                let visible = (f32::from(state.base_handle.bounds().size.height) / h) as usize;
                (self.flow.locate(top).line.min(from.list_len() - 1), visible)
            };
            let current = from.list_index(self.active_item());
            // Preserve the active line's screen position, or the topmost
            // visible line if the user has scrolled away from the selection.
            let (anchor, offset) = if visible == 0 || (top..top + visible).contains(&current) {
                (
                    to.list_index(to.index(self.active, self.side)),
                    current.saturating_sub(top).min(visible),
                )
            } else {
                let slot = match from.list_row(top).expect("top item is visible") {
                    ListRow::Text(item) => {
                        let at = from.row(item).expect("projected text row");
                        to.list_index(to.index(at.aligned, at.source.unwrap_or(self.side)))
                    }
                    ListRow::Separator { next_group, .. } => {
                        to.list_index(to.starts[next_group]) - 1
                    }
                };
                (slot, 0)
            };
            self.selection = self.selection.and_then(|s| s.remap(from, to));
            if mode == ViewMode::Unified && m.row(self.active).line(self.side).is_none() {
                self.side = 1 - self.side;
            }
            self.flow = flow::Flow::default();
            self.scroll
                .scroll_to_item_strict(anchor.saturating_sub(offset), ScrollStrategy::Top);
        }
        settings::set_mode(mode);
    }

    pub(crate) fn row_height(&self) -> f32 {
        settings::row_height()
    }
    pub(crate) fn pan(&mut self, delta: isize) {
        self.column = if settings::word_wrap() {
            0
        } else {
            self.column
                .saturating_add_signed(delta)
                .min(self.flow.extent.max)
        };
    }

    pub(crate) fn drag_bar(&mut self, drag: flow::Drag, at: Point<Pixels>) {
        self.panning = Some(drag);
        drag.apply(at, &mut self.column, &self.scroll);
    }

    pub(super) fn release_pointer(
        &mut self,
        event: &MouseUpEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dragging = false;
        if let Some(drag) = self.panning.take() {
            drag.apply(event.position, &mut self.column, &self.scroll);
            cx.notify();
        }
        self.resize.end(event, cx);
    }
}
