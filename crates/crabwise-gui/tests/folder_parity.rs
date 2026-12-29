use crabwise_core::Operation;
use crabwise_gui::tree::Tree;
use crabwise_io::folders::{Config, Filter, Status, Text, compare};
use serde_json::{Value, json};
use std::{env, fs, process::Command};

#[test]
fn preview_selection_and_collapsed_folders_survive_completion() {
    let root = tempfile::tempdir().unwrap();
    let cfg = Config::new(root.path().join("a"), root.path().join("b"));
    for r in &cfg.roots {
        fs::create_dir_all(r.join("alpha")).unwrap();
        fs::create_dir_all(r.join("beta")).unwrap();
        fs::write(r.join("alpha/file"), b"file").unwrap();
        fs::write(r.join("beta/file"), b"file").unwrap();
    }
    let mut tree = Tree::default();
    let result = crabwise_io::folders::compare_with_preview(
        &cfg,
        &Operation::default(),
        |_| {},
        Some(|report| {
            tree.publish(report, false);
            assert_eq!(tree.visible.len(), 2);
            tree.selected = 1;
            tree.toggle();
        }),
    )
    .unwrap();
    tree.publish(result, false);
    assert_eq!(tree.current().unwrap().path, "beta");
    assert!(tree.collapsed(tree.current().unwrap()));
    assert_eq!(tree.visible.len(), 3);
    assert_eq!(tree.report.counts.identical, 2);
}

#[test]
fn tree_selection_survives_refresh_filter_and_collapse() {
    let root = tempfile::tempdir().unwrap();
    let cfg = Config::new(root.path().join("a"), root.path().join("b"));
    for r in &cfg.roots {
        fs::create_dir_all(r.join("src/nested")).unwrap();
        fs::write(r.join("src/nested/f.rs"), "left").unwrap();
    }
    let refresh =
        |t: &mut Tree| t.publish(compare(&cfg, &Operation::default(), |_| {}).unwrap(), false);
    let mut t = Tree::default();
    refresh(&mut t);
    t.toggle();
    assert_eq!(t.visible.len(), 1);
    t.expand_all(true);
    t.selected = 2;
    let req = t.request(&cfg).unwrap();
    fs::write(&req.paths[1], "right").unwrap();
    fs::write(cfg.roots[1].join("added"), "right").unwrap();
    refresh(&mut t);
    assert_eq!(t.selected, 3);
    t.filter(Filter::Only(Status::Different));
    assert_eq!(t.selected, 2);
    assert_eq!(t.current().unwrap().path, "src/nested/f.rs");
    assert_eq!(t.entry(0).unwrap().descendants.unwrap().different, 1);
}

#[test]
#[ignore = "uses the release CLI"]
fn folder_report_matches_the_desktop_tree() {
    let root = tempfile::tempdir().unwrap();
    let mut cfg = Config::new(root.path().join("à"), root.path().join("右"));
    for (i, r) in cfg.roots.iter().enumerate() {
        fs::create_dir_all(r.join("src/empty")).unwrap();
        fs::write(r.join("src/f.rs"), format!("fn f(){{}} // {i}\n")).unwrap();
        fs::write(r.join("blob"), [0, i as u8]).unwrap();
        fs::write(r.join("same"), b"same").unwrap();
        fs::write(r.join(format!("only{i}")), b"file").unwrap();
    }
    fs::create_dir(cfg.roots[0].join("kind")).unwrap();
    fs::write(cfg.roots[1].join("kind"), "not a directory").unwrap();
    for flags in [
        &[][..],
        &["--text"][..],
        &["--text", "--status", "changes"][..],
        &["--left-encoding", "windows-1252"][..],
    ] {
        cfg.text = (!flags.is_empty()).then(Text::default);
        if flags.contains(&"--left-encoding") {
            cfg.text.as_mut().unwrap().encodings[0] = Some(crabwise_core::Encoding::Windows1252);
        }
        for missing in [false, true] {
            let mut cfg = cfg.clone();
            if missing {
                cfg.roots[0].push("missing");
            }
            let mut t = Tree::default();
            t.publish(compare(&cfg, &Operation::default(), |_| {}).unwrap(), false);
            if flags.contains(&"--status") {
                t.filter(Filter::Changes);
            }
            let out = Command::new(env::var_os("CRABWISE_CLI").unwrap())
                .args(["folders", "--format", "json"])
                .args(flags)
                .args(&cfg.roots)
                .output()
                .unwrap();
            assert_eq!(
                out.status.code(),
                Some(i32::from(t.report.exit_code(false)))
            );
            let json: Value = serde_json::from_slice(&out.stdout).unwrap();
            assert_eq!(json["counts"], json!(t.report.counts));
            let rows = t
                .visible
                .iter()
                .map(|&i| &t.report.entries[i])
                .collect::<Vec<_>>();
            assert_eq!(json["entries"], json!(rows));
        }
    }
}

#[test]
fn different_code_pages_propagate_from_tree_to_text_comparison() {
    use crabwise_core::Encoding;
    let root = tempfile::tempdir().unwrap();
    let mut config = Config::new(root.path().join("old"), root.path().join("new"));
    for r in &config.roots {
        fs::create_dir(r).unwrap();
        fs::write(r.join("a.txt"), b"\x80").unwrap();
    }
    let encodings = [Some(Encoding::Latin1), Some(Encoding::Windows1252)];
    config.text = Some(Text {
        encodings,
        ..Default::default()
    });
    let mut tree = Tree::default();
    tree.publish(
        compare(&config, &Operation::default(), |_| {}).unwrap(),
        false,
    );
    assert_eq!(tree.current().unwrap().status, Status::Different);
    let req = tree.request(&config).unwrap();
    assert_eq!(req.encodings, encodings);
    let model = crabwise_gui::Diff::compute(&req, &Operation::default()).unwrap();
    assert_eq!(model.docs.each_ref().map(|d| d.as_str()), ["\u{80}", "€"]);
}

#[test]
fn opening_a_pair_keeps_custom_alignment_and_text_options() {
    use crabwise_core::{Algorithm, AlignmentOptions, Encoding, Pairing};
    let root = tempfile::tempdir().unwrap();
    let mut cfg = Config::new(root.path().join("a"), root.path().join("b"));
    for r in &cfg.roots {
        fs::create_dir(r).unwrap();
        fs::write(r.join("example.rs"), b"fn test() {}\n").unwrap();
    }
    let mut text = Text {
        profile: "rust".into(),
        encodings: [Some(Encoding::Utf8), None],
        alignment: AlignmentOptions {
            algorithm: Algorithm::Patience,
            similarity: Some(false),
            skew_tolerance: 327,
            max_work: 54321,
            diagnostics: true,
        },
        ..Default::default()
    };
    text.view.pairing = Pairing::Separate;
    text.view.ignore_unimportant = true;
    text.options.set_ignore_whitespace(true);
    cfg.text = Some(text);
    let mut tree = Tree::default();
    tree.publish(compare(&cfg, &Operation::bounded(), |_| {}).unwrap(), false);
    let req = tree.request(&cfg).unwrap();
    let rules = crabwise_gui::tree::rules(&req);
    let expected = cfg.text.unwrap();
    assert_eq!(rules.profile, expected.profile);
    assert_eq!(rules.options, expected.options);
    assert_eq!(rules.encodings, expected.encodings);
    assert_eq!(rules.alignment, expected.alignment);
    assert!(rules.view.ignore_unimportant);
    assert_eq!(rules.view.pairing, Pairing::Separate);
    assert!(!rules.view.inline);
}
