//! Reusable controls shared by desktop sessions.
use super::*;
use crate::i18n::tr;
use crate::icons::{Icon, icon};

pub(super) fn panel_button(
    id: &'static str,
    title: impl Into<SharedString>,
    glyph: Option<Icon>,
) -> Stateful<Div> {
    let p = palette();
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .px(px(10.))
        .h(px(30.))
        .rounded(px(6.))
        .cursor_pointer()
        .border_1()
        .border_color(rgb(p.border))
        .bg(rgb(p.paper))
        .hover(|d| d.bg(rgb(accent().tint)).border_color(rgb(accent().color)))
        .when_some(glyph, |d, i| d.child(icon(i, p.muted, 15.)))
        .child(title.into())
}

pub(super) fn bytes(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{:.1} KiB", n as f64 / 1024.)
    } else {
        format!("{:.1} MiB", n as f64 / (1024. * 1024.))
    }
}

pub(super) const ALGORITHMS: [(Algorithm, &str); 4] = [
    (Algorithm::Standard, "controls-standard"),
    (Algorithm::Myers, "controls-myers"),
    (Algorithm::Patience, "controls-patience"),
    (Algorithm::Position, "controls-position"),
];

// Normally the loaded model supplies the profiles including custom grammars.
// Only an empty or failed session needs the fallback catalogue.
pub(super) fn session_profiles(library: &crabwise_io::grammars::Session) -> &[String] {
    if let Some(catalog) = library.cached() {
        return &catalog.names;
    }

    static NAMES: std::sync::LazyLock<Vec<String>> = std::sync::LazyLock::new(|| {
        crabwise_core::GrammarRegistry::default()
            .iter()
            .map(|g| g.name.clone())
            .collect()
    });
    &NAMES
}

pub(super) fn profile_names(profiles: &[String]) -> impl Iterator<Item = &str> {
    std::iter::once("auto").chain(profiles.iter().map(String::as_str))
}

pub(super) fn profile_label(name: &str) -> String {
    match name {
        "auto" => tr("controls-automatic"),
        "plain" => tr("controls-text"),
        "rust" => "Rust",
        "cpp" => "C/C++",
        "csharp" => "C#",
        "css" => "CSS",
        "dfm" => "DFM",
        "javascript" => "JavaScript",
        "typescript" => "TypeScript",
        "vb" => "Visual Basic",
        "reg" => tr("controls-registry"),
        "sql" => "SQL",
        "html" => "HTML",
        "cobol" => "COBOL",
        "xml" => "XML",
        "python" => "Python",
        "java" => "Java",
        "perl" => "Perl",
        "pascal" => "Pascal",
        "bash" => "Bash",
        other => other,
    }
    .into()
}

/// Shared modal background. Block clicks on the session beneath the dialog.
pub(super) fn scrim() -> Div {
    div()
        .absolute()
        .inset_0()
        .occlude()
        .bg(rgba(palette().overlay))
        .flex()
        .items_center()
        .justify_center()
}

pub(super) fn label(text: impl Into<SharedString>, color: u32) -> Div {
    div()
        .text_color(rgb(color))
        .whitespace_nowrap()
        .child(text.into())
}

pub(super) fn line_action(
    side: usize,
    item: Option<usize>,
) -> (Icon, &'static str, u32, &'static str) {
    let (glyph, key) = if side == 0 {
        (Icon::CopyRight, "→")
    } else {
        (Icon::CopyLeft, "←")
    };
    let title = match (side, item) {
        (0, Some(_)) => tr("controls-copy-line-to-right"),
        (0, None) => tr("controls-delete-right-line"),
        (_, Some(_)) => tr("controls-copy-line-to-left"),
        (_, None) => tr("controls-delete-left-line"),
    };
    let ink = if item.is_none() {
        palette().minus
    } else {
        accent().color
    };

    (glyph, title, ink, key)
}

pub(super) fn separator() -> Div {
    div()
        .flex_none()
        .h(px(22.))
        .w(px(1.))
        .bg(rgb(palette().border))
        .mx(px(3.))
}

#[cfg(all(test, feature = "dpi-tests"))]
thread_local! {
    pub(crate) static LAST_TOOLTIP: std::cell::RefCell<Option<SharedString>> = const { std::cell::RefCell::new(None) };
}

struct Tooltip(SharedString);
impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        #[cfg(all(test, feature = "dpi-tests"))]
        LAST_TOOLTIP.replace(Some(self.0.clone()));
        div()
            .rounded(px(6.))
            .bg(rgb(palette().ink))
            .text_color(rgb(palette().paper))
            .font_family("Segoe UI")
            .text_size(px(13.))
            .px(px(10.))
            .py(px(6.))
            .max_w(px(580.))
            .child(self.0.clone())
    }
}
pub(super) fn tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = text.into();
    move |_, cx| cx.new(|_| Tooltip(text.clone())).into()
}

pub(super) const TOOLBAR_HEIGHT: f32 = 46.;
pub(super) const TOOL_HEIGHT: f32 = 33.;
pub(super) const SOURCE_HEIGHT: f32 = 63.;

pub(super) fn toolbar(width: f32) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(TOOLBAR_HEIGHT))
        .px(px(if width < 960. { 8. } else { 15. }))
        .gap(px(if width < 960. { 3. } else { 5. }))
        .border_b_1()
        .border_color(rgb(palette().border))
}

pub(super) fn sources(rail: f32) -> Div {
    div()
        .flex()
        .items_center()
        .flex_none()
        .h(px(SOURCE_HEIGHT))
        .pr(px(rail))
        .bg(rgb(palette().panel))
        .border_b_1()
        .border_color(rgb(palette().border))
}

pub(super) struct Source {
    pub name: String,
    pub caption: String,
    pub meta: Option<String>,
    pub dirty: bool,
    pub glyph: Icon,
}

pub(super) fn source_header(
    d: Stateful<Div>,
    side: usize,
    width: f32,
    src: Source,
) -> Stateful<Div> {
    let Source {
        name,
        caption,
        meta,
        dirty,
        glyph,
    } = src;
    d.flex_none()
        .w(px(width))
        .min_w_0()
        .h_full()
        .flex()
        .items_center()
        .gap(px(11.))
        .px(px(16.))
        .when(side == 0, |d| {
            d.border_r_1().border_color(rgb(palette().border))
        })
        .cursor_pointer()
        .hover(|d| d.bg(rgb(accent().tint)))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .size(px(33.))
                .rounded(px(8.))
                .bg(rgb(if side == 0 {
                    palette().removed
                } else {
                    palette().added
                }))
                .child(icon(
                    glyph,
                    if side == 0 {
                        palette().minus
                    } else {
                        palette().plus
                    },
                    19.,
                )),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    label(name, palette().ink)
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(15.)),
                )
                .when(!caption.is_empty(), |d| {
                    d.child(
                        label(caption, palette().muted)
                            .truncate()
                            .text_ellipsis_start()
                            .text_size(px(12.)),
                    )
                }),
        )
        .when_some(
            meta.filter(|_| width >= if dirty { 485. } else { 425. }),
            |d, t| {
                d.child(label(t, palette().muted).text_size(px(if width < 485. {
                    11.
                } else {
                    12.
                })))
            },
        )
}

pub(super) fn tool_button(
    id: &'static str,
    glyph: Option<Icon>,
    title: impl Into<SharedString>,
    primary: bool,
    menu: bool,
) -> Stateful<Div> {
    let title = title.into();
    let fg = if primary {
        palette().paper
    } else {
        palette().ink
    };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(7.))
        .h(px(TOOL_HEIGHT))
        .px(px(if title.is_empty() { 8. } else { 11. }))
        .rounded(px(7.))
        .cursor_pointer()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(fg))
        .bg(rgb(if primary {
            accent().color
        } else {
            palette().paper
        }))
        .when(menu, |d| d.border_1().border_color(rgb(palette().border)))
        .hover(move |d| {
            d.bg(rgb(if primary {
                accent().hover
            } else {
                accent().tint
            }))
        })
        .when_some(glyph, |d, i| d.child(icon(i, fg, 17.)))
        .when(!title.is_empty(), |d| {
            d.child(label(title, fg).max_w(px(118.)).truncate())
        })
        .when(menu, |d| d.child(icon(Icon::Down, palette().muted, 12.)))
}

pub(super) fn navigation<V: 'static>(
    width: f32,
    current: Option<usize>,
    total: usize,
    empty: (&'static str, u32),
    step: fn(&mut V, bool, &mut Context<V>),
    cx: &mut Context<V>,
) -> Div {
    let p = palette();
    let mut nav = div().flex().flex_none().items_center().gap(px(5.));
    if total == 0 {
        return nav.child(
            label(empty.0, empty.1)
                .font_weight(FontWeight::SEMIBOLD)
                .mr(px(8.)),
        );
    }
    if width >= 1400. {
        nav = nav.child(div().text_color(rgb(p.muted)).child(tr("controls-change")));
    }
    for next in [false, true] {
        if next {
            let idx = current.map_or_else(|| "–".into(), |i| (i + 1).to_string());
            nav = nav.child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{idx} / {total}")),
            );
        }
        nav = nav.child(
            tool_button(
                if next { "next" } else { "prev" },
                Some(if next { Icon::Down } else { Icon::Up }),
                "",
                false,
                false,
            )
            .tooltip(tooltip(if next {
                tr("controls-next-change-f7")
            } else {
                tr("controls-previous-change-shift-plus-f7")
            }))
            .on_click(cx.listener(move |v, _, _, cx| {
                cx.stop_propagation();
                step(v, next, cx)
            })),
        );
    }
    nav
}

pub(super) fn layout_switch<T: 'static>(
    width: f32,
    current: ViewMode,
    unified: bool,
    select: fn(&mut T, ViewMode, &mut Window, &mut Context<T>),
    cx: &mut Context<T>,
) -> Div {
    let mut switch = div()
        .flex()
        .flex_none()
        .items_center()
        .p(px(2.))
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(palette().border))
        .bg(rgb(palette().panel));
    for (id, mode, glyph, name) in [
        (
            "side-by-side",
            ViewMode::SideBySide,
            Icon::SideBySide,
            tr("controls-side-by-side"),
        ),
        (
            "unified",
            ViewMode::Unified,
            Icon::Unified,
            tr("controls-unified"),
        ),
        (
            "connected",
            ViewMode::Connected,
            Icon::Connected,
            tr("controls-connected"),
        ),
    ] {
        if !unified && mode == ViewMode::Unified {
            continue;
        }
        let selected = current == mode;
        let ink = if selected {
            accent().color
        } else {
            palette().muted
        };
        switch = switch.child(
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .h(px(27.))
                .px(px(if width < 960. { 6. } else { 9. }))
                .rounded(px(5.))
                .cursor_pointer()
                .when(selected, |d| {
                    d.bg(rgb(accent().tint))
                        .border_1()
                        .border_color(rgb(accent().border))
                })
                .when(!selected, |d| {
                    d.hover(|d| d.bg(rgb(palette().hover_gutter)))
                })
                .child(icon(glyph, ink, 18.))
                .when(width >= 1520. || (selected && width >= 1250.), |d| {
                    d.child(label(name, ink).font_weight(FontWeight::SEMIBOLD))
                })
                .tooltip(tooltip(format!("{name}  ·  Ctrl+U")))
                .on_click(cx.listener(move |v, _, w, cx| select(v, mode, w, cx))),
        );
    }
    switch
}
