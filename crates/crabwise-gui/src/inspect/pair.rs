//! Hex and table replace their whole model at once. The folder tree streams
//! partial results and deliberately has a separate loading protocol.
use super::*;

#[derive(Default)]
pub(crate) struct FileLoad {
    jobs: Jobs,
    pub error: String,
}

impl FileLoad {
    pub fn busy(&self) -> bool {
        self.jobs.busy()
    }

    pub fn cancel<T: 'static>(&mut self, cx: &mut Context<T>) {
        if self.busy() {
            self.jobs.cancel();
            self.error = "Comparison cancelled".into();
            cx.notify();
        }
    }

    pub fn placeholder(&self, view: Div, glyph: Icon, empty_files: bool) -> Div {
        let p = palette();
        let hint = if !self.error.is_empty() {
            i18n::diagnostic(&self.error)
        } else if self.busy() {
            tr("folders-comparing").to_owned()
        } else if empty_files {
            tr("controls-both-files-are-empty").to_owned()
        } else {
            tr("shell-open-or-drop-two-files-to-compare").to_owned()
        };
        view.flex_col()
            .gap(px(14.))
            .items_center()
            .justify_center()
            .px(px(18.))
            .text_color(rgb(if self.error.is_empty() {
                p.muted
            } else {
                p.warn
            }))
            .child(icons::icon(glyph, p.thumb, 38.))
            .child(hint)
    }
}

pub(crate) trait FilePair: Inspect {
    fn loader(&mut self) -> &mut FileLoad;

    /// A drop, swap or option change can supersede an in-flight load. Discard
    /// both stale successes and stale failures before updating the view.
    fn load_pair<M: Send + 'static>(
        &mut self,
        open: impl FnOnce(&[PathBuf; 2], &Operation) -> Result<M, String> + Send + 'static,
        install: impl FnOnce(&mut Self, M) + 'static,
        cx: &mut Context<Self>,
    ) {
        let loader = self.loader();
        loader.jobs.cancel();
        loader.error.clear();
        let panel = self.panel_mut();
        panel.focus_next = true;
        panel.stop_scrolling();
        panel.scroll = UniformListScrollHandle::new();
        cx.notify();
        if self.paths().iter().any(|path| path.as_os_str().is_empty()) {
            return;
        }
        let paths = self.paths().clone();
        let op = Operation::bounded();
        let id = self.loader().jobs.begin(&op);
        let task = cx.background_spawn(async move { open(&paths, &op) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |v, cx| {
                if !v.loader().jobs.accept(id) {
                    return;
                }
                match result {
                    Ok(model) => install(v, model),
                    Err(error) => v.loader().error = error,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn leave(&self, cx: &mut Context<Self>) {
        let next = if self.panel().from_folders {
            Start::BackToFolders
        } else {
            Start::Home
        };
        let _ = self.panel().owner.update(cx, |v, cx| v.show(next, cx));
    }

    fn rail(&self, count: usize, marks: Vec<flow::Mark>, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .pt(px(settings::row_height()))
            .h_full()
            .child(flow::vertical_scrollbar(
                &self.panel().scroll,
                grid::RAIL,
                count,
                marks,
                false,
                Self::move_thumb,
                cx,
            ))
    }

    fn pair_frame(
        &mut self,
        key: fn(&mut Self, &KeyDownEvent, &mut Window, &mut Context<Self>),
        toolbar: Div,
        width: f32,
        rail: f32,
        meta: [Option<String>; 2],
        cx: &mut Context<Self>,
    ) -> Div {
        let half = (width - rail) / 2.;
        let [left, right] = meta;
        let headers = controls::sources(rail)
            .child(self.source(0, half, left, cx))
            .child(self.source(1, half, right, cx));
        self.frame(key, cx)
            .on_drop(cx.listener(|v, paths: &ExternalPaths, _, cx| {
                if !v.panel().editing() {
                    let side = usize::from(v.path(0).is_some());
                    v.set_paths(paths.paths(), side, cx);
                }
            }))
            .child(self.menubar(cx))
            .child(toolbar)
            .child(headers)
    }
}
