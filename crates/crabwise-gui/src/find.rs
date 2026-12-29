//! Literal single-pane search. Coordinates stay in the document/alignment's
//! UTF-8 bytes, independent of wrapping, tabs and the visual projection.
use super::*;
use crate::{
    controls::tooltip,
    icons::{Icon, icon},
};
use crabwise_gui::{TextWindow, display_width};
use field::Field;
use regex::{Regex, RegexBuilder};
use std::ops::Range;

pub const HEIGHT: f32 = 40.;
pub const RESULT: usize = 3;

#[derive(Debug, PartialEq, Eq)]
pub struct Hit {
    pub row: usize,
    pub bytes: Range<usize>,
}

struct Checkpoint {
    row: usize,
    byte: usize,
    ordinal: usize,
}

/// Store the first match on each matching line and sparse checkpoints on
/// very long lines. A query like " " must not allocate a range per space.
#[derive(Default)]
struct Matches {
    pattern: Option<Regex>,
    starts: Vec<Checkpoint>,
    count: usize,
}

impl Matches {
    fn scan<'a>(query: &str, exact: bool, rows: usize, line: impl Fn(usize) -> &'a str) -> Self {
        let mut index = Self::default();
        if query.is_empty() {
            return index;
        }
        let Ok(pattern) = RegexBuilder::new(&regex::escape(query))
            .case_insensitive(!exact)
            .build()
        else {
            return index;
        };
        for row in 0..rows {
            for (i, m) in pattern.find_iter(line(row)).enumerate() {
                if i.is_multiple_of(128) {
                    index.starts.push(Checkpoint {
                        row,
                        byte: m.start(),
                        ordinal: index.count,
                    });
                }
                index.count += 1;
            }
        }
        index.pattern = Some(pattern);
        index
    }

    fn hit<'a>(&self, index: usize, line: impl Fn(usize) -> &'a str) -> Option<Hit> {
        let i = self
            .starts
            .partition_point(|s| s.ordinal <= index)
            .checked_sub(1)?;
        let mark = &self.starts[i];
        let m = self
            .pattern
            .as_ref()?
            .find_iter(&line(mark.row)[mark.byte..])
            .nth(index - mark.ordinal)?;
        Some(Hit {
            row: mark.row,
            bytes: mark.byte + m.start()..mark.byte + m.end(),
        })
    }

    fn visible(&self, row: usize, text: &str, map: &TextWindow, current: usize) -> Highlights {
        let mut result = Highlights::default();
        let Some(pattern) = self.pattern.as_ref() else {
            return result;
        };
        let first = map.original(0);
        let last = map.original(map.text.len());
        let next = self
            .starts
            .partition_point(|s| (s.row, s.byte) <= (row, first));
        let i = if next > 0 && self.starts[next - 1].row == row {
            next - 1
        } else {
            next
        };
        let Some(mark) = self.starts.get(i).filter(|s| s.row == row && s.byte < last) else {
            return result;
        };
        for (n, m) in pattern.find_iter(&text[mark.byte..]).enumerate() {
            if mark.byte + m.start() >= last {
                break;
            }
            if mark.byte + m.end() <= first {
                continue;
            }
            let range = map.display(mark.byte + m.start()..mark.byte + m.end());
            if !range.is_empty() {
                result.0.push((range, mark.ordinal + n == current));
            }
        }
        result
    }
}

#[derive(Default)]
pub struct Highlights(Vec<(Range<usize>, bool)>);
impl Highlights {
    pub fn paint(&self, shape: &ShapedLine, bounds: Bounds<Pixels>, w: &mut Window) {
        for (range, active) in &self.0 {
            let start = shape.x_for_index(range.start);
            let width = shape.x_for_index(range.end) - start;
            let color = match (*active, settings::CURRENT.get().dark) {
                (true, true) => 0x875016,
                (false, true) => 0x514523,
                (true, false) => 0xffbe55,
                (false, false) => 0xffec9e,
            };
            let rect = Bounds::new(
                bounds.origin + point(start, px(1.)),
                size(width, bounds.size.height - px(2.)),
            );
            w.paint_quad(fill(rect, rgb(color)));
            if *active {
                w.paint_quad(fill(
                    Bounds::new(
                        point(rect.left(), rect.bottom() - px(2.)),
                        size(width, px(2.)),
                    ),
                    rgb(palette().warn),
                ));
            }
        }
    }
}

pub struct Search {
    field: Entity<Field>,
    owner: FocusHandle,
    pub open: bool,
    pub side: usize,
    exact: bool,
    query: String,
    matches: Matches,
    current: usize,
    dirty: bool,
    reveal: bool,
}

#[derive(Clone, Copy)]
enum Action {
    Pane(usize),
    Case,
    Step(bool),
    Close,
}

impl Search {
    pub fn new<T: 'static>(owner: &FocusHandle, cx: &mut Context<T>) -> Self {
        let field = cx.new(Field::new);
        cx.observe(&field, |_, _, cx| cx.notify()).detach();
        Self {
            field,
            owner: owner.clone(),
            open: false,
            side: 0,
            exact: false,
            query: String::new(),
            matches: Matches::default(),
            current: 0,
            dirty: true,
            reveal: false,
        }
    }
    pub fn invalidate(&mut self) {
        self.dirty = true;
        self.reveal = false;
    }

    pub fn focused(&self, w: &Window, cx: &App) -> bool {
        self.open && self.field.read(cx).focus.is_focused(w)
    }

    fn act(&mut self, a: Action, w: &mut Window, cx: &mut App) {
        match a {
            Action::Close => {
                self.open = false;
                self.matches = Matches::default();
                self.dirty = true;
                self.owner.focus(w, cx);
                return;
            }
            Action::Case => {
                self.exact = !self.exact;
                self.dirty = true;
            }
            Action::Pane(side) => {
                if self.side != side {
                    self.dirty = true;
                    self.side = side;
                }
            }
            Action::Step(forward) => {
                let count = self.matches.count;
                if count > 0 {
                    self.current = if forward {
                        (self.current + 1) % count
                    } else {
                        (self.current + count - 1) % count
                    };
                }
            }
        }
        self.reveal = true;
        self.field.read(cx).focus.clone().focus(w, cx);
    }

    pub fn show(&mut self, side: usize, w: &mut Window, cx: &mut App) {
        let focused = self.focused(w, cx);
        self.open = true;
        if !focused {
            self.act(Action::Pane(side), w, cx);
        }
        self.field.update(cx, |field, cx| field.select_all(w, cx));
    }

    pub fn key<T: 'static>(
        &mut self,
        e: &KeyDownEvent,
        side: usize,
        w: &mut Window,
        cx: &mut Context<T>,
    ) -> bool {
        let k = &e.keystroke;
        let focused = self.focused(w, cx);
        let ctrl = k.modifiers.control || k.modifiers.platform;
        match k.key.as_str() {
            "f" if ctrl => self.show(side, w, cx),
            "escape" if self.open => self.act(Action::Close, w, cx),
            "f3" if self.open => self.act(Action::Step(!k.modifiers.shift), w, cx),
            "enter" if focused => self.act(Action::Step(!k.modifiers.shift), w, cx),
            _ => return focused,
        }
        cx.notify();
        cx.stop_propagation();
        w.prevent_default();
        true
    }

    /// Re-index only after edits, query or pane changes. Invalidation by an
    /// edit must not pull the viewport away from the user's current position.
    pub fn refresh<'a>(
        &mut self,
        rows: usize,
        line: impl Fn(usize) -> &'a str,
        cx: &App,
    ) -> Option<Hit> {
        if !self.open {
            return None;
        }
        let query = &self.field.read(cx).text;
        if self.query != *query {
            self.query.clone_from(query);
            self.reveal = true;
            self.dirty = true;
        }
        if self.dirty {
            self.matches = Matches::scan(&self.query, self.exact, rows, &line);
            self.current = if self.reveal {
                0
            } else {
                self.current.min(self.matches.count.saturating_sub(1))
            };
            self.dirty = false;
        }
        if !std::mem::take(&mut self.reveal) {
            return None;
        }
        self.matches.hit(self.current, line)
    }

    pub fn highlights(&self, side: usize, row: usize, text: &str, map: &TextWindow) -> Highlights {
        if !self.open || self.dirty || side != self.side {
            return Highlights::default();
        }
        self.matches.visible(row, text, map, self.current)
    }

    pub fn bar<T: 'static>(
        &self,
        panes: &[(usize, &'static str)],
        filtered: bool,
        get: fn(&mut T) -> &mut Self,
        cx: &mut Context<T>,
    ) -> Div {
        let button =
            |id: usize, action: Action, active: bool, tip: &'static str, content: AnyElement| {
                div()
                    .id(("find-button", id))
                    .h(px(26.))
                    .px(px(7.))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .items_center()
                    .rounded(px(5.))
                    .text_color(rgb(if active {
                        accent().color
                    } else {
                        palette().ink
                    }))
                    .when(active, |d| {
                        d.bg(rgb(accent().tint)).font_weight(FontWeight::SEMIBOLD)
                    })
                    .hover(|d| d.bg(rgb(palette().track)))
                    .cursor_pointer()
                    .tooltip(tooltip(tip))
                    .child(content)
                    .on_click(cx.listener(move |v, _, w, cx| {
                        get(v).act(action, w, cx);
                        cx.notify();
                    }))
            };
        let count = self.matches.count;
        let n = if count == 0 { 0 } else { self.current + 1 };
        let bad = count == 0 && !self.query.is_empty();
        let owner = self.owner.clone();
        let focus = self.field.read(cx).focus.clone();
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(HEIGHT))
            .px(px(10.))
            .gap(px(4.))
            .bg(rgb(palette().panel))
            .border_b_1()
            .border_color(rgb(palette().border))
            .on_mouse_down_out(cx.listener(move |_, e: &MouseDownEvent, w, cx| {
                if e.button == MouseButton::Left && focus.is_focused(w) {
                    owner.focus(w, cx);
                    cx.notify();
                }
            }))
            .child(
                div()
                    .pr(px(4.))
                    .text_color(rgb(palette().muted))
                    .child(if filtered {
                        tr("controls-find-in-visible-lines")
                    } else {
                        tr("controls-find")
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .max_w(px(460.))
                    .h(px(28.))
                    .child(self.field.clone()),
            )
            .child(
                div()
                    .px(px(6.))
                    .text_color(rgb(if bad { palette().warn } else { palette().muted }))
                    .child(format!("{n} / {count}")),
            )
            .child(button(
                4,
                Action::Case,
                self.exact,
                tr("controls-match-case"),
                div().child("Aa").into_any_element(),
            ))
            .child(button(
                5,
                Action::Step(false),
                false,
                tr("controls-previous-match-shift-plus-enter"),
                icon(Icon::Up, palette().ink, 16.).into_any_element(),
            ))
            .child(button(
                6,
                Action::Step(true),
                false,
                tr("controls-next-match-enter"),
                icon(Icon::Down, palette().ink, 16.).into_any_element(),
            ))
            .children(panes.iter().map(|&(i, title)| {
                button(
                    i,
                    Action::Pane(i),
                    self.side == i,
                    title,
                    div().child(title).into_any_element(),
                )
            }))
            .child(button(
                7,
                Action::Close,
                false,
                tr("merge-close"),
                icon(Icon::Close, palette().muted, 15.).into_any_element(),
            ))
    }
}

pub fn reveal_column(
    column: &mut usize,
    text: &str,
    hit: &Hit,
    visible: usize,
    extent: flow::Extent,
) {
    if !extent.needed() {
        return;
    }
    let start = display_width(&text[..hit.bytes.start]);
    let end = display_width(&text[..hit.bytes.end]);
    if start < *column || end > *column + visible {
        *column = start
            .saturating_sub(visible.saturating_sub(end - start) / 2)
            .min(extent.max);
    }
}

#[cfg(test)]
impl Search {
    pub fn status(&self) -> (&str, usize, usize) {
        (&self.query, self.current, self.matches.count)
    }
}

#[cfg(test)]
mod tests {
    use super::{Hit, Matches, TextWindow};
    #[test]
    fn search_is_literal_unicode_aware_and_case_optional() {
        let lines = ["sauté [a].", "", "SAUtÉ [a]. sauté [a]."];
        let line = |row: usize| lines[row];
        let index = Matches::scan("sauté [a].", false, lines.len(), line);
        assert_eq!(index.count, 3);
        assert_eq!(
            index.hit(1, line),
            Some(Hit {
                row: 2,
                bytes: 0..11
            })
        );
        assert_eq!(
            index.hit(2, line),
            Some(Hit {
                row: 2,
                bytes: 12..23
            })
        );
        assert!(index.hit(3, line).is_none());
        assert_eq!(Matches::scan("sauté", true, 3, line).count, 2);
        assert_eq!(Matches::scan("", false, 3, line).count, 0);
    }
    #[test]
    fn highlights_span_wrapped_fragments_and_sparse_checkpoints() {
        let text = "猫ab".repeat(1000);
        let line = |_| text.as_str();
        let index = Matches::scan("ab", true, 1, line);
        let hit = index.hit(891, line).unwrap();
        assert_eq!(hit.bytes, 4458..4460);
        let a = TextWindow::fragment(&text, 4455..4459);
        let b = TextWindow::fragment(&text, 4459..4465);
        assert_eq!(index.visible(0, &text, &a, 891).0, vec![(3..4, true)]);
        assert_eq!(
            index.visible(0, &text, &b, 891).0,
            vec![(0..1, true), (4..6, false)]
        );
        assert!(index.visible(1, &text, &a, 891).0.is_empty());
        assert_eq!(index.starts.len(), 8);
    }
}
