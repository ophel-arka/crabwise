//! Virtualized delimited data comparison, with independent format and key controls.
use super::*;
use controls::panel_button as button;
use crabwise_core::table::{
    ColumnStatus, Columns, Config, Delimiter, Headers, Reason, Rows, Status,
};
use crabwise_gui::table::Grid;
use icons::Icon;

use inspect::{FileLoad, FilePair, Inspect, Panel};
mod actions;
mod layout;
#[cfg(test)]
pub(crate) mod smoke;

pub(super) struct TableView {
    panel: Panel,
    paths: [PathBuf; 2],
    cfg: Config,
    model: Option<Grid>,
    load: FileLoad,
    width: usize,
    filtered: bool,
    reveal: bool,
}
impl FilePair for TableView {
    fn loader(&mut self) -> &mut FileLoad {
        &mut self.load
    }
}

impl TableView {
    pub(super) fn new(
        paths: [PathBuf; 2],
        cfg: Config,
        from_folders: bool,
        owner: WeakEntity<Workspace>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            panel: Panel::new(owner, from_folders, cx),
            paths,
            cfg,
            model: None,
            load: FileLoad::default(),
            width: 16,
            reveal: false,
            filtered: false,
        };
        view.reload(cx);
        view
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.model = None;
        let cfg = self.cfg.clone();
        self.load_pair(
            move |paths, op| Grid::open(paths, &cfg, op),
            |v, mut model| {
                model.filter(v.filtered);
                v.model = Some(model);
                v.reveal = true;
            },
            cx,
        );
    }

    fn toggle_key(&mut self, j: usize, cx: &mut Context<Self>) {
        let Some(m) = &self.model else {
            return;
        };
        if m.data.columns[j].indices.contains(&None) {
            return;
        }
        if let Some(k) = m.data.keys.iter().position(|&i| i == j) {
            self.cfg.keys.remove(k);
        } else {
            // Prefer a stable name when both columns are uniquely labelled.
            let name = m.data.label(j, 0).filter(|n| {
                !n.is_empty()
                    && !n.starts_with('#')
                    && Some(*n) == m.data.label(j, 1)
                    && m.data.columns[j].status != ColumnStatus::Ambiguous
                    && m.data.by_name
            });
            self.cfg
                .keys
                .push(name.map_or_else(|| format!("#{}", j + 1), str::to_owned));
        }
        self.cfg.rows = Rows::Auto;
        self.reload(cx);
    }
    fn filter(&mut self, cx: &mut Context<Self>) {
        self.filtered = !self.filtered;
        if let Some(m) = &mut self.model {
            m.filter(self.filtered);
        }
        self.panel.scroll = UniformListScrollHandle::new();
        self.reveal = true;
        cx.notify();
    }
    fn page_columns(&mut self, next: bool, cx: &mut Context<Self>) {
        if let Some(m) = &mut self.model {
            let j = if next {
                m.column + self.width
            } else {
                m.column.saturating_sub(self.width)
            };
            m.select(m.slot, j, m.side);
            cx.notify();
        }
    }
    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(m) = &mut self.model {
            m.navigate(forward);
            self.reveal = true;
            cx.notify();
        }
    }

    fn copy(&self, cx: &mut Context<Self>) {
        if let Some(m) = &self.model
            && let Some(i) = m.selected()
            && let Some(cell) = m.data.cell(i, m.column, m.side)
        {
            cx.write_to_clipboard(ClipboardItem::new_string(cell.value.clone()));
        }
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let ctrl = k.modifiers.control || k.modifiers.platform;
        let key = k.key.as_str();
        match key {
            "up" if k.modifiers.alt => self.leave(cx),
            "escape" => self.cancel(cx),
            _ => {
                let Some(m) = &mut self.model else {
                    return;
                };
                let n = (f32::from(
                    self.panel
                        .scroll
                        .0
                        .borrow()
                        .base_handle
                        .bounds()
                        .size
                        .height,
                ) / settings::row_height())
                .max(1.) as usize;
                let (mut slot, mut col, mut side) = (m.slot, m.column, m.side);
                match key {
                    "left" => col = col.saturating_sub(1),
                    "right" => col += 1,
                    "up" => slot = slot.saturating_sub(1),
                    "down" => slot += 1,
                    "pageup" => slot = slot.saturating_sub(n),
                    "pagedown" => slot += n,
                    "home" if ctrl => slot = 0,
                    "end" if ctrl => slot = m.count(),
                    "home" => col = 0,
                    "end" => col = m.data.columns.len(),
                    "tab" => side = 1 - side,
                    _ => return,
                }
                m.select(slot, col, side);
                if m.count() > 0 {
                    self.panel
                        .scroll
                        .scroll_to_item(m.slot, ScrollStrategy::Nearest);
                }
            }
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
}
