//! Path controls shared by all sessions. The editor never writes files.
use super::*;
use crate::{
    controls::tooltip,
    field::Field,
    icons::{Icon, icon},
};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Input(usize),
    Output,
}

pub enum Action {
    Edit,
    Copied,
    Missing,
}

pub fn full_path(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_owned())
}

fn typed_path(text: &str) -> Option<PathBuf> {
    // Windows Explorer's Copy as path includes double quotes.
    let text = text.trim();
    let value = text
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(text);
    (!value.is_empty()).then(|| full_path(Path::new(value)))
}

fn validate(path: &Path, target: Target) -> Result<(), &'static str> {
    match target {
        Target::Input(_) if !path.is_file() => Err(tr("controls-choose-an-existing-file")),
        Target::Output
            if path.file_name().is_none()
                || path.is_dir()
                || !path.parent().is_some_and(Path::is_dir) =>
        {
            Err(tr("controls-enter-a-file-name-in-an-existing-folder"))
        }
        _ => Ok(()),
    }
}

fn reveal(path: &Path, cx: &App) -> bool {
    if path.is_dir() {
        cx.open_with_system(path);
    } else if path.is_file() {
        cx.reveal_path(path);
    } else if let Some(dir) = path.parent().filter(|dir| dir.is_dir()) {
        // A newly chosen merge destination may not exist yet.
        cx.open_with_system(dir);
    } else {
        return false;
    }
    true
}

fn copy(path: &Path, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(path.display().to_string()));
}

fn small_button(id: &'static str, glyph: Icon, hint: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .size(px(24.))
        .rounded(px(5.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|d| d.bg(rgb(palette().track)))
        .child(icon(glyph, palette().muted, 15.))
        .tooltip(tooltip(hint.into()))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// Keep the filename clickable for the file chooser. At narrow widths the
/// editor exposes the same copy and reveal actions without crowding the name.
pub fn controls<T: 'static>(
    path: Option<&Path>,
    wide: bool,
    output: bool,
    handle: impl Fn(&mut T, Action, &mut Window, &mut Context<T>) + Copy + 'static,
    cx: &mut Context<T>,
) -> Div {
    path_controls(path, wide, output, false, handle, cx)
}

pub fn path_controls<T: 'static>(
    path: Option<&Path>,
    wide: bool,
    output: bool,
    folder: bool,
    handle: impl Fn(&mut T, Action, &mut Window, &mut Context<T>) + Copy + 'static,
    cx: &mut Context<T>,
) -> Div {
    let group = if wide && let Some(path) = path {
        location_controls(path, handle, cx)
    } else {
        div().flex().flex_none().items_center()
    };
    let tip = if folder {
        tr("inspect-edit-folder-path")
    } else if output {
        tr("controls-output-path-and-actions")
    } else if wide {
        tr("controls-edit-file-path")
    } else {
        tr("controls-file-path-and-actions")
    };
    let tip = path.map_or_else(
        || tip.to_string(),
        |path| format!("{tip}  ·  {}", full_path(path).display()),
    );
    group.child(
        small_button(
            "edit-path",
            if wide { Icon::Pencil } else { Icon::Down },
            tip,
        )
        .on_click(cx.listener(move |v, _, w, cx| {
            cx.stop_propagation();
            handle(v, Action::Edit, w, cx);
        })),
    )
}

/// Copy and reveal remain available for destinations fixed by the caller.
pub fn location_controls<T: 'static>(
    path: &Path,
    handle: impl Fn(&mut T, Action, &mut Window, &mut Context<T>) + Copy + 'static,
    cx: &mut Context<T>,
) -> Div {
    let path = full_path(path);
    let folder = path.clone();
    let tip = format!("{}  ·  {}", tr("controls-copy-full-path"), path.display());
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(1.))
        .child(
            small_button("copy-path", Icon::Copy, tip).on_click(cx.listener(move |v, _, w, cx| {
                cx.stop_propagation();
                copy(&path, cx);
                handle(v, Action::Copied, w, cx);
            })),
        )
        .child(
            small_button("reveal-path", Icon::Open, tr("controls-show-in-folder")).on_click(
                cx.listener(move |v, _, w, cx| {
                    cx.stop_propagation();
                    if !reveal(&folder, cx) {
                        handle(v, Action::Missing, w, cx);
                    }
                }),
            ),
        )
}

pub struct Editor {
    pub target: Target,
    folder: bool,
    title: &'static str,
    pub(super) field: Entity<Field>,
    message: Option<(&'static str, bool)>,
}

impl Editor {
    pub fn new<T: 'static>(
        target: Target,
        title: &'static str,
        path: Option<&Path>,
        w: &mut Window,
        cx: &mut Context<T>,
    ) -> Self {
        let field = cx.new(Field::new);
        field.update(cx, |field, cx| {
            if let Some(path) = path {
                field.text = full_path(path).display().to_string();
            }
            field.select_all(w, cx);
        });
        Self {
            target,
            folder: false,
            title,
            field,
            message: None,
        }
    }

    pub fn folder(mut self, is_folder: bool) -> Self {
        self.folder = is_folder;
        self
    }

    pub fn path(&mut self, cx: &App) -> Option<PathBuf> {
        let value = typed_path(&self.field.read(cx).text);
        let valid = match &value {
            Some(path) if self.folder && path.is_dir() => Ok(()),
            _ if self.folder => Err(tr("inspect-choose-an-existing-folder")),
            Some(path) => validate(path, self.target),
            None => Err(tr("controls-enter-a-file-path")),
        };
        if let Err(message) = valid {
            self.message = Some((message, true));
            return None;
        }
        value
    }

    pub fn render<T: 'static>(
        &self,
        get: fn(&mut T) -> Option<&mut Editor>,
        finish: fn(&mut T, bool, &mut Window, &mut Context<T>),
        cx: &mut Context<T>,
    ) -> Div {
        let output = self.target == Target::Output;
        let action = if self.folder {
            tr("inspect-open-folder")
        } else if output {
            tr("controls-set-destination")
        } else {
            tr("controls-open-file")
        };
        let row = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .h(px(33.))
                    .min_w_0()
                    .flex_1()
                    .child(self.field.clone()),
            )
            .children(
                [
                    (
                        true,
                        "copy-edited",
                        Icon::Copy,
                        tr("controls-copy-full-path"),
                    ),
                    (
                        false,
                        "show-edited",
                        Icon::Open,
                        tr("controls-show-in-folder"),
                    ),
                ]
                .into_iter()
                .map(|(copying, id, glyph, hint)| {
                    small_button(id, glyph, hint).on_click(cx.listener(move |v, _, _, cx| {
                        let Some(editor) = get(v) else { return };
                        editor.message = match typed_path(&editor.field.read(cx).text) {
                            None => Some((tr("controls-enter-a-file-path"), true)),
                            Some(path) if copying => {
                                copy(&path, cx);
                                Some((tr("controls-path-copied"), false))
                            }
                            Some(path) if !reveal(&path, cx) => {
                                Some((tr("controls-folder-not-found"), true))
                            }
                            _ => None,
                        };
                        cx.notify();
                    }))
                }),
            );
        let message = self.message.unwrap_or_else(|| {
            if self.folder {
                (tr("inspect-enter-a-path-or-drop-a-folder-here"), false)
            } else if output {
                (tr("controls-destination-hint"), false)
            } else {
                (tr("controls-enter-a-path-or-drop-a-file-here"), false)
            }
        });
        let commands = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.))
                    .text_color(rgb(if message.1 {
                        palette().minus
                    } else {
                        palette().muted
                    }))
                    .child(message.0),
            )
            .children(
                [
                    (false, "cancel-path", tr("controls-cancel")),
                    (true, "use-path", action),
                ]
                .into_iter()
                .map(|(apply, id, label)| {
                    div()
                        .id(id)
                        .flex_none()
                        .px(px(14.))
                        .py(px(8.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .bg(rgb(if apply {
                            accent().color
                        } else {
                            palette().panel
                        }))
                        .text_color(rgb(if apply {
                            palette().paper
                        } else {
                            palette().ink
                        }))
                        .hover(move |d| {
                            d.bg(rgb(if apply {
                                accent().hover
                            } else {
                                palette().track
                            }))
                        })
                        .child(label)
                        .on_click(cx.listener(move |v, _, w, cx| finish(v, apply, w, cx)))
                }),
            );
        controls::scrim().child(
            div()
                .w(px(718.))
                .flex()
                .flex_col()
                .p(px(18.))
                .gap(px(14.))
                .bg(rgb(palette().paper))
                .rounded(px(10.))
                .shadow_lg()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(16.))
                        .child(format!(
                            "{}  ·  {}",
                            self.title,
                            if self.folder {
                                tr("inspect-edit-folder-path")
                            } else if output {
                                tr("controls-output-path")
                            } else {
                                tr("controls-edit-file-path")
                            }
                        )),
                )
                .child(row)
                .child(commands)
                .on_drop(cx.listener(move |v, paths: &ExternalPaths, w, cx| {
                    let Some(editor) = get(v) else { return };
                    if let [file] = paths.paths() {
                        editor.field.update(cx, |f, cx| {
                            f.text = full_path(file).display().to_string();
                            f.select_all(w, cx);
                        });
                        editor.message = None;
                    } else {
                        editor.message = Some((
                            if editor.folder {
                                tr("inspect-drop-a-single-folder")
                            } else {
                                tr("controls-drop-a-single-file")
                            },
                            true,
                        ));
                    }
                    cx.stop_propagation();
                    cx.notify();
                })),
        )
    }
}

/// GPUI 0.3 only switches from keyboard to pointer mode for regular mouse
/// events. Native file drags synthesize the move *after* that check, so a
/// drop immediately following a key press would miss every hover hitbox.
/// Forward that first pointer position once, after normal drag dispatch.
pub fn drag_enter(_: &DragMoveEvent<ExternalPaths>, w: &mut Window, cx: &mut App) {
    if w.last_input_was_keyboard() {
        w.defer(cx, |w, cx| {
            if cx.has_active_drag() && w.last_input_was_keyboard() {
                let position = w.mouse_position();
                w.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position,
                        pressed_button: Some(MouseButton::Left),
                        ..Default::default()
                    }),
                    cx,
                );
            }
        });
    }
}

/// A drop-only layer shares the exact panel widths used by the headers, even
/// when no rows are loaded. It leaves pointer selection and wheel events alone.
pub fn drop_zones<T: 'static, const N: usize>(
    widths: [f32; N],
    order: [usize; N],
    receive: impl Fn(&mut T, usize, &[PathBuf], &mut Window, &mut Context<T>) + Copy + 'static,
    cx: &mut Context<T>,
) -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .children(widths.into_iter().zip(order).map(|(width, side)| {
            div()
                .w(px(width))
                .flex_none()
                .h_full()
                .drag_over::<ExternalPaths>(|d, _, _, _| {
                    d.border_2()
                        .border_color(rgb(accent().color))
                        .bg(rgba((accent().color << 8) | 0x20))
                })
                .on_drop(cx.listener(move |v, paths: &ExternalPaths, w, cx| {
                    cx.stop_propagation();
                    receive(v, side, paths.paths(), w, cx);
                }))
        }))
}

#[cfg(test)]
mod tests {
    use super::{Target, full_path, typed_path, validate};
    use std::path::Path;

    #[test]
    fn path_from_explorer_is_absolute_and_keeps_spaces_and_unicode() {
        let path = Path::new("two words").join("sauté 🦀.txt");
        let text = format!("  \"{}\"  ", path.display());
        let value = typed_path(&text).unwrap();
        assert!(value.is_absolute());
        assert_eq!(value, full_path(&path));
        assert_eq!(typed_path("  "), None);
        assert_eq!(typed_path("\"\""), None);
    }

    #[test]
    fn choosing_a_destination_does_not_require_or_create_an_input_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new result.txt");
        assert!(validate(&path, Target::Input(0)).is_err());
        assert!(validate(dir.path(), Target::Input(1)).is_err());
        assert!(validate(dir.path(), Target::Output).is_err());
        assert!(validate(&path, Target::Output).is_ok());
        assert!(!path.exists());
        std::fs::write(&path, "hello").unwrap();
        assert!(validate(&path, Target::Input(1)).is_ok());
        assert!(validate(&path, Target::Output).is_ok());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "hello");
    }
}
