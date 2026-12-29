//! Continuous output editor. The display has a virtual row for each empty
//! decision. Its placeholder and its line ending never enter the saved text.
use super::*;
use crabwise_gui::TextWindow;
use std::{
    cell::{Cell, RefCell},
    ops::Range,
};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default)]
pub(super) struct Editor {
    pub text: String,
    starts: Vec<usize>,
    syntax: Vec<Vec<crabwise_core::Span>>,
    max_columns: usize,
    tagged_columns: usize,
    spans: Vec<Range<usize>>,
    virtual_rows: Vec<Range<usize>>,
    marked: Option<Range<usize>>,
    anchor: usize,
    head: usize,
    drag: bool,
    visible: RefCell<Vec<Rc<DrawnLine>>>,
}

struct DrawnLine {
    rect: Cell<Bounds<Pixels>>,
    start: usize,
    map: TextWindow,
    shape: ShapedLine,
}

impl DrawnLine {
    fn hit(&self, x: Pixels) -> usize {
        self.start
            + self
                .map
                .original(self.shape.closest_index_for_x(x - self.rect.get().left()))
    }
    fn x(&self, at: usize) -> Pixels {
        let local = at.saturating_sub(self.start);
        self.rect.get().left() + self.shape.x_for_index(self.map.display(local..local).start)
    }
}

impl Editor {
    pub(super) fn syntax(&self, row: usize) -> &[crabwise_core::Span] {
        self.syntax.get(row).map_or(&[], Vec::as_slice)
    }
    pub(super) fn clear_geometry(&self) {
        self.visible.borrow_mut().clear();
    }
    pub(super) fn refresh(&mut self, m: &Review) {
        self.text.clear();
        self.starts.clear();
        self.max_columns = 0;
        self.tagged_columns = 0;
        self.spans.clear();
        self.virtual_rows.clear();
        self.visible.borrow_mut().clear();
        self.marked = None;
        let sep = m.ending().as_str();
        let last_text = m.blocks().iter().rposition(|b| !b.text().is_empty());
        for (index, b) in m.blocks().iter().enumerate() {
            if b.output_rows() == 0 {
                self.spans.push(self.text.len()..self.text.len());
                continue;
            }
            let start = self.text.len();
            let body = &b.text()[usize::from(b.joined_lf())..];
            self.max_columns = self.max_columns.max(b.columns());
            if b.choice() != Choice::Automatic || m.automatic_origin(index).is_some() {
                let first = body.split(['\r', '\n']).next().unwrap_or_default();
                self.tagged_columns = self.tagged_columns.max(crabwise_gui::display_width(first));
            }
            // Index within the display block. A virtual empty decision is a
            // separate line even between a bare CR and an LF.
            self.starts.push(start);
            for (i, c) in body.bytes().enumerate() {
                if i + 1 < body.len()
                    && (c == b'\n' || (c == b'\r' && body.as_bytes()[i + 1] != b'\n'))
                {
                    self.starts.push(start + i + 1);
                }
            }
            self.text.push_str(body);
            self.spans.push(start..self.text.len());
            if b.output_start() + b.output_rows() < m.output_rows() && !body.ends_with(['\r', '\n'])
            {
                let spacer = if body.is_empty() && sep == "\n" && self.text.ends_with('\r') {
                    "\r\n"
                } else {
                    sep
                };
                let at = self.text.len();
                self.text.push_str(spacer);
                if body.is_empty() || last_text == Some(index) {
                    self.virtual_rows.push(at..self.text.len());
                }
            }
        }
        debug_assert_eq!(m.output_rows(), self.starts.len());
        if self.starts.last() != Some(&self.text.len()) && self.text.ends_with(['\r', '\n']) {
            self.starts.push(self.text.len());
        }
        self.head = self.text.floor_char_boundary(self.head);
        self.anchor = self.text.floor_char_boundary(self.anchor);
    }
    pub(super) fn rows(&self) -> usize {
        self.starts.len()
    }
    pub(super) fn jump(&mut self, block: usize) {
        self.move_to(self.spans[block].start, false);
    }
    pub(super) fn release(&mut self) {
        self.drag = false;
    }
    pub(super) fn reset_selection(&mut self) {
        self.anchor = self.head;
        self.drag = false;
        self.marked = None;
    }
    pub(super) fn move_to(&mut self, at: usize, shift: bool) {
        self.head = self.text.floor_char_boundary(at);
        if !shift {
            self.anchor = self.head;
        }
        self.marked = None;
    }
    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
    fn selected_text(&self) -> String {
        let mut range = self.selection();
        let mut text = String::new();
        for gap in &self.virtual_rows {
            if gap.start >= range.end {
                break;
            }
            if gap.end <= range.start {
                continue;
            }
            if gap.start > range.start {
                text.push_str(&self.text[range.start..gap.start]);
            }
            range.start = gap.end.min(range.end);
        }
        text.push_str(&self.text[range]);
        text
    }
    fn row_at(&self, at: usize) -> usize {
        self.starts.partition_point(|&s| s <= at).saturating_sub(1)
    }
    fn row(&self) -> usize {
        self.row_at(self.head)
    }
    pub(super) fn seek(&mut self, row: usize, byte: usize) {
        self.move_to(self.starts[row] + byte, false);
    }
    pub(super) fn body(&self, row: usize) -> &str {
        self.text[self.starts[row]..self.starts.get(row + 1).copied().unwrap_or(self.text.len())]
            .trim_end_matches(['\r', '\n'])
    }
    fn block_at(&self, at: usize, m: &Review) -> usize {
        m.output_row(self.row_at(at).min(m.output_rows() - 1)).0
    }

    fn replace(&mut self, m: &mut Review, range: Range<usize>, insert: &str) -> Result<(), String> {
        if range.is_empty() && insert.is_empty() {
            return Ok(());
        }
        let first = self.block_at(range.start, m);
        let mut last = self.block_at(range.end, m);
        let mut raw =
            m.blocks()[first].text()[..usize::from(m.blocks()[first].joined_lf())].to_string();
        raw.push_str(&self.text[self.spans[first].start..range.start]);
        raw.push_str(insert);
        let next_head = range.start + insert.len();
        // Keep a following, untouched choice independent when selecting up
        // to the start of its first line (e.g. cut an entire preceding line).
        if first != last
            && self.spans[last].start == range.end
            && (raw.is_empty() || raw.ends_with(['\n', '\r']))
        {
            last -= 1;
        } else {
            // A whole block can end in an implicit EOF join. Materialize
            // that separator only when a new line was inserted before it.
            let end = self.spans[last].end;
            if range.end < end {
                raw.push_str(&self.text[range.end..end]);
            } else if range.end == end
                && !insert.is_empty()
                && insert.ends_with(['\r', '\n'])
                && self.starts.get(self.row_at(end) + 1).is_some()
                && !m.blocks()[last].text().ends_with(['\r', '\n'])
            {
                raw.push_str(m.ending().as_str());
            }
        }
        // Backspace at a boundary must never silently discard the choices
        // in an unresolved conflict, whose row has no real output bytes.
        if (first != last || insert.is_empty())
            && m.blocks()[first..=last]
                .iter()
                .any(|b| b.choice() == Choice::Pending)
        {
            return Err("Edit the open conflict directly or choose a source first".into());
        }
        m.edit_span(first..last + 1, raw, Some((self.head, next_head)))?;
        self.refresh(m);
        self.move_to(next_head, false);
        Ok(())
    }

    fn adjacent(&self, forward: bool) -> usize {
        if forward {
            self.head
                + self.text[self.head..]
                    .graphemes(true)
                    .next()
                    .map_or(0, str::len)
        } else {
            self.head
                - self.text[..self.head]
                    .graphemes(true)
                    .next_back()
                    .map_or(0, str::len)
        }
    }
    fn hit(&self, p: Point<Pixels>) -> Option<usize> {
        self.visible
            .borrow()
            .iter()
            .find(|line| line.rect.get().contains(&p))
            .map(|line| self.text.floor_char_boundary(line.hit(p.x)))
    }
}

// Use the editor's exact line boundaries, including virtual empty decisions.
// These can differ from str::lines(), for example at a bare CR.
fn highlight(
    rules: &crabwise_core::Rules,
    text: &str,
    starts: &[usize],
    op: &Operation,
) -> Result<Vec<Vec<crabwise_core::Span>>, crabwise_core::Stop> {
    rules.highlight_lines(
        starts.iter().enumerate().map(|(row, &start)| {
            let end = starts.get(row + 1).copied().unwrap_or(text.len());
            text[start..end].trim_end_matches(['\r', '\n'])
        }),
        op,
    )
}

impl MergeView {
    pub(super) fn highlight_result(&mut self, cx: &mut Context<Self>) {
        if self.find.side == find::RESULT {
            self.find.invalidate();
        }
        self.output.invalidate();
        self.highlight_jobs.cancel();
        let ed = &mut self.editor;
        ed.syntax.clear();
        let Some(m) = &self.review else { return };
        if m.profile() == "plain" {
            return;
        }
        let op = operation();
        // Keep small edits in the same frame. Long scans are cancellable and
        // only the current revision may install its spans.
        if ed.text.len() <= 16 * 1024 {
            ed.syntax = highlight(m.rules(), &ed.text, &ed.starts, &op).unwrap_or_default();
            return;
        }
        let id = self.highlight_jobs.begin(&op);
        let rules = Arc::clone(m.rules());
        let (text, starts) = (ed.text.clone(), ed.starts.clone());
        let task = cx.background_spawn(async move { highlight(&rules, &text, &starts, &op) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |v, cx| {
                if v.highlight_jobs.accept(id)
                    && let Ok(spans) = result
                {
                    v.editor.syntax = spans;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn tagged(m: &Review, row: usize) -> bool {
        if row >= m.output_rows() {
            return false;
        }
        let index = m.output_row(row).0;
        let b = &m.blocks()[index];
        b.output_start() == row
            && (b.choice() != Choice::Automatic || m.automatic_origin(index).is_some())
    }

    pub(super) fn layout_output(&mut self, w: &Window) {
        let Some(m) = self.review.as_ref() else {
            return;
        };
        let ed = &self.editor;
        let width = result_capacity(w);
        let tag = tag_columns(w);
        let mut extent = flow::Extent::default();
        extent.include(ed.max_columns, width);
        extent.include(ed.tagged_columns, width.saturating_sub(tag).max(1));
        self.output.extent = extent;
        self.output
            .reflow(ed.rows(), [width], tag, &self.result, |row| {
                [(ed.body(row), Self::tagged(m, row))]
            });
        self.pan(true, 0);
    }

    pub(super) fn focus_result(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.editing = true;
        self.input.clear();
        self.focus.focus(w, cx);
        self.editor.jump(self.active);
        self.reveal(w, cx);
    }

    pub(super) fn reveal(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.layout_output(w);
        let Some(m) = self.review.as_ref() else {
            return;
        };
        let row = self.editor.row();
        self.linked.drive(true);
        let block = self.editor.block_at(self.editor.head, m);
        if self.active != block {
            self.active = block;
            let source = &m.blocks()[block];
            if !source.rows.is_empty() {
                self.connected.navigate(
                    &self.source,
                    &self.sources,
                    source.rows.start,
                    ScrollStrategy::Nearest,
                );
            }
        }
        if !settings::word_wrap() {
            let tag = if Self::tagged(m, row) {
                tag_columns(w)
            } else {
                0
            };
            let visible = result_capacity(w).saturating_sub(tag).max(1);
            let col = crabwise_gui::display_width(
                &self.editor.text[self.editor.starts[row]..self.editor.head],
            );
            self.result_column = self.result_column.min(col).max(col.saturating_sub(visible));
        }
        let visual = self
            .output
            .at_byte(row, self.editor.head - self.editor.starts[row]);
        self.result.scroll_to_item(visual, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn replace_text(
        &mut self,
        range: Range<usize>,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editing || self.dialog.is_some() || self.saving {
            return;
        }
        let Some(m) = self.review.as_mut() else {
            return;
        };
        if let Err(e) = self.editor.replace(m, range, text) {
            self.fail(e, cx);
            return;
        }
        self.highlight_result(cx);
        self.status = Feedback::default();
        self.reveal(w, cx);
        w.notify_text_input_changed(&self.focus);
    }

    pub(super) fn has_selected_text(&self) -> bool {
        !self.editor.selection().is_empty()
    }

    pub(super) fn editor_command(&mut self, cmd: MergeCmd, w: &mut Window, cx: &mut Context<Self>) {
        let ed = &mut self.editor;
        let sel = ed.selection();
        match cmd {
            MergeCmd::SelectAll => {
                ed.anchor = 0;
                ed.head = ed.text.len();
            }
            MergeCmd::Copy | MergeCmd::Cut if !sel.is_empty() => {
                cx.write_to_clipboard(ClipboardItem::new_string(ed.selected_text()));
                if cmd == MergeCmd::Cut {
                    self.replace_text(sel, "", w, cx);
                }
            }
            MergeCmd::Paste => {
                if let Some(text) = cx.read_from_clipboard().and_then(|v| v.text()) {
                    self.replace_text(sel, &text, w, cx);
                }
            }
            _ => return,
        }
        self.reveal(w, cx);
        w.notify_text_selection_changed(&self.focus);
    }

    pub(super) fn editor_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let ctrl = k.modifiers.control || k.modifiers.platform;
        let shift = k.modifiers.shift;
        let ed = &mut self.editor;
        if ed.marked.is_some() && !ctrl {
            return;
        }
        let sel = ed.selection();
        let row = ed.row();
        match (ctrl, k.key.as_str()) {
            (false, "enter") => {
                let newline = self.review.as_ref().unwrap().ending().as_str();
                self.replace_text(sel, newline, w, cx)
            }
            (false, "tab") => self.replace_text(sel, "\t", w, cx),
            (_, "home") => ed.move_to(if ctrl { 0 } else { ed.starts[row] }, shift),
            (_, "end") => ed.move_to(
                if ctrl {
                    ed.text.len()
                } else {
                    ed.starts[row] + ed.body(row).len()
                },
                shift,
            ),
            (_, "left" | "right") => {
                let forward = k.key == "right";
                let at = if !shift && !sel.is_empty() {
                    if forward { sel.end } else { sel.start }
                } else {
                    ed.adjacent(forward)
                };
                ed.move_to(at, shift);
            }
            (_, "up" | "down" | "pageup" | "pagedown") => {
                let n = if k.key.starts_with("page") {
                    (f32::from(self.result.0.borrow().base_handle.bounds().size.height)
                        / settings::row_height())
                    .max(1.) as usize
                } else {
                    1
                };
                let relative = ed.head - ed.starts[row];
                let visual = self.output.at_byte(row, relative);
                let from = self
                    .output
                    .range(self.output.locate(visual), 0, ed.body(row).len());
                let target = self.output.locate(if k.key.ends_with("up") {
                    visual.saturating_sub(n)
                } else {
                    (visual + n).min(self.output.count(ed.rows()) - 1)
                });
                let body = ed.body(target.line);
                let range = self.output.range(target, 0, body.len());
                let col = ed.body(row)[from.start..relative.min(from.end)]
                    .graphemes(true)
                    .count();
                let mut offset = body[range.clone()]
                    .grapheme_indices(true)
                    .nth(col)
                    .map_or(range.end, |(i, _)| range.start + i);
                // A soft boundary belongs to the following display row.
                if offset == range.end && offset != body.len() {
                    offset = body[range.clone()]
                        .grapheme_indices(true)
                        .next_back()
                        .map_or(range.start, |(i, _)| range.start + i);
                }
                ed.move_to(ed.starts[target.line] + offset, shift);
            }
            (_, "backspace" | "delete") => {
                let range = if sel.is_empty() {
                    let at = ed.adjacent(k.key == "delete");
                    ed.head.min(at)..ed.head.max(at)
                } else {
                    sel
                };
                if !range.is_empty() {
                    self.replace_text(range, "", w, cx);
                }
            }
            _ => return, // Ordinary text and IME go through EntityInputHandler.
        }
        self.reveal(w, cx);
        w.notify_text_selection_changed(&self.focus);
        cx.stop_propagation();
        w.prevent_default();
    }

    pub(super) fn result_body(
        &self,
        visual: flow::Row,
        color: u32,
        hint: Option<&str>,
        removed: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let ed = &self.editor;
        let row = visual.line;
        let start = ed.starts[row];
        let body = ed.body(row);
        let width =
            (f32::from(w.viewport_size().width) / (settings::font_size() * 0.28)).max(20.) as usize;
        let map = self.output.text(visual, 0, body, self.result_column, width);
        let preview = hint.filter(|_| !(self.editing && row == ed.row()));
        let display = preview.unwrap_or(&map.text).to_owned();
        let runs = if preview.is_some() {
            vec![TextRun {
                len: display.len(),
                font: font(if removed { "Consolas" } else { "Segoe UI" }),
                color: rgb(color).into(),
                background_color: None,
                underline: None,
                strikethrough: removed.then_some(StrikethroughStyle {
                    thickness: px(1.),
                    color: Some(rgb(color).into()),
                }),
            }]
        } else {
            grid::syntax_runs(&map, ed.syntax(row), palette().ink)
        };
        let shape = w.text_system().shape_line(
            display.into(),
            px(if preview.is_some() && !removed {
                13.
            } else {
                settings::font_size()
            }),
            &runs,
            None,
        );
        let matches = self.find.highlights(find::RESULT, row, body, &map);
        let drawn = Rc::new(DrawnLine {
            rect: Cell::default(),
            start,
            map,
            shape,
        });
        let press = drawn.clone();
        let drag = drawn.clone();
        let end = start + body.len();
        let selected = ed.selection();
        let first = start + drawn.map.original(0);
        let last = start + drawn.map.original(drawn.map.text.len());
        let highlight =
            self.editing && !selected.is_empty() && selected.start <= last && selected.end > first;
        let caret = (self.editing
            && self.dialog.is_none()
            && ed.row() == row
            && self.focus.is_focused(w)
            && ed.head >= first
            && (ed.head < last || (ed.head == last && drawn.map.end)))
            .then_some(ed.head);
        let line_end = ed.starts.get(row + 1).copied().unwrap_or(end);
        ed.visible.borrow_mut().push(drawn.clone());
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .ml(px(9.))
            .cursor_text()
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                    if v.saving || v.dialog.is_some() {
                        return;
                    }
                    let at = press.hit(e.position.x);
                    let shift = e.modifiers.shift && v.editing;
                    v.editing = true;
                    v.input.clear();
                    v.focus.focus(w, cx);
                    if e.click_count >= 2 {
                        v.editor.move_to(start, false);
                        v.editor.move_to(line_end, true);
                        v.editor.release();
                    } else {
                        v.editor.move_to(at, shift);
                        v.editor.drag = true;
                    }
                    v.reveal(w, cx);
                    w.notify_text_selection_changed(&v.focus);
                    cx.stop_propagation();
                }),
            )
            .on_mouse_move(cx.listener(move |v, e: &MouseMoveEvent, w, cx| {
                if v.editing && v.editor.drag && e.pressed_button == Some(MouseButton::Left) {
                    let at = drag.hit(e.position.x);
                    if at != v.editor.head {
                        v.editor.move_to(at, true);
                        v.reveal(w, cx);
                        w.notify_text_selection_changed(&v.focus);
                    }
                }
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        drawn.rect.set(bounds);
                        matches.paint(&drawn.shape, bounds, window);
                        if highlight {
                            let x = drawn.x(selected.start);
                            let width = (drawn.x(selected.end) - x).max(px(2.));
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(x, bounds.top()),
                                    size(width, bounds.size.height),
                                ),
                                rgb(accent().selection),
                            ));
                        }
                        let _ = drawn.shape.paint(
                            bounds.origin,
                            bounds.size.height,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                        if let Some(at) = caret {
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(drawn.x(at), bounds.top() + px(2.)),
                                    size(px(1.6), bounds.size.height - px(4.)),
                                ),
                                rgb(palette().ink),
                            ));
                        }
                    },
                )
                .size_full(),
            )
    }
    pub(super) fn result_input(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let focus = self.focus.clone();
        canvas(
            |_, _, _| (),
            move |bounds, _, w, cx| {
                w.handle_input(&focus, ElementInputHandler::new(bounds, view.clone()), cx);
            },
        )
        .absolute()
        .inset_0()
    }
}
impl EntityInputHandler for MergeView {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let r = text_input::byte_range(&self.editor.text, r);
        *actual = Some(text_input::unit_range(&self.editor.text, r.clone()));
        Some(self.editor.text[r].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: text_input::unit_range(&self.editor.text, self.editor.selection()),
            reversed: self.editor.head < self.editor.anchor,
        })
    }
    fn set_selected_text_range(&mut self, r: Range<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let r = text_input::byte_range(&self.editor.text, r);
        self.editor.anchor = r.start;
        self.editor.head = r.end;
        self.reveal(w, cx);
        w.notify_text_selection_changed(&self.focus);
        cx.notify();
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.editor.text.encode_utf16().count())
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.editor
            .marked
            .clone()
            .map(|r| text_input::unit_range(&self.editor.text, r))
    }
    fn unmark_text(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.editor.marked = None;
        w.notify_text_input_changed(&self.focus);
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = text_input::replacement_range(
            &self.editor.text,
            r,
            self.editor.marked.clone(),
            self.editor.selection(),
        );
        self.replace_text(range, s, w, cx);
        w.notify_text_input_changed(&self.focus);
        cx.notify();
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        sel: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if s.contains('\0') || self.dialog.is_some() || !self.editing || self.saving {
            return;
        }
        let range = text_input::replacement_range(
            &self.editor.text,
            r,
            self.editor.marked.clone(),
            self.editor.selection(),
        );
        let start = range.start;
        self.replace_text(range, s, w, cx);
        if self.status.is_error()
            || start + s.len() > self.editor.text.len()
            || !self.editor.text.is_char_boundary(start + s.len())
        {
            return;
        }
        self.editor.marked = (!s.is_empty()).then_some(start..start + s.len());
        if let Some(sel) = sel {
            self.editor.anchor = start + text_input::byte_offset(s, sel.start);
            self.editor.head = start + text_input::byte_offset(s, sel.end);
        }
        w.notify_text_input_changed(&self.focus);
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let r = text_input::byte_range(&self.editor.text, r);
        let lines = self.editor.visible.borrow();
        let l = lines
            .iter()
            .filter(|l| l.start + l.map.original(0) <= r.start)
            .max_by_key(|l| l.start + l.map.original(0))?;
        Some(Bounds::from_corners(
            point(l.x(r.start), l.rect.get().top()),
            point(l.x(r.end).max(l.x(r.start) + px(1.)), l.rect.get().bottom()),
        ))
    }
    fn selection_bounds_for_range(
        &mut self,
        r: Range<usize>,
        bounds: Bounds<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(r, bounds, w, cx)
            .into_iter()
            .collect()
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(
            self.editor.text[..self.editor.hit(p)?]
                .encode_utf16()
                .count(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Choice, Editor, MergeRequest, Resolution, Review, operation, text_input};
    use crabwise_core::merge::ConflictPolicy;
    use std::fs;

    fn session(input: [&str; 3]) -> (Review, Editor) {
        session_as(input, "txt", |_| {})
    }

    fn session_as(
        input: [&str; 3],
        ext: &str,
        configure: impl FnOnce(&mut MergeRequest),
    ) -> (Review, Editor) {
        let d = tempfile::tempdir().unwrap();
        let [base, left, right] =
            ["base", "left", "right"].map(|p| d.path().join(format!("{p}.{ext}")));
        let mut req = MergeRequest::files(base, left, right);
        for (path, s) in req.paths().into_iter().zip(input) {
            fs::write(path, s).unwrap();
        }
        req.policy = ConflictPolicy::Direct;
        configure(&mut req);
        let m = Review::compute(&req, &operation()).unwrap();
        let mut ed = Editor::default();
        ed.refresh(&m);
        (m, ed)
    }

    #[test]
    fn merge_uses_the_same_multiline_cpp_rules_for_sources_and_editable_result() {
        use crabwise_core::Element;
        let body = "/* open\r\ninside */\nint x = 7; // note\n";
        let (mut m, mut ed) = session_as([body; 3], "cpp", |_| {});
        assert_eq!(m.profile(), "cpp");
        assert!(m.uses_profile("auto") && m.uses_profile("cpp"));
        let scan = |m: &Review, ed: &Editor| {
            super::highlight(m.rules(), &ed.text, &ed.starts, &operation()).unwrap()
        };
        let original = scan(&m, &ed);
        for side in 0..3 {
            for (row, tokens) in original.iter().enumerate().take(3) {
                assert_eq!(m.input_spans(side, row), tokens);
            }
        }
        assert_eq!(original[1][0].element, Element::Comment);
        assert!(original[2].iter().any(|s| s.element == Element::Number));
        ed.replace(&mut m, 0..2, "//").unwrap();
        assert_ne!(scan(&m, &ed)[1][0].element, Element::Comment);
        assert_eq!(m.input_spans(0, 1)[0].element, Element::Comment);
        m.undo().unwrap();
        ed.refresh(&m);
        assert_eq!(scan(&m, &ed), original);
    }

    #[test]
    fn custom_grammar_highlights_a_decision_and_preserves_line_numbers_after_a_prompt() {
        let (mut m, mut ed) = session_as(
            [
                "start\n\"\"\"\nbase\n\"\"\"\nend",
                "start\n\"\"\"\nleft\n\"\"\"\nend",
                "start\n\"\"\"\nright\n\"\"\"\nend",
            ],
            "txt",
            |req| {
                req.diff.grammars.push(
                    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("../../examples/grammars/java-text-blocks.json"),
                );
                req.diff.profile = "java-modern".into();
            },
        );
        assert!(m.profiles().iter().any(|s| s == "java-modern"));
        assert!(!m.uses_profile("auto"));
        let before = super::highlight(m.rules(), &ed.text, &ed.starts, &operation()).unwrap();
        assert_eq!(ed.text, "start\n\"\"\"\n\n\"\"\"\nend");
        assert!(before[2].is_empty());
        assert_eq!(before[4], m.input_spans(0, 4));
        m.choose(1, Choice::Pick(Resolution::Left)).unwrap();
        ed.refresh(&m);
        let after = super::highlight(m.rules(), &ed.text, &ed.starts, &operation()).unwrap();
        assert_eq!(after[2][0].element, crabwise_core::Element::String);
        assert_eq!(after[2], m.input_spans(1, 2));
        assert_eq!(m.bytes(false, &operation()).unwrap(), ed.text.as_bytes());
    }

    #[test]
    fn inline_typing_is_immediately_visible_to_save_and_undo() {
        let (mut m, mut ed) = session(["a\nb\nc\n", "a\nL\nc\n", "a\nR\nc\n"]);
        let b = m.block_for_conflict(1).unwrap();
        ed.jump(b);
        assert_eq!(ed.head, 2);
        // Neither the prompt nor its artificial newline is copied.
        ed.move_to(ed.text.len(), true);
        assert_eq!(ed.selected_text(), "c\n");
        assert!(ed.replace(&mut m, 1..2, "").is_err());
        assert!(ed.replace(&mut m, 2..3, "").is_err());
        assert_eq!(m.unresolved(), 1);
        ed.jump(b);
        for s in ["4", "🦀", "\n", "雪"] {
            ed.replace(&mut m, ed.selection(), s).unwrap();
        }
        assert_eq!(m.unresolved(), 0);
        assert_eq!(ed.text, "a\n4🦀\n雪\nc\n");
        assert_eq!(m.bytes(false, &operation()).unwrap(), ed.text.as_bytes());
        assert_eq!(text_input::byte_offset(&ed.text, 4), 3);
        for _ in 0..4 {
            assert_eq!(m.undo(), Some(b));
        }
        assert_eq!(m.unresolved(), 1);
        assert!(!m.dirty());
        for _ in 0..4 {
            m.redo();
        }
        assert_eq!(m.bytes(false, &operation()).unwrap(), ed.text.as_bytes());
    }

    #[test]
    fn replacing_across_resolved_blocks_is_a_single_undo_step() {
        let (mut m, mut ed) = session(["a\r\nb\r\nc", "LEFT\r\nb\r\nY", "X\r\nb\r\nRIGHT"]);
        m.choose(1, Choice::Pick(Resolution::Left)).unwrap();
        m.choose(2, Choice::Pick(Resolution::Right)).unwrap();
        ed.refresh(&m);
        assert_eq!(ed.text, "LEFT\r\nb\r\nRIGHT");
        ed.replace(&mut m, 2..11, "-").unwrap();
        assert_eq!(ed.text, "LE-GHT");
        assert_eq!(m.bytes(false, &operation()).unwrap(), ed.text.as_bytes());
        assert_eq!(ed.rows(), 1);
        m.undo();
        ed.refresh(&m);
        assert_eq!(ed.text, "LEFT\r\nb\r\nRIGHT");
        assert_eq!(
            m.blocks()[m.block_for_conflict(2).unwrap()].choice(),
            Choice::Pick(Resolution::Right)
        );
        m.redo();
        assert_eq!(m.bytes(false, &operation()).unwrap(), b"LE-GHT");
    }

    #[test]
    fn trailing_line_and_native_utf16_offsets_survive_unicode_edits() {
        let (mut m, mut ed) = session([""; 3]);
        for s in ["a\r\n", "🦀", "\t", "e\u{301}"] {
            ed.replace(&mut m, ed.selection(), s).unwrap();
        }
        assert_eq!(ed.rows(), 2);
        assert_eq!(text_input::byte_range(&ed.text, 3..5), 3..7);
        let back = ed.adjacent(false);
        assert_eq!(&ed.text[back..], "e\u{301}");
        ed.replace(&mut m, back..ed.head, "").unwrap();
        assert_eq!(
            m.bytes(false, &operation()).unwrap(),
            "a\r\n🦀\t".as_bytes()
        );
        ed.replace(&mut m, 3..7, "🐾").unwrap();
        assert_eq!(
            m.bytes(false, &operation()).unwrap(),
            "a\r\n🐾\t".as_bytes()
        );
        m.undo();
        assert_eq!(
            m.bytes(false, &operation()).unwrap(),
            "a\r\n🦀\t".as_bytes()
        );
    }

    #[test]
    fn copy_and_line_indices_skip_deleted_content_with_mixed_line_endings() {
        let (mut m, mut ed) = session(["a\rb\nc\n", "a\rc\n", "a\rb\nc\n"]);
        assert_eq!(m.output_rows(), 3);
        ed.move_to(ed.text.len(), true);
        assert_eq!(ed.selected_text(), "a\rc\n");
        let p = ed.spans[m.next_auto(0, true).unwrap()].start;
        ed.replace(&mut m, p..p, "x").unwrap();
        assert_eq!(m.bytes(false, &operation()).unwrap(), ed.text.as_bytes());
    }
}
