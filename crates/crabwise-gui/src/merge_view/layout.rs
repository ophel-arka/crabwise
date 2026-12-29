//! Compose the merge view after reflowing sources and revealing search results.
mod choices;
mod chrome;
mod dialogs;
mod rows;

use super::actions::{choice_actions, decision, source_pick};
use super::*;
use crate::icons::{Icon, icon};
pub(super) use choices::colors;

const CHOICES_HEIGHT: f32 = 50.;
const FOOTER_HEIGHT: f32 = 39.;

fn chip(s: impl Into<SharedString>, ink: u32, bg: u32) -> Div {
    controls::label(s, ink)
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .px(px(8.))
        .py(px(3.))
        .rounded(px(5.))
        .bg(rgb(bg))
        .flex_none()
}

fn button(
    id: &'static str,
    label: impl Into<SharedString>,
    glyph: Option<Icon>,
    cmd: MergeCmd,
    enabled: bool,
    cx: &mut Context<MergeView>,
) -> Stateful<Div> {
    let primary = matches!(cmd, MergeCmd::Save(false) | MergeCmd::Confirm);
    let bg = if enabled && primary {
        accent().color
    } else {
        palette().paper
    };
    let fg = if !enabled {
        palette().disabled
    } else if primary {
        palette().paper
    } else {
        palette().ink
    };
    let label = label.into();
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .flex_none()
        .h(px(controls::TOOL_HEIGHT))
        .gap(px(6.))
        .px(px(if label.is_empty() { 8. } else { 10. }))
        .border_1()
        .border_color(rgb(if primary && enabled {
            accent().color
        } else {
            palette().border
        }))
        .rounded(px(7.))
        .bg(rgb(bg))
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(13.))
        .when_some(glyph, |d, i| d.child(icon(i, fg, 16.)))
        .when(!label.is_empty(), |d| d.child(controls::label(label, fg)))
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(move |d| {
                    d.bg(rgb(if primary {
                        accent().hover
                    } else {
                        accent().tint
                    }))
                })
                .on_click(cx.listener(move |v, _, w, cx| v.act(cmd, w, cx)))
        })
}

impl MergeView {
    fn reflow_sources(&mut self, widths: [f32; 3], w: &Window) {
        let Some(m) = &self.review else { return };
        let advance = flow::advance(w);
        let inset = number_width(m) + 5. + 9. + 1.;
        let action = if connected::enabled() {
            0
        } else {
            (29. / advance).ceil() as usize
        };
        let capacities = ORDER.map(|i| flow::capacity(widths[i] - inset, advance));
        let mut extent = flow::Extent::default();
        for (width, (total, tagged)) in capacities.into_iter().zip(m.source_columns()) {
            extent.include(total, width);
            extent.include(tagged, width.saturating_sub(action).max(1));
        }
        self.sources.extent = extent;
        self.connected.reflow(
            m,
            &mut self.sources,
            &self.source,
            capacities,
            action,
            |row| {
                let (index, _, lines) = m.input_row(row);
                let b = &m.blocks()[index];
                let tagged = row == b.rows.start
                    && (b.conflict.is_some() || m.automatic_origin(index).is_some());
                let docs = m.docs();
                [0, 1, 2].map(|s| {
                    let text = lines[s].map_or("", |n| docs[s].line_text(n));
                    (text, tagged)
                })
            },
        );
    }

    fn reveal_search(&mut self, widths: [f32; 3], w: &Window, cx: &mut Context<Self>) {
        if !self.find.open {
            return;
        }
        let Some(m) = &self.review else { return };
        let side = self.find.side;
        if side == find::RESULT {
            let body = |row| self.editor.body(row);
            if let Some(hit) = self.find.refresh(self.editor.rows(), body, cx) {
                self.linked.drive(true);
                let row = hit.row;
                let visible = result_capacity(w).saturating_sub(tag_columns(w)).max(1);
                find::reveal_column(
                    &mut self.result_column,
                    body(row),
                    &hit,
                    visible,
                    self.output.extent,
                );
                self.result.scroll_to_item(
                    self.output.at_byte(row, hit.bytes.start),
                    ScrollStrategy::Center,
                );
                self.active = m.output_row(row.min(m.output_rows() - 1)).0;
                self.pane = side;
                self.input.clear();
                self.editor.seek(row, hit.bytes.start);
                let block = &m.blocks()[self.active];
                if !block.rows.is_empty() {
                    let offset = row
                        .saturating_sub(block.output_start())
                        .min(block.rows.len() - 1);
                    let aligned = self.sources.first(block.rows.start + offset);
                    let target = if connected::enabled() {
                        self.connected.layout.boundary(aligned)
                    } else {
                        aligned
                    };
                    self.source.scroll_to_item(target, ScrollStrategy::Nearest);
                }
            }
        } else {
            let doc = m.docs()[side];
            let line = |row| m.input_row(row).2[side].map_or("", |n| doc.line_text(n));
            if let Some(hit) = self.find.refresh(m.input_rows(), line, cx) {
                self.linked.drive(false);
                let row = hit.row;
                let visible = flow::capacity(
                    widths[ORDER[side]] - number_width(m) - 44.,
                    flow::advance(w),
                );
                find::reveal_column(
                    &mut self.column,
                    line(row),
                    &hit,
                    visible,
                    self.sources.extent,
                );
                let aligned = self.sources.at_side(row, side, hit.bytes.start);
                let target = if connected::enabled() {
                    self.connected.layout.target(side, aligned)
                } else {
                    aligned
                };
                self.source.scroll_to_item(target, ScrollStrategy::Center);
                self.active = m.input_row(row).0;
                self.pane = side;
                self.editing = false;
                self.input.clear();
                let block = &m.blocks()[self.active];
                let offset = (row - block.rows.start).min(block.output_rows().saturating_sub(1));
                self.result.scroll_to_item(
                    self.output
                        .first((block.output_start() + offset).min(self.editor.rows() - 1)),
                    ScrollStrategy::Nearest,
                );
            }
        }
    }
}

impl Render for MergeView {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.focus_next {
            self.focus_next = false;
            self.focus.focus(w, cx);
        }
        let width = f32::from(w.viewport_size().width);
        let height = f32::from(w.viewport_size().height);
        let widths = source_widths(w);
        let band = connected::width();
        let extent = (width - RAIL - 2. * band).max(0.);
        self.layout_output(w);
        self.reflow_sources(widths, w);
        self.pan(false, 0);
        self.reveal_search(widths, w, cx);
        if let Some((output, columns)) =
            flow::AutoScroll::tick(&mut self.autoscroll, w, &self.source, &self.result)
        {
            self.pan(output, columns);
        }
        self.sync_scroll(w);
        let mut root = div()
            .relative()
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(palette().paper))
            .text_color(rgb(palette().ink))
            .font_family("Segoe UI")
            .text_size(px(13.))
            .on_key_down(cx.listener(Self::key))
            .on_drag_move(files::drag_enter)
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release_pointer))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::release_pointer))
            .child(self.menubar(cx))
            .child(self.top(width, cx));
        if self.find.open {
            root = root.child(self.find.bar(
                &[
                    (1, tr("controls-left")),
                    (0, tr("merge-base")),
                    (2, tr("controls-right")),
                    (find::RESULT, tr("merge-result")),
                ],
                false,
                |v| &mut v.find,
                cx,
            ));
        }
        let header = self.source_headers(widths, band, cx);
        let zone_widths = [
            widths[0] + band / 2.,
            widths[1] + band,
            widths[2] + band / 2.,
        ];
        let zones = files::drop_zones(
            zone_widths,
            ORDER,
            |v, side, paths, _, cx| {
                v.change_paths(side, paths, cx);
            },
            cx,
        );
        if let Some(m) = &self.review {
            let source_bar = self.sources.extent.needed();
            let result_bar = self.output.extent.needed();
            let tracks = (usize::from(source_bar) + usize::from(result_bar)) as f32 * flow::TRACK;
            let bar = if self.find.open { find::HEIGHT } else { 0. };
            let available = (height
                - bar
                - commands::HEIGHT
                - controls::TOOLBAR_HEIGHT
                - controls::SOURCE_HEIGHT
                - CHOICES_HEIGHT
                - FOOTER_HEIGHT
                - panes::BAR
                - tracks)
                .max(0.);
            let sources = panes::sizes().sources_height(available);
            root = root
                .child(
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .child(header)
                        .child(
                            div()
                                .h(px(sources))
                                .flex_none()
                                .child(self.list(m, false, cx)),
                        )
                        .child(zones)
                        .child(
                            self.resize
                                .handle(panes::Split::LeftBase, widths[0], extent, cx),
                        )
                        .child(
                            self.resize
                                .handle(panes::Split::BaseRight, widths[0] + widths[1], extent, cx)
                                .left(px(widths[0] + widths[1] + band - panes::BAR / 2.)),
                        ),
                )
                .when(source_bar, |d| {
                    d.child(flow::scrollbar(
                        self.sources.extent,
                        self.column,
                        false,
                        Self::drag_bar,
                        cx,
                    ))
                })
                .child(
                    self.resize
                        .handle(panes::Split::Sources, sources, available, cx),
                )
                .child(self.choices(m, width, cx))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .relative()
                        .child(self.list(m, true, cx))
                        .drag_over::<ExternalPaths>(|d, _, _, _| {
                            d.border_2().border_color(rgb(accent().color))
                        })
                        .on_drop(cx.listener(|v, paths: &ExternalPaths, w, cx| {
                            if let [file] = paths.paths() {
                                v.file_action(
                                    files::Target::Output,
                                    files::Action::Edit,
                                    Some(file),
                                    w,
                                    cx,
                                )
                            } else {
                                v.fail("Drop a single file.", cx);
                            }
                        }))
                        .when(
                            self.editing
                                && self.dialog.is_none()
                                && !self.saving
                                && self.commands.popup.is_none()
                                && !self.find.focused(w, cx),
                            |d| d.child(self.result_input(cx)),
                        ),
                )
                .when(result_bar, |d| {
                    d.child(flow::scrollbar(
                        self.output.extent,
                        self.result_column,
                        true,
                        Self::drag_bar,
                        cx,
                    ))
                });
        } else {
            root = root.child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(header)
                    .child(self.empty_inputs(zone_widths, cx))
                    .child(zones),
            );
        }
        root = root
            .child(self.footer(width, cx))
            .children(self.resize.overlay(cx))
            .children(
                self.autoscroll
                    .as_ref()
                    .map(|scroll| scroll.overlay(|v| &mut v.autoscroll, cx)),
            )
            .children(
                self.panning
                    .map(|drag| flow::overlay(drag, Self::drag_bar, cx)),
            );
        if let (Some(p), Some(m)) = (self.menu, &self.review) {
            root = root.child(self.context_menu(m, p, width, height, cx));
        }
        root = root.children(self.command_popup(w, cx));
        if let Some(dialog) = &self.dialog {
            root = root.child(self.overlay(dialog, height, cx));
        }
        root
    }
}
