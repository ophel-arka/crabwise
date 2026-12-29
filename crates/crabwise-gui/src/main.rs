#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[macro_use]
mod i18n;
mod codec_picker;
mod commands;
use commands::Host;
mod field;
mod files;
mod find;
mod flow;
mod folders;
mod git_merge;
mod hex_view;
mod inspect;
mod panes;
mod recent;
mod settings;
mod shell;
mod table_view;
#[cfg(any(feature = "measure-gui", test))]
use shell::Screen;
use shell::Workspace;
mod startup;
use startup::Start;
mod text_input;
mod theme;
use theme::{accent, palette};
mod connected;
mod controls;
mod diff_view;
use crate::i18n::tr;
use diff_view::{Cmd, DiffView, Menu, Toggle};
#[cfg(test)]
use diff_view::{DiffDialog, Leave};
mod merge_view;
use crabwise_gui::review::MergeRequest;
use merge_view::MergeView;
#[cfg(test)]
#[path = "../tests/support/cart.rs"]
mod cart;
mod grid;
mod icons;
#[cfg(test)]
#[path = "../tests/support/orders.rs"]
mod orders;
#[cfg(feature = "measure-gui")]
mod probe;
#[cfg(test)]
mod window_test;

use crabwise_core::{Algorithm, Operation, Stage};
use crabwise_gui::{Changes, Diff, Jobs, ListRow, Request, Selection, ViewMode};
use gpui::{prelude::*, *};
use std::{
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};

fn main() -> std::process::ExitCode {
    let (start, tool) = Start::launch(std::env::args_os());
    run(start, tool)
}

fn run(start: Start, tool: Option<git_merge::Session>) -> std::process::ExitCode {
    let outcome = tool.as_ref().map(git_merge::Session::outcome);
    gpui_platform::application().run(move |cx| {
        let mut initial = size(px(1320.), px(860.));
        if let Some(display) = cx.primary_display() {
            let size = display.bounds().size;
            initial.width = initial.width.min(size.width * 0.92);
            initial.height = initial.height.min(size.height * 0.88);
        }
        let bounds = Bounds::centered(None, initial, cx);
        let prefs = settings::Preferences::load();
        cx.on_window_closed(move |cx, _| {
            if cx.windows().is_empty() {
                if let Some(prefs) = &prefs
                    && let Err(e) = prefs.save()
                {
                    eprintln!("Could not save settings: {e}");
                }
                cx.quit()
            }
        })
        .detach();
        // The first scan can install the factory grammars. Overlap that disk
        // work with native window creation and share the very same snapshot.
        let initial = crabwise_io::grammars::Library::user()
            .map(|lib| lib.session())
            .unwrap_or_default();
        let preload = initial.clone();
        cx.background_spawn(async move {
            preload.catalog();
        })
        .detach();
        let opening = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(810.), px(440.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Crabwise".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |window, cx| {
                let view = cx.new(|cx| Workspace::new(start, tool, initial, window, cx));
                #[cfg(feature = "measure-gui")]
                probe::start(&view, window);
                #[cfg(test)]
                merge_view::git_test::drive(&view, window, cx);
                view
            },
        );
        cx.spawn(async move |cx| {
            if let Err(error) = opening.await {
                eprintln!("Could not open Crabwise: {error}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
    outcome.map_or(std::process::ExitCode::SUCCESS, |report| {
        report.take().code()
    })
}
