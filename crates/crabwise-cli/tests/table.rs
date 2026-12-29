use serde_json::{Value, json};
use std::{fs, process::Command};

#[test]
fn table_cli_preserves_fields_and_reports_errors() {
    let dir = tempfile::tempdir().unwrap();
    let run = |args: &[&str], code| {
        let p = Command::new(env!("CARGO_BIN_EXE_crabwise-cli"))
            .current_dir(dir.path())
            .args(["table", "a.csv", "b.tsv"])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(
            p.status.code(),
            Some(code),
            "{}",
            String::from_utf8_lossy(&p.stderr)
        );
        p.stdout
    };
    fs::write(dir.path().join("a.csv"), "id,msg\n1,\"a,b\"\n2,\n").unwrap();
    fs::write(dir.path().join("b.tsv"), "id\tmsg\n2\n1\ta,b\n").unwrap();
    let doc: Value = serde_json::from_slice(&run(&["--key", "id", "--format", "json"], 1)).unwrap();
    assert_eq!(doc["schema_version"], 1);
    assert_eq!(doc["kind"], "table");
    assert_eq!(doc["alignment"], "key");
    assert_eq!(
        doc["tables"][0]["records"][0]["cells"][1]["source_bytes"],
        json!({"start":9,"end":14})
    );
    assert_eq!(doc["rows"][0]["indices"], json!([0, 1]));
    assert_eq!(doc["rows"][1]["changes"], json!([1]));
    let text = String::from_utf8(run(&["--key", "#1"], 1)).unwrap();
    assert!(text.contains("\"\" -> <missing>"));
    fs::write(dir.path().join("b.tsv"), "id\tmsg\n2\t\n1\ta,b\n").unwrap();
    run(&["--key", "id"], 0);
    run(&["--rows", "position"], 1);
    for opts in [
        &["--timeout-ms", "0"][..],
        &["--key", "bad"],
        &["--key", "id", "--rows", "position"],
        &["--delimiter", "\""],
    ] {
        assert!(run(opts, 2).is_empty());
    }
}

#[test]
fn table_cells_keep_multibyte_input_coordinates() {
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("a"), b"id,v\r\n1,\x82\xa0").unwrap();
    fs::write(d.path().join("b"), "id,v\r\n1,あ").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_crabwise-cli"))
        .current_dir(d.path())
        .args([
            "table",
            "a",
            "b",
            "--format",
            "json",
            "--headers",
            "yes",
            "--left-encoding",
            "shift_jis",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(doc["tables"][0]["encoding"], "shift_jis");
    for (side, end) in [(0, 10), (1, 11)] {
        assert_eq!(
            doc["tables"][side]["records"][0]["cells"][1]["source_bytes"],
            json!({"start":8,"end":end})
        );
    }
}
