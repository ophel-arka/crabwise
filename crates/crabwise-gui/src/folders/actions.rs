use super::*;
use Choice::*;
use commands::{Entry as Item, Group::*};
use inspect::Command::{self, Local};

#[derive(Clone, Copy)]
pub(crate) enum Choice {
    Compare,
    Hex,
    Table,
    Options,
    Show(Filter),
    Expand(bool),
}

impl Inspect for FolderView {
    type Local = Choice;
    const MODE: inspect::Mode = inspect::Mode::Folders;
    fn panel(&self) -> &Panel {
        &self.panel
    }
    fn panel_mut(&mut self) -> &mut Panel {
        &mut self.panel
    }
    fn paths(&self) -> &[PathBuf; 2] {
        &self.config.roots
    }
    fn encoding(
        &self,
        side: usize,
    ) -> Option<(
        Option<crabwise_core::Encoding>,
        Option<crabwise_core::Encoding>,
    )> {
        self.config
            .text
            .as_ref()
            .map(|text| (text.encodings[side], None))
    }
    fn reopen(
        &mut self,
        side: usize,
        encoding: Option<crabwise_core::Encoding>,
        cx: &mut Context<Self>,
    ) {
        self.rules.encodings[side] = encoding;
        self.config.text = Some(self.rules.clone());
        self.scan(cx);
    }
    fn busy(&self) -> bool {
        self.jobs.busy()
    }
    fn modal(&self) -> bool {
        self.options.is_some()
    }
    fn swap(&mut self, cx: &mut Context<Self>) {
        self.config.roots.swap(0, 1);
        self.rules.encodings.swap(0, 1);
        if let Some(text) = &mut self.config.text {
            text.encodings = self.rules.encodings;
        }
        self.scan(cx);
    }
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.scan(cx);
    }

    fn set_paths(&mut self, paths: &[PathBuf], side: usize, cx: &mut Context<Self>) {
        match paths {
            [a, b] => self.config.roots = [a.clone(), b.clone()],
            [p] => self.config.roots[side] = p.clone(),
            _ => {
                self.message = "Choose one or two folders".into();
                cx.notify();
                return;
            }
        }
        if paths.len() == 2 {
            self.rules.encodings = [None; 2];
        } else {
            self.rules.encodings[side] = None;
        }
        self.rules.library = self.rules.library.fresh();
        Workspace::observe_files(&self.panel.owner, &self.rules.library, cx);
        if let Some(text) = &mut self.config.text {
            text.encodings = self.rules.encodings;
            text.library = self.rules.library.clone();
        }
        self.tree = Tree::new(self.tree.filter);
        self.panel.autoscroll = None;
        self.panel.scroll = UniformListScrollHandle::new();
        self.scan(cx);
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(token) = self.stop.take() {
            token.cancel();
            cx.notify();
        }
    }

    fn options(&self, rows: &mut Vec<Item<Command<Choice>>>) {
        use commands::Branch;
        let pair = !self.jobs.busy() && self.tree.can_open_hex();
        rows.extend([
            Item::new(Edit, tr("folders-comparison-options"), "", Local(Options)),
            Item::branch(View, tr("inspect-filter-by-status"), "", Branch::Filters),
            Item::new(View, tr("folders-expand-all"), "", Local(Expand(true))),
            Item::new(View, tr("folders-collapse-all"), "", Local(Expand(false))),
            Item::new(Task, tr("folders-open-diff"), "", Local(Compare))
                .enabled(self.tree.can_open() && !self.jobs.busy()),
            Item::new(Task, tr("hex-title"), "Ctrl+Enter", Local(Hex)).enabled(pair),
            Item::new(Task, tr("table-title"), "Ctrl+Shift+Enter", Local(Table)).enabled(pair),
        ]);
        for filter in [Filter::All, Filter::Changes, Filter::Issues]
            .into_iter()
            .chain(Status::ALL.map(Filter::Only))
        {
            let count = self
                .tree
                .report
                .counts
                .matching(filter, self.config.ignore_unimportant());
            rows.push(
                Item::action(
                    View,
                    format!("{}  ·  {count}", layout::label(filter)),
                    "",
                    commands::Action::Run(Local(Show(filter))),
                )
                .under(Branch::Filters)
                .checked(filter == self.tree.filter),
            );
        }
    }
    fn run(&mut self, choice: Choice, _: &mut Window, cx: &mut Context<Self>) {
        match choice {
            Compare => self.activate(cx),
            Hex => self.inspect(false, cx),
            Table => self.inspect(true, cx),
            Options => self.options = Some(OptionsPanel::new(&self.config, &self.rules, cx)),
            Show(filter) => self.filter(filter, cx),
            Expand(value) => self.tree.expand_all(value),
        }
        cx.notify();
    }
}
