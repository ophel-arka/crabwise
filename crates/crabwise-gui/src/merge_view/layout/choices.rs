//! Block decisions, quick picks and their toolbar and context menu.
use super::*;

use crabwise_core::merge::{ConflictKind, Origin};

pub(super) fn describe(m: &Review, index: usize) -> &'static str {
    let c = m.blocks()[index].choice();
    if c != Choice::Automatic {
        return decision(c);
    }
    match m.automatic_origin(index) {
        Some(Origin::Left) => tr("merge-auto-left"),
        Some(Origin::Right) => tr("merge-auto-right"),
        Some(Origin::Both) => tr("merge-auto-both"),
        _ => tr("merge-unchanged"),
    }
}

pub(in super::super) fn colors(choice: Choice) -> (u32, u32) {
    match choice {
        Choice::Pending => (palette().warn, palette().warn_bg),
        Choice::Manual => (palette().manual, palette().manual_bg),
        Choice::Pick(Resolution::Left) => (palette().left, palette().left_bg),
        Choice::Pick(Resolution::Right) => (palette().right, palette().right_bg),
        Choice::Pick(Resolution::Base) => (palette().base, palette().base_bg),
        Choice::Automatic => (palette().auto, palette().auto_bg),
        _ => (palette().mix, palette().mix_bg),
    }
}

pub(super) fn dot(color: u32) -> Div {
    div().size(px(8.)).flex_none().rounded_full().bg(rgb(color))
}

/// Document order for the two concatenating resolutions.
pub(super) fn source_order(choice: Choice) -> Option<[usize; 2]> {
    match choice {
        Choice::Pick(Resolution::Both) => Some([1, 2]),
        Choice::RightThenLeft => Some([2, 1]),
        _ => None,
    }
}

/// Keep each dot next to its source name in the toolbar, the context menu
/// and the result badge. Narrow toolbars use the localized initials.
pub(super) fn choice_content(choice: Choice, label: &'static str, color: u32) -> Div {
    let d = div().flex().gap(px(5.)).items_center().flex_none();
    if let Some([first, second]) = source_order(choice) {
        let side = |index| {
            let source = source_pick(index);
            let ink = colors(source).0;
            let name = if label.is_empty() {
                if index == 1 {
                    tr("controls-l")
                } else {
                    tr("controls-r")
                }
            } else {
                decision(source)
            };
            div()
                .flex()
                .gap(px(4.))
                .items_center()
                .child(dot(ink))
                .child(controls::label(name, ink))
        };
        return d
            .child(side(first))
            .child(icon(Icon::CopyRight, palette().muted, 13.))
            .child(side(second));
    }
    let d = match choice {
        Choice::Pick(Resolution::Combine) => d
            .child(dot(palette().left))
            .child(controls::label("+", palette().muted))
            .child(dot(palette().right)),
        Choice::Automatic => d.child(icon(Icon::Auto, palette().auto, 15.)),
        Choice::Pending => d.child(icon(Icon::Reload, palette().warn, 14.)),
        Choice::Manual => d.child(icon(Icon::Pencil, color, 14.)),
        _ => d.child(dot(color)),
    };
    d.when(!label.is_empty(), |d| {
        d.child(controls::label(label, color))
    })
}

impl MergeView {
    pub(in super::super) fn quick_choice(
        &self,
        index: usize,
        side: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let c = source_pick(side);
        let (fg, bg) = colors(c);
        let source = [
            tr("merge-use-base"),
            tr("merge-use-left"),
            tr("merge-use-right"),
        ][side];
        let empty = self.review.as_ref().is_some_and(|m| {
            m.sections()[m.blocks()[index].sections.clone()]
                .iter()
                .all(|section| {
                    let r = &section.ranges;
                    [&r.base, &r.left, &r.right][side].is_empty()
                })
        });
        let label = if empty {
            format!("{source} · {}", tr("merge-remove-block-from-result"))
        } else {
            source.to_owned()
        };
        div()
            .id(("apply-source", side))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .w(px(23.))
            .h(px(19.))
            .mx(px(3.))
            .rounded(px(4.))
            .border_1()
            .border_color(rgb(fg))
            .bg(rgb(palette().paper))
            .hover(move |d| d.bg(rgb(bg)))
            .child(icon(Icon::ApplyDown, fg, 14.))
            .tooltip(controls::tooltip(label))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.stop_propagation()),
            )
            .on_click(cx.listener(move |v, _, w, cx| {
                v.focus.focus(w, cx);
                v.active = index;
                v.pane = side;
                v.act(MergeCmd::Choose(c), w, cx);
                cx.stop_propagation();
            }))
    }

    pub(super) fn block_menu(
        &mut self,
        e: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        cx.stop_propagation();
        cx.notify();
        let Some(m) = &self.review else { return };
        let source = if connected::enabled() {
            self.compact_hit(m, e.position, w)
        } else {
            self.sources
                .hit(&self.source, e.position, m.input_rows())
                .map(|row| m.input_row(row).0)
        };
        let Some(index) = source.or_else(|| self.result_hit(m, e.position)) else {
            return;
        };
        self.show_menu(index, e.position, w, cx);
    }

    pub(super) fn show_menu(
        &mut self,
        index: usize,
        p: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.saving || self.dialog.is_some() {
            return;
        }
        self.active = index;
        self.editing = false;
        self.editor.reset_selection();
        self.input.release();
        self.menu = Some(p);
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(super) fn choices(&self, m: &Review, width: f32, cx: &mut Context<Self>) -> Div {
        let index = self.active;
        let b = &m.blocks()[index];
        let (fg, bg) = colors(b.choice());
        let output_action = |v: &mut Self, action, w: &mut Window, cx: &mut Context<Self>| {
            v.file_action(files::Target::Output, action, None, w, cx)
        };
        let output_controls = match self.req.output.as_deref() {
            Some(path) if self.git.is_some() => files::location_controls(path, output_action, cx),
            path => files::controls(path, width >= 1410., true, output_action, cx),
        };
        let mut d = div()
            .flex()
            .items_center()
            .h(px(CHOICES_HEIGHT))
            .flex_none()
            .gap(px(5.))
            .px(px(11.))
            .bg(rgb(palette().panel))
            .border_y_1()
            .border_color(rgb(palette().border))
            .child(
                controls::label(tr("merge-result"), palette().ink)
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD),
            )
            .child(codec_picker::button(
                3,
                Some(m.encoding()),
                |v: &mut Self, w, cx| v.act(MergeCmd::Encoding, w, cx),
                cx,
            ))
            .child(div().id("output-path").child(output_controls));
        let linked = settings::link_result_scroll();
        let mapped = settings::result_connected();
        for (id, icon, cmd, on, hint, key) in [
            (
                "link-scroll",
                Icon::Link,
                MergeCmd::LinkScroll,
                linked,
                if linked {
                    tr("merge-unlink-vertical-scrolling")
                } else {
                    tr("merge-link-vertical-scrolling")
                },
                "Ctrl+Shift+L",
            ),
            (
                "result-view",
                Icon::Connected,
                MergeCmd::ResultLayout,
                mapped,
                if mapped {
                    tr("merge-hide-result-connections")
                } else {
                    tr("merge-show-result-connections")
                },
                "Ctrl+Shift+U",
            ),
        ] {
            d = d.child(
                button(id, "", Some(icon), cmd, true, cx)
                    .when(on, |d| {
                        d.bg(rgb(accent().tint)).border_color(rgb(accent().color))
                    })
                    .tooltip(controls::tooltip(format!("{hint}  ·  {key}"))),
            );
        }
        if let Some(id) = b.conflict {
            let kind = if m.conflicts()[id - 1].kind == ConflictKind::Nearby {
                tr("merge-nearby")
            } else {
                tr("merge-direct")
            };
            let label = if width >= 1190. {
                format!("#{id}  ·  {kind}")
            } else {
                format!("#{id}")
            };
            d = d.child(chip(label, fg, bg));
        } else {
            d = d.child(chip(
                describe(m, index),
                fg,
                if m.automatic_origin(index).is_none() && b.choice() == Choice::Automatic {
                    palette().base_bg
                } else {
                    bg
                },
            ));
        }
        let count = self.auto_count;
        if count > 0 {
            d = d.child(
                button(
                    "next-auto",
                    if width > 1070. {
                        msg!(merge_automatic, count = count)
                    } else {
                        String::new()
                    },
                    Some(Icon::Auto),
                    MergeCmd::NextAuto(true),
                    true,
                    cx,
                )
                .bg(rgb(palette().auto_bg))
                .border_color(rgb(palette().auto_border))
                .tooltip(controls::tooltip(tr("merge-next-automatic-change-f8"))),
            );
        }
        d = d.child(div().flex_1());
        for (i, action) in choice_actions(m, index).enumerate() {
            let c = action.choice;
            let (ink, bg) = colors(c);
            let name = action.label;
            let long = source_order(c).is_some();
            let label = if (long && width < 1250.)
                || (width < 960. && matches!(c, Choice::Pick(_)))
                || (width < 1130.
                    && matches!(c, Choice::Pending | Choice::Pick(Resolution::Combine)))
            {
                ""
            } else {
                name
            };
            d = d.child(
                div()
                    .id(("choice", i))
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(31.))
                    .gap(px(5.))
                    .flex_none()
                    .px(px(if width < 1140. { 7. } else { 10. }))
                    .border_1()
                    .rounded(px(7.))
                    .border_color(rgb(if action.selected {
                        ink
                    } else {
                        palette().border
                    }))
                    .bg(rgb(bg))
                    .hover(move |d| d.border_color(rgb(ink)))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(choice_content(c, label, ink))
                    .tooltip(controls::tooltip(name))
                    .on_click(cx.listener(move |v, _, w, cx| v.act(MergeCmd::Choose(c), w, cx))),
            );
        }
        d.child(
            button(
                "edit",
                if width >= 1190. { tr("merge-edit") } else { "" },
                Some(Icon::Pencil),
                MergeCmd::Edit,
                true,
                cx,
            )
            .tooltip(controls::tooltip(tr("merge-edit-here"))),
        )
    }

    pub(super) fn context_menu(
        &self,
        m: &Review,
        p: Point<Pixels>,
        width: f32,
        height: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let index = self.active;
        let choices: Vec<_> = choice_actions(m, index).collect();
        let mut menu = div()
            .absolute()
            .flex()
            .flex_col()
            .p(px(5.))
            .w(px(229.))
            .top(px(f32::from(p.y)
                .min(height - ((choices.len() + 1) as f32 * 32. + 22.))
                .max(4.)))
            .left(px(f32::from(p.x).min(width - 238.).max(4.)))
            .bg(rgb(palette().paper))
            .border_1()
            .border_color(rgb(palette().border))
            .rounded(px(9.))
            .shadow_lg()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.stop_propagation()),
            );
        for (i, action) in choices.into_iter().enumerate() {
            let c = action.choice;
            let (ink, bg) = colors(c);
            menu = menu.child(
                div()
                    .id(("menu-choice", i))
                    .h(px(32.))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(10.))
                    .cursor_pointer()
                    .rounded(px(5.))
                    .hover(move |d| d.bg(rgb(bg)))
                    .child(choice_content(c, action.label, ink))
                    .when(action.selected, |d| {
                        d.child(div().flex_1()).child(icon(Icon::Tick, ink, 14.))
                    })
                    .on_click(cx.listener(move |v, _, w, cx| v.act(MergeCmd::Choose(c), w, cx))),
            );
        }
        menu = menu.child(button(
            "edit-context",
            tr("merge-edit-here"),
            Some(Icon::Pencil),
            MergeCmd::Edit,
            true,
            cx,
        ));
        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, _, cx| {
                    v.menu = None;
                    cx.notify();
                    cx.stop_propagation();
                }),
            )
            .on_mouse_down(MouseButton::Right, cx.listener(Self::block_menu))
            .child(menu)
    }
}
