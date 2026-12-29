//! Shared rendering and pointer geometry for adjacent compact panes.
mod layout;
use super::*;
pub(crate) use layout::Layout;
use std::ops::Range;

pub(crate) const WIDTH: f32 = 62.;
pub(crate) const BUTTON_WIDTH: f32 = 26.;

pub(crate) fn viewport(list: &UniformListScrollHandle) -> (f64, f64) {
    let list = list.0.borrow();
    let base = &list.base_handle;
    let h = settings::row_height() as f64;
    (
        -f32::from(base.offset().y) as f64 / h,
        f32::from(base.bounds().size.height) as f64 / h,
    )
}

#[derive(Clone, Copy)]
pub(crate) struct Ribbon {
    pub group: usize,
    top: [f32; 2],
    bottom: [f32; 2],
    ink: u32,
    emphasis: u32,
    outline: Option<Outline>,
}

#[derive(Clone, Copy)]
struct Outline {
    changed: bool,
    edges: [bool; 2],
}

impl Ribbon {
    pub fn new(group: usize, top: [f32; 2], bottom: [f32; 2], ink: u32, height: f32) -> Self {
        // Bound tessellation even when the far end is millions of rows away.
        let clip = |y: f32| y.clamp(-height * 2., height * 3.);
        Self {
            group,
            top: top.map(clip),
            bottom: bottom.map(clip),
            ink,
            emphasis: accent().color,
            outline: None,
        }
    }

    /// Merge continues the same contour through *both* bands. An unchanged
    /// pair only needs the outline, even if both endpoints are empty.
    pub fn for_merge(mut self, changed: bool, edges: [bool; 2]) -> Self {
        self.emphasis = self.ink;
        self.outline = Some(Outline { changed, edges });
        self
    }

    /// Only a collapsed edge represents an insertion point. Keep the true
    /// coordinates until painting, including at the first and last line.
    fn guide(self, bounds: Bounds<Pixels>, left: f32, stroke: f32) -> Option<[Point<Pixels>; 2]> {
        // Merge draws one overlay for all three columns.
        if self.outline.is_some() {
            return None;
        }
        let side = (0..2).find(|&s| self.top[s] == self.bottom[s])?;
        let y = self.top[side];
        let height = f32::from(bounds.size.height);
        if height < stroke || !(0. ..=height).contains(&y) {
            return None;
        }
        let y = bounds.top() + px(y.clamp(stroke / 2., height - stroke / 2.));
        // Start the dash pattern at the tip in either direction.
        let (start, end) = if side == 0 {
            (bounds.left() + px(left), bounds.left())
        } else {
            (bounds.left() + px(left + WIDTH), bounds.right())
        };
        Some([point(start, y), point(end, y)])
    }

    fn paint_guide(self, bounds: Bounds<Pixels>, left: f32, strong: bool, w: &mut Window) {
        let stroke = if strong { 2. } else { 1.35 };
        let Some([start, end]) = self.guide(bounds, left, stroke) else {
            return;
        };
        let mut path = PathBuilder::stroke(px(stroke)).dash_array(&[px(6.), px(4.)]);
        path.move_to(start);
        path.line_to(end);
        if let Ok(path) = path.build() {
            let ink = if strong { self.emphasis } else { self.ink };
            w.paint_path(path, rgba((ink << 8) | if strong { 0xe6 } else { 0xb8 }));
        }
    }

    fn edges(mut self) -> [[f32; 2]; 2] {
        if self.outline.is_some() {
            return [self.top, self.bottom];
        }
        for side in 0..2 {
            if self.top[side] == self.bottom[side] {
                self.top[side] -= 0.9;
                self.bottom[side] += 0.9;
            }
        }
        [self.top, self.bottom]
    }

    pub fn hit(self, x: f32, y: f32) -> bool {
        // The cubic uses control points at one and two thirds of the width,
        // so x is linear in t. Use the same curve for painting and picking.
        let t = (x / WIDTH).clamp(0., 1.);
        let k = t * t * (3. - 2. * t);
        let sample = |[a, b]: [f32; 2]| a + (b - a) * k;
        let [top, bottom] = self.edges();
        (sample(top) - 2. ..=sample(bottom) + 2.).contains(&y)
    }

    fn center(self, height: f32, h: f32) -> f32 {
        let middle = |[a, b]: [f32; 2]| ((a + b) / 2.).clamp(0., height);
        ((middle(self.top) + middle(self.bottom)) / 2.).clamp(h / 2., (height - h / 2.).max(h / 2.))
    }

    pub fn paint(self, bounds: Bounds<Pixels>, active: bool, hover: bool, w: &mut Window) {
        let width = f32::from(bounds.size.width);
        let p = |x: f32, y: f32| bounds.origin + point(px(width * x), px(y));
        let [[a, b], [c, d]] = self.edges();
        let ink = if hover || active {
            self.emphasis
        } else {
            self.ink
        };
        let draw = |mut path: PathBuilder, fill| {
            path.move_to(p(0., a));
            path.cubic_bezier_to(p(1., b), p(1. / 3., a), p(2. / 3., b));
            if fill {
                path.line_to(p(1., d));
            } else {
                path.move_to(p(1., d));
            }
            path.cubic_bezier_to(p(0., c), p(2. / 3., d), p(1. / 3., c));
            if fill {
                path.close();
            }
            path.build()
        };
        if self.outline.is_none_or(|o| o.changed)
            && self.top != self.bottom
            && let Ok(path) = draw(PathBuilder::fill(), true)
        {
            let alpha = if hover {
                0x66
            } else if active {
                0x48
            } else {
                0x2d
            };
            w.paint_path(path, rgba((ink << 8) | alpha));
        }
        let strong = hover || active;
        if let Some(outline) = self.outline {
            let collapsed = self.top == self.bottom;
            let mut path = PathBuilder::stroke(px(if strong { 1.5 } else { 1. }));
            if collapsed {
                path = path.dash_array(&[px(5.), px(4.)]);
            }
            if outline.edges[0] || (collapsed && outline.edges[1]) {
                path.move_to(p(0., a));
                path.cubic_bezier_to(p(1., b), p(1. / 3., a), p(2. / 3., b));
            }
            if !collapsed && outline.edges[1] {
                path.move_to(p(0., c));
                path.cubic_bezier_to(p(1., d), p(1. / 3., c), p(2. / 3., d));
            }
            if outline.edges.contains(&true)
                && let Ok(path) = path.build()
            {
                let alpha = if strong {
                    0xcc
                } else if outline.changed {
                    0x95
                } else {
                    0x70
                };
                w.paint_path(path, rgba((ink << 8) | alpha));
            }
            return;
        }
        if let Ok(path) = draw(
            PathBuilder::stroke(px(if strong { 1.6 } else { 1. })),
            false,
        ) {
            w.paint_path(path, rgba((ink << 8) | if strong { 0xff } else { 0x90 }));
        }
    }
}

pub(crate) struct Band {
    pub origin: Point<Pixels>,
    pub height: f32,
    pub row_height: f32,
    pub ribbons: Vec<Ribbon>,
}

impl Band {
    pub fn actions(&self, hover: Option<usize>, active: &Range<usize>) -> Option<Ribbon> {
        // Nearby conflicts can have several links in the same band. Use
        // the first visible one, unless the pointer targets another link.
        if let Some(group) = hover
            && let Some(r) = self.ribbons.iter().find(|r| r.group == group)
        {
            return r.outline.is_none_or(|o| o.changed).then_some(*r);
        }
        self.ribbons.iter().copied().find(|r| {
            active.contains(&r.group)
                && r.outline.is_none_or(|o| o.changed)
                && r.bottom[0] + r.bottom[1] > 0.
                && r.top[0] + r.top[1] < self.height * 2.
        })
    }

    pub fn pick(&self, at: Point<Pixels>, actions: Option<Ribbon>) -> Option<usize> {
        let pos = at - self.origin;
        let (x, y) = (f32::from(pos.x), f32::from(pos.y));
        if !(0. ..WIDTH).contains(&x) || !(0. ..self.height).contains(&y) {
            return None;
        }
        // The buttons can extend past a narrow ribbon. Keep them available
        // while moving onto them without covering the full width of the band.
        if let Some(r) = actions
            && (x - WIDTH / 2.).abs() <= BUTTON_WIDTH
            && (y - r.center(self.height, self.row_height)).abs() <= self.row_height / 2.
        {
            return Some(r.group);
        }
        self.ribbons.iter().find(|r| r.hit(x, y)).map(|r| r.group)
    }
}

/// The diff transfers a change between files. Merge buttons instead take
/// one of the two adjacent inputs for the corresponding result block.
pub(crate) trait Host: Sized + 'static {
    fn hovered(&mut self, index: usize) -> &mut Option<usize>;
    fn selected(&self) -> Range<usize>;
    fn select_ribbon(&mut self, group: usize, w: &mut Window, cx: &mut Context<Self>);
    fn ribbon_buttons(&self, index: usize, group: usize, cx: &mut Context<Self>) -> Div;
}

impl Band {
    pub fn layers<T: Host>(
        self,
        index: usize,
        x: f32,
        widths: [f32; 2],
        host: &mut T,
        w: &Window,
        cx: &mut Context<T>,
    ) -> [AnyElement; 2] {
        let band = Rc::new(self);
        let selected = host.selected();
        // Scrolling can put a different ribbon under a stationary mouse.
        let actions = band.actions(*host.hovered(index), &selected);
        let hover = band.pick(w.mouse_position(), actions);
        *host.hovered(index) = hover;
        let h = band.row_height;
        let height = band.height;
        let actions = band.actions(hover, &selected);
        let guides = band.clone();
        let highlighted = selected.clone();
        let overlay = canvas(
            |_, _, _| (),
            move |bounds, _, w, _| {
                for &ribbon in &guides.ribbons {
                    let strong = highlighted.contains(&ribbon.group) || hover == Some(ribbon.group);
                    ribbon.paint_guide(bounds, widths[0], strong, w);
                }
            },
        )
        .absolute()
        .left(px(x))
        .top_0()
        .w(px(widths[0] + WIDTH + widths[1]))
        .h_full();
        let painted = band.clone();
        let motion = band.clone();
        let strip = div()
            .id(("connected-band", index))
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(x + widths[0]))
            .w(px(WIDTH))
            .overflow_hidden()
            .bg(rgb(palette().panel))
            .when(hover.is_some(), |d| d.cursor_pointer())
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        for &ribbon in &painted.ribbons {
                            ribbon.paint(
                                bounds,
                                selected.contains(&ribbon.group),
                                hover == Some(ribbon.group),
                                w,
                            );
                        }
                    },
                )
                .size_full(),
            )
            .on_mouse_move(cx.listener(move |view, e: &MouseMoveEvent, _, cx| {
                let group = motion.pick(e.position, actions);
                if *view.hovered(index) != group {
                    *view.hovered(index) = group;
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(move |view, over: &bool, _, cx| {
                if !over && view.hovered(index).take().is_some() {
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, e: &MouseDownEvent, w, cx| {
                    if let Some(g) = band.pick(e.position, actions) {
                        view.select_ribbon(g, w, cx);
                        cx.stop_propagation();
                        cx.notify();
                    }
                }),
            )
            .when_some(actions, |d, r| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(r.center(height, h) - h / 2.))
                        .w_full()
                        .h(px(h))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(host.ribbon_buttons(index, r.group, cx)),
                )
            });
        [overlay.into_any_element(), strip.into_any_element()]
    }
}

#[cfg(test)]
mod tests {
    use super::{Band, Ribbon, WIDTH};
    use gpui::{Bounds, point, px, size};

    #[test]
    fn guides_run_from_the_tip_to_the_outer_edge_of_only_the_missing_pane() {
        let bounds = Bounds::new(point(px(8.), px(100.)), size(px(970.), px(240.)));
        let guide = |top, bottom| Ribbon::new(0, top, bottom, 0, 240.).guide(bounds, 340., 1.);
        let at = |x, y| point(px(x), px(y));
        assert_eq!(
            guide([36.5, 12.], [36.5, 84.]),
            Some([at(348., 136.5), at(8., 136.5)])
        );
        assert_eq!(
            guide([24., 73.], [72., 73.]),
            Some([at(348. + WIDTH, 173.), at(978., 173.)])
        );
        assert_eq!(guide([24., 73.], [72., 97.]), None);
    }

    #[test]
    fn merge_contour_does_not_widen_a_shared_insertion_point() {
        let r = Ribbon::new(0, [12., 24.], [48., 24.], 0x2466be, 240.).for_merge(true, [true; 2]);
        assert_eq!(r.edges(), [[12., 24.], [48., 24.]]);
        assert_eq!(r.emphasis, r.ink);
        assert!(r.hit(WIDTH, 24.));
        let pass =
            Ribbon::new(0, [24., 36.], [24., 36.], 0x2466be, 240.).for_merge(false, [true; 2]);
        assert!(pass.hit(WIDTH / 2., 30.));
        assert!(!pass.hit(WIDTH / 2., 33.));
    }

    #[test]
    fn guides_at_the_viewport_edges_stay_visible_without_pinning_offscreen_tips() {
        let bounds = Bounds::new(point(px(0.), px(0.)), size(px(900.), px(240.)));
        let guide = |y| {
            Ribbon::new(0, [24., y], [72., y], 0, 240.)
                .guide(bounds, 450., 2.)
                .map(|[start, _]| start.y)
        };
        assert_eq!(guide(0.), Some(px(1.)));
        assert_eq!(guide(240.), Some(px(239.)));
        assert_eq!(guide(-1.), None);
        assert_eq!(guide(241.), None);
    }

    #[test]
    fn picking_after_scroll_drops_old_buttons_and_off_screen_controls() {
        let mut band = Band {
            origin: point(px(150.), px(100.)),
            height: 240.,
            row_height: 24.,
            ribbons: vec![
                Ribbon::new(0, [0., 0.], [24., 24.], 0, 240.),
                Ribbon::new(1, [48., 48.], [72., 72.], 0, 240.),
            ],
        };
        let pointer = band.origin + point(px(18.), px(12.));
        assert_eq!(band.pick(pointer, band.actions(None, &(0..1))), Some(0));
        for r in &mut band.ribbons {
            r.top = r.top.map(|y| y - 48.);
            r.bottom = r.bottom.map(|y| y - 48.);
        }
        band.ribbons.remove(0);
        assert_eq!(band.pick(pointer, band.actions(Some(0), &(0..1))), Some(1));
        assert_eq!(band.pick(point(px(110.), px(110.)), None), None);
        band.ribbons[0].bottom = [-40., 12.];
        assert!(band.actions(None, &(1..2)).is_none());
    }

    #[test]
    fn hit_area_tracks_the_cubic_instead_of_the_bounding_box() {
        let r = Ribbon::new(0, [10., 90.], [50., 92.], 0, 240.);
        assert!(r.hit(0., 12.));
        assert!(!r.hit(WIDTH, 12.));
        assert!(r.hit(WIDTH / 2., 55.));
        assert!(!r.hit(WIDTH / 2., 88.));
        assert!(r.hit(WIDTH, 91.));
        assert!(r.hit(WIDTH / 4., 23.));
    }
}
