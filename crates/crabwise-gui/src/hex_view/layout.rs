use super::*;
use crabwise_core::binary::Cell;

#[derive(Clone, Copy)]
struct Metrics {
    count: usize,
    address: f32,
    hex: f32,
    ascii: f32,
}

impl Metrics {
    fn new(width: f32) -> Self {
        let font = settings::font_size();
        let address = (font * 4.65).ceil() + 18.;
        let hex = (font * 1.48).ceil();
        let ascii = (font * 0.60).ceil();
        let usable = (width - grid::RAIL) / 2. - address - 40.;
        let count = [16, 8, 4]
            .into_iter()
            .find(|&n| (hex + ascii) * n as f32 <= usable)
            .unwrap_or(2);
        Self {
            count,
            address,
            hex,
            ascii,
        }
    }
}

fn range_label(r: &std::ops::Range<usize>) -> String {
    if r.is_empty() {
        format!("+{:08X}", r.start)
    } else if r.len() == 1 {
        format!("{:08X}", r.start)
    } else {
        format!("{:08X}–{:08X}", r.start, r.end - 1)
    }
}

impl HexView {
    fn toolbar(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let p = palette();
        if let Some(side) = self.jumping {
            let mut row = controls::toolbar(width).child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr("hex-go-to-hex-offset")),
            );
            for (s, label) in [tr("controls-left"), tr("controls-right")]
                .into_iter()
                .enumerate()
            {
                row = row.child(
                    button(if s == 0 { "jump-l" } else { "jump-r" }, label, None)
                        .when(s == side, |b| {
                            b.bg(rgb(accent().tint)).text_color(rgb(accent().color))
                        })
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.jumping = Some(s);
                            v.invalid = false;
                            v.address.read(cx).focus.clone().focus(w, cx);
                            cx.notify();
                        })),
                );
            }
            return row
                .child(div().w(px(144.)).h(px(29.)).child(self.address.clone()))
                .child(
                    button("jump-ok", tr("hex-go"), None)
                        .on_click(cx.listener(|v, _, _, cx| v.jump(cx))),
                )
                .child(
                    button("jump-cancel", tr("controls-cancel"), None).on_click(cx.listener(
                        |v, _, _, cx| {
                            v.jumping = None;
                            v.panel.focus_next = true;
                            cx.notify();
                        },
                    )),
                )
                .when(self.invalid, |b| {
                    b.child(
                        div()
                            .text_color(rgb(p.warn))
                            .child(tr("hex-invalid-offset")),
                    )
                });
        }
        let available = self.selected().is_some();
        let align = if self.alignment == Alignment::Auto {
            tr("hex-auto-align")
        } else {
            tr("hex-by-offset")
        };
        self.tools(width, cx)
            .child(
                controls::tool_button("hex-align", Some(Icon::Align), align, false, false)
                    .tooltip(controls::tooltip(tr("hex-alignment-hint")))
                    .on_click(cx.listener(|v, _, _, cx| v.toggle(cx))),
            )
            .child(
                controls::tool_button("hex-jump", Some(Icon::Hex), tr("hex-go-to"), false, false)
                    .tooltip(controls::tooltip(tr("hex-go-to-hex-offset-tooltip")))
                    .when(!available, |b| b.opacity(0.45).cursor_default())
                    .when(available, |b| {
                        b.on_click(cx.listener(|v, _, w, cx| v.show_jump(w, cx)))
                    }),
            )
            .child(div().flex_1())
            .when_some(self.model.as_ref(), |d, m| {
                d.child(controls::navigation(
                    width,
                    m.current().and_then(|b| b.change),
                    m.pair.diff.changes.len(),
                    (tr("controls-identical"), palette().plus),
                    Self::step,
                    cx,
                ))
            })
    }

    fn row(&self, slot: Option<usize>, metrics: Metrics, cx: &mut Context<Self>) -> Div {
        let p = palette();
        let model = self.model.as_ref().unwrap();
        let first = slot.unwrap_or(0) * metrics.count;
        let cells = slot.map(|i| model.row(i, metrics.count));
        let active = cells
            .as_ref()
            .is_some_and(|r| (first..first + r.len()).contains(&model.column));
        let mut row = div()
            .flex()
            .flex_none()
            .items_center()
            .font(grid::mono())
            .text_size(px(settings::font_size()))
            .h(px(settings::row_height()))
            .w_full()
            .overflow_hidden()
            .when(slot.is_none(), |d| {
                d.bg(rgb(p.panel)).text_color(rgb(p.muted))
            })
            .when(active, |d| d.bg(rgb(p.panel)));
        for side in 0..2 {
            let address = match &cells {
                None => tr("hex-offset").to_owned(),
                Some(cells) => cells
                    .iter()
                    .find_map(|c| c.offsets[side])
                    .map_or("········".into(), |x| format!("{x:08X}")),
            };
            let mut pane = div()
                .flex()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .items_center()
                .h_full()
                .when(side == 1, |d| d.border_l_1().border_color(rgb(p.divider)))
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .h_full()
                        .items_center()
                        .justify_center()
                        .w(px(metrics.address))
                        .mr(px(9.))
                        .bg(rgb(if active { p.active_gutter } else { p.gutter }))
                        .text_color(rgb(if active {
                            accent().color
                        } else {
                            p.line_number
                        }))
                        .child(address),
                );
            for text in [false, true] {
                if text {
                    pane = pane.child(
                        div()
                            .ml(px(8.))
                            .mr(px(6.))
                            .h_full()
                            .w(px(1.))
                            .bg(rgb(p.border)),
                    );
                    if slot.is_none() {
                        pane = pane.child(div().text_size(px(11.)).child("ASCII"));
                        break;
                    }
                }
                for k in 0..metrics.count {
                    if !text && k != 0 && k % 8 == 0 {
                        pane = pane.child(div().w(px(7.)).flex_none());
                    }
                    let width = if text { metrics.ascii } else { metrics.hex };
                    let tile = div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .w(px(width))
                        .h_full();
                    pane = if let Some(cells) = &cells {
                        if let Some(cell) = cells.get(k) {
                            pane.child(self.byte(tile, *cell, (first + k, side), text, cx))
                        } else {
                            pane.child(tile)
                        }
                    } else {
                        pane.child(tile.child(format!("{k:02X}")))
                    };
                }
            }
            row = row.child(pane);
        }
        row
    }

    fn byte(
        &self,
        tile: Div,
        cell: Cell,
        (col, side): (usize, usize),
        text: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = palette();
        let model = self.model.as_ref().unwrap();
        let selected = model.column == col;
        let byte = cell.offsets[side].map(|i| model.pair.data[side][i]);
        let changed = cell.change.is_some();
        let value = match byte {
            Some(b) if text => ascii(b).to_string(),
            Some(b) => format!("{b:02X}"),
            None if text => " ".into(),
            None => "··".into(),
        };
        let (ink, bg) = if byte.is_none() {
            (p.line_number, Some(p.gap))
        } else if changed && side == 0 {
            (p.minus, Some(p.removed))
        } else if changed {
            (p.plus, Some(p.added))
        } else if text && byte.is_some_and(|b| !(32..=126).contains(&b)) {
            (p.line_number, None)
        } else {
            (p.ink, None)
        };
        tile.when_some(bg, |t, c| t.bg(rgb(c)))
            .text_color(rgb(ink))
            .when(selected, |t| {
                t.border_color(rgb(accent().color))
                    .when(model.side == side, |t| t.border_1())
                    .when(model.side != side, |t| t.border_b_2())
            })
            .cursor_pointer()
            .child(value)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, _, w, cx| {
                    if let Some(m) = &mut v.model {
                        m.select(col, side);
                        v.jumping = None;
                        v.panel.focus.focus(w, cx);
                        cx.notify();
                    }
                }),
            )
    }

    fn footer(&self, cx: &mut Context<Self>) -> Div {
        let p = palette();
        let mut row = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(7.))
            .px(px(12.))
            .bg(rgb(p.panel))
            .h(px(39.))
            .border_t_1()
            .border_color(rgb(p.border))
            .child(div().text_color(rgb(p.muted)).child(tr("hex-read-only")));
        if let Some(m) = &self.model {
            if m.pair.diff.positional_fallbacks > 0 {
                row = row.child(div().text_color(rgb(p.warn)).child(format!(
                    "{} × {}",
                    tr("hex-by-offset"),
                    m.pair.diff.positional_fallbacks
                )));
            }
            if let Some(c) = m.current() {
                if let Some(i) = c.change {
                    let change = &m.pair.diff.changes[i];
                    let label = match change.kind {
                        Kind::Insert => tr("hex-insertion"),
                        Kind::Delete => tr("hex-deletion"),
                        Kind::Replace => tr("hex-replacement"),
                    };
                    row = row
                        .child(
                            div()
                                .ml(px(5.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(label),
                        )
                        .child(
                            div()
                                .font(grid::mono())
                                .text_color(rgb(p.minus))
                                .child(range_label(&change.left)),
                        )
                        .child(
                            div()
                                .font(grid::mono())
                                .text_color(rgb(p.plus))
                                .child(range_label(&change.right)),
                        );
                }
                if let Some((side, offset)) = self.selected() {
                    let value = m.pair.data[side][offset];
                    row = row
                        .child(div().flex_1())
                        .child(
                            button(
                                "hex-copy-offset",
                                format!(
                                    "{}  0x{offset:08X}",
                                    [tr("controls-left"), tr("controls-right")][side]
                                ),
                                Some(Icon::Copy),
                            )
                            .tooltip(controls::tooltip(tr("hex-copy-offset-tooltip")))
                            .on_click(cx.listener(|v, _, _, cx| v.copy(true, cx))),
                        )
                        .child(
                            button(
                                "hex-copy-value",
                                format!("{value:02X}   {value}   {:08b}", value),
                                None,
                            )
                            .font(grid::mono())
                            .tooltip(controls::tooltip(tr("hex-copy-hex-byte-tooltip")))
                            .on_click(cx.listener(|v, _, _, cx| v.copy(false, cx))),
                        );
                }
            }
        }
        row
    }

    fn body(&self, metrics: Metrics, cx: &mut Context<Self>) -> Div {
        let p = palette();
        let view = div().flex().flex_1().min_h_0().overflow_hidden();
        let count = self
            .model
            .as_ref()
            .map_or(0, |m| m.pair.diff.columns.div_ceil(metrics.count));
        if count == 0 || !self.load.error.is_empty() {
            return self.load.placeholder(view, Icon::Hex, self.model.is_some());
        }
        let marks = self
            .model
            .as_ref()
            .unwrap()
            .overview
            .iter()
            .map(|(r, k)| {
                let ink = match k {
                    Kind::Insert => p.plus,
                    Kind::Delete => p.minus,
                    Kind::Replace => p.change,
                };
                (r.start / metrics.count..r.end.div_ceil(metrics.count), ink)
            })
            .collect();
        view.when(self.jumping.is_none(), |body| {
            body.on_mouse_down(
                MouseButton::Middle,
                flow::AutoScroll::start(false, |v| &mut v.panel.autoscroll, cx),
            )
        })
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(self.row(None, metrics, cx))
                .child(
                    div().flex_1().min_h_0().child(
                        uniform_list(
                            "hex-rows",
                            count,
                            cx.processor(move |v, range: std::ops::Range<usize>, _, cx| {
                                range
                                    .map(|i| v.row(Some(i), metrics, cx))
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .track_scroll(&self.panel.scroll)
                        .size_full(),
                    ),
                ),
        )
        .child(self.rail(count, marks, cx))
    }
}

impl Render for HexView {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.panel.focus_on_render(w, cx);
        let width = f32::from(w.viewport_size().width);
        let metrics = Metrics::new(width);
        if let Some(m) = &self.model
            && m.pair.diff.columns > 0
        {
            if self.reveal {
                self.panel
                    .scroll
                    .scroll_to_item(m.column / metrics.count, ScrollStrategy::Center);
                self.reveal = false;
            } else if metrics.count != self.width {
                let top = -f32::from(self.panel.scroll.0.borrow().base_handle.offset().y);
                let first = (top / settings::row_height()).max(0.) as usize * self.width;
                self.panel
                    .scroll
                    .scroll_to_item_strict(first / metrics.count, ScrollStrategy::Top);
            }
        }
        self.width = metrics.count;
        flow::AutoScroll::tick_vertical(&mut self.panel.autoscroll, w, &self.panel.scroll);
        let meta = [0, 1].map(|side: usize| {
            self.model
                .as_ref()
                .map(|m| bytes(m.pair.diff.sizes[side] as u64))
        });
        let frame = self
            .pair_frame(
                Self::key,
                self.toolbar(width, cx),
                width,
                grid::RAIL,
                meta,
                cx,
            )
            .child(self.body(metrics, cx))
            .child(self.footer(cx));
        self.with_overlays(frame, w, cx)
    }
}
