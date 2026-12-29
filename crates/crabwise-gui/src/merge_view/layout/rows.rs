//! Virtualized source and result rows, gutters and scrollbar marks.
use super::*;

use super::choices::{choice_content, describe, dot, source_order};

impl MergeView {
    fn input_line(
        &self,
        m: &Review,
        visual: flow::Row,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut row = div()
            .id(self.sources.first(visual.line) + visual.part)
            .flex()
            .w_full()
            .h(px(settings::row_height()));
        for side in ORDER {
            row = row.child(self.input_cell(m, visual, side, w, cx));
        }
        row
    }

    pub(in super::super) fn input_cell(
        &self,
        m: &Review,
        visual: flow::Row,
        side: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let n = visual.line;
        let first = visual.part == 0;
        let (index, section, lines) = m.input_row(n);
        let b = &m.blocks()[index];
        let selected = self.active == index;
        let change = b.conflict.is_some() || m.automatic_origin(index).is_some();
        let multi_source = b.source_parts().next().is_some();
        let width = source_widths(w)[ORDER[side]];
        let line = lines[side];
        let has_change = connected::source_changed(section.origin, side);
        let (ink, tint) = colors(source_pick(side));
        let (bg, fg) = if line.is_none() {
            (palette().gap, palette().muted)
        } else if has_change {
            (tint, ink)
        } else if selected {
            (palette().gutter, palette().muted)
        } else {
            (palette().paper, palette().line_number)
        };
        let rail = if multi_source {
            ink
        } else if selected {
            palette().ink
        } else if change {
            colors(b.choice()).0
        } else {
            bg
        };
        let mut cell = div()
            .flex()
            .items_center()
            .w(px(width))
            .flex_none()
            .min_w_0()
            .h_full()
            .bg(rgb(bg))
            .overflow_hidden()
            .when(side != 2, |d| {
                d.border_r_1().border_color(rgb(palette().border))
            })
            .child(
                div()
                    .w(px(if selected { 5. } else { 3. }))
                    .h_full()
                    .bg(rgb(rail))
                    .flex_none(),
            )
            .child(
                controls::label(
                    line.filter(|_| first)
                        .map_or_else(String::new, |i| (i + 1).to_string()),
                    fg,
                )
                .w(px(number_width(m)))
                .text_right()
                .flex_none()
                .font_family("Consolas")
                .text_size(px(12.)),
            );
        if let Some(line) = line {
            cell = cell.child(self.input_text(
                side,
                line,
                visual,
                if has_change {
                    [
                        palette().base_text,
                        palette().left_text,
                        palette().right_text,
                    ][side]
                } else {
                    palette().ink
                },
                w,
                cx,
            ));
        } else {
            cell = cell.child(theme::gap_surface());
        }
        if !connected::enabled() && first && change && n == b.rows.start {
            cell = cell.child(self.quick_choice(index, side, cx));
        }
        cell.cursor_pointer().on_mouse_down(
            MouseButton::Left,
            cx.listener(move |v, _, w, cx| {
                v.pane = side;
                v.input.clear();
                v.select_input(n, w, cx);
            }),
        )
    }

    fn output_line(
        &self,
        m: &Review,
        visual: flow::Row,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let row = visual.line;
        let tail = row >= m.output_rows();
        let (index, num, _) = m.output_row(row.min(m.output_rows() - 1));
        let b = &m.blocks()[index];
        let active = index == self.active;
        let first = visual.part == 0 && row == b.output_start() && !tail;
        let show_tag = b.choice() != Choice::Automatic || m.automatic_origin(index).is_some();
        let source_part = b.source_at(row);
        let (fg, bg) = if let Some(part) = &source_part {
            colors(part.choice)
        } else if show_tag {
            colors(b.choice())
        } else {
            (palette().muted, palette().paper)
        };
        let number = if visual.part != 0 {
            None
        } else if tail {
            num.map(|i| i + 2)
        } else {
            num.map(|i| i + 1)
        };
        let hint = if num.is_none() && !tail {
            Some(if b.choice() == Choice::Pending {
                tr("merge-click-to-type-a-resolution")
            } else {
                tr("merge-empty")
            })
        } else {
            None
        };
        let removed = (hint.is_some() && settings::result_connected())
            .then(|| result_map::removed(m, index))
            .flatten();
        let source = (!b.rows.is_empty()).then(|| {
            source_part.as_ref().map_or_else(
                || b.rows.start + (row - b.output_start()).min(b.rows.len() - 1),
                |part| (part.input_start + (row - part.rows.start)).min(b.rows.end - 1),
            )
        });
        let gutter_ink = if active && !show_tag {
            palette().ink
        } else {
            fg
        };
        let mut line = div()
            .id(self.output.first(row) + visual.part)
            .flex()
            .items_center()
            .w_full()
            .h(px(settings::row_height()))
            .bg(rgb(bg))
            .when(settings::result_connected(), |d| {
                d.child(
                    div()
                        .flex_none()
                        .w(px(result_map::width()))
                        .h_full()
                        .bg(rgb(palette().panel)),
                )
            })
            .child(
                div()
                    .id("gutter")
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .w(px(67.))
                    .h_full()
                    .flex_none()
                    .bg(rgb(if active {
                        palette().active_gutter
                    } else {
                        palette().gap
                    }))
                    .hover(|d| d.bg(rgb(palette().hover_gutter)))
                    .tooltip(controls::tooltip(tr("merge-select-block")))
                    .child(
                        div()
                            .w(px(if active { 5. } else { 3. }))
                            .h_full()
                            .bg(rgb(gutter_ink)),
                    )
                    .child(div().flex().w(px(18.)).justify_center().when(
                        (first && show_tag)
                            || (visual.part == 0
                                && source_part.is_some_and(|part| row == part.rows.start)),
                        |d| {
                            if b.choice() == Choice::Automatic {
                                d.child(icon(Icon::Auto, palette().auto, 14.))
                            } else {
                                d.child(dot(fg))
                            }
                        },
                    ))
                    .child(
                        controls::label(
                            removed.as_ref().map_or_else(
                                || number.map_or_else(String::new, |n| n.to_string()),
                                |(n, _)| format!("−{n}"),
                            ),
                            gutter_ink,
                        )
                        .flex_1()
                        .mr(px(5.))
                        .text_right()
                        .font_family("Consolas")
                        .text_size(px(12.)),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, _, w, cx| {
                            v.active = index;
                            v.pane = find::RESULT;
                            v.editing = false;
                            v.input.clear();
                            v.editor.reset_selection();
                            v.linked.drive(true);
                            v.focus.focus(w, cx);
                            if let Some(n) = source {
                                v.connected.navigate(
                                    &v.source,
                                    &v.sources,
                                    n,
                                    ScrollStrategy::Nearest,
                                );
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
            )
            .child(self.result_body(
                visual,
                if hint.is_some() { fg } else { palette().ink },
                removed.as_ref().map(|(_, text)| text.as_str()).or(hint),
                removed.is_some(),
                w,
                cx,
            ));
        if first && show_tag {
            let text = describe(m, index);
            let ordered = source_order(b.choice()).is_some();
            line = line.child(
                div()
                    .id("decision")
                    .max_w(px(TAG_WIDTH))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .px(px(8.))
                    .h(px(20.))
                    .flex_none()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(palette().paper)))
                    .when(ordered, |d| d.bg(rgb(palette().mix_bg)))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when_some(b.conflict, |d, id| {
                        d.child(controls::label(format!("#{id}"), fg))
                    })
                    .child(choice_content(b.choice(), text, fg))
                    .child(icon(Icon::Down, fg, 12.))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                            v.show_menu(index, e.position, w, cx);
                            cx.stop_propagation();
                        }),
                    ),
            );
        }
        line
    }

    pub(super) fn list(
        &self,
        m: &Review,
        output: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let compact = !output && connected::enabled();
        let count = if output {
            self.output.count(self.editor.rows())
        } else if compact {
            self.connected.layout.count()
        } else {
            self.sources.count(m.input_rows())
        };
        let handle = if output { &self.result } else { &self.source };
        let mut list = if compact {
            self.compact_list(cx)
        } else {
            uniform_list(
                (if output { "result" } else { "sources" }, self.revision),
                count,
                cx.processor(move |v, range: std::ops::Range<usize>, w, cx| {
                    let mut lines = Vec::with_capacity(range.len());
                    if let Some(m) = v.review.as_ref() {
                        if output {
                            v.editor.clear_geometry();
                        }
                        for row in range {
                            if output {
                                let visual = v.output.locate(row);
                                if visual.line < v.editor.rows() {
                                    lines.push(v.output_line(m, visual, w, cx).into_any_element());
                                }
                            } else {
                                let visual = v.sources.locate(row);
                                if visual.line < m.input_rows() {
                                    lines.push(v.input_line(m, visual, w, cx).into_any_element());
                                }
                            }
                        }
                    }
                    lines
                }),
            )
        }
        .track_scroll(handle)
        .size_full();
        // Keep overview painting bounded even on very large merge maps.
        let mut marks = Vec::new();
        let mut overview = (output && settings::result_connected())
            .then(|| result_map::Overview::new(self, m, cx));
        for (i, block) in m.blocks().iter().enumerate() {
            if block.conflict.is_none()
                && m.automatic_origin(i).is_none()
                && block.choice() == Choice::Automatic
            {
                continue;
            }
            if let Some(overview) = &mut overview {
                overview.add(self, m, i);
            }
            let mut mark = |rows: std::ops::Range<usize>, choice| {
                let first = |row| {
                    if output {
                        self.output.first(row)
                    } else {
                        self.sources.first(row)
                    }
                };
                let range = first(rows.start)..first(rows.end);
                let range = if compact {
                    self.connected.layout.mark(range)
                } else {
                    range
                };
                let ink = colors(choice).0;
                flow::add_mark(&mut marks, range, ink, count);
            };
            let mut marked = false;
            if output {
                for part in block.source_parts().filter(|part| !part.rows.is_empty()) {
                    mark(part.rows, part.choice);
                    marked = true;
                }
            }
            if !marked {
                mark(
                    if output {
                        block.output_start()..block.output_start() + block.output_rows()
                    } else {
                        block.rows.clone()
                    },
                    block.choice(),
                );
            }
        }
        if let Some(overview) = overview {
            list = list.with_decoration(overview);
        }
        div()
            .flex()
            .size_full()
            .overflow_hidden()
            .relative()
            .on_mouse_down(MouseButton::Right, cx.listener(Self::block_menu))
            .on_mouse_down(
                MouseButton::Middle,
                flow::AutoScroll::start(output, |v| &mut v.autoscroll, cx),
            )
            .when(
                self.dialog.is_none()
                    && self.menu.is_none()
                    && if output {
                        self.output.extent.needed()
                    } else {
                        self.sources.extent.needed()
                    },
                |d| {
                    d.child(flow::wheel(
                        move |v: &mut Self, delta| v.pan(output, delta),
                        cx,
                    ))
                },
            )
            .child(div().flex_1().h_full().min_w_0().child(list))
            .child(flow::vertical_scrollbar(
                handle,
                RAIL,
                count,
                marks,
                output,
                Self::drag_bar,
                cx,
            ))
    }
}
