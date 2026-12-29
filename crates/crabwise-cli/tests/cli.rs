use std::{fs, path::Path, process::Command};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");

fn run(dir: &Path, args: &[&str], expected: i32) -> Vec<u8> {
    let result = Command::new(env!("CARGO_BIN_EXE_crabwise-cli"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(expected), "{args:?}: {result:?}");
    if expected == 2 {
        assert!(result.stdout.is_empty());
        assert!(result.stderr.starts_with(b"crabwise-cli: "));
        result.stderr
    } else {
        assert!(result.stderr.is_empty());
        result.stdout
    }
}

fn cli(args: &[&str], expected: i32) -> Vec<u8> {
    run(Path::new(FIXTURES), args, expected)
}

#[test]
fn automatic_cpp_profile_distinguishes_url_and_comments() {
    let compare = |extra: &[&str], expected| {
        let mut args = vec!["compare", "--format", "json"];
        args.extend_from_slice(extra);
        args.extend(["g01-left.cpp", "g01-right.cpp"]);
        serde_json::from_slice::<serde_json::Value>(&cli(&args, expected)).unwrap()
    };
    let report = compare(&["--ignore-unimportant"], 0);
    assert_eq!(report["rules"]["profile"], "cpp");
    assert_eq!(report["outcome"], "equivalent");
    let spans = report["left"]["lines"][2]["spans"].as_array().unwrap();
    assert!(spans.iter().any(|s| s["element"] == "string"));
    assert!(!spans.iter().any(|s| s["element"] == "comment"));
    assert_eq!(compare(&["--keep-comments"], 1)["outcome"], "different");
    let data = cli(
        &[
            "profiles",
            "--grammar",
            "../examples/grammars/notes.json",
            "--show",
            "notes",
        ],
        0,
    );
    let profile: serde_json::Value = serde_json::from_slice(&data).unwrap();
    assert_eq!(profile["name"], "notes");
}

#[test]
fn automatic_profiles_cover_csharp_typescript_and_css_variants() {
    with_inputs("language-variants", b"", b"", |dir| {
        for (left, right, expected) in [
            ("a.cs", "b.CSX", "csharp"),
            ("a.d.ts", "b.TSX", "typescript"),
            ("a.mts", "b.cts", "typescript"),
            ("a.css", "b.CSS", "css"),
        ] {
            fs::write(dir.join(left), "/* before */").unwrap();
            fs::write(dir.join(right), "/* after */").unwrap();
            let report = run(
                dir,
                &[
                    "compare",
                    "--format",
                    "json",
                    "--ignore-unimportant",
                    left,
                    right,
                ],
                0,
            );
            let report: serde_json::Value = serde_json::from_slice(&report).unwrap();
            assert_eq!(report["rules"]["profile"], expected);
            assert_eq!(report["outcome"], "equivalent");
            for name in [left, right] {
                fs::remove_file(dir.join(name)).unwrap();
            }
        }
    });
}

#[test]
fn grammar_cli_supports_export_local_overrides_and_strict_errors() {
    let listing = String::from_utf8(cli(&["profiles"], 0)).unwrap();
    assert_eq!(listing.lines().count(), 19);
    let mut profile: serde_json::Value =
        serde_json::from_slice(&cli(&["profiles", "--show", "cpp"], 0)).unwrap();
    profile["name"] = "sample".into();
    profile["extensions"] = serde_json::json!(["rs"]);
    with_inputs("grammar", b"x // one\n", b"x // two\n", |dir| {
        let file = dir.join("sample.json");
        fs::write(&file, serde_json::to_vec(&profile).unwrap()).unwrap();
        let result = run(
            dir,
            &[
                "diff",
                "--format",
                "json",
                "--grammar",
                "sample.json",
                "a.rs",
                "b.rs",
            ],
            1,
        );
        let report: serde_json::Value = serde_json::from_slice(&result).unwrap();
        assert_eq!(report["rules"]["profile"], "sample");
        assert_eq!(report["outcome"], "equivalent");
        assert_eq!(
            run(
                dir,
                &[
                    "compare",
                    "--grammar",
                    "sample.json",
                    "--profile",
                    "sample",
                    "--ignore-unimportant",
                    "a.rs",
                    "b.rs"
                ],
                0
            ),
            b"equivalent\n"
        );
        run(dir, &["compare", "--profile", "sample", "a.rs", "b.rs"], 2);
        run(
            dir,
            &[
                "diff",
                "--profile",
                "plain",
                "--grammar",
                "missing.json",
                "a.rs",
                "b.rs",
            ],
            2,
        );
        fs::write(&file, br#"{"name":"broken","typo":1}"#).unwrap();
        run(dir, &["profiles", "--grammar", "sample.json"], 2);
        fs::remove_file(file).unwrap();
    });
}

#[test]
fn d01_empty_and_blank_have_correct_coordinates() {
    assert_eq!(
        cli(&["diff", "d01-empty.txt", "d01-blank.txt"], 1),
        b"--- d01-empty.txt\n+++ d01-blank.txt\n@@ -0,0 +1 @@\n+\n"
    );
    assert_eq!(
        cli(&["diff", "d01-blank.txt", "d01-empty.txt"], 1),
        b"--- d01-blank.txt\n+++ d01-empty.txt\n@@ -1 +0,0 @@\n-\n"
    );
}

#[test]
fn d02_zero_context_and_joined_hunks() {
    assert_eq!(
        cli(&["diff", "-U0", "d02-body.txt", "d02-edges.txt"], 1),
        b"--- d02-body.txt\n+++ d02-edges.txt\n@@ -0,0 +1 @@\n+head\n@@ -1,0 +3 @@\n+tail\n"
    );
    assert_eq!(
        cli(
            &[
                "diff",
                "d02-edges.txt",
                "d02-body.txt",
                "--context-lines",
                "1"
            ],
            1
        ),
        b"--- d02-edges.txt\n+++ d02-body.txt\n@@ -1,3 +1 @@\n-head\n body\n-tail\n"
    );
}

#[test]
fn d03_mixed_endings_and_missing_final_newline() {
    assert_eq!(
        cli(&["diff", "d03-left.txt", "d03-right.txt"], 1),
        include_bytes!("../../../fixtures/d03.expected.diff")
    );
    assert_eq!(cli(&["diff", "-U", "0", "d03-right.txt", "d03-left.txt"], 1),
        b"--- d03-right.txt\n+++ d03-left.txt\n@@ -1 +1 @@\n-a\n+a\r\n@@ -3 +3 @@\n-c\n+c\n\\ No newline at end of file\n");
}

#[test]
fn d04_exit_codes_and_channels() {
    assert_eq!(
        cli(&["compare", "d01-empty.txt", "d01-empty.txt"], 0),
        b"identical\n"
    );
    assert_eq!(
        cli(&["compare", "d03-left.txt", "d03-right.txt"], 1),
        b"different\n"
    );
    assert!(cli(&["diff", "d03-right.txt", "d03-right.txt"], 0).is_empty());
    for subcommand in ["compare", "diff"] {
        let err = cli(&[subcommand, "d01-blank.txt", "missing.txt"], 2);
        assert!(String::from_utf8_lossy(&err).contains("missing.txt"));
    }
}

#[test]
fn d05_duplicate_and_q01_replacement() {
    assert_eq!(
        cli(&["diff", "d05-left.txt", "d05-right.txt"], 1),
        b"--- d05-left.txt\n+++ d05-right.txt\n@@ -1,3 +1,2 @@\n go\n go\n-go\n"
    );
    assert_eq!(
        cli(
            &[
                "diff",
                "--algorithm",
                "myers",
                "q01-left.txt",
                "q01-right.txt"
            ],
            1
        ),
        b"--- q01-left.txt\n+++ q01-right.txt\n@@ -1,3 +1,3 @@\n A\n-B\n+X\n C\n"
    );
}

#[test]
fn invalid_arguments_are_not_differences() {
    for args in [
        &[][..],
        &["diff"],
        &["compare", "a", "b", "c"],
        &["diff", "-U", "-1", "a", "b"],
        &["diff", "--algorithm", "standard", "a", "b"],
        &["compare", "--unknown", "a", "b"],
    ] {
        cli(args, 2);
    }
    assert!(cli(&["--help"], 0).starts_with(b"Crabwise"));
    assert_eq!(
        cli(&["-V"], 0),
        format!("crabwise-cli {}\n", env!("CARGO_PKG_VERSION")).as_bytes()
    );
}

#[test]
fn binary_reading_unicode_paths_and_end_of_options() {
    let dir = std::env::temp_dir().join(format!("crabwise-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let (a, b) = ("-sauté one", "two");
    let mut bytes = vec![0; 100_000];
    fs::write(dir.join(a), &bytes).unwrap();
    fs::write(dir.join(b), &bytes).unwrap();
    assert_eq!(run(&dir, &["compare", "--", a, b], 0), b"identical\n");
    bytes.push(0xff);
    fs::write(dir.join(b), &bytes).unwrap();
    assert_eq!(run(&dir, &["compare", "--", a, b], 1), b"different\n");
    for (x, y, error) in [(a, b, "NUL"), (b, a, "invalid UTF-8")] {
        let err = run(&dir, &["diff", "--", x, y], 2);
        assert!(String::from_utf8_lossy(&err).contains(error));
    }

    fs::write(dir.join(a), "\u{feff}🙂\nend").unwrap();
    fs::write(dir.join(b), "🙂\nend").unwrap();
    assert_eq!(run(&dir, &["diff", "--", a, b], 1),
        "--- \"-sauté one\"\n+++ two\n@@ -1,2 +1,2 @@\n-\u{feff}🙂\n+🙂\n end\n\\ No newline at end of file\n".as_bytes());
    assert_eq!(fs::read_to_string(dir.join(a)).unwrap(), "\u{feff}🙂\nend");
    assert_eq!(fs::read_to_string(dir.join(b)).unwrap(), "🙂\nend");
    fs::remove_file(dir.join(a)).unwrap();
    fs::remove_file(dir.join(b)).unwrap();
    fs::remove_dir(&dir).unwrap();
}

fn with_inputs(test: &str, a: &[u8], b: &[u8], check: impl FnOnce(&Path)) {
    let dir = std::env::temp_dir().join(format!("crabwise-{test}-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("a.rs"), a).unwrap();
    fs::write(dir.join("b.rs"), b).unwrap();
    check(&dir);
    for (name, original) in [("a.rs", a), ("b.rs", b)] {
        assert_eq!(fs::read(dir.join(name)).unwrap(), original);
        fs::remove_file(dir.join(name)).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

#[test]
fn d06_d07_utf16_preview_and_malformed_input() {
    with_inputs("utf16", b"a\r\n", b"\xfe\xff\0a\0\r\0\n", |dir| {
        assert_eq!(run(dir, &["compare", "a.rs", "b.rs"], 1), b"different\n");
        assert_eq!(
            run(dir, &["compare", "--profile", "plain", "a.rs", "b.rs"], 1),
            b"equivalent\n"
        );
        assert_eq!(
            run(dir, &["compare", "--ignore-unimportant", "a.rs", "b.rs"], 0),
            b"equivalent\n"
        );
        assert!(run(dir, &["diff", "a.rs", "b.rs"], 1).starts_with(b"# UTF-8 preview"));
        let j: serde_json::Value =
            serde_json::from_slice(&run(dir, &["diff", "--format", "json", "a.rs", "b.rs"], 1))
                .unwrap();
        assert_eq!(j["encoding_changed"], true);
        assert_eq!(j["right"]["encoding"], "utf16_be");
        assert_eq!(j["right"]["lines"][0]["source_bytes"]["end"], 8);
        assert_eq!(j["edits"][0]["class"], "equal");
    });
    with_inputs("invalid16", b"", b"\xff\xfeX", |dir| {
        assert_eq!(run(dir, &["compare", "a.rs", "b.rs"], 1), b"different\n");
        let err = run(dir, &["diff", "--format", "json", "a.rs", "b.rs"], 2);
        assert!(String::from_utf8_lossy(&err).contains("invalid UTF-16 at byte 2"));
    });
}

#[test]
fn d08_d09_filter_preserves_original_json_and_status() {
    with_inputs(
        "filter",
        "sauté\t🙂\n".as_bytes(),
        "sauté🙂\n".as_bytes(),
        |dir| {
            for cmd in ["compare", "diff"] {
                let args = [cmd, "a.rs", "b.rs", "--ignore-inner-space"];
                let plain = run(dir, &args, 1);
                let filtered = run(dir, &[&args[..], &["--ignore-unimportant"]].concat(), 0);
                if cmd == "compare" {
                    assert_eq!(plain, b"equivalent\n");
                    assert_eq!(filtered, b"equivalent\n");
                } else {
                    assert!(plain.starts_with(b"# Crabwise text report"));
                    assert!(filtered.is_empty());
                }
                for (filter, code) in [(false, 1), (true, 0)] {
                    let mut argv = args.to_vec();
                    argv.extend(["--format", "json", "--inline"]);
                    if filter {
                        argv.push("--ignore-unimportant");
                    }
                    let j: serde_json::Value =
                        serde_json::from_slice(&run(dir, &argv, code)).unwrap();
                    assert_eq!(j["outcome"], "equivalent");
                    assert_eq!(j["view"]["ignore_unimportant"], filter);
                    assert_eq!(j["rules"]["ignore_inner_space"], true);
                    assert_eq!(j["left"]["lines"][0]["text"], "sauté\t🙂");
                    assert_eq!(j["right"]["lines"][0]["text"], "sauté🙂");
                    assert_eq!(j["edits"][0]["class"], "unimportant");
                    assert_eq!(j["edits"][0]["visible"], !filter);
                    assert_eq!(
                        j["edits"][0]["inline"][1]["left"],
                        serde_json::json!({"start":6,"end":7})
                    );
                }
            }
        },
    );
}

#[test]
fn p03_p07_cli_preserves_rule_order_and_rejects_unsupported_rules() {
    with_inputs("rules", b"id=123 // note\n", b"id=N // note\n", |dir| {
        let args = [
            "diff",
            "--profile",
            "rust",
            "--weight",
            "wp2",
            "id",
            "--weight",
            "wp5",
            "id",
            "--replace",
            r"\d+",
            "N",
            "--replace",
            "123",
            "X",
            "--format",
            "json",
            "a.rs",
            "b.rs",
            "--ignore-unimportant",
        ];
        let j: serde_json::Value = serde_json::from_slice(&run(dir, &args, 0)).unwrap();
        assert_eq!(j["left"]["lines"][0]["weight"], 250);
        assert_eq!(j["left"]["lines"][0]["substitutions"][0]["rule"], 0);
        assert_eq!(j["edits"][0]["class"], "substitution");
        assert_eq!(j["edits"][0]["visible"], false);
        for invalid in [
            &["--weight", "wp6", "id"][..],
            &["--weight", "wp1", "("],
            &["--replace", r"(x)\1", "x"],
            &["--inline"],
        ] {
            run(dir, &[&["diff", "a.rs", "b.rs"], invalid].concat(), 2);
        }
    });
}

#[test]
fn d06_bare_cr_stays_inside_one_git_line() {
    with_inputs("barecr", b"A\rB\n", b"X\rB\n", |dir| {
        assert_eq!(
            run(dir, &["diff", "-U0", "a.rs", "b.rs"], 1),
            b"--- a.rs\n+++ b.rs\n@@ -1 +1 @@\n-A\rB\n+X\rB\n"
        );
        let j: serde_json::Value =
            serde_json::from_slice(&run(dir, &["diff", "--format", "json", "a.rs", "b.rs"], 1))
                .unwrap();
        assert_eq!(j["left"]["lines"][0]["ending"], "cr");
        assert_eq!(j["edits"][1]["class"], "equal");
    });
}

#[test]
fn algorithms_and_diagnostics_use_the_requested_profile() {
    for algorithm in ["standard", "myers", "position", "patience"] {
        let data = cli(
            &[
                "diff",
                "--algorithm",
                algorithm,
                "--format",
                "json",
                "--diagnostics",
                "q01-left.txt",
                "q01-right.txt",
            ],
            1,
        );
        let j: serde_json::Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(j["algorithm"], algorithm);
        assert!(j["diagnostics"].is_object());
        assert_eq!(
            j["settings"]["similarity"],
            matches!(algorithm, "standard" | "patience")
        );
    }
    let data = cli(
        &[
            "compare",
            "--format",
            "json",
            "q01-left.txt",
            "q01-right.txt",
        ],
        1,
    );
    let j: serde_json::Value = serde_json::from_slice(&data).unwrap();
    assert_eq!(j["algorithm"], "standard");
    for flags in [
        &["--algorithm", "myers", "--similarity", "on"][..],
        &["--algorithm", "position", "--similarity", "off"],
        &["--max-work", "1"],
        &["--skew-tolerance", "0"],
        &["--similarity", "on", "--never-align-diffs"],
    ] {
        cli(
            &[
                &["diff", "--format", "json", "q01-left.txt", "q01-right.txt"],
                flags,
            ]
            .concat(),
            2,
        );
    }
}

#[test]
fn per_side_encoding_overrides_and_original_offsets() {
    use serde_json::{Value, json};
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    fs::write(dir.join("a"), b"\x80\r\nend").unwrap();
    fs::write(dir.join("b"), "€\r\nend").unwrap();
    run(dir, &["diff", "a", "b"], 2);
    let read = |encoding: &str, code| {
        let bytes = run(
            dir,
            &[
                "compare",
                "a",
                "b",
                "--format",
                "json",
                "--encoding",
                encoding,
                "--right-encoding",
                "auto",
                "--ignore-unimportant",
            ],
            code,
        );
        serde_json::from_slice::<Value>(&bytes).unwrap()
    };
    let value = read("windows-1252", 0);
    assert_eq!(value["left"]["encoding"], "windows_1252");
    assert_eq!(value["right"]["encoding"], "utf8");
    assert_eq!(
        value["left"]["lines"][0]["source_bytes"],
        json!({"start":0,"end":3})
    );
    assert_eq!(
        value["right"]["lines"][1]["source_bytes"],
        json!({"start":5,"end":8})
    );
    assert_eq!(read("iso-8859-1", 1)["left"]["lines"][0]["text"], "\u{80}");
    fs::write(dir.join("a"), b"\x82\xa0\r\nend").unwrap();
    let value = read("shift_jis", 1);
    assert_eq!(value["left"]["lines"][0]["text"], "あ");
    assert_eq!(
        value["left"]["lines"][1]["source_bytes"],
        json!({"start":4,"end":7})
    );
    assert!(
        run(dir, &["diff", "a", "b", "--left-encoding", "shift_jis"], 1)
            .starts_with(b"# UTF-8 preview (Shift_JIS -> UTF-8), display only")
    );
    run(dir, &["compare", "a", "b", "--encoding", "ansi"], 2);
    run(dir, &["compare", "a", "b", "--encoding", "oem"], 2);
}
