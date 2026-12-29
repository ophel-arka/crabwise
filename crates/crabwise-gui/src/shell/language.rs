//! One language picker for Home, Settings and the five session screens.
use super::*;

pub(super) struct Picker {
    focus: FocusHandle,
    previous: Option<FocusHandle>,
    cursor: usize,
    scroll: ScrollHandle,
}

impl Workspace {
    pub(crate) fn show_languages(owner: &WeakEntity<Self>, w: &mut Window, cx: &mut App) {
        let owner = owner.clone();
        w.defer(cx, move |w, cx| {
            let _ = owner.update(cx, |v, cx| v.open_languages(w, cx));
        });
    }

    pub(super) fn open_languages(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.languages.is_some() {
            return;
        }
        let previous = w.focused(cx);
        let focus = cx.focus_handle();
        focus.focus(w, cx);
        let cursor = i18n::LANGUAGES
            .iter()
            .position(|l| l.code == i18n::locale())
            .unwrap_or_default();
        let scroll = ScrollHandle::new();
        scroll.scroll_to_item(cursor);
        self.languages = Some(Picker {
            focus,
            previous,
            cursor,
            scroll,
        });
        cx.notify();
    }

    pub(super) fn close_languages(
        &mut self,
        code: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(picker) = self.languages.take() else {
            return;
        };
        if let Some(code) = code
            && code != i18n::locale()
        {
            i18n::select(code);
            if let Screen::Diff(diff) = &self.screen {
                diff.update(cx, |v, cx| {
                    v.translate_message();
                    cx.notify();
                });
            }
            cx.refresh_windows();
        }
        if let Some(previous) = picker.previous {
            previous.focus(w, cx);
        }
        cx.notify();
    }

    fn language_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = &mut self.languages else {
            return;
        };
        let locales = i18n::LANGUAGES;
        let n = locales.len();
        let key = &e.keystroke;
        let index = picker.cursor;
        picker.cursor = match key.key.as_str() {
            "down" => (index + 1) % n,
            "up" => (index + n - 1) % n,
            "home" => 0,
            "end" => n - 1,
            "enter" | "space" => return self.close_languages(Some(locales[index].code), w, cx),
            "escape" => return self.close_languages(None, w, cx),
            _ => return,
        };
        picker.scroll.scroll_to_item(picker.cursor);
        cx.notify();
    }

    pub(super) fn render_languages(&self, picker: &Picker, cx: &mut Context<Self>) -> Div {
        let p = palette();
        let a = accent();
        let list = div()
            .id("languages")
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&picker.scroll)
            .children(i18n::LANGUAGES.iter().enumerate().map(|(i, lang)| {
                let selected = i18n::locale() == lang.code;
                div()
                    .id(("language", i))
                    .w_full()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(12.))
                    .p(px(10.))
                    .cursor_pointer()
                    .border_1()
                    .border_color(rgb(p.paper))
                    .rounded(px(6.))
                    .when(i == picker.cursor, |d| {
                        d.bg(rgb(a.tint)).border_color(rgb(a.color))
                    })
                    .hover(|d| d.bg(rgb(a.tint)))
                    .child(
                        div()
                            .w(px(18.))
                            .flex_none()
                            .when(selected, |d| d.child(icon(Icon::Tick, a.color, 16.))),
                    )
                    .child(div().flex_1().min_w_0().child(lang.name))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(p.muted))
                            .child(lang.code.to_ascii_uppercase()),
                    )
                    .on_click(
                        cx.listener(move |v, _, w, cx| v.close_languages(Some(lang.code), w, cx)),
                    )
            }));
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(p.overlay))
            .flex()
            .items_center()
            .justify_center()
            .font_family("Segoe UI")
            .text_size(px(14.))
            .text_color(rgb(p.ink))
            .track_focus(&picker.focus)
            .on_key_down(cx.listener(|v, e, w, cx| {
                cx.stop_propagation();
                w.prevent_default();
                v.language_key(e, w, cx);
            }))
            .child(div().absolute().inset_0().on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, w, cx| v.close_languages(None, w, cx)),
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(390.))
                    .max_h(relative(0.82))
                    .gap(px(12.))
                    .p(px(18.))
                    .occlude()
                    .border_1()
                    .border_color(rgb(p.border))
                    .rounded(px(10.))
                    .bg(rgb(p.paper))
                    .shadow_lg()
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .gap(px(12.))
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(19.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(tr("shell-language")),
                            )
                            .child(
                                controls::panel_button("close-language", "", Some(Icon::Close))
                                    .tooltip(controls::tooltip(tr("controls-cancel")))
                                    .on_click(
                                        cx.listener(|v, _, w, cx| v.close_languages(None, w, cx)),
                                    ),
                            ),
                    )
                    .child(list),
            )
    }
}
