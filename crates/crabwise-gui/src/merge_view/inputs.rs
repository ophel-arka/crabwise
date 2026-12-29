use super::*;
use crabwise_core::Document;
use crabwise_gui::{Position, Selection, TextWindow};
use std::cell::Cell;

#[derive(Default)]
pub(super) struct InputSelection {
    selected: Option<Selection>,
    dragging: bool,
}

impl InputSelection {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(super) fn release(&mut self) {
        self.dragging = false;
    }

    pub(super) fn active(&self) -> bool {
        self.selected.is_some()
    }

    pub(super) fn select_all(&mut self, m: &Review) {
        if let Some(s) = &mut self.selected {
            let doc = m.docs()[s.side];
            s.anchor = Position { row: 0, byte: 0 };
            s.head = Position {
                row: doc.line_count().saturating_sub(1),
                byte: usize::MAX,
            };
        }
        self.release();
    }

    pub(super) fn copy(&self, m: &Review) -> Option<String> {
        let s = self.selected?;
        Some(copy_document(s, m.docs()[s.side]))
    }
}

// Positions refer to source document lines, so alignment gaps contribute
// neither text nor line breaks, including when dragging backwards.
fn copy_document(s: Selection, doc: &Document) -> String {
    let start = s.anchor.min(s.head);
    let end = s.anchor.max(s.head);
    if end.row >= doc.line_count() {
        return String::new();
    }
    let first = doc.slice(start.row..start.row + 1);
    let last = doc.slice(end.row..end.row + 1);
    let raw = doc.slice(start.row..end.row + 1);
    let a = start.byte.min(first.len());
    let b = raw.len() - last.len() + end.byte.min(last.len());
    raw.get(a..b).unwrap_or_default().to_owned()
}

struct InputPaint {
    map: TextWindow,
    shaped: ShapedLine,
    origin: Cell<Pixels>,
    highlight: Option<std::ops::Range<usize>>,
    ending_selected: bool,
    matches: find::Highlights,
}

impl InputPaint {
    fn hit(&self, line: usize, x: Pixels) -> Position {
        let index = self.shaped.closest_index_for_x(x - self.origin.get());
        Position {
            row: line,
            byte: self.map.original(index),
        }
    }

    fn paint(&self, bounds: Bounds<Pixels>, w: &mut Window, cx: &mut App) {
        self.origin.set(bounds.left());
        self.matches.paint(&self.shaped, bounds, w);
        if let Some(range) = &self.highlight {
            let start = self.shaped.x_for_index(range.start);
            let end = self.shaped.x_for_index(range.end)
                + if self.ending_selected { px(8.) } else { px(0.) };
            if end > start {
                w.paint_quad(fill(
                    Bounds::new(
                        bounds.origin + point(start, px(1.)),
                        size(end - start, bounds.size.height - px(2.)),
                    ),
                    rgb(accent().selection),
                ));
            }
        }
        let _ = self.shaped.paint(
            bounds.origin,
            bounds.size.height,
            TextAlign::Left,
            None,
            w,
            cx,
        );
    }
}

impl MergeView {
    pub(super) fn input_text(
        &self,
        side: usize,
        line: usize,
        visual: flow::Row,
        color: u32,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let width = (source_widths(w)[ORDER[side]] / (settings::font_size() * 0.56)) as usize;
        let m = self.review.as_ref().unwrap();
        let doc = m.docs()[side];
        let len = doc.slice(line..line + 1).len();
        let text = doc.line_text(line);
        let row = visual.line;
        let map = self
            .sources
            .text(visual, side, text, self.column, width * 2 + 10);
        let range = self
            .input
            .selected
            .filter(|s| s.side == side)
            .and_then(|s| s.range(line, len));
        let ending_selected = range.as_ref().is_some_and(|r| r.end > text.len())
            && map.end
            && (visual.part == 0 || !map.text.is_empty());
        let highlight = range.map(|r| map.display(r));
        let runs = grid::syntax_runs(&map, m.input_spans(side, line), color);
        let shaped = w.text_system().shape_line(
            map.text.clone().into(),
            px(settings::font_size()),
            &runs,
            None,
        );
        let paint = Rc::new(InputPaint {
            matches: self.find.highlights(side, row, text, &map),
            map,
            shaped,
            origin: Cell::new(px(0.)),
            highlight,
            ending_selected,
        });
        let start = paint.clone();
        let drag = paint.clone();
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .ml(px(9.))
            .overflow_hidden()
            .cursor_text()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                    v.pane = side;
                    v.select_input(row, w, cx);
                    let hit = start.hit(line, e.position.x);
                    let anchor = v
                        .input
                        .selected
                        .filter(|s| s.side == side && e.modifiers.shift)
                        .map_or(hit, |s| s.anchor);
                    if e.click_count >= 2 {
                        v.input.selected = Some(Selection {
                            side,
                            anchor: Position { row: line, byte: 0 },
                            head: Position {
                                row: line,
                                byte: len,
                            },
                        });
                        v.input.release();
                    } else {
                        v.input.selected = Some(Selection {
                            side,
                            anchor,
                            head: hit,
                        });
                        v.input.dragging = true;
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |v, e: &MouseMoveEvent, _, cx| {
                if v.input.dragging
                    && e.pressed_button == Some(MouseButton::Left)
                    && let Some(s) = &mut v.input.selected
                    && s.side == side
                {
                    let hit = drag.hit(line, e.position.x);
                    if s.head != hit {
                        s.head = hit;
                        cx.notify();
                    }
                }
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, cx| paint.paint(bounds, w, cx),
                )
                .size_full(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Document, Position, Selection, copy_document};

    #[test]
    fn copy_input_preserves_tabs_graphemes_and_mixed_endings() {
        let doc = Document::from_utf8("x\te\u{301}\r\n\rsecond\nlast".as_bytes().to_vec()).unwrap();
        let s = Selection {
            side: 0,
            anchor: Position { row: 3, byte: 2 },
            head: Position { row: 0, byte: 1 },
        };
        assert_eq!(copy_document(s, &doc), "\te\u{301}\r\n\rsecond\nla");
    }

    #[test]
    fn copy_all_preserves_last_terminator_and_empty_document() {
        let s = Selection {
            side: 0,
            anchor: Position { row: 0, byte: 0 },
            head: Position {
                row: 1,
                byte: usize::MAX,
            },
        };
        let doc = Document::from_utf8(b"one\r\ntwo\n".to_vec()).unwrap();
        assert_eq!(copy_document(s, &doc), "one\r\ntwo\n");
        let empty = Document::from_utf8(vec![]).unwrap();
        assert_eq!(copy_document(s, &empty), "");
    }
}
