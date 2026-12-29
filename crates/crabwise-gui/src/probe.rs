//! Opt-in release benchmark. Only linked by scripts/gui.ps1 -Measure.
use super::*;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub(super) fn start(view: &Entity<Workspace>, window: &Window) {
    let Some(path) = std::env::var_os("CRABWISE_MEASURE_DIR") else {
        return;
    };
    if std::env::var_os("CRABWISE_MEASURE_CYCLES").is_some() {
        Cycles {
            path: path.into(),
            view: view.downgrade(),
            step: 0,
            settled: 0,
        }
        .schedule(window);
        return;
    }
    let probe = Probe {
        path: path.into(),
        view: view.downgrade(),
        first: 0.,
        ready: 0.,
        last: Instant::now(),
        frames: Vec::new(),
        warmup: 6,
    };
    probe.schedule(window);
}

// Record resident memory on the same window, including the intervals on Home.
// The parent samples after the old scene has been released, before advancing.
struct Cycles {
    path: PathBuf,
    view: WeakEntity<Workspace>,
    step: usize,
    settled: usize,
}

impl Cycles {
    fn schedule(mut self, w: &Window) {
        w.on_next_frame(move |w, cx| {
            let Some(view) = self.view.upgrade() else {
                return;
            };
            let ready = match &view.read(cx).screen {
                Screen::Home | Screen::Folders(_) | Screen::Hex(_) | Screen::Table(_) => true,
                Screen::Diff(d) => d.read(cx).model.is_some(),
                Screen::Merge(m) => m.read(cx).measured_scroll().is_some(),
            };
            if ready {
                self.settled += 1;
                let flag = self.path.join(format!("sample-{}", self.step));
                if self.settled == 12 {
                    std::fs::write(flag, b"").unwrap();
                } else if self.settled > 12 && !flag.exists() {
                    self.step += 1;
                    if self.step == 16 {
                        w.remove_window();
                        return;
                    }
                    self.settled = 0;
                    let start = if self.step.is_multiple_of(2) {
                        Start::parse(std::env::args_os())
                    } else {
                        Start::Home
                    };
                    view.update(cx, |v, cx| v.show(start, cx));
                }
            }
            self.schedule(w);
        });
    }
}

struct Probe {
    path: PathBuf,
    view: WeakEntity<Workspace>,
    first: f64,
    ready: f64,
    last: Instant,
    frames: Vec<f64>,
    warmup: usize,
}

impl Probe {
    fn schedule(mut self, w: &Window) {
        w.on_next_frame(move |w, cx| {
            let at = Instant::now();
            let stamp = || {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_secs_f64()
            };
            if self.first == 0. {
                self.first = stamp();
            }
            let Some(view) = self.view.upgrade() else {
                return;
            };
            let workspace = view.read(cx);
            let (handle, id) = match &workspace.screen {
                Screen::Merge(m) => (m.read(cx).measured_scroll(), m.entity_id()),
                Screen::Diff(d) => {
                    let diff = d.read(cx);
                    (diff.model.as_ref().map(|_| &diff.scroll), d.entity_id())
                }
                Screen::Folders(f) => {
                    let (rows, busy) = f.read(cx).measured_rows();
                    if self.ready == 0. && rows > 0 {
                        self.ready = stamp();
                    }
                    if busy {
                        self.schedule(w);
                    } else {
                        let report = serde_json::json!({
                            "first": self.first, "ready": self.ready,
                            "complete": stamp(), "rows": rows,
                        });
                        std::fs::write(self.path.join("folders.json"), report.to_string()).unwrap();
                        w.remove_window();
                    }
                    return;
                }
                Screen::Home | Screen::Hex(_) | Screen::Table(_) => return,
            };
            let Some(handle) = handle.filter(|h| h.0.borrow().base_handle.max_offset().y > px(0.))
            else {
                self.schedule(w);
                return;
            };
            if self.ready == 0. {
                self.ready = stamp();
                std::fs::write(self.path.join("ready"), b"").unwrap();
            }
            if self.warmup > 0 {
                self.warmup -= 1;
            } else {
                self.frames
                    .push(at.duration_since(self.last).as_secs_f64() * 1000.);
            }
            self.last = at;
            if self.frames.len() == 48 {
                let (mode, conflicts) = match &workspace.screen {
                    Screen::Merge(m) => (settings::merge_mode(), m.read(cx).measured_conflicts()),
                    _ => (settings::mode(), None),
                };
                let scroll = handle.0.borrow().base_handle.offset().y;
                let report = serde_json::json!({
                    "mode": format!("{mode:?}"), "conflicts": conflicts,
                    "scrolled_px": -f32::from(scroll),
                    "first": self.first, "ready": self.ready, "frames_ms": self.frames,
                    "width": f32::from(w.viewport_size().width),
                    "height": f32::from(w.viewport_size().height)
                });
                std::fs::write(self.path.join("frames.json"), report.to_string()).unwrap();
                w.remove_window();
                return;
            }
            let base = handle.0.borrow().base_handle.clone();
            let y = settings::row_height() * (80 + self.frames.len() * 3) as f32;
            base.set_offset(point(px(0.), -px(y)));
            cx.notify(id);
            self.schedule(w);
        });
    }
}
