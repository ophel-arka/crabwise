use crabwise_core::{Algorithm, GrammarRegistry, Operation};
use crabwise_gui::{Diff, Request, ViewMode};
use serde_json::Value;
use std::{
    env, fs,
    ops::Range,
    path::{Path, PathBuf},
    process::Command,
};

const ALGORITHMS: [(Algorithm, &str); 4] = [
    (Algorithm::Standard, "standard"),
    (Algorithm::Myers, "myers"),
    (Algorithm::Patience, "patience"),
    (Algorithm::Position, "position"),
];

// Representative syntax, comment/literal changes and UTF-8 for each built-in profile.
const GRAMMARS: [(&str, &str, &str, &str, &str); 19] = [
    ("plain", "txt", "plain text", "note ~", "value ~"),
    (
        "csharp",
        "cs",
        "public record Entry(int Id);",
        "// ~",
        r#"var label = $@"// ~ {id}";"#,
    ),
    (
        "typescript",
        "ts",
        "type User = { id: bigint };",
        "// ~",
        "const title = `// ~`;",
    ),
    (
        "css",
        "css",
        ".tag { color: #ff0; }",
        "/* ~ */",
        r#".tag::after { content: "/* ~ */"; }"#,
    ),
    ("rust", "rs", "fn show() {}", "// ~", "let s = \"// ~\";"),
    ("bash", "sh", "echo $HOME", "# ~", "echo \"# ~\""),
    ("cpp", "cpp", "int value;", "// ~", "puts(\"// ~\");"),
    (
        "cobol",
        "cob",
        "000100 MOVE A TO B",
        "000010* ~",
        "000200 DISPLAY \"* ~\"",
    ),
    (
        "dfm",
        "dfm",
        "object Form1: TForm1",
        "  Caption = '~'",
        "  Text = 'Hello ''~'''",
    ),
    (
        "pascal",
        "pas",
        "procedure Work;",
        "{ ~ }",
        "writeln('// ~');",
    ),
    (
        "html",
        "html",
        "<b>A</b>",
        "<!-- ~ -->",
        "<p title=\"<!-- ~ -->\">",
    ),
    ("java", "java", "int value;", "// ~", "String s = \"// ~\";"),
    (
        "javascript",
        "js",
        "let value = 2;",
        "// ~",
        "const s = `// ~`;",
    ),
    ("perl", "pl", "print $x;", "# ~", "print \"# ~\";"),
    ("python", "py", "print(value)", "# ~", "print(\"# ~\")"),
    ("reg", "reg", "[Settings]", "; ~", "\"key\"=\"; ~\""),
    (
        "sql",
        "sql",
        "SELECT id FROM users",
        "-- ~",
        "SELECT '-- ~';",
    ),
    ("vb", "vb", "Dim value As String", "' ~", "MsgBox \"' ~\""),
    (
        "xml",
        "xml",
        "<item/>",
        "<!-- ~ -->",
        "<tag a=\"<!-- ~ -->\"/>",
    ),
];

fn range(json: &Value) -> Range<usize> {
    let start = json["start"].as_u64().unwrap() as usize;
    let end = json["end"].as_u64().unwrap() as usize;
    assert!(start <= end);
    start..end
}

fn compare(cli: &Path, left: &Path, right: &Path, profile: &str) {
    compare_with(cli, left, right, profile, None, [None; 2]);
}

fn compare_with(
    cli: &Path,
    left: &Path,
    right: &Path,
    profile: &str,
    grammar: Option<&Path>,
    encodings: [Option<crabwise_core::Encoding>; 2],
) {
    for (algorithm, name) in ALGORITHMS {
        for filter in [false, true] {
            let context = format!(
                "{} / {} ({profile}, {name}, filter={filter})",
                left.display(),
                right.display()
            );
            let mut command = Command::new(cli);
            command.args([
                "diff",
                "--inline",
                "--format",
                "json",
                "--profile",
                profile,
                "--algorithm",
                name,
            ]);
            if let Some(path) = grammar {
                command.arg("--grammar").arg(path).args([
                    "--keep-comments",
                    "--ignore-whitespace",
                    "--ignore-case",
                    "--ignore-eol",
                    "--never-align-diffs",
                ]);
            }
            if filter {
                command.arg("--ignore-unimportant");
            }
            for (arg, enc) in ["--left-encoding", "--right-encoding"]
                .into_iter()
                .zip(encodings)
            {
                if let Some(enc) = enc {
                    command.arg(arg).arg(enc.label());
                }
            }
            let output = command.arg(left).arg(right).output().unwrap();
            assert!(
                matches!(output.status.code(), Some(0 | 1)),
                "{context}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                output.stderr.is_empty(),
                "{context}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let report: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(report["schema_version"], 1, "{context}");
            assert_eq!(report["kind"], "comparison", "{context}");
            assert_eq!(report["algorithm"], name, "{context}");
            assert_eq!(report["view"]["inline"], true, "{context}");
            assert_eq!(report["view"]["ignore_unimportant"], filter, "{context}");
            let different = match report["outcome"].as_str().unwrap() {
                "identical" => false,
                "equivalent" => !filter,
                "different" => true,
                outcome => panic!("{context}: unexpected outcome {outcome}"),
            };
            assert_eq!(
                output.status.code(),
                Some(i32::from(different)),
                "{context}"
            );

            let mut req = Request::files(left.to_owned(), right.to_owned());
            req.encodings = encodings;
            req.profile = profile.into();
            req.alignment.algorithm = algorithm;
            req.ignore_unimportant = filter;
            if let Some(path) = grammar {
                req.grammars = vec![path.to_owned()];
                req.separate = true;
                let opt = &mut req.options;
                opt.keep_comments = true;
                opt.ignore_case = true;
                opt.ignore_leading_space = true;
                opt.ignore_inner_space = true;
                opt.ignore_trailing_space = true;
                opt.ignore_eol = true;
            }
            let model = Diff::compute(&req, &Operation::default())
                .unwrap_or_else(|error| panic!("{context}: {error:?}"));
            assert_eq!(
                model.profile,
                report["rules"]["profile"].as_str().unwrap(),
                "{context}"
            );
            assert_eq!(
                model.encoding_changed,
                report["encoding_changed"].as_bool().unwrap(),
                "{context}"
            );

            assert_eq!(
                model.outcome.as_str(),
                report["outcome"].as_str().unwrap(),
                "{context}: outcome"
            );
            let edits = report["edits"].as_array().unwrap();
            assert_eq!(model.edits.len(), edits.len(), "{context}: edit count");
            let mut groups: Vec<Range<usize>> = Vec::new();
            let mut index = 0;
            let mut shown = Vec::new();
            let mut counts = crabwise_gui::Counts::default();
            for (edit_index, expected) in edits.iter().enumerate() {
                // Compare one logical edit at a time to keep mismatch output small.
                assert_eq!(
                    serde_json::to_value(&model.edits[edit_index]).unwrap(),
                    *expected,
                    "{context}: edit {edit_index}"
                );
                let a = range(&expected["left"]);
                let b = range(&expected["right"]);
                let count = a.len().max(b.len());
                assert!(count > 0);
                if matches!(
                    expected["class"].as_str(),
                    Some("unimportant" | "substitution")
                ) {
                    counts.minor += count;
                }
                if expected["visible"] == true {
                    shown.extend(index..index + count);
                    match expected["kind"].as_str().unwrap() {
                        "insert" => counts.added += count,
                        "delete" => counts.removed += count,
                        "replace" => counts.replaced += count,
                        "equal" => {}
                        kind => panic!("{context}: unrecognized edit {kind}"),
                    }
                }
                if expected["class"] != "equal" && expected["visible"].as_bool().unwrap() {
                    match groups.last_mut() {
                        Some(group) if group.end == index => group.end += count,
                        _ => groups.push(index..index + count),
                    }
                }
                for offset in 0..count {
                    let row = &model.rows[index + offset];
                    assert_eq!(
                        row.line(0),
                        (offset < a.len()).then_some(a.start + offset),
                        "{context}: left visual row {}",
                        index + offset
                    );
                    assert_eq!(
                        row.line(1),
                        (offset < b.len()).then_some(b.start + offset),
                        "{context}: right visual row {}",
                        index + offset
                    );
                }
                index += count;
            }
            assert_eq!(model.rows.len(), index, "{context}: visual row count");
            assert_eq!(model.shown, shown, "{context}: visible rows");
            assert_eq!(model.counts, counts, "{context}: status counts");
            assert_eq!(model.starts.len(), groups.len());
            for (&start, group) in model.starts.iter().zip(&groups) {
                assert_eq!(shown[start], group.start, "{context}: navigation target");
            }
            assert_eq!(model.groups, groups, "{context}: navigation groups");

            // Reconstruct each CLI source from the single list. Context
            // contributes to both sources, each changed line to just one.
            let view = model.view(ViewMode::Unified);
            for side in 0..2 {
                let expected: Vec<_> = shown
                    .iter()
                    .filter_map(|&i| model.rows[i].line(side))
                    .collect();
                let actual: Vec<_> = (0..view.len)
                    .filter_map(|index| {
                        let at = view.row(index).expect("missing unified row");
                        if at.source.is_some_and(|s| s != side) {
                            return None;
                        }
                        assert_eq!(
                            view.index(at.aligned, side),
                            index,
                            "{context}: unified position"
                        );
                        Some(
                            model
                                .row(at.aligned)
                                .line(side)
                                .expect("gap in unified output"),
                        )
                    })
                    .collect();
                assert_eq!(actual, expected, "{context}: unified source {side}");
            }
        }
    }
}

/// Explicit release-CLI parity check: set CRABWISE_CLI to an absolute path and
/// run `cargo test --manifest-path crates/crabwise-gui/Cargo.toml --test cli_parity -- --ignored`.
#[test]
#[ignore = "requires an independently built release CLI (CRABWISE_CLI)"]
fn u01_cli_parity() {
    let cli =
        PathBuf::from(env::var_os("CRABWISE_CLI").expect("set CRABWISE_CLI to the release CLI"));
    assert!(
        cli.is_absolute() && cli.is_file(),
        "CRABWISE_CLI must point to an existing absolute executable path"
    );
    let work = tempfile::tempdir().unwrap();
    let file = |name: &str, data: &[u8]| {
        let path = work.path().join(name);
        fs::write(&path, data).unwrap();
        path
    };
    for grammar in GrammarRegistry::default().iter() {
        assert!(
            GRAMMARS.iter().any(|sample| sample.0 == grammar.name),
            "missing sample for {}",
            grammar.name
        );
    }
    for (profile, extension, anchor, comment, literal) in GRAMMARS {
        let a = format!("{anchor}\n{anchor}\n{literal}\n{comment}\n{literal}\n{anchor}\n")
            .replace('~', "sauté 👩‍💻");
        let b = format!(
            "{anchor}\n{anchor}\n{literal}\n{comment}\n{literal}\n{anchor}\n{anchor}\n{anchor}\n"
        )
        .replace('~', "雪☃ e\u{301}");
        let left = file(&format!("{profile}-left.{extension}"), a.as_bytes());
        let right = file(&format!("{profile}-right.{extension}"), b.as_bytes());
        // Exercise automatic routing for every named language.
        compare(
            &cli,
            &left,
            &right,
            if profile == "plain" { profile } else { "auto" },
        );
    }

    let unicode = "alpha 👩‍💻\r\nline e\u{301}\nlast";
    let utf8 = file("utf8.txt", unicode.as_bytes());
    let utf16_bytes: Vec<u8> = [0xff, 0xfe]
        .into_iter()
        .chain(unicode.encode_utf16().flat_map(u16::to_le_bytes))
        .collect();
    let utf16 = file("utf16.txt", &utf16_bytes);
    let bom = file("bom.txt", format!("\u{feff}{unicode}").as_bytes());
    let changed = file("changed.py", "alpha 🦀\nline é\nlast\nnew\n".as_bytes());
    use crabwise_core::Encoding::*;
    let west = file("win.txt", b"price \x80\r\nend");
    let east = file("jp.txt", b"price \x82\xa0\r\nend");
    compare_with(
        &cli,
        &west,
        &east,
        "plain",
        None,
        [Some(Windows1252), Some(ShiftJis)],
    );
    compare(&cli, &utf8, &utf16, "plain");
    compare(&cli, &utf8, &bom, "auto");
    compare(&cli, &utf16, &changed, "auto"); // mismatched extensions
    compare(&cli, &changed, &utf16, "plain"); // reverse asymmetry

    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let grammar = fixtures.join("../examples/grammars/java-text-blocks.json");
    let left = file(
        "before café.java",
        "String s = \"\"\"\r\n// Café\r\n\"\"\";\r\n// Old\r\n".as_bytes(),
    );
    let right = file(
        "after café.java",
        "string s = \"\"\"\n // DÉCOR\n\"\"\";\n// new\n".as_bytes(),
    );
    compare_with(
        &cli,
        &left,
        &right,
        "java-modern",
        Some(&grammar),
        [None; 2],
    );
    for (left, right) in [
        ("d01-empty.txt", "d01-blank.txt"),
        ("d02-edges.txt", "d02-body.txt"),
        ("q01-left.txt", "q01-right.txt"),
        ("g01-left.cpp", "g01-right.cpp"),
        ("p04-left.java", "p04-right.java"),
    ] {
        compare(&cli, &fixtures.join(left), &fixtures.join(right), "auto");
    }
}
