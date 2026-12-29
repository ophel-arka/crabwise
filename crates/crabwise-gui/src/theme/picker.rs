use super::{ACCENTS, CURRENT, GapStyle, Settings, accent, palette};
use crate::{
    controls::tooltip,
    i18n::tr,
    icons::{Icon, icon},
};
use gpui::{prelude::*, *};

fn swatch_name(index: usize) -> &'static str {
    crate::i18n::message(ACCENTS[index].0)
}

/// A miniature code view previews the two surfaces with the selected accent.
fn preview(candidate: Settings) -> Div {
    let p = candidate.palette();
    let a = candidate.accent();
    let bar = |width, color| div().w(px(width)).h(px(4.)).rounded(px(2.)).bg(rgb(color));
    div()
        .w_full()
        .h(px(58.))
        .rounded(px(6.))
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(rgb(p.paper))
        .border_1()
        .border_color(rgb(p.border))
        .child(
            div()
                .h(px(16.))
                .flex()
                .items_center()
                .gap(px(5.))
                .px(px(7.))
                .bg(rgb(p.panel))
                .child(bar(22., a.color))
                .child(bar(15., p.thumb))
                .child(bar(19., p.thumb)),
        )
        .child(
            div()
                .h(px(13.))
                .flex()
                .items_center()
                .gap(px(4.))
                .pl(px(12.))
                .child(bar(24., p.keyword))
                .child(bar(48., p.muted)),
        )
        .child(
            div()
                .h(px(13.))
                .flex()
                .items_center()
                .gap(px(4.))
                .bg(rgb(a.tint))
                .pl(px(20.))
                .child(bar(43., a.color))
                .child(bar(29., p.muted)),
        )
        .child(
            div()
                .h(px(13.))
                .flex()
                .items_center()
                .pl(px(12.))
                .child(bar(57., p.muted)),
        )
}

fn option<V: 'static>(
    id: (&'static str, usize),
    candidate: Settings,
    selected: bool,
    focused: bool,
    title: &'static str,
    sample: Div,
    cx: &mut Context<V>,
) -> impl IntoElement {
    let a = accent();
    let p = palette();
    div()
        .id(id)
        .flex_1()
        .flex()
        .flex_col()
        .gap(px(5.))
        .p(px(6.))
        .rounded(px(9.))
        .border_1()
        .border_color(rgb(if focused {
            p.ink
        } else if selected {
            a.color
        } else {
            p.border
        }))
        .bg(rgb(if selected { a.tint } else { p.panel }))
        .cursor_pointer()
        .hover(|d| d.border_color(rgb(accent().color)))
        .child(sample)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .justify_center()
                .text_color(rgb(if selected { a.color } else { p.ink }))
                .when(selected, |d| d.child(icon(Icon::Tick, a.color, 14.)))
                .child(title),
        )
        .on_click(cx.listener(move |_, _, _, cx| {
            CURRENT.set(candidate);
            cx.notify();
        }))
}

pub const PICKER_ITEMS: usize = 2 + ACCENTS.len() + GapStyle::ALL.len();
pub const PICKER_WIDTH: f32 = 332.;

// Keep keyboard order identical to the preview rows.
fn candidate(index: usize) -> Settings {
    let mut prefs = CURRENT.get();
    if index < 2 {
        prefs.dark = index == 1;
    } else if index < 2 + ACCENTS.len() {
        prefs.accent = index - 2;
    } else {
        prefs.gaps = GapStyle::ALL[index - 2 - ACCENTS.len()];
    }
    prefs
}

pub fn apply_picker(index: usize) {
    CURRENT.set(candidate(index));
}

pub fn picker<V: 'static>(
    cx: &mut Context<V>,
    focus: Option<usize>,
    close: fn(&mut V, &mut Window, &mut Context<V>),
) -> Div {
    let p = palette();
    div()
        .w(px(PICKER_WIDTH))
        .occlude()
        .flex()
        .flex_col()
        .p(px(13.))
        .gap(px(9.))
        .rounded(px(12.))
        .border_1()
        .border_color(rgb(p.border))
        .shadow_lg()
        .bg(rgb(p.paper))
        .text_color(rgb(p.ink))
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_size(px(16.)).child(tr("controls-appearance")))
                .child(
                    div()
                        .id("close-appearance")
                        .size(px(24.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(|d| d.bg(rgb(accent().tint)))
                        .child(icon(Icon::Close, p.muted, 15.))
                        .on_click(cx.listener(move |v, _, w, cx| close(v, w, cx))),
                ),
        )
        .child(appearance(cx, focus))
}

/// Shared controls for the compact menu and the full settings page.
pub fn appearance<V: 'static>(cx: &mut Context<V>, focus: Option<usize>) -> Div {
    let prefs = CURRENT.get();
    let a = accent();
    let p = palette();
    let mut modes = div().flex().gap(px(10.));
    for (dark, title) in [(false, tr("controls-light")), (true, tr("controls-dark"))] {
        let candidate = candidate(usize::from(dark));
        let selected = prefs.dark == dark;
        modes = modes.child(option(
            ("mode", usize::from(dark)),
            candidate,
            selected,
            focus == Some(usize::from(dark)),
            title,
            preview(candidate),
            cx,
        ));
    }
    let mut accents = div().flex().justify_between().items_center();
    for i in 0..ACCENTS.len() {
        let candidate = candidate(i + 2);
        let selected = i == prefs.accent;
        let color = candidate.accent().color;
        accents = accents.child(
            div()
                .id(("accent", i))
                .size(px(38.))
                .rounded_full()
                .border_2()
                .border_color(rgb(if focus == Some(i + 2) {
                    p.ink
                } else if selected {
                    color
                } else {
                    p.paper
                }))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |d| d.border_color(rgb(color)))
                .tooltip(tooltip(swatch_name(i)))
                .child(
                    div()
                        .size(px(28.))
                        .rounded_full()
                        .bg(rgb(color))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(selected, |d| d.child(icon(Icon::Tick, p.paper, 17.))),
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    CURRENT.set(candidate);
                    cx.notify();
                })),
        );
    }
    let mut gaps = div().flex().gap(px(6.)).text_size(px(12.));
    for (i, style) in GapStyle::ALL.into_iter().enumerate() {
        let sample = div()
            .flex()
            .w_full()
            .h(px(23.))
            .rounded(px(4.))
            .overflow_hidden()
            .bg(rgb(p.gap))
            .child(style.surface());
        gaps = gaps.child(option(
            ("gap-style", i),
            candidate(2 + ACCENTS.len() + i),
            style == prefs.gaps,
            focus == Some(2 + ACCENTS.len() + i),
            crate::i18n::message(style.name()),
            sample,
            cx,
        ));
    }
    div()
        .flex()
        .flex_col()
        .gap(px(9.))
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(modes)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .mt(px(3.))
                .child(tr("controls-accent-color"))
                .child(
                    div()
                        .text_color(rgb(a.color))
                        .child(swatch_name(prefs.accent)),
                ),
        )
        .child(accents)
        .child(tr("controls-alignment-gaps"))
        .child(gaps)
        .child(
            div()
                .flex()
                .justify_between()
                .text_color(rgb(p.muted))
                .text_size(px(12.))
                .child(tr("controls-toggle-light-dark"))
                .child("Ctrl+Shift+T"),
        )
}
