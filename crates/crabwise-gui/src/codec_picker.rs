//! Encoding choices shared by document headers and the merge result.
use super::*;
use crabwise_core::Encoding;

#[derive(Clone, Copy)]
pub(super) struct Picker {
    pub side: usize,
    pub output: bool,
    more: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Action {
    Show(Picker),
    Choose(Option<Encoding>),
    Hex,
    Cancel,
}

#[cfg(windows)]
fn system_encodings() -> [Option<Encoding>; 2] {
    use std::sync::OnceLock;
    use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};
    static PAGES: OnceLock<[Option<Encoding>; 2]> = OnceLock::new();
    *PAGES.get_or_init(|| {
        let pages = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey(r"SYSTEM\CurrentControlSet\Control\Nls\CodePage")
            .ok();
        ["ACP", "OEMCP"].map(|key| {
            pages
                .as_ref()?
                .get_value::<String, _>(key)
                .ok()?
                .parse()
                .ok()
        })
    })
}

/// File errors include the input path. Keep a direct way to retry even
/// when no document was decoded and the grid could not be constructed.
pub(super) fn retry<T: 'static, const N: usize>(
    message: &str,
    paths: [&std::path::Path; N],
    open: impl Fn(&mut T, usize, &mut Window, &mut Context<T>) + 'static,
    cx: &mut Context<T>,
) -> Option<Stateful<Div>> {
    let side = paths.iter().position(|p| {
        !p.as_os_str().is_empty() && message.starts_with(&format!("{}: ", p.display()))
    })?;
    Some(
        controls::panel_button("retry-encoding", tr("controls-reopen-with-encoding"), None)
            .on_click(cx.listener(move |v, _, w, cx| open(v, side, w, cx))),
    )
}

#[cfg(test)]
thread_local! {
    static OPTION_POINTS: std::cell::RefCell<std::collections::HashMap<String, Point<Pixels>>> =
        std::cell::RefCell::default();
}

#[cfg(test)]
pub(super) fn option_point(name: &str) -> Result<Point<Pixels>, String> {
    OPTION_POINTS
        .with_borrow_mut(|points| points.remove(name))
        .ok_or_else(|| format!("missing encoding option {name}"))
}

pub(super) fn button<T: 'static>(
    side: usize,
    encoding: Option<Encoding>,
    open: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
    cx: &mut Context<T>,
) -> Stateful<Div> {
    let p = palette();
    let label = encoding.map_or(tr("controls-automatic"), Encoding::label);
    let compact = match encoding {
        Some(Encoding::Utf16LeNoBom) => "UTF-16 LE",
        Some(Encoding::Utf16BeNoBom) => "UTF-16 BE",
        _ => label,
    };
    div()
        .id(("encoding", side))
        .flex_none()
        .flex()
        .items_center()
        .h(px(24.))
        .px(px(6.))
        .text_size(px(12.))
        .text_color(rgb(p.muted))
        .bg(rgb(p.paper))
        .border_1()
        .border_color(rgb(p.border))
        .rounded(px(5.))
        .cursor_pointer()
        .hover(|d| d.border_color(rgb(accent().color)).text_color(rgb(p.ink)))
        .child(format!("{compact} ▾"))
        .tooltip(controls::tooltip(format!(
            "{} · {label}",
            tr("merge-encoding")
        )))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |v, _, w, cx| {
            cx.stop_propagation();
            open(v, w, cx)
        }))
}

impl Picker {
    pub fn input(side: usize) -> Self {
        Self {
            side,
            output: false,
            more: false,
        }
    }
    pub fn result() -> Self {
        Self {
            side: 3,
            output: true,
            more: false,
        }
    }

    pub fn render<T: 'static>(
        self,
        current: Option<Encoding>,
        can_convert: bool,
        can_hex: bool,
        handle: fn(&mut T, Self, Action, &mut Window, &mut Context<T>),
        cx: &mut Context<T>,
    ) -> Div {
        use Encoding::*;
        let p = palette();
        let option = |name: String, selected: bool, action: Action| {
            let button = div();
            #[cfg(test)]
            let button = {
                let key = name.clone();
                button.on_children_prepainted(move |children, _, _| {
                    if let Some(label) = children.first() {
                        OPTION_POINTS.with_borrow_mut(|p| p.insert(key.clone(), label.center()));
                    }
                })
            };
            button
                .id(SharedString::from(name.clone()))
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .justify_center()
                .h(px(30.))
                .rounded(px(5.))
                .cursor_pointer()
                .border_1()
                .border_color(rgb(if selected { accent().color } else { p.border }))
                .bg(rgb(if selected { accent().tint } else { p.paper }))
                .hover(|d| d.border_color(rgb(accent().color)).bg(rgb(accent().tint)))
                .child(name)
                .on_click(cx.listener(move |v, _, w, cx| {
                    cx.stop_propagation();
                    handle(v, self, action, w, cx)
                }))
        };
        let row = || div().flex().flex_none().gap(px(7.));
        let head = |name: &'static str| {
            div()
                .mt(px(3.))
                .text_color(rgb(p.muted))
                .text_size(px(12.))
                .child(name)
        };
        let canonical = |e: Encoding| {
            if self.output {
                e
            } else {
                match e {
                    Utf8Bom => Utf8,
                    Utf16Le => Utf16LeNoBom,
                    Utf16Be => Utf16BeNoBom,
                    other => other,
                }
            }
        };
        let choice = |e: Encoding| {
            option(
                match (self.output, e) {
                    (false, Utf16LeNoBom) => "UTF-16 LE".into(),
                    (false, Utf16BeNoBom) => "UTF-16 BE".into(),
                    (true, Utf16LeNoBom) => format!("UTF-16 LE · {}", tr("controls-no-bom")),
                    (true, Utf16BeNoBom) => format!("UTF-16 BE · {}", tr("controls-no-bom")),
                    _ => e.label().into(),
                },
                current.map(canonical) == Some(e),
                Action::Choose(Some(e)),
            )
        };
        let pair = |a, b| row().child(choice(a)).child(choice(b));
        let switch = |output| {
            Action::Show(Self {
                output,
                more: false,
                ..self
            })
        };
        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(17.))
            .w(px(440.))
            .bg(rgb(p.panel))
            .rounded(px(11.))
            .shadow_lg()
            .text_size(px(13.))
            .text_color(rgb(p.ink));
        if can_convert {
            card = card.child(
                row()
                    .child(option(
                        tr("controls-reopen-with-encoding").into(),
                        !self.output,
                        switch(false),
                    ))
                    .child(option(
                        tr("controls-save-with-encoding").into(),
                        self.output,
                        switch(true),
                    )),
            );
        } else {
            card = card.child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(16.))
                    .child(if self.output {
                        tr("controls-save-with-encoding")
                    } else {
                        tr("controls-reopen-with-encoding")
                    }),
            );
        }
        card = card.child(head(if self.output {
            tr("controls-output-encoding-hint")
        } else {
            tr("controls-input-encoding-hint")
        }));
        if self.more {
            card = card
                .child(head(tr("controls-europe")))
                .child(pair(Windows1250, Windows1251))
                .child(row().child(choice(Latin9)))
                .child(head("DOS"))
                .child(pair(Cp850, Cp437))
                .child(head(tr("controls-japan-and-china")))
                .child(pair(ShiftJis, Gb18030));
        } else {
            card = if self.output {
                card.child(pair(Utf8, Utf8Bom))
                    .child(pair(Utf16Le, Utf16Be))
            } else {
                card.child(
                    row()
                        .child(option(
                            tr("controls-automatic").into(),
                            current.is_none(),
                            Action::Choose(None),
                        ))
                        .child(choice(Utf8)),
                )
            };
            card = card
                .child(pair(Utf16LeNoBom, Utf16BeNoBom))
                .child(pair(Windows1252, Latin1));
            #[cfg(windows)]
            {
                let pages = system_encodings();
                if pages.iter().any(Option::is_some) {
                    let mut shortcuts = row();
                    for (name, page) in [tr("controls-system-ansi"), tr("controls-system-oem")]
                        .into_iter()
                        .zip(pages)
                    {
                        if let Some(e) = page {
                            shortcuts = shortcuts.child(option(
                                format!("{name} ({})", e.label()),
                                false,
                                Action::Choose(Some(e)),
                            ));
                        }
                    }
                    card = card.child(shortcuts);
                }
            }
        }
        let mut footer = row().mt(px(5.)).child(option(
            if self.more {
                tr("controls-back")
            } else {
                tr("controls-more-encodings")
            }
            .into(),
            false,
            Action::Show(Self {
                more: !self.more,
                ..self
            }),
        ));
        if !self.output && can_hex {
            footer = footer.child(option(
                tr("controls-open-in-hex").into(),
                false,
                Action::Hex,
            ));
        }
        card =
            card.child(footer.child(option(tr("controls-cancel").into(), false, Action::Cancel)));
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(palette().overlay))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(card)
    }
}
