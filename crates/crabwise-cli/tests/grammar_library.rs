use std::{fs, process::Command};

#[test]
fn cli_uses_the_user_library_only_on_request_and_never_discovers_project_grammars() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let cfg = if cfg!(target_os = "macos") {
        root.join("Library/Application Support")
    } else {
        root.to_path_buf()
    };
    let active = cfg.join("Crabwise/grammars");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_crabwise-cli"))
            .args(args)
            .current_dir(root)
            .env("APPDATA", root)
            .env("HOME", root)
            .env("XDG_CONFIG_HOME", root)
            .output()
            .unwrap()
    };
    fs::create_dir(root.join("grammars")).unwrap();
    fs::write(
        root.join("grammars/project.json"),
        r#"{"name":"untrusted"}"#,
    )
    .unwrap();
    fs::write(root.join("a.notes"), "section one # A\n").unwrap();
    fs::write(root.join("b.notes"), "section one # B\n").unwrap();
    let args = ["compare", "--ignore-unimportant", "a.notes", "b.notes"];
    assert_eq!(run(&args).status.code(), Some(1));
    assert!(!active.exists());
    fs::create_dir_all(&active).unwrap();
    fs::write(
        active.join("notes.json"),
        include_bytes!("../../../examples/grammars/notes.json"),
    )
    .unwrap();
    fs::write(active.join("broken.json"), "{").unwrap();
    let out = run(&["profiles", "--user-grammars"]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("broken.json"));
    let list = String::from_utf8(out.stdout).unwrap();
    assert!(list.contains("notes"));
    assert!(!list.contains("untrusted"));
    assert!(active.join("rust.json").is_file());
    assert_eq!(run(&args).status.code(), Some(1));
    let out = run(&[&args[..], &["--user-grammars"]].concat());
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    fs::copy(active.join("notes.json"), root.join("local.json")).unwrap();
    let explicit = run(&[&args[..], &["--grammar", "local.json"]].concat());
    assert!(explicit.status.success());
    assert_eq!(explicit.stdout, out.stdout);
    assert!(explicit.stderr.is_empty());

    fs::create_dir(root.join("L")).unwrap();
    fs::create_dir(root.join("R")).unwrap();
    fs::copy(root.join("a.notes"), root.join("L/test.notes")).unwrap();
    fs::copy(root.join("b.notes"), root.join("R/test.notes")).unwrap();
    for args in [
        &["diff", "--ignore-unimportant", "a.notes", "b.notes"][..],
        &["merge", "--base", "a.notes", "a.notes", "b.notes"],
        &["folders", "--ignore-unimportant", "L", "R"],
    ] {
        let options = ["--profile", "notes", "--format", "json"];
        let user = run(&[args, &options, &["--user-grammars"]].concat());
        let local = run(&[args, &options, &["--grammar", "local.json"]].concat());
        assert!(
            user.status.success(),
            "{args:?} {}",
            String::from_utf8_lossy(&user.stderr)
        );
        assert!(local.status.success());
        assert_eq!(user.stdout, local.stdout);
        if args[0] == "merge" {
            assert_eq!(
                user.stderr, local.stderr,
                "merge report must stay machine readable"
            );
        }
    }
}
