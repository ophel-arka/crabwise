use super::*;
use Choice::*;
use commands::{Entry as Item, Group::*};
use inspect::Command::{self, Local};

#[derive(Clone, Copy)]
pub(crate) enum Choice {
    Copy,
    Step(bool),
    Filter,
    Key,
    Separator(Delimiter),
    Header(Headers),
    Column(Columns),
    Row(Rows),
}

impl Inspect for TableView {
    type Local = Choice;
    const MODE: inspect::Mode = inspect::Mode::Tables;
    fn panel(&self) -> &Panel {
        &self.panel
    }
    fn panel_mut(&mut self) -> &mut Panel {
        &mut self.panel
    }
    fn paths(&self) -> &[PathBuf; 2] {
        &self.paths
    }
    fn encoding(
        &self,
        side: usize,
    ) -> Option<(
        Option<crabwise_core::Encoding>,
        Option<crabwise_core::Encoding>,
    )> {
        Some((
            self.cfg.encodings[side],
            self.model.as_ref().map(|m| m.data.tables[side].encoding),
        ))
    }
    fn reopen(
        &mut self,
        side: usize,
        encoding: Option<crabwise_core::Encoding>,
        cx: &mut Context<Self>,
    ) {
        self.cfg.encodings[side] = encoding;
        self.reload(cx);
    }
    fn busy(&self) -> bool {
        self.load.busy()
    }
    fn set_paths(&mut self, files: &[PathBuf], side: usize, cx: &mut Context<Self>) {
        match files {
            [a, b] => {
                self.paths = [a.clone(), b.clone()];
                self.cfg.encodings = [None; 2];
            }
            [p] => {
                self.paths[side] = p.clone();
                self.cfg.encodings[side] = None;
            }
            _ => {
                self.load.error = "Choose one or two files".into();
                cx.notify();
                return;
            }
        }
        self.reload(cx);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.reload(cx);
    }

    fn swap(&mut self, cx: &mut Context<Self>) {
        // Preserve the actual key when header mapping permutes columns.
        if let Some(m) = &self.model {
            self.cfg.keys = m
                .data
                .keys
                .iter()
                .map(|&j| format!("#{}", m.data.columns[j].indices[1].unwrap() + 1))
                .collect();
            if !self.cfg.keys.is_empty() && m.data.by_name {
                self.cfg.headers = Headers::Yes;
            }
        }
        self.paths.swap(0, 1);
        self.cfg.encodings.swap(0, 1);
        self.reload(cx);
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.load.cancel(cx);
    }

    fn options(&self, rows: &mut Vec<Item<Command<Choice>>>) {
        use commands::Branch;
        let changes = self
            .model
            .as_ref()
            .is_some_and(|m| m.data.different_rows > 0);
        let copy = self.model.as_ref().is_some_and(|m| {
            m.selected()
                .and_then(|i| m.data.cell(i, m.column, m.side))
                .is_some()
        });
        let key = self.model.as_ref().is_some_and(|m| {
            m.data
                .columns
                .get(m.column)
                .is_some_and(|col| !col.indices.contains(&None))
        });
        rows.extend([
            Item::new(Edit, tr("inspect-copy-cell"), "Ctrl+C", Local(Copy)).enabled(copy),
            Item::new(View, tr("controls-changes-only"), "Ctrl+M", Local(Filter))
                .checked(self.filtered),
            Item::new(
                Task,
                tr("controls-previous-change"),
                "Shift+F7",
                Local(Step(false)),
            )
            .enabled(changes),
            Item::new(Task, tr("controls-next-change"), "F7", Local(Step(true))).enabled(changes),
            Item::branch(Task, tr("table-separator"), "", Branch::Delimiter),
            Item::branch(Task, tr("table-headers"), "", Branch::Headers),
            Item::branch(Task, tr("table-columns"), "", Branch::Columns),
            Item::branch(Task, tr("table-rows"), "", Branch::Rows),
            Item::new(Task, tr("inspect-toggle-key-column"), "Ctrl+K", Local(Key))
                .enabled(key)
                .checked(
                    self.model
                        .as_ref()
                        .is_some_and(|m| m.data.keys.contains(&m.column)),
                ),
        ]);
        let cfg = &self.cfg;
        for (label, value) in [
            (tr("merge-auto"), Delimiter::Auto),
            (tr("inspect-comma"), Delimiter::Char(',')),
            (tr("inspect-tab"), Delimiter::Char('\t')),
            (tr("inspect-semicolon"), Delimiter::Char(';')),
            (tr("inspect-pipe"), Delimiter::Char('|')),
        ] {
            rows.push(
                Item::new(Task, label, "", Local(Separator(value)))
                    .under(Branch::Delimiter)
                    .checked(cfg.delimiter == value),
            );
        }
        for (label, value) in [
            (tr("merge-auto"), Headers::Auto),
            (tr("table-yes"), Headers::Yes),
            (tr("table-no"), Headers::No),
        ] {
            rows.push(
                Item::new(Task, label, "", Local(Header(value)))
                    .under(Branch::Headers)
                    .checked(cfg.headers == value),
            );
        }
        for (label, value) in [
            (tr("merge-auto"), Columns::Auto),
            (tr("controls-position"), Columns::Position),
            (tr("table-name"), Columns::Name),
        ] {
            rows.push(
                Item::new(Task, label, "", Local(Column(value)))
                    .under(Branch::Columns)
                    .checked(cfg.columns == value),
            );
        }
        for (label, value) in [
            (tr("merge-auto"), Rows::Auto),
            (tr("controls-position"), Rows::Position),
        ] {
            rows.push(
                Item::new(Task, label, "", Local(Row(value)))
                    .under(Branch::Rows)
                    .checked(cfg.keys.is_empty() && cfg.rows == value),
            );
        }
        if !cfg.keys.is_empty() {
            rows.push(
                Item::new(
                    Task,
                    tr("inspect-clear-key-columns"),
                    "",
                    Local(Row(Rows::Auto)),
                )
                .under(Branch::Rows),
            );
        }
    }

    fn run(&mut self, choice: Choice, _: &mut Window, cx: &mut Context<Self>) {
        match choice {
            Copy => return self.copy(cx),
            Step(next) => return self.step(next, cx),
            Filter => return self.filter(cx),
            Key => {
                if let Some(m) = &self.model
                    && m.column < m.data.columns.len()
                {
                    self.toggle_key(m.column, cx)
                }
                return;
            }
            Separator(delim) => {
                if self.cfg.delimiter == delim {
                    return;
                }
                self.cfg.delimiter = delim;
            }
            Header(headers) => {
                if self.cfg.headers == headers {
                    return;
                }
                self.cfg.headers = headers;
                if headers == Headers::No && self.cfg.columns == Columns::Name {
                    self.cfg.columns = Columns::Auto;
                }
            }
            Column(columns) => {
                if self.cfg.columns == columns {
                    return;
                }
                self.cfg.columns = columns;
                if columns == Columns::Name {
                    self.cfg.headers = Headers::Yes;
                }
            }
            Row(rows) => {
                if self.cfg.rows == rows && self.cfg.keys.is_empty() {
                    return;
                }
                self.cfg.rows = rows;
            }
        }
        // A structural change can invalidate both column names and positional keys.
        self.cfg.keys.clear();
        if self.cfg.rows == Rows::Key {
            self.cfg.rows = Rows::Auto;
        }
        self.reload(cx);
    }
}
