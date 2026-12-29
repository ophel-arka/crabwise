//! Native single-line input shared by search and file paths. Its IME and
//! selection stay independent of the merge result.
use super::*;
use std::{cell::Cell, ops::Range};
use unicode_segmentation::UnicodeSegmentation;

pub(super) struct Field {
    pub focus: FocusHandle,
    pub text: String,
    anchor: usize,
    head: usize,
    marked: Option<Range<usize>>,
    shape: Option<ShapedLine>,
    origin: Rc<Cell<Point<Pixels>>>,
}

impl Field {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            text: String::new(),
            anchor: 0,
            head: 0,
            marked: None,
            shape: None,
            origin: Rc::default(),
        }
    }

    pub fn select_all(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(w, cx);
        self.anchor = 0;
        self.head = self.text.len();
        self.marked = None;
        w.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    fn replace(&mut self, r: Range<usize>, text: &str, w: &mut Window, cx: &mut Context<Self>) {
        let s = text.split(['\r', '\n', '\0']).next().unwrap_or_default();
        self.text.replace_range(r.clone(), s);
        self.head = r.start + s.len();
        self.anchor = self.head;
        self.marked = None;
        w.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = &e.keystroke;
        if self.marked.is_some() {
            return;
        }
        let shift = key.modifiers.shift;
        let mut r = self.selection();
        let before = || {
            self.text[..self.head]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        };
        let after = || {
            self.text[self.head..]
                .graphemes(true)
                .next()
                .map_or(self.head, |g| self.head + g.len())
        };
        match (
            key.modifiers.control || key.modifiers.platform,
            key.key.as_str(),
        ) {
            (true, "a") => self.select_all(w, cx),
            (true, "c" | "x") => {
                if !r.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        self.text[r.clone()].to_owned(),
                    ));
                    if key.key == "x" {
                        self.replace(r, "", w, cx);
                    }
                }
            }
            (true, "v") => {
                if let Some(text) = cx.read_from_clipboard().and_then(|v| v.text()) {
                    self.replace(r, &text, w, cx);
                }
            }
            (_, "backspace" | "delete") => {
                if r.is_empty() {
                    if key.key == "backspace" {
                        r.start = before()
                    } else {
                        r.end = after()
                    }
                }
                self.replace(r, "", w, cx);
            }
            (_, k @ ("left" | "right" | "home" | "end")) => {
                self.head = match k {
                    "home" => 0,
                    "end" => self.text.len(),
                    "left" if !shift && !r.is_empty() => r.start,
                    "right" if !shift && !r.is_empty() => r.end,
                    "left" => before(),
                    _ => after(),
                };
                if !shift {
                    self.anchor = self.head;
                }
            }
            _ => return,
        }
        w.notify_text_selection_changed(&self.focus);
        cx.notify();
        cx.stop_propagation();
        w.prevent_default();
    }

    fn hit(&self, p: Point<Pixels>) -> usize {
        let byte = self
            .shape
            .as_ref()
            .map_or(0, |s| s.closest_index_for_x(p.x - self.origin.get().x));
        self.text.floor_char_boundary(byte.min(self.text.len()))
    }
}

impl Render for Field {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(w);
        let focus = self.focus.clone();
        let entity = cx.entity();
        let run = TextRun {
            len: self.text.len(),
            font: font("Segoe UI"),
            color: rgb(palette().ink).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shape = w
            .text_system()
            .shape_line(self.text.clone().into(), px(14.), &[run], None);
        self.shape = Some(shape.clone());
        let range = self.selection();
        let head = self.head;
        let origin = self.origin.clone();
        div()
            .track_focus(&self.focus)
            .size_full()
            .px(px(7.))
            .bg(rgb(palette().paper))
            .border_1()
            .border_color(rgb(if focused {
                accent().color
            } else {
                palette().border
            }))
            .rounded(px(5.))
            .cursor_text()
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|f, e: &MouseDownEvent, w, cx| {
                    f.focus.focus(w, cx);
                    if e.click_count >= 2 {
                        f.select_all(w, cx)
                    } else {
                        f.head = f.hit(e.position);
                        if !e.modifiers.shift {
                            f.anchor = f.head;
                        }
                        w.notify_text_selection_changed(&f.focus);
                        cx.notify();
                    }
                    cx.stop_propagation();
                }),
            )
            .on_mouse_move(cx.listener(|f, e: &MouseMoveEvent, w, cx| {
                if e.pressed_button == Some(MouseButton::Left) && f.focus.is_focused(w) {
                    f.head = f.hit(e.position);
                    w.notify_text_selection_changed(&f.focus);
                    cx.notify();
                }
            }))
            .child(
                div().size_full().overflow_hidden().child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, w, cx| {
                            w.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                            let caret = shape.x_for_index(head);
                            let x =
                                bounds.left() - (caret - bounds.size.width + px(2.)).max(px(0.));
                            let at = point(x, bounds.top());
                            origin.set(at);
                            let strip = |x: Pixels, width| {
                                Bounds::new(
                                    point(x, bounds.top() + px(3.)),
                                    size(width, bounds.size.height - px(6.)),
                                )
                            };
                            if focused && !range.is_empty() {
                                let a = shape.x_for_index(range.start);
                                w.paint_quad(fill(
                                    strip(x + a, shape.x_for_index(range.end) - a),
                                    rgb(accent().selection),
                                ));
                            }
                            let _ =
                                shape.paint(at, bounds.size.height, TextAlign::Left, None, w, cx);
                            if focused && range.is_empty() {
                                w.paint_quad(fill(strip(x + caret, px(1.5)), rgb(palette().ink)));
                            }
                        },
                    )
                    .size_full(),
                ),
            )
    }
}

impl EntityInputHandler for Field {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let r = text_input::byte_range(&self.text, r);
        *actual = Some(text_input::unit_range(&self.text, r.clone()));
        Some(self.text[r].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: text_input::unit_range(&self.text, self.selection()),
            reversed: self.head < self.anchor,
        })
    }
    fn set_selected_text_range(&mut self, r: Range<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let r = text_input::byte_range(&self.text, r);
        self.anchor = r.start;
        self.head = r.end;
        w.notify_text_selection_changed(&self.focus);
        cx.notify();
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.text.encode_utf16().count())
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked
            .clone()
            .map(|r| text_input::unit_range(&self.text, r))
    }
    fn unmark_text(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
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
        let r = text_input::replacement_range(&self.text, r, self.marked.clone(), self.selection());
        self.replace(r, s, w, cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        sel: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = text_input::replacement_range(&self.text, r, self.marked.clone(), self.selection());
        let start = r.start;
        self.replace(r, s, w, cx);
        let end = self.head;
        self.marked = (start < end).then_some(start..end);
        if let Some(sel) = sel {
            let s = &self.text[start..end];
            self.anchor = start + text_input::byte_offset(s, sel.start);
            self.head = start + text_input::byte_offset(s, sel.end);
        }
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let r = text_input::byte_range(&self.text, r);
        let s = self.shape.as_ref()?;
        let x = s.x_for_index(r.start);
        Some(Bounds::new(
            self.origin.get() + point(x, px(0.)),
            size((s.x_for_index(r.end) - x).max(px(1.)), bounds.size.height),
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
        Some(self.text[..self.hit(p)].encode_utf16().count())
    }
}
