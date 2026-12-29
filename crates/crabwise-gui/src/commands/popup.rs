//! The menu bar owns both panels. Toolbar and footer pickers have their own anchors.
use super::*;

const PAD: f32 = 7.; // Border and padding on each side.
const MARGIN: f32 = 8.;

impl Branch {
    fn width(self) -> f32 {
        match self {
            Self::Appearance => theme::PICKER_WIDTH,
            Self::Result | Self::Lines | Self::Font => 354.,
            Self::Filters => 332.,
            Self::Grammar | Self::Layout => 248.,
            Self::Algorithm
            | Self::Encoding
            | Self::Delimiter
            | Self::Headers
            | Self::Columns
            | Self::Rows => 208.,
        }
    }
}

struct Placement {
    left: f32,
    width: f32,
    flip: bool,
}

impl Placement {
    fn new(group: Group, viewport: f32, widest: f32) -> Self {
        if group == Group::Search {
            let width = 540_f32.min(viewport - 2. * MARGIN);
            return Self {
                left: (viewport - width) / 2.,
                width,
                flip: false,
            };
        }
        let width = match group {
            Group::View | Group::Settings => 308.,
            _ => 348.,
        };
        let anchor = MARGIN
            + Group::BAR
                .iter()
                .take_while(|&&g| g != group)
                .map(|g| g.width())
                .sum::<f32>();
        // Reserve room once so the first panel never shifts when crossing rows.
        let limit = viewport - MARGIN - width;
        let flip = anchor + widest > limit && anchor >= widest + MARGIN;
        let left = anchor
            .min(if flip { limit } else { limit - widest })
            .max(MARGIN);
        Self { left, width, flip }
    }

    fn child_left(&self, width: f32) -> f32 {
        if self.flip {
            self.left - width + 1.
        } else {
            self.left + self.width - 1.
        }
    }
}

fn panel(left: f32, top: f32, width: f32) -> Div {
    div()
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(width))
        .flex()
        .flex_col()
        .p(px(PAD - 1.))
        .rounded(px(9.))
        .shadow_lg()
        .bg(rgb(palette().paper))
        .border_1()
        .border_color(rgb(palette().border))
        .occlude()
}

// Don't switch branches while the mouse is travelling diagonally to a child.
// Leaving the row or using the keyboard drops the timer. Clicks are immediate.
fn hover<V: Host>(host: &mut V, i: usize, branch: Option<Branch>, over: bool, cx: &mut Context<V>) {
    let menus = host.menus();
    if !over {
        if menus.hover.as_ref().is_some_and(|(row, _)| *row == i) {
            menus.hover = None;
        }
        return;
    }
    menus.hover = None;
    if menus.child == branch {
        if menus.root.navigating || menus.root.cursor != i {
            menus.root.navigating = false;
            menus.root.cursor = i;
            cx.notify();
        }
        return;
    }
    let timer = cx.spawn(async move |entity, cx| {
        cx.background_executor()
            .timer(Duration::from_millis(150))
            .await;
        let _ = entity.update(cx, |v, cx| v.select_parent(i, branch, false, cx));
    });
    menus.hover = Some((i, timer));
}

struct List {
    group: Group,
    nested: bool,
    flip: bool,
    max_height: f32,
}

impl List {
    fn render<V: Host>(
        &self,
        items: Vec<Entry<V::Cmd>>,
        menus: &Menus,
        cx: &mut Context<V>,
    ) -> impl IntoElement {
        let p = palette();
        let search = self.group == Group::Search && !self.nested;
        let level = if self.nested {
            &menus.nested
        } else {
            &menus.root
        };
        let id = if self.nested {
            "command-sublist"
        } else {
            "command-list"
        };
        let scrolling = ROW * items.len() as f32 > self.max_height;
        let mut list = div()
            .id((id, self.group as usize))
            .flex()
            .flex_col()
            .max_h(px(self.max_height))
            .overflow_y_scroll()
            .track_scroll(&level.scroll);
        if items.is_empty() {
            list = list.child(
                div()
                    .p(px(14.))
                    .text_color(rgb(p.muted))
                    .child(tr("shell-no-matching-commands")),
            );
        }
        for (i, item) in items.into_iter().enumerate() {
            let ink = if !item.enabled {
                p.disabled
            } else if item.checked {
                accent().color
            } else {
                p.ink
            };
            let branch = item.opens();
            let expanded = !search && branch.is_some() && branch == menus.child;
            let arrow = if self.flip {
                Icon::ChevronLeft
            } else {
                Icon::ChevronRight
            };
            let highlighted = expanded || (i == level.cursor && level.navigating);
            list = list.child(
                div()
                    .id(("command-item", i))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(7.))
                    .px(px(9.))
                    .h(px(ROW))
                    .rounded(px(5.))
                    .text_color(rgb(ink))
                    .whitespace_nowrap()
                    .when(highlighted, |d| d.bg(rgb(accent().tint)))
                    .child(
                        div()
                            .size(px(14.))
                            .flex_none()
                            .when(item.checked, |d| d.child(icon(Icon::Tick, ink, 14.)))
                            .when(self.flip && branch.is_some(), |d| {
                                d.child(icon(arrow, p.muted, 13.))
                            }),
                    )
                    .when(search, |d| {
                        d.child(
                            div()
                                .w(px(90.))
                                .text_size(px(12.))
                                .text_color(rgb(p.muted))
                                .child(V::group_name(item.group)),
                        )
                    })
                    .child(div().flex_1().truncate().child(item.name))
                    .when(!item.key.is_empty(), |d| {
                        d.child(
                            div()
                                .flex_none()
                                .text_size(px(12.))
                                .text_color(rgb(if item.enabled { p.muted } else { p.disabled }))
                                .child(item.key),
                        )
                    })
                    .when(!self.flip && branch.is_some(), |d| {
                        d.child(icon(arrow, p.muted, 13.))
                    })
                    .when(!self.nested && !search, |d| {
                        d.on_hover(cx.listener(move |v, over: &bool, _, cx| {
                            hover(v, i, branch, *over, cx);
                        }))
                    })
                    .when(item.enabled, |d| {
                        d.cursor_pointer()
                            .hover(|d| d.bg(rgb(p.track)))
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.activate(i, item.action.clone(), false, w, cx);
                            }))
                    }),
            );
        }
        div().relative().child(list).when(scrolling, |d| {
            let scroll = level.scroll.clone();
            d.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        let travel = f32::from(scroll.max_offset().y);
                        if travel <= 0. {
                            return;
                        }
                        let height = f32::from(bounds.size.height);
                        let length = (height * height / (height + travel)).max(14.);
                        let y = -f32::from(scroll.offset().y) / travel * (height - length);
                        let thumb = Bounds::new(
                            bounds.origin + point(px(0.), px(y)),
                            size(px(3.), px(length)),
                        );
                        w.paint_quad(fill(thumb, rgb(palette().thumb)));
                    },
                )
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .w(px(3.)),
            )
        })
    }
}

fn appearance<V: Host>(menu: &Menus, left: f32, top: f32, cx: &mut Context<V>) -> Div {
    let focus = menu.nested.navigating.then_some(menu.nested.cursor);
    theme::picker(cx, focus, V::back)
        .absolute()
        .left(px(left))
        .top(px(top))
}

pub(super) fn render<V: Host>(host: &mut V, w: &Window, cx: &mut Context<V>) -> Option<Div> {
    let group = host.menus().popup?;
    if host.blocked() {
        *host.menus() = Menus::default();
        return None;
    }
    let search = group == Group::Search;
    let size = w.viewport_size();
    let height = f32::from(size.height) - HEIGHT;
    let items = host.filtered(group, cx);
    let widest = items
        .iter()
        .filter_map(Entry::opens)
        .map(Branch::width)
        .fold(0., f32::max);
    let place = Placement::new(group, f32::from(size.width), widest);
    let menu = host.menus();
    menu.root.cursor = menu.root.cursor.min(items.len().saturating_sub(1));
    let overlay = div()
        .absolute()
        .top(px(HEIGHT))
        .bottom_0()
        .left_0()
        .right_0()
        .occlude()
        .child(
            div()
                .absolute()
                .inset_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|v, _, w, cx| v.close_menu(w, cx)),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|v, _, w, cx| v.close_menu(w, cx)),
                ),
        );
    let p = palette();
    if let (Some(x), Some(branch)) = (menu.toolbar_x, menu.child) {
        let width = branch.width();
        let left = (x - width / 2.)
            .min(f32::from(size.width) - width - MARGIN)
            .max(MARGIN);
        let top = controls::TOOLBAR_HEIGHT;
        let choices = host.children(group, branch);
        let list = List {
            group,
            nested: true,
            flip: false,
            max_height: height - top - 2. * (PAD + MARGIN),
        };
        return Some(overlay.child(panel(left, top, width).child(list.render(
            choices,
            host.menus(),
            cx,
        ))));
    }
    let mut root = panel(place.left, if search { 14. } else { 2. }, place.width);
    if let Some(input) = &menu.search {
        // Keep the search and its scroll position intact while choosing an option.
        if let Some(branch) = menu.child {
            if branch == Branch::Appearance {
                let left = (f32::from(size.width) - theme::PICKER_WIDTH) / 2.;
                return Some(overlay.child(appearance(menu, left, 14., cx)));
            }
            let title = items.get(menu.root.cursor)?.name.clone();
            let choices = host.children(group, branch);
            let list = List {
                group,
                nested: true,
                flip: false,
                max_height: height - 90.,
            };
            let header = div()
                .id("back-to-search")
                .flex()
                .items_center()
                .h(px(38.))
                .gap(px(8.))
                .px(px(8.))
                .rounded(px(5.))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(p.track)))
                .child(icon(Icon::ChevronLeft, p.muted, 14.))
                .child(
                    div()
                        .text_color(rgb(p.muted))
                        .child(tr("shell-search-commands")),
                )
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .on_click(cx.listener(|v, _, w, cx| v.back(w, cx)));
            return Some(
                overlay.child(
                    root.child(header)
                        .child(list.render(choices, host.menus(), cx)),
                ),
            );
        }
        root = root.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(43.))
                .px(px(5.))
                .child(
                    div()
                        .text_color(rgb(p.muted))
                        .child(tr("shell-search-commands")),
                )
                .child(div().h(px(32.)).flex_1().child(input.clone()))
                .child(
                    div()
                        .id("close-search")
                        .cursor_pointer()
                        .p(px(5.))
                        .rounded(px(5.))
                        .hover(|d| d.bg(rgb(p.track)))
                        .child(icon(Icon::Close, p.muted, 16.))
                        .on_click(cx.listener(|v, _, w, cx| v.close_menu(w, cx))),
                ),
        );
    }
    let list = List {
        group,
        nested: false,
        flip: place.flip,
        max_height: (height - if search { 100. } else { 30. }).min(ROW * 14.),
    };
    let mut overlay = overlay.child(root.child(list.render(items, menu, cx)));
    if let Some(branch) = menu.child {
        let left = place.child_left(branch.width());
        let anchor = 2. + menu.root.cursor as f32 * ROW + f32::from(menu.root.scroll.offset().y);
        let top = |h: f32| anchor.min(height - h - MARGIN).max(2.);
        let child = if branch == Branch::Appearance {
            appearance(menu, left, top(376.), cx)
        } else {
            let choices = host.children(group, branch);
            let max_height = (height - 2. * (PAD + MARGIN)).min(ROW * choices.len() as f32);
            let list = List {
                group,
                nested: true,
                flip: false,
                max_height,
            };
            panel(left, top(max_height + 2. * PAD), branch.width()).child(list.render(
                choices,
                host.menus(),
                cx,
            ))
        };
        overlay = overlay.child(child);
    }
    Some(overlay)
}

#[cfg(test)]
mod tests {
    use super::{Branch, Group, MARGIN, Placement};

    #[test]
    fn both_panels_fit_without_moving_the_parent() {
        for width in [810., 950., 1024., 1280., 1920.] {
            for (group, widest) in [
                (Group::View, Branch::Result),
                (Group::Settings, Branch::Appearance),
                (Group::Task, Branch::Filters),
                (Group::File, Branch::Encoding),
            ] {
                let placement = Placement::new(group, width, widest.width());
                assert!(
                    placement.left >= MARGIN && placement.left + placement.width <= width - MARGIN
                );
                for child in [widest.width(), 208.] {
                    let left = placement.child_left(child);
                    assert!(left >= MARGIN && left + child <= width - MARGIN);
                    assert!(
                        left + child <= placement.left + 1.
                            || left >= placement.left + placement.width - 1.
                    );
                }
            }
        }
    }
}
