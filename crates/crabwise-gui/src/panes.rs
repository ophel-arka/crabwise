//! Layout shared by the virtual rows and their file headers. Keep preferred
//! proportions separate from the bounds imposed by the current window.
use super::*;

pub const BAR: f32 = 7.;
const MIN_WIDTH: f32 = 180.;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sizes {
    pub diff: f32,
    pub merge: [f32; 2],
    pub sources: f32,
}

impl Default for Sizes {
    fn default() -> Self {
        Self {
            diff: 0.5,
            merge: [1. / 3., 2. / 3.],
            sources: 0.56,
        }
    }
}

impl Sizes {
    pub fn diff_widths(self, width: f32) -> [f32; 2] {
        let min = MIN_WIDTH.min(width / 2.);
        let left = (width * self.diff).clamp(min, width - min);
        [left, width - left]
    }

    pub fn merge_widths(self, width: f32) -> [f32; 3] {
        let min = MIN_WIDTH.min(width / 3.);
        let left = (width * self.merge[0]).clamp(min, (width - 2. * min).max(min));
        let end = (width * self.merge[1]).clamp(left + min, (width - min).max(left + min));
        [left, end - left, width - end]
    }

    pub fn sources_height(self, available: f32) -> f32 {
        let min = 90_f32.min(available / 2.);
        (available * self.sources).clamp(min, available - min)
    }
}

pub fn sizes() -> Sizes {
    settings::CURRENT.get().panes
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Split {
    Diff,
    LeftBase,
    BaseRight,
    Sources,
}

#[derive(Clone, Copy)]
struct Drag {
    split: Split,
    origin: f32,
    size: f32,
    extent: f32,
    initial: Sizes,
}

impl Drag {
    fn update(self, at: Point<Pixels>) -> Sizes {
        let mut next = self.initial;
        let delta = self.split.axis(at) - self.origin;
        if delta == 0. {
            return next;
        }
        let size = self.size + delta;
        let extent = self.extent;
        match self.split {
            Split::Diff => {
                let min = MIN_WIDTH.min(extent / 2.);
                next.diff = size.clamp(min, extent - min) / extent;
            }
            Split::LeftBase | Split::BaseRight => {
                let [left, _, right] = next.merge_widths(extent);
                let min = MIN_WIDTH.min(extent / 3.);
                let (x, y) = if self.split == Split::LeftBase {
                    (
                        size.clamp(min, (extent - right - min).max(min)),
                        extent - right,
                    )
                } else {
                    (left, size.clamp(left + min, (extent - min).max(left + min)))
                };
                next.merge = [x / extent, y / extent];
            }
            Split::Sources => {
                next.sources = size / extent;
                next.sources = next.sources_height(extent) / extent;
            }
        }
        next
    }
}

impl Split {
    fn vertical(self) -> bool {
        matches!(self, Self::Diff | Self::LeftBase | Self::BaseRight)
    }

    fn axis(self, point: Point<Pixels>) -> f32 {
        f32::from(if self.vertical() { point.x } else { point.y })
    }

    fn cursor(self) -> CursorStyle {
        if self.vertical() {
            CursorStyle::ResizeLeftRight
        } else {
            CursorStyle::ResizeUpDown
        }
    }

    fn reset(self, sizes: &mut Sizes) {
        let defaults = Sizes::default();
        match self {
            Self::Diff => sizes.diff = defaults.diff,
            Self::LeftBase | Self::BaseRight => sizes.merge = defaults.merge,
            Self::Sources => sizes.sources = defaults.sources,
        }
    }
}

/// A temporary overlay captures moves across text, buttons and scrollbars
/// without changing the document selection or focusing an editor.
#[derive(Clone, Default)]
pub struct Resize(Rc<std::cell::Cell<Option<Drag>>>);

impl Resize {
    fn apply<T: 'static>(&self, at: Point<Pixels>, cx: &mut Context<T>) {
        if let Some(drag) = self.0.get() {
            let mut prefs = settings::CURRENT.get();
            let next = drag.update(at);
            if prefs.panes != next {
                prefs.panes = next;
                settings::CURRENT.set(prefs);
                cx.notify();
            }
        }
    }

    pub fn end<T: 'static>(&self, event: &MouseUpEvent, cx: &mut Context<T>) {
        // A fast drag can finish before the first overlay frame is painted.
        self.apply(event.position, cx);
        if self.0.take().is_some() {
            cx.notify();
        }
    }

    pub fn handle<T: 'static>(
        &self,
        split: Split,
        size: f32,
        extent: f32,
        cx: &mut Context<T>,
    ) -> impl IntoElement + Styled + use<T> {
        let drag = self.clone();
        let vertical = split.vertical();
        div()
            .id(("resize", split as usize))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .cursor(split.cursor())
            .when(vertical, |d| {
                d.absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(size - BAR / 2.))
                    .w(px(BAR))
            })
            .when(!vertical, |d| {
                d.w_full().h(px(BAR)).bg(rgb(palette().panel))
            })
            .hover(|d| d.bg(rgb(accent().tint)))
            .child(
                if vertical {
                    div().absolute().top(px(18.)).w(px(3.)).h(px(23.))
                } else {
                    div().w(px(42.)).h(px(3.))
                }
                .rounded_full()
                .bg(rgb(palette().line_number)),
            )
            .tooltip(controls::tooltip(tr(
                "controls-drag-to-resize-double-click-to-reset",
            )))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, e: &MouseDownEvent, _, cx| {
                    if e.click_count >= 2 {
                        let mut prefs = settings::CURRENT.get();
                        split.reset(&mut prefs.panes);
                        settings::CURRENT.set(prefs);
                        drag.0.set(None);
                    } else {
                        drag.0.set(Some(Drag {
                            split,
                            size,
                            extent: extent.max(1.),
                            origin: split.axis(e.position),
                            initial: sizes(),
                        }));
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
    }

    pub fn overlay<T: 'static>(&self, cx: &mut Context<T>) -> Option<Div> {
        let drag = self.0.get()?;
        let state = self.clone();
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .cursor(drag.split.cursor())
                .on_mouse_move(cx.listener(move |_, e: &MouseMoveEvent, _, cx| {
                    if e.pressed_button == Some(MouseButton::Left) {
                        state.apply(e.position, cx);
                    }
                    cx.stop_propagation();
                })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Drag, Sizes, Split, point, px};

    fn drag(split: Split, size: f32, extent: f32, delta: f32) -> Sizes {
        let start = Drag {
            split,
            size,
            extent,
            initial: Sizes::default(),
            origin: 20.,
        };
        let moved = px(20. + delta);
        let at = if split.vertical() {
            point(moved, px(0.))
        } else {
            point(px(0.), moved)
        };
        start.update(at)
    }

    fn close<const N: usize>(actual: [f32; N], expected: [f32; N]) {
        for (a, b) in actual.into_iter().zip(expected) {
            assert!((a - b).abs() < 0.001, "expected {b}, got {a}");
        }
    }

    #[test]
    fn diff_proportions_survive_window_resize_and_clamp_at_both_sides() {
        let saved = drag(Split::Diff, 500., 1000., 120.);
        close(saved.diff_widths(2000.), [1240., 760.]);
        close(saved.diff_widths(300.), [150., 150.]);
        close(saved.diff_widths(1000.), [620., 380.]);
        for (delta, widths) in [(-900., [180., 820.]), (900., [820., 180.])] {
            close(
                drag(Split::Diff, 500., 1000., delta).diff_widths(1000.),
                widths,
            );
        }
    }

    #[test]
    fn merge_drag_keeps_the_other_divider_fixed_and_all_sources_visible() {
        for (split, start, delta, expected) in [
            (Split::LeftBase, 400., 100., [500., 300., 400.]),
            (Split::LeftBase, 400., 650., [620., 180., 400.]),
            (Split::BaseRight, 800., 150., [400., 550., 250.]),
            (Split::BaseRight, 800., -630., [400., 180., 620.]),
        ] {
            let mut s = drag(split, start, 1200., delta);
            close(s.merge_widths(1200.), expected);
            close(s.merge_widths(420.), [140.; 3]);
            split.reset(&mut s);
            assert_eq!(s, Sizes::default());
        }
    }

    #[test]
    fn source_divider_limits_both_panes_and_can_be_reset() {
        let mut s = drag(Split::Sources, 560., 1000., -180.);
        close(
            [s.sources_height(1000.), s.sources_height(500.)],
            [380., 190.],
        );
        close(
            [drag(Split::Sources, 560., 1000., 800.).sources_height(1000.)],
            [910.],
        );
        Split::Sources.reset(&mut s);
        assert_eq!(s, Sizes::default());
    }
}
