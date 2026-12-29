use super::*;
use Choice::*;
use commands::{Entry as Item, Group::*};
use inspect::Command::{self, Local};

#[derive(Clone, Copy)]
pub(crate) enum Choice {
    Copy(bool),
    Step(bool),
    Jump,
    Align,
}

impl Inspect for HexView {
    type Local = Choice;
    const MODE: inspect::Mode = inspect::Mode::Hex;
    fn panel(&self) -> &Panel {
        &self.panel
    }
    fn panel_mut(&mut self) -> &mut Panel {
        &mut self.panel
    }
    fn paths(&self) -> &[PathBuf; 2] {
        &self.paths
    }
    fn busy(&self) -> bool {
        self.load.busy()
    }
    fn set_paths(&mut self, files: &[PathBuf], side: usize, cx: &mut Context<Self>) {
        match files {
            [a, b] => self.paths = [a.clone(), b.clone()],
            [p] => {
                self.paths[side] = p.clone();
            }
            _ => {
                self.load.error = "Choose one or two files".into();
                cx.notify();
                return;
            }
        }
        self.reload(None, cx);
    }

    fn modal(&self) -> bool {
        self.jumping.is_some()
    }
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.reload(self.selected(), cx);
    }

    fn swap(&mut self, cx: &mut Context<Self>) {
        let keep = self.selected().map(|(side, offset)| (1 - side, offset));
        self.paths.swap(0, 1);
        self.reload(keep, cx);
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.load.cancel(cx);
    }

    fn options(&self, rows: &mut Vec<Item<Command<Choice>>>) {
        let changes = self
            .model
            .as_ref()
            .is_some_and(|m| !m.pair.diff.changes.is_empty());
        let selected = self.selected().is_some();
        rows.extend([
            Item::new(Edit, tr("inspect-copy-byte"), "Ctrl+C", Local(Copy(false)))
                .enabled(selected),
            Item::new(
                Edit,
                tr("inspect-copy-offset"),
                "Ctrl+Shift+C",
                Local(Copy(true)),
            )
            .enabled(selected),
            Item::new(View, tr("hex-go-to-hex-offset"), "Ctrl+G", Local(Jump)).enabled(selected),
            Item::new(
                Task,
                tr("controls-previous-change"),
                "Shift+F7",
                Local(Step(false)),
            )
            .enabled(changes),
            Item::new(Task, tr("controls-next-change"), "F7", Local(Step(true))).enabled(changes),
            Item::new(Task, tr("hex-auto-align"), "", Local(Align))
                .checked(self.alignment == Alignment::Auto),
        ]);
    }

    fn run(&mut self, choice: Choice, w: &mut Window, cx: &mut Context<Self>) {
        match choice {
            Copy(address) => self.copy(address, cx),
            Step(next) => self.step(next, cx),
            Jump => self.show_jump(w, cx),
            Align => self.toggle(cx),
        }
    }
}
