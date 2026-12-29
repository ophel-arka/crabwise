//! Read-only byte viewer. Keep file I/O and alignment off the window thread.
use super::*;
use controls::{bytes, panel_button as button};
use crabwise_core::binary::{Alignment, Kind};
use crabwise_gui::hex::{Hex, ascii};
use icons::Icon;

use inspect::{FileLoad, FilePair, Inspect, Panel};
mod actions;
mod layout;
#[cfg(test)]
pub(crate) mod smoke;

pub(super) struct HexView {
    panel: Panel,
    paths: [PathBuf; 2],
    alignment: Alignment,
    model: Option<Hex>,
    load: FileLoad,
    width: usize,
    reveal: bool,
    address: Entity<field::Field>,
    jumping: Option<usize>,
    invalid: bool,
}

impl FilePair for HexView {
    fn loader(&mut self) -> &mut FileLoad {
        &mut self.load
    }
}

impl HexView {
    pub(super) fn new(
        paths: [PathBuf; 2],
        alignment: Alignment,
        from_folders: bool,
        owner: WeakEntity<Workspace>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            panel: Panel::new(owner, from_folders, cx),
            paths,
            alignment,
            model: None,
            load: FileLoad::default(),
            width: 16,
            reveal: false,
            address: cx.new(field::Field::new),
            jumping: None,
            invalid: false,
        };
        view.reload(None, cx);
        view
    }

    fn reload(&mut self, keep: Option<(usize, usize)>, cx: &mut Context<Self>) {
        self.model = None;
        self.jumping = None;
        let mode = self.alignment;
        self.load_pair(
            move |paths, op| Hex::open(paths, mode, op),
            move |v, mut model| {
                if let Some((side, offset)) = keep
                    && let Some(col) = model.pair.diff.column_for(side, offset)
                {
                    model.select(col, side);
                }
                v.model = Some(model);
                v.reveal = true;
            },
            cx,
        );
    }

    fn selected(&self) -> Option<(usize, usize)> {
        let m = self.model.as_ref()?;
        Some((m.side, m.current()?.offsets[m.side]?))
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        self.alignment = match self.alignment {
            Alignment::Auto => Alignment::Position,
            Alignment::Position => Alignment::Auto,
        };
        self.reload(self.selected(), cx);
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(m) = &mut self.model {
            m.navigate(forward);
            self.reveal = true;
            cx.notify();
        }
    }

    fn show_jump(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some((side, offset)) = self.selected() else {
            return;
        };
        self.jumping = Some(side);
        self.invalid = false;
        self.address.update(cx, |f, cx| {
            f.text = format!("{offset:08X}");
            f.select_all(w, cx);
        });
        cx.notify();
    }

    fn jump(&mut self, cx: &mut Context<Self>) {
        if let (Some(m), Some(side)) = (&mut self.model, self.jumping) {
            if m.seek(side, &self.address.read(cx).text) {
                self.jumping = None;
                self.panel.focus_next = true;
                self.reveal = true;
            } else {
                self.invalid = true;
            }
            cx.notify();
        }
    }

    fn copy(&self, address: bool, cx: &mut Context<Self>) {
        if let Some((side, offset)) = self.selected()
            && let Some(m) = &self.model
        {
            cx.write_to_clipboard(ClipboardItem::new_string(if address {
                format!("0x{offset:08X}")
            } else {
                format!("{:02X}", m.pair.data[side][offset])
            }));
        }
    }

    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let ctrl = k.modifiers.control || k.modifiers.platform;
        let key = k.key.as_str();
        if self.jumping.is_some() {
            match key {
                "escape" => {
                    self.jumping = None;
                    self.panel.focus_next = true;
                }
                "enter" => self.jump(cx),
                _ => return,
            }
        } else {
            match key {
                "up" if k.modifiers.alt => self.leave(cx),
                "escape" => self.cancel(cx),
                _ => {
                    let Some(m) = &mut self.model else {
                        return;
                    };
                    let col = m.column;
                    let page = (f32::from(
                        self.panel
                            .scroll
                            .0
                            .borrow()
                            .base_handle
                            .bounds()
                            .size
                            .height,
                    ) / settings::row_height())
                    .max(1.) as usize
                        * self.width;
                    let next = match key {
                        "left" => col.saturating_sub(1),
                        "right" => col + 1,
                        "up" => col.saturating_sub(self.width),
                        "down" => col + self.width,
                        "pageup" => col.saturating_sub(page),
                        "pagedown" => col + page,
                        "home" if ctrl => 0,
                        "end" if ctrl => m.pair.diff.columns.saturating_sub(1),
                        "home" => col / self.width * self.width,
                        "end" => (col / self.width + 1) * self.width - 1,
                        "tab" => col,
                        _ => return,
                    };
                    m.select(next, if key == "tab" { 1 - m.side } else { m.side });
                    self.panel
                        .scroll
                        .scroll_to_item(m.column / self.width, ScrollStrategy::Nearest);
                }
            }
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
}
