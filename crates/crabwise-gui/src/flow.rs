//! Visual continuations for fixed-height virtual lists. Only lines that wrap
//! allocate an index. Document, alignment and editor coordinates stay logical.
use super::*;
use crabwise_gui::{TextWindow, wrap_breaks};
use std::ops::Range;
use std::time::{Duration, Instant};

pub fn advance(w: &Window) -> f32 {
    let fonts = w.text_system();
    let font = fonts.resolve_font(&grid::mono());
    fonts
        .em_advance(font, px(settings::font_size()))
        .map(f32::from)
        .unwrap_or(settings::font_size() * 0.6)
        .max(1.)
}

pub fn capacity(pixels: f32, advance: f32) -> usize {
    ((pixels - 3.) / advance).floor().max(1.) as usize
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Extent {
    pub max: usize,
    visible: usize,
}

impl Extent {
    /// The pane with the largest overflow sets the shared scroll range.
    pub fn include(&mut self, columns: usize, visible: usize) {
        let max = columns.saturating_sub(visible);
        if max > self.max {
            *self = Self { max, visible };
        }
    }

    pub fn needed(self) -> bool {
        self.max > 0 && !settings::word_wrap()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AutoScroll, Axis, Duration, Extent, Flow, Row, ScrollStrategy, Thumb,
        UniformListScrollHandle, mark_bounds, point, px, scroll_speed, settings, wrap_breaks,
    };
    use crabwise_gui::{TextWindow, display_width};

    #[test]
    fn word_boundaries_tabs_and_unicode_are_lossless() {
        assert_eq!(wrap_breaks("one two three", 8, 8), [8]);
        assert_eq!(wrap_breaks("unbroken", 2, 3), [2, 5]);
        for line in [
            "",
            "sauté 👩‍💻\t雪 🦀 end",
            "e\u{301}e\u{301}e\u{301}e\u{301}",
            "   abc\tdef",
            "a\t\tb\n".trim_end(),
        ] {
            let breaks = wrap_breaks(line, 5, 5);
            let mut start = 0;
            let mut recovered = String::new();
            for end in breaks.into_iter().chain([line.len()]) {
                let part = TextWindow::fragment(line, start..end);
                assert!(display_width(&part.text) <= 5);
                assert_eq!(part.original(0), start);
                assert_eq!(part.original(part.text.len()), end);
                assert_eq!(part.end, end == line.len());
                assert_eq!(part.display(0..line.len()), 0..part.text.len());
                recovered.push_str(&line[start..end]);
                start = end;
            }
            assert_eq!(recovered, line);
        }
    }

    #[test]
    fn aligned_wrapping_uses_the_tallest_cell_and_remaps_scroll_targets() {
        settings::toggle_wrap();
        let scroll = UniformListScrollHandle::new();
        scroll.scroll_to_item(3, ScrollStrategy::Center);
        let mut flow = Flow::default();
        flow.extent.include(10, 4);
        let text = |line| match line {
            1 => [("0123456789", false), ("abcd", false)],
            3 => [("abc", false), ("123456", true)],
            _ => [("", false); 2],
        };
        flow.reflow(5, [4, 5], 3, &scroll, text);
        assert_eq!(flow.count(5), 8);
        assert_eq!(flow.first(2), 4);
        assert_eq!(flow.first(3), 5);
        assert_eq!(flow.at_byte(1, 4), 2);
        let at = flow.locate(3);
        assert_eq!(at, Row { line: 1, part: 2 });
        assert_eq!(flow.range(at, 0, 10), 8..10);
        assert_eq!(flow.range(at, 1, 4), 4..4);
        assert_eq!(flow.range(flow.locate(6), 1, 6), 2..6);
        for i in 0..flow.count(5) {
            let row = flow.locate(i);
            assert_eq!(flow.first(row.line) + row.part, i);
        }
        let target = || {
            scroll
                .0
                .borrow()
                .deferred_scroll_to_item
                .as_ref()
                .unwrap()
                .item_index
        };
        assert_eq!(target(), 5);
        flow.reflow(5, [4, 5], 3, &scroll, |_| panic!("unexpected rescan"));
        flow.reflow(5, [2, 4], 3, &scroll, text);
        assert_eq!(target(), 7);
        settings::toggle_wrap();
        flow.reflow(5, [2, 4], 3, &scroll, text);
        assert_eq!(flow.count(5), 5);
        assert_eq!(target(), 3);
    }

    #[test]
    fn one_very_long_line_can_reach_its_tail_and_keep_byte_offsets() {
        settings::toggle_wrap();
        let text = "0123456789".repeat(25_000) + "xyz";
        let mut flow = Flow::default();
        flow.extent.include(text.len(), 100);
        flow.reflow(1, [100], 0, &UniformListScrollHandle::new(), |_| {
            [(&text, false)]
        });
        let last = flow.locate(flow.count(1) - 1);
        assert_eq!(last.part, 2500);
        let end = flow.text(last, 0, &text, 0, 100);
        assert_eq!(end.text, "xyz");
        assert_eq!(end.original(3), text.len());
        settings::toggle_wrap();
        let tail = TextWindow::new(&text, flow.extent.max, 100);
        assert!(tail.end && tail.text.ends_with("xyz"));
    }

    #[test]
    fn scrollbar_tracks_overflow_in_each_pane_and_preserves_grab_point() {
        let mut extent = Extent::default();
        extent.include(75, 120);
        extent.include(20, 20);
        assert!(!extent.needed());
        extent.include(55, 20);
        extent.include(110, 100);
        assert_eq!(extent.max, 35);
        let list = UniformListScrollHandle::new();
        let thumb = Thumb::new(550., 20. / 55., 0., 24.);
        let drag = thumb.grab(px(25.), px(45.), Axis::Horizontal(extent.max), false);
        let mut column = 0;
        for (x, expected) in [(-5., 0), (145., 10), (900., 35)] {
            drag.apply(point(px(x), px(120.)), &mut column, &list);
            assert_eq!(column, expected);
        }
    }

    #[test]
    fn vertical_drag_keeps_grip_and_scrolls_by_pixels_without_selecting_rows() {
        let list = UniformListScrollHandle::new();
        let base = list.0.borrow().base_handle.clone();
        list.scroll_to_item(25, ScrollStrategy::Center);
        base.set_offset(point(px(-8.), px(-240.)));
        let thumb = Thumb::new(400., 0.5, 0.6, 14.);
        let drag = thumb.grab(px(100.), px(235.), Axis::Vertical(400.), false);
        let mut column = 9;
        for (y, expected) in [
            (235., 240.),
            (236., 242.),
            (236.25, 242.5),
            (-5., 0.),
            (980., 400.),
        ] {
            drag.apply(point(px(-400.), px(y)), &mut column, &list);
            assert!((f32::from(base.offset().y) + expected).abs() < 0.001);
            assert_eq!(base.offset().x, px(-8.));
            assert_eq!(column, 9);
        }
        assert!(list.0.borrow().deferred_scroll_to_item.is_none());
    }

    #[test]
    fn marks_follow_visual_range_with_minimum_at_both_ends() {
        assert_eq!(mark_bounds(50..150, 200, 400.), (100., 200.));
        assert_eq!(mark_bounds(0..1, 200, 400.), (0., 3.));
        assert_eq!(mark_bounds(200..200, 200, 400.), (397., 3.));
        assert_eq!(mark_bounds(0..0, 0, 2.), (0., 2.));
    }

    #[test]
    fn middle_scroll_has_a_dead_zone_and_a_speed_limit() {
        assert_eq!(scroll_speed(8.), 0.);
        assert!(scroll_speed(24.) > 0.);
        assert_eq!(-scroll_speed(24.), scroll_speed(-24.));
        assert!(scroll_speed(240.) > scroll_speed(24.));
        assert_eq!(scroll_speed(5000.), 3600.);
    }

    #[test]
    fn quick_middle_click_latches_even_if_the_pointer_has_already_moved() {
        let origin = point(px(200.), px(100.));
        let far = point(px(300.), px(10.));
        let mut scroll = AutoScroll::new(origin, false);
        assert!(!scroll.stop_on_release(far, Duration::from_millis(60)));
        assert!(!scroll.stop_on_release(origin, Duration::from_millis(400)));
        assert!(scroll.stop_on_release(far, Duration::from_millis(400)));
        scroll.moved = true;
        assert!(!scroll.stop_on_release(origin, Duration::from_millis(60)));
        assert!(scroll.stop_on_release(origin, Duration::from_millis(400)));
    }

    #[test]
    fn track_click_centers_the_thumb_and_respects_minimum_thumb_size() {
        let list = UniformListScrollHandle::new();
        let thumb = Thumb::new(400., 0.001, 0., 14.);
        assert_eq!(thumb.length, 14.);
        let mut column = 0;
        let drag = thumb.grab(px(80.), px(280.), Axis::Vertical(399_600.), true);
        drag.apply(point(px(0.), px(280.)), &mut column, &list);
        assert_eq!(list.0.borrow().base_handle.offset().y, px(-199_800.));
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub line: usize,
    pub part: usize,
}

struct Extra<const N: usize> {
    line: usize,
    first: usize,
    added: usize,
    breaks: [Vec<usize>; N],
}

#[derive(Default)]
pub struct Flow<const N: usize> {
    extra: Vec<Extra<N>>,
    key: Option<([usize; N], usize, usize)>,
    pub extent: Extent,
}

impl<const N: usize> Flow<N> {
    pub fn invalidate(&mut self) {
        self.key = None;
    }

    pub fn count(&self, rows: usize) -> usize {
        self.first(rows)
    }

    pub fn first(&self, line: usize) -> usize {
        let n = self.extra.partition_point(|x| x.line < line);
        if n == 0 {
            return line;
        }
        let x = &self.extra[n - 1];
        x.first + x.added + (line - x.line)
    }

    /// Resolve clicks through an open context menu using the same list geometry
    /// as the initial click. Exclude the rail and space below the last row.
    pub fn hit(
        &self,
        list: &UniformListScrollHandle,
        at: Point<Pixels>,
        rows: usize,
    ) -> Option<usize> {
        let handle = &list.0.borrow().base_handle;
        let bounds = handle.bounds();
        if !bounds.contains(&at) {
            return None;
        }
        let y = f32::from(at.y - bounds.top() - handle.offset().y);
        let slot = (y / settings::row_height()).floor() as usize;
        (y >= 0. && slot < self.count(rows)).then(|| self.locate(slot).line)
    }

    pub fn locate(&self, visual: usize) -> Row {
        let n = self.extra.partition_point(|x| x.first <= visual);
        if n == 0 {
            return Row {
                line: visual,
                part: 0,
            };
        }
        let x = &self.extra[n - 1];
        let offset = visual - x.first;
        if offset <= x.added {
            Row {
                line: x.line,
                part: offset,
            }
        } else {
            Row {
                line: x.line + offset - x.added,
                part: 0,
            }
        }
    }

    fn breaks(&self, line: usize, side: usize) -> &[usize] {
        self.extra
            .binary_search_by_key(&line, |x| x.line)
            .map_or(&[], |i| self.extra[i].breaks[side].as_slice())
    }

    pub fn at_byte(&self, line: usize, byte: usize) -> usize {
        self.at_side(line, 0, byte)
    }

    pub fn parts(&self, line: usize, side: usize) -> usize {
        self.breaks(line, side).len() + 1
    }

    pub fn at_side(&self, line: usize, side: usize, byte: usize) -> usize {
        self.first(line) + self.breaks(line, side).partition_point(|&b| b <= byte)
    }

    pub fn range(&self, row: Row, side: usize, len: usize) -> Range<usize> {
        let breaks = self.breaks(row.line, side);
        let start = if row.part == 0 {
            0
        } else {
            breaks.get(row.part - 1).copied().unwrap_or(len)
        };
        start..breaks.get(row.part).copied().unwrap_or(len)
    }

    pub fn text(
        &self,
        row: Row,
        side: usize,
        text: &str,
        column: usize,
        limit: usize,
    ) -> TextWindow {
        if settings::word_wrap() {
            TextWindow::fragment(text, self.range(row, side, text.len()))
        } else {
            TextWindow::new(text, column, limit)
        }
    }

    /// The callback returns text and the columns occupied by first-line actions.
    pub fn reflow<'a>(
        &mut self,
        rows: usize,
        widths: [usize; N],
        reserve: usize,
        handle: &UniformListScrollHandle,
        text: impl Fn(usize) -> [(&'a str, bool); N],
    ) {
        if self.is_current(rows, widths, reserve) {
            return;
        }
        if self.extra.is_empty() && self.wrap_widths(widths) == [0; N] {
            self.key = Some(([0; N], reserve, rows));
            return;
        }
        let mut state = handle.0.borrow_mut();
        let top = (-f32::from(state.base_handle.offset().y) / settings::row_height()) as usize;
        let target = self.locate(
            state
                .deferred_scroll_to_item
                .as_ref()
                .map_or(top, |d| d.item_index),
        );
        self.rebuild(rows, widths, reserve, text);
        // Pending selections (including F7 and post-edit reveals) refer to the
        // old layout. Preserve their target or the topmost visible line.
        let line = target.line.min(rows.saturating_sub(1));
        let mapped = (self.first(line) + target.part).min(self.first(line + 1) - 1);
        if let Some(request) = &mut state.deferred_scroll_to_item {
            request.item_index = mapped;
        } else if mapped != top && rows != 0 {
            drop(state);
            handle.scroll_to_item_strict(mapped, ScrollStrategy::Top);
        }
    }

    fn wrap_widths(&self, widths: [usize; N]) -> [usize; N] {
        if settings::word_wrap() && self.extent.max > 0 {
            widths
        } else {
            [0; N]
        }
    }

    pub fn is_current(&self, rows: usize, widths: [usize; N], reserve: usize) -> bool {
        self.key == Some((self.wrap_widths(widths), reserve, rows))
    }

    /// Recompute the break table without adjusting a scroll handle. Connected
    /// uses a shared scroll coordinate distinct from the aligned visual rows.
    pub fn rebuild<'a>(
        &mut self,
        rows: usize,
        widths: [usize; N],
        reserve: usize,
        text: impl Fn(usize) -> [(&'a str, bool); N],
    ) {
        let widths = self.wrap_widths(widths);
        self.key = Some((widths, reserve, rows));
        self.extra.clear();
        if widths != [0; N] {
            let mut offset = 0;
            for line in 0..rows {
                let cells = text(line);
                let breaks: [Vec<usize>; N] = std::array::from_fn(|i| {
                    let (body, action) = cells[i];
                    let first = if action {
                        widths[i].saturating_sub(reserve)
                    } else {
                        widths[i]
                    };
                    wrap_breaks(body, first, widths[i])
                });
                let added = breaks.iter().map(Vec::len).max().unwrap_or(0);
                if added > 0 {
                    self.extra.push(Extra {
                        line,
                        first: line + offset,
                        added,
                        breaks,
                    });
                    offset += added;
                }
            }
        }
    }
}

/// Distances are in logical pixels for vertical scrolling. Only horizontal
/// scrolling snaps to columns. Both axes keep the point grabbed on the thumb.
#[derive(Clone, Copy)]
enum Axis {
    Horizontal(usize),
    Vertical(f32),
}

#[derive(Clone, Copy)]
pub struct Drag {
    origin: f32,
    travel: f32,
    axis: Axis,
    pub output: bool,
}

impl Drag {
    fn fraction(self, at: Pixels) -> f32 {
        ((f32::from(at) - self.origin) / self.travel).clamp(0., 1.)
    }

    pub fn apply(
        self,
        position: Point<Pixels>,
        column: &mut usize,
        list: &UniformListScrollHandle,
    ) {
        match self.axis {
            Axis::Horizontal(max) => {
                *column = (self.fraction(position.x) * max as f32).round() as usize
            }
            Axis::Vertical(max) => {
                let mut state = list.0.borrow_mut();
                // Direct manipulation takes precedence over queued keyboard navigation.
                state.deferred_scroll_to_item = None;
                let base = &state.base_handle;
                base.set_offset(point(base.offset().x, px(-self.fraction(position.y) * max)));
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Thumb {
    start: f32,
    length: f32,
    travel: f32,
}

impl Thumb {
    fn new(track: f32, fraction: f32, position: f32, minimum: f32) -> Self {
        let length = (track * fraction).max(minimum).min((track - 1.).max(0.));
        let travel = (track - length).max(1.);
        Self {
            start: travel * position.clamp(0., 1.),
            length,
            travel,
        }
    }

    fn grab(self, edge: Pixels, pointer: Pixels, axis: Axis, output: bool) -> Drag {
        let at = f32::from(pointer - edge);
        let grip = if (self.start..=self.start + self.length).contains(&at) {
            at - self.start
        } else {
            self.length / 2.
        };
        Drag {
            origin: f32::from(edge) + grip,
            travel: self.travel,
            axis,
            output,
        }
    }
}

pub const TRACK: f32 = 14.;

pub fn scrollbar<T: 'static>(
    extent: Extent,
    column: usize,
    output: bool,
    start: impl Fn(&mut T, Drag, Point<Pixels>) + 'static,
    cx: &mut Context<T>,
) -> Div {
    let area = Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
    let hit = area.clone();
    let geometry = move |width: f32| {
        let fraction = extent.visible as f32 / (extent.visible + extent.max).max(1) as f32;
        Thumb::new(
            width,
            fraction,
            column as f32 / extent.max.max(1) as f32,
            24.,
        )
    };
    div()
        .h(px(TRACK))
        .w_full()
        .flex_none()
        .bg(rgb(palette().track))
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, e: &MouseDownEvent, _, cx| {
                let b = hit.get();
                let thumb = geometry(f32::from(b.size.width));
                let drag = thumb.grab(b.left(), e.position.x, Axis::Horizontal(extent.max), output);
                start(view, drag, e.position);
                cx.stop_propagation();
                cx.notify();
            }),
        )
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, w, _| {
                    area.set(bounds);
                    let thumb = geometry(f32::from(bounds.size.width));
                    let rect = Bounds::new(
                        bounds.origin + point(px(thumb.start), px(3.)),
                        size(px(thumb.length), px(TRACK - 6.)),
                    );
                    w.paint_quad(fill(rect, rgb(palette().thumb)));
                },
            )
            .size_full(),
        )
}

pub(super) type Mark = (Range<usize>, u32);

/// Coalesce dense marks without rounding the coordinates of a visible range.
pub fn add_mark(marks: &mut Vec<Mark>, rows: Range<usize>, ink: u32, count: usize) {
    let bin = |row: usize| row * 1024 / count.max(1);
    if let Some((last, color)) = marks.last_mut()
        && bin(last.start) == bin(rows.start)
        && bin(rows.start) == bin(rows.end)
    {
        last.end = last.end.max(rows.end);
        if ink == palette().warn {
            *color = ink;
        }
    } else {
        marks.push((rows, ink));
    }
}

pub(crate) fn mark_bounds(range: Range<usize>, count: usize, h: f32) -> (f32, f32) {
    let unit = h / count.max(1) as f32;
    let height = (range.len() as f32 * unit).max(3.).min(h);
    let top = (range.start as f32 * unit).min(h - height);
    (top, height)
}

/// Use the list's measured content range, including wrapped rows and separators.
/// The overview marks are decorative and never influence the scroll position.
pub fn vertical_scrollbar<T: 'static>(
    list: &UniformListScrollHandle,
    width: f32,
    count: usize,
    marks: Vec<Mark>,
    output: bool,
    start: impl Fn(&mut T, Drag, Point<Pixels>) + 'static,
    cx: &mut Context<T>,
) -> Div {
    let list = list.clone();
    let area = Rc::new(std::cell::Cell::new(None::<(Pixels, Thumb, f32)>));
    let hit = area.clone();
    div()
        .flex_none()
        .w(px(width))
        .h_full()
        .bg(rgb(palette().track))
        .border_l_1()
        .border_color(rgb(palette().border))
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, e: &MouseDownEvent, _, cx| {
                if let Some((top, thumb, max)) = hit.get() {
                    let drag = thumb.grab(top, e.position.y, Axis::Vertical(max), output);
                    start(view, drag, e.position);
                    cx.stop_propagation();
                    cx.notify();
                }
            }),
        )
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, w, _| {
                    let h = f32::from(bounds.size.height);
                    let strip = |top, height| {
                        Bounds::new(
                            bounds.origin + point(px(1.), px(top)),
                            size(bounds.size.width - px(2.), px(height)),
                        )
                    };
                    // Keep even a one-line unresolved conflict visible next
                    // to a larger automatic or resolved change.
                    for pending in [false, true] {
                        for (range, color) in &marks {
                            if (*color == palette().warn) == pending {
                                let (top, height) = mark_bounds(range.clone(), count, h);
                                w.paint_quad(fill(strip(top, height), rgb(*color)));
                            }
                        }
                    }
                    let base = &list.0.borrow().base_handle;
                    let max = f32::from(base.max_offset().y);
                    if max > 0. && h > 1. {
                        let thumb =
                            Thumb::new(h, h / (h + max), -f32::from(base.offset().y) / max, 14.);
                        area.set(Some((bounds.top(), thumb, max)));
                        w.paint_quad(fill(
                            strip(thumb.start, thumb.length),
                            rgba(palette().scroll),
                        ));
                    } else {
                        area.set(None);
                    }
                },
            )
            .size_full(),
        )
}

pub fn overlay<T: 'static>(
    drag: Drag,
    update: impl Fn(&mut T, Drag, Point<Pixels>) + 'static,
    cx: &mut Context<T>,
) -> Div {
    // The platform captures the pointer for a button drag. Listen on the
    // window so negative/out-of-viewport positions also reach the thumb.
    let moved = cx.listener(move |view, e: &MouseMoveEvent, _, cx| {
        update(view, drag, e.position);
        cx.notify();
        cx.stop_propagation();
    });
    div()
        .absolute()
        .inset_0()
        .occlude()
        .cursor(match drag.axis {
            Axis::Horizontal(_) => CursorStyle::ResizeLeftRight,
            Axis::Vertical(_) => CursorStyle::ResizeUpDown,
        })
        .child(
            canvas(
                |_, _, _| (),
                move |_, _, w, _| {
                    w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                        if phase == DispatchPhase::Capture
                            && e.pressed_button == Some(MouseButton::Left)
                        {
                            moved(e, w, cx);
                        }
                    });
                },
            )
            .size_full(),
        )
}

/// Intercept horizontal gestures before the virtual list can also apply the
/// delta to its vertical offset. Confine the listener to this list's bounds.
pub fn wheel<T: 'static>(pan: impl Fn(&mut T, isize) + 'static, cx: &mut Context<T>) -> AnyElement {
    let scroll = cx.listener(move |view, delta: &isize, _, cx| {
        pan(view, *delta);
        cx.notify();
        cx.stop_propagation();
    });
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            w.on_mouse_event(move |e: &ScrollEvent, phase, w, cx| {
                if phase == DispatchPhase::Capture
                    && bounds.contains(&e.position)
                    && let Some(delta) = horizontal_delta(e)
                {
                    scroll(&delta, w, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

fn horizontal_delta(e: &ScrollEvent) -> Option<isize> {
    let delta = e.delta.pixel_delta(px(settings::row_height()));
    if e.modifiers.shift || delta.x.abs() > delta.y.abs() {
        let dx = if delta.x != px(0.) { delta.x } else { delta.y };
        Some((-f32::from(dx) / 5.).round() as isize)
    } else {
        None
    }
}

/// Middle-click toggles scrolling. Holding the button while moving also
/// supports a temporary scroll that ends on release.
pub struct AutoScroll {
    origin: Point<Pixels>,
    pub output: bool,
    started: Instant,
    last: Instant,
    remainder: f32,
    moved: bool,
}

fn scroll_speed(distance: f32) -> f32 {
    let d = (distance.abs() - 8.).max(0.);
    distance.signum() * (3. * d + 0.045 * d * d).min(3600.)
}

impl AutoScroll {
    fn new(origin: Point<Pixels>, output: bool) -> Self {
        let now = Instant::now();
        Self {
            origin,
            output,
            started: now,
            last: now,
            remainder: 0.,
            moved: false,
        }
    }

    pub fn start<T: 'static>(
        output: bool,
        state: fn(&mut T) -> &mut Option<Self>,
        cx: &Context<T>,
    ) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |view, e: &MouseDownEvent, _, cx| {
            *state(view) = Some(Self::new(e.position, output));
            cx.stop_propagation();
            cx.notify();
        })
    }

    /// Escape only stops the current gesture. Other keys keep their usual action.
    pub fn stop_for_key<T: 'static>(
        state: &mut Option<Self>,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<T>,
    ) -> bool {
        if state.take().is_none() {
            return false;
        }
        cx.notify();
        if key.key != "escape" {
            return false;
        }
        cx.stop_propagation();
        w.prevent_default();
        true
    }

    fn direction(&self, at: Point<Pixels>) -> Point<f32> {
        let d = at - self.origin;
        point(scroll_speed(d.x.into()), scroll_speed(d.y.into()))
    }

    fn stop_on_release(&self, at: Point<Pixels>, held: Duration) -> bool {
        // A fast click can cross the dead zone before the mouse-up arrives.
        // Only a sustained press with motion is a temporary drag.
        let v = self.direction(at);
        held >= Duration::from_millis(180) && (self.moved || v.x != 0. || v.y != 0.)
    }

    pub fn tick_vertical(state: &mut Option<Self>, w: &Window, list: &UniformListScrollHandle) {
        if state.is_none() {
            return;
        }
        if list.0.borrow().base_handle.max_offset().y <= px(0.) {
            *state = None;
            return;
        }
        Self::move_list(state, w, list, list);
    }

    pub fn tick(
        state: &mut Option<Self>,
        w: &Window,
        source: &UniformListScrollHandle,
        result: &UniformListScrollHandle,
    ) -> Option<(bool, isize)> {
        let dx = Self::move_list(state, w, source, result)?;
        let scroll = state.as_mut()?;
        scroll.remainder += dx / advance(w);
        let columns = scroll.remainder.trunc() as isize;
        scroll.remainder -= columns as f32;
        Some((scroll.output, columns))
    }

    fn move_list(
        state: &mut Option<Self>,
        w: &Window,
        source: &UniformListScrollHandle,
        result: &UniformListScrollHandle,
    ) -> Option<f32> {
        let scroll = state.as_mut()?;
        if !w.is_window_active() {
            *state = None;
            return None;
        }
        let now = Instant::now();
        let dt = (now - scroll.last).as_secs_f32().min(0.05);
        scroll.last = now;
        let v = scroll.direction(w.mouse_position());
        scroll.moved |= v.x != 0. || v.y != 0.;
        if v.y != 0. {
            let list = if scroll.output { result } else { source };
            let mut list = list.0.borrow_mut();
            list.deferred_scroll_to_item = None;
            let base = &list.base_handle;
            let mut offset = base.offset();
            offset.y = (offset.y - px(dt * v.y)).clamp(-base.max_offset().y, px(0.));
            base.set_offset(offset);
        }
        w.request_animation_frame();
        Some(dt * v.x)
    }

    pub fn overlay<T: 'static>(
        &self,
        state: fn(&mut T) -> &mut Option<Self>,
        cx: &mut Context<T>,
    ) -> Div {
        use crate::icons::{Icon, icon};
        let cancel = cx.listener(move |view, _: &MouseDownEvent, _, cx| {
            *state(view) = None;
            cx.stop_propagation();
            cx.notify();
        });
        let release = cx.listener(move |view, e: &MouseUpEvent, _, cx| {
            if e.button == MouseButton::Middle
                && state(view)
                    .as_ref()
                    .is_some_and(|s| s.stop_on_release(e.position, s.started.elapsed()))
            {
                *state(view) = None;
                cx.notify();
            }
            cx.stop_propagation();
        });
        div()
            .absolute()
            .inset_0()
            .occlude()
            .cursor(CursorStyle::ResizeUpDown)
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, w, _| {
                        w.on_mouse_event(move |e: &MouseDownEvent, phase, w, cx| {
                            if phase == DispatchPhase::Capture {
                                cancel(e, w, cx);
                            }
                        });
                        w.on_mouse_event(move |e: &MouseUpEvent, phase, w, cx| {
                            if phase == DispatchPhase::Capture {
                                release(e, w, cx);
                            }
                        });
                    },
                )
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .left(self.origin.x - px(15.))
                    .top(self.origin.y - px(15.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .size(px(30.))
                    .rounded_full()
                    .bg(rgb(palette().paper))
                    .border_1()
                    .border_color(rgb(accent().color))
                    .shadow_md()
                    .child(icon(Icon::Up, accent().color, 13.))
                    .child(icon(Icon::Down, accent().color, 13.)),
            )
    }
}
