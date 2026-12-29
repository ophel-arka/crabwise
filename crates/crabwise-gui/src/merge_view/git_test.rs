//! Child process for scripts/check_git_tools.py. Only the test binary exposes
//! this driver. The release executable never reads the test environment.
use super::{Choice, Dialog, Feedback, Leave, MergeCmd, Resolution, Screen, Start, Workspace};
use gpui::{App, Entity, EntityInputHandler, Window};
use std::{process::ExitCode, time::Duration};

#[test]
#[ignore = "invoked by the Git integration test in an isolated worktree"]
fn git_process() {
    let Ok(args) = std::env::var("CRABWISE_TEST_GIT_ARGS") else {
        return;
    };
    let args: Vec<String> = serde_json::from_str(&args).unwrap();
    let (start, tool) = Start::launch(args.into_iter());
    assert!(matches!(start, Start::Merge(_)) && tool.is_some());
    assert!(
        tool.as_ref()
            .unwrap()
            .is_destination("café with spaces.txt".as_ref())
    );
    let code = crate::run(start, tool);
    // libtest maps all failing tests to 101. Forward the real application's
    // status so Git can exercise its trustExitCode path.
    if code != ExitCode::SUCCESS {
        std::process::exit(if code == ExitCode::from(1) { 1 } else { 2 });
    }
}

pub(crate) fn drive(workspace: &Entity<Workspace>, window: &Window, cx: &mut App) {
    let action = std::env::var("CRABWISE_TEST_GIT_ACTION").unwrap();
    let Screen::Merge(view) = &workspace.read(cx).screen else {
        unreachable!();
    };
    let view = view.clone();
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let mut started = false;
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
            let done = handle
                .update(cx, |_, w, cx| {
                    view.update(cx, |v, cx| {
                        if v.jobs.busy() || v.saving {
                            return false;
                        }
                        if !started {
                            started = true;
                            match action.as_str() {
                                "discard" => assert!(v.review.as_ref().unwrap().unresolved() > 0),
                                "copy" | "copy-save" | "markers" => {
                                    if action == "markers" {
                                        v.prepare_save(v.req.output.clone().unwrap(), true, cx);
                                        assert!(v.status.is_error() && !v.saving);
                                    }
                                    v.prepare_save("copy.txt".into(), action == "markers", cx);
                                    return false;
                                }
                                "left" => {
                                    v.act(MergeCmd::Choose(Choice::Pick(Resolution::Left)), w, cx)
                                }
                                "save" | "identical" | "edit-after-save" | "write-error"
                                | "external-change" | "cancel-save" | "reload" => {}
                                _ => panic!("unexpected test action"),
                            }
                            if action != "discard" {
                                v.act(MergeCmd::Save(false), w, cx);
                                return false;
                            }
                        }
                        if matches!(v.dialog, Some(Dialog::Overwrite(_))) {
                            if action == "write-error" {
                                // Fail the optimistic check during publication.
                                std::fs::write(
                                    v.req.output.as_ref().unwrap(),
                                    b"changed during confirmation",
                                )
                                .unwrap();
                            }
                            if action == "cancel-save" {
                                v.act(MergeCmd::Cancel, w, cx);
                            } else {
                                v.act(MergeCmd::Confirm, w, cx);
                                return false;
                            }
                        }
                        if action == "copy-save" && matches!(v.status, Feedback::CopySaved(_)) {
                            v.act(MergeCmd::Save(false), w, cx);
                            return false;
                        }
                        if action == "reload" && matches!(v.status, Feedback::Saved(_)) {
                            v.act(MergeCmd::Reload, w, cx);
                            assert!(matches!(v.dialog, Some(Dialog::Leave(Leave::Replace(_)))));
                            v.act(MergeCmd::Confirm, w, cx);
                            return false;
                        }
                        if action == "edit-after-save" {
                            assert!(matches!(v.status, Feedback::Saved(_)));
                            v.editing = true;
                            v.replace_text_in_range(Some(0..0), "edit", w, cx);
                            assert!(v.protected());
                        }
                        if action == "external-change" {
                            assert!(matches!(v.status, Feedback::Saved(_)));
                            std::fs::write(v.req.output.as_ref().unwrap(), b"changed after saving")
                                .unwrap();
                        }
                        if v.can_close(cx) {
                            w.remove_window();
                        } else {
                            assert!(matches!(v.dialog, Some(Dialog::Leave(Leave::Close))));
                            v.act(MergeCmd::Confirm, w, cx);
                        }
                        true
                    })
                })
                .unwrap();
            if done {
                break;
            }
        }
    })
    .detach();
}
