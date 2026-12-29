use crabwise_core::Operation;
use crabwise_io::folders::{
    Config, Criterion, Filter, Progress, Report, Status, Text, compare, compare_with_preview,
};
use std::fs;
use tempfile::TempDir;

fn roots() -> (TempDir, Config) {
    let dir = tempfile::tempdir().unwrap();
    let cfg = Config::new(dir.path().join("before"), dir.path().join("after"));
    for r in &cfg.roots {
        fs::create_dir(r).unwrap();
    }
    (dir, cfg)
}

fn both(cfg: &Config, path: &str, left: &[u8], right: &[u8]) {
    for (r, bytes) in cfg.roots.iter().zip([left, right]) {
        let p = r.join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    }
}

#[test]
fn preview_aligns_only_the_roots_and_never_guesses_equality() {
    let (_d, mut cfg) = roots();
    both(&cfg, "common/deep/item.txt", b"a", b"b");
    both(&cfg, "pair.txt", b"a", b"a");
    both(&cfg, "target/ignore", b"x", b"y");
    fs::create_dir(cfg.roots[1].join("only")).unwrap();
    cfg.exclude.push("target".into());
    let mut seen = false;
    let result = compare_with_preview(
        &cfg,
        &Operation::default(),
        |_| {},
        Some(|top: Report| {
            assert!(!top.inventory_complete);
            assert_eq!(top.exit_code(false), 2);
            assert_eq!(
                top.entries
                    .iter()
                    .map(|e| e.path.as_str())
                    .collect::<Vec<_>>(),
                ["common", "only", "pair.txt"]
            );
            assert_eq!(top.counts.pending, 2);
            assert_eq!(top.counts.right_only, 1);
            assert!(
                top.entries
                    .iter()
                    .all(|e| e.parent.is_none() && e.depth == 0)
            );
            assert_eq!(top.entries[0].status, Status::Pending);
            assert_eq!(top.entries[2].status, Status::Pending);
            seen = true;
        }),
    )
    .unwrap();
    assert!(seen && result.inventory_complete);
    assert_eq!(result.counts.identical, 1);
    assert_eq!(result.counts.different, 1);
    assert_eq!(result.counts.total(), 5);

    cfg.include.push("**/item.txt".into());
    let filtered = compare_with_preview(
        &cfg,
        &Operation::default(),
        |_| {},
        Some(|_| panic!("cannot infer matching ancestors from the root listing")),
    )
    .unwrap();
    assert_eq!(filtered.counts.total(), 3);
}

#[test]
fn cancelling_after_preview_keeps_unscanned_branches_pending() {
    let (_d, cfg) = roots();
    both(&cfg, "dir/a", b"1", b"2");
    let op = Operation::default();
    let r = compare_with_preview(&cfg, &op, |_| {}, Some(|_| op.cancellation().cancel())).unwrap();
    assert!(r.interrupted.is_some());
    assert!(!r.inventory_complete);
    assert_eq!(r.counts.pending, 1);
    assert_eq!(r.counts.total(), 1);
    assert_eq!(r.exit_code(false), 2);
}

#[test]
fn same_timestamp_is_no_proof_and_aggregates_are_recursive() {
    let (_d, cfg) = roots();
    let [a, b] = &cfg.roots;
    let mut x = vec![0; 65537];
    let mut y = x.clone();
    y[65536] = 1;
    both(&cfg, "src/à/中", &x, &y);
    both(&cfg, "src/à/unchanged", &x, &x);
    x.clear();
    both(&cfg, "empty", &x, &x);
    for root in &cfg.roots {
        fs::File::options()
            .write(true)
            .open(root.join("src/à/中"))
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1700000000))
            .unwrap();
        fs::create_dir(root.join("blank")).unwrap();
    }
    fs::create_dir(a.join("mix")).unwrap();
    fs::write(a.join("mix/only"), "a").unwrap();
    fs::write(b.join("mix"), "file").unwrap();
    fs::write(b.join("added"), "b").unwrap();
    let op = Operation::default();
    let r = compare(&cfg, &op, |_| {}).unwrap();
    assert_eq!(r.counts.total(), 9);
    assert_eq!(r.counts.identical, 2);
    assert_eq!(r.counts.type_conflict, 1);
    assert_eq!(r.counts.left_only, 1);
    assert_eq!(r.counts.right_only, 1);
    assert_eq!(r.counts.different, 1);
    let shown = r.visible(Filter::Only(Status::Different), false);
    assert_eq!(
        shown
            .iter()
            .map(|&i| r.entries[i].path.as_str())
            .collect::<Vec<_>>(),
        ["src", "src/à", "src/à/中"]
    );
    assert_eq!(r.entries[shown[0]].descendants.unwrap().identical, 1);
    let differing = &r.entries[shown[2]];
    assert_eq!(differing.criterion, Criterion::Bytes);
    assert!(!r.changed_on_disk(&cfg, &op));
    fs::write(a.join("src/à/中"), "changed").unwrap();
    assert!(r.changed_on_disk(&cfg, &op));
    assert!(differing.checked_paths(&cfg).is_err());
}

#[test]
fn text_equivalence_binary_fallback_and_masks() {
    let (_d, mut cfg) = roots();
    both(
        &cfg,
        "src/test.rs",
        b"fn f(){} // old\n",
        b"fn f(){} // longer\n",
    );
    both(&cfg, "generated/tmp.rs", b"1", b"2");
    both(&cfg, "x.bin", b"\0a", b"\0b");
    both(&cfg, "missing.txt", b"x", b"y");
    cfg.include = vec!["**/*.rs".into(), "?.bin".into()];
    cfg.exclude = vec!["generated".into()];
    cfg.text = Some(Text::default());
    let r = compare(&cfg, &Operation::default(), |_| {}).unwrap();
    assert_eq!(r.entries.len(), 3);
    assert_eq!(r.entries[1].profile.as_deref(), Some("rust"));
    assert_eq!(r.entries[1].status, Status::Equivalent);
    assert_eq!(r.entries[2].status, Status::Different);
    assert!(r.entries[2].binary);
    assert_eq!(r.counts.changes(true), 1);
    assert_eq!(r.counts.changes(false), 2);
}

#[test]
fn path_case_keeps_real_spellings() {
    let (_d, mut cfg) = roots();
    fs::write(cfg.roots[0].join("Name"), b"a").unwrap();
    fs::write(cfg.roots[1].join("name"), b"a").unwrap();
    cfg.ignore_name_case = false;
    assert_eq!(
        compare(&cfg, &Operation::default(), |_| {})
            .unwrap()
            .counts
            .total(),
        2
    );
    cfg.ignore_name_case = true;
    let r = compare(&cfg, &Operation::default(), |_| {}).unwrap();
    assert_eq!(r.entries[0].status, Status::Identical);
    assert_eq!(r.entries[0].right.as_ref().unwrap().path, "name");
    #[cfg(unix)]
    {
        fs::write(cfg.roots[0].join("name"), b"a").unwrap();
        if fs::read_dir(&cfg.roots[0]).unwrap().count() == 2 {
            let r = compare(&cfg, &Operation::default(), |_| {}).unwrap();
            assert_eq!(r.counts.error, 3);
        }
    }
}

#[test]
fn errors_and_interruption_never_mean_equal_or_missing() {
    let (_d, cfg) = roots();
    for i in 0..6 {
        both(&cfg, &i.to_string(), b"a", b"a");
    }
    let op = Operation::default();
    let r = compare(&cfg, &op, |p| match p {
        Progress::Comparing { done: 0, .. } => {
            fs::write(cfg.roots[1].join("0"), b"edited").unwrap()
        }
        Progress::Comparing { done: 1, .. } => fs::remove_file(cfg.roots[1].join("1")).unwrap(),
        Progress::Comparing { done: 3, .. } => op.cancellation().cancel(),
        _ => {}
    })
    .unwrap();
    assert_eq!(r.counts.error, 2);
    assert_eq!(r.counts.identical, 1);
    assert_eq!(r.counts.pending, 3);
    assert!(r.interrupted.is_some() && r.inventory_complete);
    assert_eq!(r.exit_code(false), 2);
    assert!(r.entries[0].error.as_ref().unwrap().contains("changed"));
    assert_eq!(r.counts.left_only, 0);
}

#[test]
fn interruption_inside_a_wide_directory_keeps_discovered_paths_pending() {
    let (_d, cfg) = roots();
    for i in 0..145 {
        fs::write(cfg.roots[0].join(i.to_string()), b"").unwrap();
    }
    let op = Operation::default();
    let r = compare(&cfg, &op, |p| {
        if p == Progress::Discovering(128) {
            op.cancellation().cancel()
        }
    })
    .unwrap();
    assert!(!r.inventory_complete);
    assert_eq!(r.counts.pending, 128);
    assert_eq!(r.counts.left_only, 0);
}

#[test]
fn text_budget_is_reused_per_file() {
    let (_d, mut cfg) = roots();
    cfg.text = Some(Text::default());
    for i in 0..32 {
        both(&cfg, &i.to_string(), &[b'a'; 2048], &[b'b'; 2048]);
    }
    let op = Operation::new(1_000_000, 10000000);
    let r = compare(&cfg, &op, |_| {}).unwrap();
    assert_eq!(r.counts.different, 32);
    assert_eq!(op.remaining_bytes(), 1_000_000);
}

#[cfg(unix)]
#[test]
fn links_never_escape_or_recurse() {
    use std::os::unix::fs::symlink;
    let (d, mut cfg) = roots();
    symlink(d.path(), cfg.roots[0].join("cycle")).unwrap();
    symlink("/does-not-exist", cfg.roots[1].join("broken")).unwrap();
    let r = compare(&cfg, &Operation::default(), |_| {}).unwrap();
    assert_eq!(r.counts.skipped, 2);
    cfg.roots[0].push("cycle");
    let r = compare(&cfg, &Operation::default(), |_| {}).unwrap();
    assert_eq!(r.exit_code(false), 2);
}

#[cfg(windows)]
#[test]
fn access_denied_is_an_error_not_an_orphan() {
    use std::os::windows::fs::OpenOptionsExt;
    let (_d, cfg) = roots();
    both(&cfg, "locked", b"abc", b"abc");
    let _lock = fs::File::options()
        .read(true)
        .share_mode(0)
        .open(cfg.roots[1].join("locked"))
        .unwrap();
    let r = compare(&cfg, &Operation::default(), |_| {}).unwrap();
    assert_eq!(r.counts.error, 1);
    assert!(r.entries[0].error.is_some());
    assert_eq!(r.exit_code(false), 2);
}

#[test]
fn post_read_validation_rejects_a_concurrent_change() {
    let (_d, mut cfg) = roots();
    cfg.text = Some(Text::default());
    both(&cfg, "file", b"old\n", b"new\n");
    let file = cfg.roots[1].join("file");
    let op = Operation::default().with_progress(move |stage| {
        // Preparing runs after decoding, before the pair verdict is published.
        if stage == crabwise_core::Stage::Preparing {
            fs::write(&file, b"another version\n").unwrap();
        }
    });
    let r = compare(&cfg, &op, |_| {}).unwrap();
    assert_eq!(r.counts.error, 1);
    assert_eq!(r.counts.different, 0);
}

#[test]
fn hidden_folder_can_gain_a_matching_file() {
    let (_d, mut cfg) = roots();
    cfg.include = vec!["*.rs".into()];
    both(&cfg, "a/b/doc.txt", b"x", b"x");
    let op = Operation::default();
    let r = compare(&cfg, &op, |_| {}).unwrap();
    assert!(r.entries.is_empty());
    assert!(!r.changed_on_disk(&cfg, &op));
    fs::write(cfg.roots[0].join("a/b/first.rs"), b"new").unwrap();
    // Force a new timestamp even on filesystems with coarse time granularity.
    let folder = cfg.roots[0].join("a/b");
    #[cfg(windows)]
    let dir = {
        use std::os::windows::fs::OpenOptionsExt;
        fs::File::options()
            .access_mode(0x100)
            .custom_flags(0x0200_0000)
            .open(folder)
            .unwrap()
    };
    #[cfg(not(windows))]
    let dir = fs::File::open(folder).unwrap();
    dir.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1700000000))
        .unwrap();
    assert!(r.changed_on_disk(&cfg, &op));
}
