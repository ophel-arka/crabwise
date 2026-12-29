use super::*;

fn preview(value: &str, limit: usize) -> String {
    let mut chars = value.chars();
    let mut text = chars
        .by_ref()
        .take(limit)
        .collect::<String>()
        .replace("\r\n", "\n")
        .replace(['\n', '\r'], " ↵ ")
        .replace('\t', " ⇥ ");
    if chars.next().is_some() {
        text.push('…');
    }
    text
}

fn show(v: Option<&str>, limit: usize) -> String {
    match v {
        None => tr("table-missing").to_string(),
        Some("") => tr("table-empty").to_string(),
        Some(s) => preview(s, limit),
    }
}
fn sep(c: char) -> String {
    if c == '\t' {
        "Tab".into()
    } else {
        format!("‘{c}’")
    }
}
fn status(s: Status) -> (&'static str, u32) {
    let p = palette();
    match s {
        Status::Ambiguous => ("?", p.warn),
        Status::LeftOnly => ("−", p.minus),
        Status::RightOnly => ("+", p.plus),
        Status::Same => ("", p.muted),
        Status::Changed => ("≠", p.change),
    }
}
impl TableView {
    fn toolbar(&self, width: f32, cx: &mut Context<Self>) -> Div {
        use commands::Branch;
        let cfg = &self.cfg;
        let delim = match cfg.delimiter {
            Delimiter::Auto => tr("merge-auto").to_owned(),
            Delimiter::Char(c) => sep(c),
        };
        let head = match cfg.headers {
            Headers::Auto => tr("merge-auto"),
            Headers::Yes => tr("table-yes"),
            Headers::No => tr("table-no"),
        };
        let cols = match cfg.columns {
            Columns::Auto => tr("merge-auto"),
            Columns::Name => tr("table-name"),
            Columns::Position => tr("controls-position"),
        };
        let keyed = !cfg.keys.is_empty();
        let rows = if keyed {
            msg!(table_keys, count = cfg.keys.len())
        } else if cfg.rows == Rows::Auto {
            tr("merge-auto").into()
        } else {
            tr("controls-position").into()
        };

        let mut bar = self.tools(width, cx);
        for (id, label, value, branch) in [
            (
                "delimiter",
                tr("table-separator"),
                delim.as_str(),
                Branch::Delimiter,
            ),
            ("headers", tr("table-headers"), head, Branch::Headers),
            ("columns", tr("table-columns"), cols, Branch::Columns),
            ("row-mode", tr("table-rows"), rows.as_str(), Branch::Rows),
        ] {
            let full = msg!(table_option, label = label, value = value);
            let title = if width >= 1250. { full.as_str() } else { label };
            bar = bar.child(
                controls::tool_button(id, None, title.to_owned(), false, true)
                    .when(keyed && branch == Branch::Rows, |d| {
                        d.bg(rgb(accent().tint))
                    })
                    .tooltip(controls::tooltip(full))
                    .on_click(cx.listener(move |v, _, w, cx| v.toolbar_menu(branch, w, cx))),
            );
        }
        bar.child(
            controls::tool_button(
                "tables-filter",
                Some(Icon::Filters),
                if width >= 1100. {
                    tr("controls-changes-only")
                } else {
                    ""
                },
                false,
                false,
            )
            .tooltip(controls::tooltip(tr("inspect-changes-only-tooltip")))
            .when(self.filtered, |b| b.bg(rgb(accent().tint)))
            .on_click(cx.listener(|v, _, _, cx| v.filter(cx))),
        )
        .child(div().flex_1())
        .when_some(self.model.as_ref(), |d, m| {
            d.child(controls::navigation(
                width,
                m.current_change(),
                m.data.different_rows,
                if m.data.different_columns > 0 {
                    (tr("inspect-columns-changed"), palette().muted)
                } else {
                    (tr("controls-identical"), palette().plus)
                },
                Self::step,
                cx,
            ))
        })
    }

    fn pages(&self, cx: &mut Context<Self>) -> Div {
        let mut d = div().flex().flex_none().items_center().gap(px(5.));
        if let Some(m) = &self.model
            && m.data.columns.len() > self.width
        {
            let start = m.column / self.width * self.width;
            let n = m.data.columns.len();
            d = d
                .child(
                    button("prev-col", "", Some(Icon::ChevronLeft))
                        .tooltip(controls::tooltip(tr("table-previous-columns")))
                        .when(start == 0, |b| b.opacity(0.4).cursor_default())
                        .when(start > 0, |b| {
                            b.on_click(cx.listener(|v, _, _, cx| v.page_columns(false, cx)))
                        }),
                )
                .child(format!(
                    "{}–{} / {n}",
                    start + 1,
                    (start + self.width).min(n)
                ))
                .child(
                    button("next-col", "", Some(Icon::ChevronRight))
                        .tooltip(controls::tooltip(tr("table-next-columns")))
                        .when(start + self.width >= n, |b| b.opacity(0.4).cursor_default())
                        .when(start + self.width < n, |b| {
                            b.on_click(cx.listener(|v, _, _, cx| v.page_columns(true, cx)))
                        }),
                );
        }
        d
    }
    fn row(&self, slot: Option<usize>, cx: &mut Context<Self>) -> Div {
        let p = palette();
        let Some(m) = self.model.as_ref() else {
            return div();
        };
        let data = &m.data;
        let i = slot.and_then(|s| m.index(s));
        let active = slot == Some(m.slot);
        let start = m.column / self.width * self.width;
        let mut row = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(settings::row_height()))
            .w_full()
            .overflow_hidden()
            .when(i.is_none(), |d| {
                d.bg(rgb(p.panel)).font_weight(FontWeight::SEMIBOLD)
            })
            .when(i.is_some(), |d| {
                d.font(grid::mono()).text_size(px(settings::font_size()))
            })
            .when(active, |d| d.bg(rgb(accent().tint)));
        for s in 0..2 {
            let mut half = div()
                .flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .items_center()
                .border_l_1()
                .border_color(rgb(p.divider));
            let (mark, color) = i.map_or(("", p.muted), |r| status(data.rows[r].status));
            let line = match i {
                None => "#".into(),
                Some(r) => data.rows[r].indices[s].map_or_else(
                    || "·".into(),
                    |n| data.tables[s].records[n].line.to_string(),
                ),
            };
            half = half.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .w(px(78.))
                    .h_full()
                    .flex_none()
                    .px(px(6.))
                    .text_size(px(12.))
                    .bg(rgb(if active { p.active_gutter } else { p.gutter }))
                    .text_color(rgb(p.line_number))
                    .child(div().text_color(rgb(color)).child(mark))
                    .child(line),
            );
            for j in start..(start + self.width).min(data.columns.len()) {
                let col = &data.columns[j];
                let base = div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .flex_1()
                    .h_full()
                    .px(px(7.))
                    .border_l_1()
                    .border_color(rgb(p.border));
                if let (Some(k), Some(r)) = (slot, i) {
                    let value = data.cell(r, j, s).map(|c| c.value.as_str());
                    let diff = data.rows[r].changes.binary_search(&j).is_ok();
                    let selected = active && j == m.column && s == m.side;
                    let special = value.is_none_or(str::is_empty);
                    let bg = if value.is_none() {
                        p.gap
                    } else if s == 0 {
                        p.removed
                    } else {
                        p.added
                    };
                    half = half.child(
                        base.id(("table-cell", (k * self.width + (j - start)) * 2 + s))
                            .cursor_pointer()
                            .when(diff, |d| d.bg(rgb(bg)))
                            .when(special, |d| d.italic().text_color(rgb(p.muted)))
                            .when(selected, |d| d.border_1().border_color(rgb(accent().color)))
                            .hover(|d| d.bg(rgb(p.hover_gutter)))
                            .child(div().truncate().child(show(value, 160)))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                if let Some(m) = &mut v.model {
                                    m.select(k, j, s);
                                }
                                cx.notify();
                            })),
                    );
                } else {
                    let key = data.keys.iter().position(|&i| i == j);
                    let enabled = !col.indices.contains(&None);
                    let marker = match col.status {
                        ColumnStatus::Moved => "↔ ",
                        ColumnStatus::Ambiguous => "? ",
                        ColumnStatus::LeftOnly => "− ",
                        ColumnStatus::RightOnly => "+ ",
                        ColumnStatus::Renamed => "≠ ",
                        ColumnStatus::Same => "",
                    };
                    let name = match col.indices[s] {
                        Some(index) => format!(
                            "#{}  {}",
                            index + 1,
                            preview(data.label(j, s).unwrap_or_default(), 100)
                        ),
                        None => tr("table-missing").to_string(),
                    };
                    let title = if let Some(k) = key {
                        format!("◆{}  {marker}{name}", k + 1)
                    } else {
                        format!("{marker}{name}")
                    };
                    let tip = if enabled {
                        tr("table-click-a-column-to-add-or-remove-a-key")
                    } else {
                        tr("table-column-missing-from-one-table")
                    };
                    half = half.child(
                        base.id(("table-key", j * 2 + s))
                            .when(col.status != ColumnStatus::Same, |b| {
                                b.text_color(rgb(p.change))
                            })
                            .when(key.is_some(), |b| {
                                b.bg(rgb(accent().tint)).text_color(rgb(accent().color))
                            })
                            .tooltip(controls::tooltip(format!("{title}  ·  {tip}")))
                            .child(div().truncate().child(title))
                            .when(enabled, |b| {
                                b.cursor_pointer()
                                    .hover(|d| d.bg(rgb(p.hover_gutter)))
                                    .on_click(cx.listener(move |v, _, _, cx| v.toggle_key(j, cx)))
                            }),
                    );
                }
            }
            row = row.child(half);
        }
        row
    }
    fn footer(&self, cx: &mut Context<Self>) -> Div {
        let p = palette();
        let Some(m) = &self.model else { return div() };
        let data = &m.data;
        let mut panel = div()
            .flex()
            .flex_none()
            .flex_col()
            .bg(rgb(p.panel))
            .border_t_1()
            .border_color(rgb(p.border));
        if let Some(i) = m.selected() {
            let mut details = div()
                .flex()
                .h(px(58.))
                .border_b_1()
                .border_color(rgb(p.border));
            for s in 0..2 {
                let cell = data.cell(i, m.column, s);
                let label = cell.map_or_else(
                    || tr("table-missing").to_string(),
                    |c| {
                        msg!(
                            table_cell,
                            line = c.line,
                            start = c.source_bytes.start,
                            end = c.source_bytes.end
                        )
                    },
                );
                let value = show(cell.map(|c| c.value.as_str()), 1024);
                details = details.child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .px(px(12.))
                        .items_center()
                        .gap(px(8.))
                        .when(s == 1, |b| b.border_l_1().border_color(rgb(p.divider)))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(3.))
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgb(if s == m.side {
                                            accent().color
                                        } else {
                                            p.muted
                                        }))
                                        .truncate()
                                        .child(label),
                                )
                                .child(div().font(grid::mono()).truncate().child(value)),
                        )
                        .when(cell.is_some(), |d| {
                            d.child(
                                button(
                                    if s == 0 { "copy-left" } else { "copy-right" },
                                    "",
                                    Some(Icon::Copy),
                                )
                                .tooltip(controls::tooltip(tr("table-copy-cell-tooltip")))
                                .on_click(cx.listener(
                                    move |v, _, _, cx| {
                                        if let Some(m) = &mut v.model {
                                            m.side = s;
                                        }
                                        v.copy(cx);
                                        cx.notify();
                                    },
                                )),
                            )
                        }),
                );
            }
            panel = panel.child(details);
        }
        let reason = m.selected().and_then(|i| data.rows[i].reason);
        let hint = match reason {
            Some(Reason::DuplicateKey) => tr("table-duplicate-key"),
            Some(Reason::EmptyKey) => tr("table-empty-key"),
            Some(Reason::MissingKey) => tr("table-missing-key"),
            None => tr("table-click-a-column-to-add-or-remove-a-key"),
        };
        let summary = msg!(
            table_summary,
            rows = msg!(count_rows, count = data.different_rows),
            columns = msg!(count_columns, count = data.different_columns),
            ambiguous = msg!(count_ambiguous, count = data.ambiguous_rows)
        );
        panel.child(
            div()
                .flex()
                .items_center()
                .flex_none()
                .h(px(30.))
                .px(px(12.))
                .gap(px(12.))
                .text_size(px(12.))
                .text_color(rgb(p.muted))
                .child(
                    div()
                        .when(data.ambiguous_rows > 0, |d| d.text_color(rgb(p.warn)))
                        .child(summary),
                )
                .child(self.pages(cx))
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_right()
                        .when(reason.is_some(), |d| d.text_color(rgb(p.warn)))
                        .child(hint),
                ),
        )
    }
    fn body(&self, scrollable: bool, cx: &mut Context<Self>) -> Div {
        let p = palette();
        let view = div().flex().flex_1().min_h_0().overflow_hidden();
        let count = self.model.as_ref().map_or(0, Grid::count);
        if self.model.is_none() || !self.load.error.is_empty() {
            return self
                .load
                .placeholder(view, Icon::Table, false)
                .children(codec_picker::retry(
                    &self.load.error,
                    self.paths.each_ref().map(|p| p.as_path()),
                    |v: &mut Self, side, _, cx| v.choose_encoding(side, cx),
                    cx,
                ));
        }
        let list = self.panel.scroll.clone();
        let id = cx.entity_id();
        // GPUI measures both the rows and their viewport during prepaint.
        // Request another frame only when that measurement changes the rail.
        view.on_children_prepainted(move |_, w, _| {
            if count > 0 && list.is_scrollable() != scrollable {
                w.on_next_frame(move |_, cx| cx.notify(id));
            }
        })
        .when(scrollable, |d| {
            d.on_mouse_down(
                MouseButton::Middle,
                flow::AutoScroll::start(false, |v| &mut v.panel.autoscroll, cx),
            )
        })
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(self.row(None, cx))
                .when(count == 0, |b| {
                    b.child(
                        div()
                            .flex()
                            .flex_1()
                            .items_center()
                            .justify_center()
                            .text_color(rgb(p.muted))
                            .child(if self.filtered {
                                tr("table-no-changed-rows")
                            } else {
                                tr("table-no-data-rows")
                            }),
                    )
                })
                .when(count > 0, |b| {
                    b.child(
                        div().flex_1().min_h_0().child(
                            uniform_list(
                                "table-rows",
                                count,
                                cx.processor(move |v, range: std::ops::Range<usize>, _, cx| {
                                    range.map(|i| v.row(Some(i), cx)).collect::<Vec<_>>()
                                }),
                            )
                            .track_scroll(&self.panel.scroll)
                            .size_full(),
                        ),
                    )
                }),
        )
        .when(scrollable, |d| {
            let marks = self
                .model
                .as_ref()
                .unwrap()
                .marks()
                .map(|(r, k)| (r, status(k).1))
                .collect();
            d.child(self.rail(count, marks, cx))
        })
    }
}

impl Render for TableView {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.panel.focus_on_render(w, cx);
        let width = f32::from(w.viewport_size().width);
        let scrollable =
            self.model.as_ref().is_some_and(|m| m.count() > 0) && self.panel.scroll.is_scrollable();
        if !scrollable {
            self.panel.stop_scrolling();
        }
        let rail = if scrollable { grid::RAIL } else { 0. };
        self.width = (((width - rail) / 2. - 78.) / (settings::font_size() * 9.0))
            .floor()
            .max(1.) as usize;
        if self.reveal
            && let Some(m) = &self.model
            && m.count() > 0
        {
            self.panel
                .scroll
                .scroll_to_item(m.slot, ScrollStrategy::Center);
            self.reveal = false;
        }
        flow::AutoScroll::tick_vertical(&mut self.panel.autoscroll, w, &self.panel.scroll);
        let meta = [0, 1].map(|side: usize| {
            self.model.as_ref().map(|m| {
                format!(
                    "{}  ·  {}",
                    sep(m.data.tables[side].delimiter),
                    m.data.tables[side].records.len()
                )
            })
        });
        let frame = self
            .pair_frame(Self::key, self.toolbar(width, cx), width, rail, meta, cx)
            .child(self.body(scrollable, cx))
            .child(self.footer(cx));
        self.with_overlays(frame, w, cx)
    }
}
