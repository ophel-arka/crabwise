use super::*;
use crate::icons::{Icon, icon};
use crabwise_core::{Class, EditKind, Element, Ending};
use crabwise_gui::{ListRow, Position, ScreenRow, TextWindow};
use std::cell::Cell;
pub(super) mod connected;

pub(super) const RAIL: f32 = 16.;
const ACTIVE_STRIPE: f32 = 3.;
use crate::connected::BUTTON_WIDTH as TRANSFER_WIDTH;
const SIGN_WIDTH: f32 = 18.;
const TEXT_INSET: f32 = 10.;

// One width for both files keeps the left edge of the text stationary,
// including on spacer rows and lines without a transfer button.
fn gutter_width(m: &Diff) -> f32 {
    let last = m.docs.iter().map(|d| d.line_count()).max().unwrap_or(0);
    let digits = (last.max(1).ilog10() + 1).max(3);
    let width = TRANSFER_WIDTH + digits as f32 * 8. + 2.;
    ACTIVE_STRIPE
        + SIGN_WIDTH
        + match settings::mode() {
            ViewMode::Unified => width * 2. + 12.,
            ViewMode::Connected => width - TRANSFER_WIDTH + 6.,
            ViewMode::SideBySide => width,
        }
}

fn syntax(kind: Element, ink: u32) -> u32 {
    match kind {
        Element::Keyword | Element::Directive => palette().keyword,
        Element::Comment => palette().comment,
        Element::String => palette().string,
        Element::Number | Element::LineNumber => palette().number,
        Element::Operator => palette().operator,
        Element::EnvironmentVar | Element::Attribute | Element::Lifetime => palette().variable,
        _ => ink,
    }
}

pub(super) fn ending(value: Ending) -> &'static str {
    match value {
        Ending::Cr => "CR",
        Ending::Lf => "LF",
        Ending::CrLf => "CRLF",
        Ending::Missing => tr("diff-no-eol"),
    }
}

fn style(
    kind: EditKind,
    class: Class,
    side: usize,
    present: bool,
) -> (u32, u32, u32, &'static str) {
    if !present {
        return (palette().gap, palette().gap, palette().muted, "");
    }
    if class == Class::Equal {
        return (palette().paper, palette().gutter, palette().line_number, "");
    }
    if class != Class::Important {
        return (palette().minor, palette().minor_rail, palette().change, "≈");
    }
    match (kind, side) {
        (EditKind::Insert, _) => (palette().added, palette().added_rail, palette().plus, "+"),
        (EditKind::Delete, _) => (
            palette().removed,
            palette().removed_rail,
            palette().minus,
            "−",
        ),
        (_, 0) => (
            palette().deleted,
            palette().deleted_rail,
            palette().minus,
            "−",
        ),
        _ => (
            palette().inserted,
            palette().inserted_rail,
            palette().plus,
            "+",
        ),
    }
}

fn separator(hidden: [usize; 2]) -> Div {
    let count = |n: usize| msg!(count_hidden, count = n);
    let [left, right] = hidden;
    let label = if left == right {
        count(left)
    } else {
        format!(
            "{}  {}    ·    {}  {}",
            tr("controls-left"),
            count(left),
            tr("controls-right"),
            count(right)
        )
    };
    let rule = || {
        div()
            .flex_1()
            .h(px(2.))
            .border_t_1()
            .border_color(rgb(palette().divider))
    };
    div()
        .size_full()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(14.))
        .bg(rgb(palette().panel))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(palette().muted))
        .child(rule())
        .child(div().flex_none().whitespace_nowrap().child(label))
        .child(rule())
}

pub(super) fn mono() -> Font {
    font(if cfg!(target_os = "windows") {
        "Consolas"
    } else {
        "monospace"
    })
}

fn run(len: usize, color: u32) -> TextRun {
    TextRun {
        len,
        font: mono(),
        color: rgb(color).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    }
}

/// Shape the same lexical spans for a clipped line in either view. Keep the
/// source tint for ordinary text while syntax roles follow the current theme.
pub(super) fn syntax_runs(
    map: &TextWindow,
    spans: &[crabwise_core::Span],
    ink: u32,
) -> Vec<TextRun> {
    let mut runs = Vec::new();
    let mut used = 0;
    let first = spans.partition_point(|s| s.range.end <= map.original(0));
    for span in &spans[first..] {
        let range = map.display(span.range.clone());
        if range.start > used {
            runs.push(run(range.start - used, ink));
        }
        if !range.is_empty() {
            runs.push(run(range.len(), syntax(span.element, ink)));
        }
        used = range.end;
        if used >= map.text.len() {
            break;
        }
    }
    if used < map.text.len() {
        runs.push(run(map.text.len() - used, ink));
    }
    runs
}

struct LinePaint {
    matches: find::Highlights,
    map: TextWindow,
    shaped: ShapedLine,
    highlights: Vec<(std::ops::Range<usize>, u32)>,
    origin: Cell<Pixels>,
}

impl LinePaint {
    fn hit(&self, row: usize, x: Pixels) -> Position {
        let at = self.shaped.closest_index_for_x(x - self.origin.get());
        Position {
            row,
            byte: self.map.original(at),
        }
    }

    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        self.origin.set(bounds.left());
        for (range, color) in &self.highlights {
            let start = self.shaped.x_for_index(range.start);
            let end = self.shaped.x_for_index(range.end);
            window.paint_quad(fill(
                Bounds::new(
                    bounds.origin + point(start, px(1.)),
                    size(end - start, bounds.size.height - px(2.)),
                ),
                rgb(*color),
            ));
        }
        self.matches.paint(&self.shaped, bounds, window);
        let _ = self.shaped.paint(
            bounds.origin,
            bounds.size.height,
            TextAlign::Left,
            None,
            window,
            cx,
        );
    }
}

fn panel_widths(window: &Window) -> [f32; 2] {
    let width = (f32::from(window.viewport_size().width) - RAIL).max(0.);
    if settings::mode() == ViewMode::Unified {
        [width; 2]
    } else {
        panes::sizes().diff_widths(width - connected::width())
    }
}

impl DiffView {
    pub(super) fn layout_rows(&mut self, m: &Diff, window: &Window, cx: &App) {
        let view = m.view(settings::mode());
        let advance = flow::advance(window);
        let inset = gutter_width(m) + TEXT_INSET + 1.;
        let widths = panel_widths(window).map(|p| {
            let capacity = flow::capacity(p - inset, advance);
            capacity
                .saturating_sub(if self.show_endings { 8 } else { 0 })
                .max(1)
        });
        let mut extent = flow::Extent::default();
        for (total, visible) in m.visible_widths.into_iter().zip(widths) {
            extent.include(total, visible);
        }
        self.flow.extent = extent;
        let text = |slot| {
            let Some(ListRow::Text(item)) = view.list_row(slot) else {
                return [("", false); 2];
            };
            let at = view.row(item).expect("projected text row");
            [0, 1].map(|side| {
                let body = m
                    .row(at.aligned)
                    .line(side)
                    .filter(|_| at.source.is_none_or(|s| side == s))
                    .map_or("", |line| m.text(side, line));
                (body, false)
            })
        };
        if view.mode == ViewMode::Connected {
            self.connected
                .reflow(m, &mut self.flow, &self.scroll, widths, text);
        } else {
            self.flow
                .reflow(view.list_len(), widths, 0, &self.scroll, text);
        }
        self.connected.apply_seek(m, &self.flow, &self.scroll);
        self.pan(0);
        let side = self.find.side;
        let line = |row| m.row(row).line(side).map_or("", |n| m.text(side, n));
        if let Some(hit) = self.find.refresh(m.shown.len(), line, cx) {
            let slot = view.list_index(view.index(hit.row, side));
            let visual = self.flow.at_side(slot, side, hit.bytes.start);
            let target = if view.mode == ViewMode::Connected {
                self.connected.layout.target(side, visual)
            } else {
                visual
            };
            self.scroll.scroll_to_item(target, ScrollStrategy::Center);
            find::reveal_column(
                &mut self.column,
                line(hit.row),
                &hit,
                widths[side],
                self.flow.extent,
            );
            self.activate(hit.row, side);
        }
    }

    fn line_paint(
        &self,
        m: &Diff,
        visual: flow::Row,
        item: usize,
        side: usize,
        line: usize,
        window: &mut Window,
    ) -> LinePaint {
        let text = m.text(side, line);
        let panel = panel_widths(window)[side];
        let limit = (panel / (settings::font_size() * 0.28)) as usize + 32;
        let map = self.flow.text(visual, side, text, self.column, limit);
        let row = m.view(settings::mode()).row(item).unwrap().aligned;
        let mut runs = syntax_runs(&map, &m.spans[side][line], palette().ink);
        let mut display = map.text.clone();
        if self.show_endings && map.end && (visual.part == 0 || !map.text.is_empty()) {
            let label = format!("  ‹{}›", ending(m.docs[side].ending(line)));
            runs.push(run(label.len(), palette().line_number));
            display.push_str(&label);
        }
        let mut highlights = vec![];
        let edit = m.edit(row);
        if let Some(inline) = &edit.inline {
            let color = if edit.class != Class::Important {
                palette().inline_change
            } else if side == 0 {
                palette().inline_remove
            } else {
                palette().inline_add
            };
            for part in inline {
                if part.kind != EditKind::Equal {
                    let range = map.display(if side == 0 {
                        part.left.clone()
                    } else {
                        part.right.clone()
                    });
                    if !range.is_empty() {
                        highlights.push((range, color));
                    }
                }
            }
        }
        if let Some(s) = self.selection
            && (settings::mode() == ViewMode::Unified || s.side == side)
            && let Some(bytes) = s.range(item, text.len())
        {
            let range = map.display(bytes);
            if !range.is_empty() {
                highlights.push((range, accent().selection));
            }
        }
        let shaped =
            window
                .text_system()
                .shape_line(display.into(), px(settings::font_size()), &runs, None);
        LinePaint {
            matches: self.find.highlights(side, row, text, &map),
            map,
            shaped,
            highlights,
            origin: Cell::new(px(0.)),
        }
    }

    fn cell(
        &self,
        m: &Diff,
        position: (usize, flow::Row),
        at: ScreenRow,
        side: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let (item, visual) = position;
        let first = visual.part == 0;
        let row = at.aligned;
        let view = m.view(settings::mode());
        let unified = view.mode == ViewMode::Unified;
        let edit = m.edit(row);
        let source = m.row(row).line(side);
        let (bg, gutter, ink, sign) = style(edit.edit.kind, edit.class, side, source.is_some());
        let active = self.active == row && at.source.is_none_or(|s| s == self.side);
        let group = m.group(row).filter(|&i| first && view.starts[i] == item);
        let click_line = move |this: &mut Self, side: usize, cx: &mut Context<Self>| {
            let Some(selection) = this
                .model
                .as_deref()
                .and_then(|m| Selection::line_in(m.view(settings::mode()), item, side))
            else {
                return;
            };
            this.side = selection.side;
            this.active = row;
            this.copied = false;
            this.dragging = false;
            this.selection = Some(selection);
            cx.notify();
        };
        let sign = match at.source {
            _ if !first => "",
            Some(0) => "−",
            Some(_) => "+",
            None => sign,
        };
        let height = px(self.row_height());
        let rail = div()
            .flex()
            .flex_none()
            .items_center()
            .h_full()
            .bg(rgb(if active { accent().tint } else { gutter }))
            .w(px(gutter_width(m)))
            .child(
                div()
                    .flex_none()
                    .w(px(ACTIVE_STRIPE))
                    .h_full()
                    .when(active, |d| d.bg(rgb(accent().color))),
            )
            .when(view.mode != ViewMode::Connected, |d| {
                d.child(self.transfer_cell(group, if unified { 0 } else { side }, cx))
            })
            .when(unified, |d| d.child(self.transfer_cell(group, 1, cx)));
        let number = |s: usize| {
            let line = m
                .row(row)
                .line(s)
                .filter(|_| first && at.source.is_none_or(|fixed| fixed == s));
            div()
                .flex_1()
                .text_right()
                .child(line.map_or_else(String::new, |l| (l + 1).to_string()))
                .when(unified && at.source.is_none(), |d| {
                    d.on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            click_line(this, s, cx);
                            cx.stop_propagation();
                        }),
                    )
                })
        };
        let labels = div()
            .flex()
            .flex_1()
            .items_center()
            .h_full()
            .text_size(px(13.))
            .font(mono())
            .text_color(rgb(if active { accent().color } else { ink }))
            .child(number(if unified { 0 } else { side }))
            .when(unified, |d| {
                d.child(
                    div()
                        .flex_none()
                        .w(px(1.))
                        .h(px(15.))
                        .mx(px(5.))
                        .bg(rgb(palette().divider)),
                )
                .child(number(1))
            })
            .child(
                div()
                    .flex_none()
                    .w(px(SIGN_WIDTH))
                    .text_center()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(ink))
                    .child(sign),
            );
        let base = div()
            .flex_none()
            .w(px(panel_widths(window)[side]))
            .min_w_0()
            .h(height)
            .flex()
            .items_center()
            .overflow_hidden()
            .bg(rgb(bg))
            .when(!unified && side == 0, |d| {
                d.border_r_1().border_color(rgb(palette().divider))
            });
        let Some(line) = source else {
            return base
                .cursor_pointer()
                .when(active, |d| d.bg(rgb(accent().tint)))
                .child(rail.child(labels))
                .child(theme::gap_surface())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| click_line(this, side, cx)),
                );
        };
        let layout = Rc::new(self.line_paint(m, visual, item, side, line, window));
        let start = layout.clone();
        let drag = layout.clone();
        base.child(rail.child(labels.cursor_pointer().on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| click_line(this, side, cx)),
        )))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .ml(px(TEXT_INSET))
                .overflow_hidden()
                .cursor_text()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                        if e.click_count >= 2 {
                            click_line(this, side, cx);
                            return;
                        }
                        let hit = start.hit(item, e.position.x);
                        let anchor = this
                            .selection
                            .filter(|s| (unified || s.side == side) && e.modifiers.shift)
                            .map_or(hit, |s| s.anchor);
                        this.active = row;
                        this.side = side;
                        this.dragging = true;
                        this.copied = false;
                        this.selection = Some(Selection {
                            side,
                            anchor,
                            head: hit,
                        });
                        cx.notify();
                    }),
                )
                .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                    if this.dragging
                        && e.pressed_button == Some(MouseButton::Left)
                        && let Some(s) = this.selection.as_mut()
                        && (unified || s.side == side)
                    {
                        let hit = drag.hit(item, e.position.x);
                        if hit != s.head {
                            s.head = hit;
                            this.side = side;
                            this.active = row;
                            cx.notify();
                        }
                    }
                }))
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, cx| layout.paint(bounds, window, cx),
                    )
                    .size_full(),
                ),
        )
    }

    fn overview(&self, m: &Diff, cx: &mut Context<Self>) -> Div {
        let view = m.view(settings::mode());
        let logical_len = view.list_len();
        let connected = view.mode == ViewMode::Connected;
        let len = if connected {
            self.connected.layout.count()
        } else {
            self.flow.count(logical_len)
        };
        let marks = view
            .overview
            .iter()
            .map(|(_, kind, rows)| {
                let at = self.flow.first(rows.start)..self.flow.first(rows.end);
                let at = if connected {
                    self.connected.layout.mark(at)
                } else {
                    at
                };
                let ink = match kind {
                    EditKind::Insert => palette().plus,
                    EditKind::Delete => palette().minus,
                    _ => accent().color,
                };
                (at, ink)
            })
            .collect();
        flow::vertical_scrollbar(&self.scroll, RAIL, len, marks, false, Self::drag_bar, cx)
    }

    fn transfer_cell(&self, group: Option<usize>, source: usize, cx: &mut Context<Self>) -> Div {
        let area = div()
            .flex_none()
            .w(px(TRANSFER_WIDTH))
            .h_full()
            .flex()
            .items_center()
            .justify_center();
        let Some(group) = group else {
            return area;
        };
        let (arrow, glyph, tip) = if source == 0 {
            ("→", Icon::CopyRight, tr("diff-copy-difference-to-right"))
        } else {
            ("←", Icon::CopyLeft, tr("diff-copy-difference-to-left"))
        };
        area.child(
            div()
                .id(("transfer", group * 2 + source))
                .w(px(22.))
                .h(px((self.row_height() - 3.).min(23.)))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .bg(rgb(palette().paper))
                .border_1()
                .border_color(rgb(accent().border))
                .child(icon(glyph, accent().color, 16.))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(accent().tint)).border_color(rgb(accent().color)))
                .tooltip(crate::controls::tooltip(format!("{tip} · Alt+{arrow}")))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.command(Cmd::Transfer(group, source), cx)
                })),
        )
    }

    pub(super) fn line_menu(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        cx.stop_propagation();
        cx.notify();
        if self.jobs.busy() || self.saving || self.dialog.is_some() {
            return;
        }
        let Some(m) = &self.model else { return };
        let view = m.view(settings::mode());
        let side = usize::from(e.position.x >= px(panel_widths(w)[0]));
        let hit = if view.mode == ViewMode::Connected {
            self.connected.hit(
                &self.flow,
                &self.scroll,
                panel_widths(w)[0],
                e.position,
                side,
            )
        } else {
            self.flow.hit(&self.scroll, e.position, view.list_len())
        };
        let Some(slot) = hit else {
            return;
        };
        let Some(ListRow::Text(item)) = view.list_row(slot) else {
            return;
        };
        let Some(at) = view.row(item) else { return };
        if m.group(at.aligned).is_none() {
            return;
        }
        let side = at.source.unwrap_or_else(|| {
            if view.mode == ViewMode::Unified {
                self.side
            } else {
                side
            }
        });
        self.focus.focus(w, cx);
        self.activate(at.aligned, side);
        self.menu = Some(Menu::Line(
            f32::from(e.position.x) as i32,
            f32::from(e.position.y) as i32,
        ));
    }

    pub(super) fn grid(&self, m: Rc<Diff>, cx: &mut Context<Self>) -> impl IntoElement {
        let mode = settings::mode();
        let name = if mode == ViewMode::Unified {
            "unified"
        } else {
            "comparison"
        };
        let list = if mode == ViewMode::Connected {
            self.connected_list(cx)
        } else {
            uniform_list(
                (name, self.revision as usize),
                self.flow.count(m.view(mode).list_len()),
                cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                    let Some(m) = this.model.as_ref() else {
                        return vec![];
                    };
                    let view = m.view(mode);
                    range
                        .filter_map(|slot| {
                            let row = div().id(slot).flex().w_full().h(px(this.row_height()));
                            let visual = this.flow.locate(slot);
                            let item = match view.list_row(visual.line)? {
                                ListRow::Text(item) => item,
                                ListRow::Separator { hidden, .. } => {
                                    return Some(row.child(separator(hidden)));
                                }
                            };
                            let at = view.row(item)?;
                            Some(match mode {
                                ViewMode::SideBySide => row
                                    .child(this.cell(m, (item, visual), at, 0, window, cx))
                                    .child(this.cell(m, (item, visual), at, 1, window, cx)),
                                ViewMode::Unified => row.child(this.cell(
                                    m,
                                    (item, visual),
                                    at,
                                    at.source.unwrap_or(this.side),
                                    window,
                                    cx,
                                )),
                                ViewMode::Connected => unreachable!(),
                            })
                        })
                        .collect::<Vec<_>>()
                }),
            )
        }
        .track_scroll(&self.scroll)
        .size_full();
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .relative()
            .on_mouse_down(MouseButton::Right, cx.listener(Self::line_menu))
            .on_mouse_down(
                MouseButton::Middle,
                flow::AutoScroll::start(false, |v| &mut v.autoscroll, cx),
            )
            .child(div().flex_1().min_w_0().h_full().child(list))
            .child(self.overview(&m, cx))
            .when(
                self.flow.extent.needed() && self.dialog.is_none() && self.menu.is_none(),
                |d| d.child(flow::wheel(Self::pan, cx)),
            )
    }
}
