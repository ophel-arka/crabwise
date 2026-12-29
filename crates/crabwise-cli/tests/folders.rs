use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn report(root: &Path, flags: &[&str], code: i32) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_crabwise-cli"))
        .current_dir(root)
        .args(["folders", "a", "b", "--format", "json"])
        .args(flags)
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(code),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["kind"], "folders");
    assert_eq!(json["schema_version"], 1);
    json
}

#[test]
fn folder_cli_keeps_exit_codes_independent_of_row_filters() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    for side in ["a", "b"] {
        fs::create_dir_all(dir.join(side).join("src")).unwrap();
        fs::write(
            dir.join(side).join("src/f.cpp"),
            format!("int i; // {side}\n"),
        )
        .unwrap();
        fs::write(dir.join(side).join("same"), b"x").unwrap();
    }
    let bytes = report(dir, &[], 1);
    assert_eq!(bytes["entries"][2]["criterion"], "bytes");
    let text = report(dir, &["--text", "--status", "identical"], 1);
    assert_eq!(text["entries"].as_array().unwrap().len(), 1);
    assert_eq!(text["counts"]["equivalent"], 1);
    let text = report(dir, &["--ignore-unimportant", "--include", "*.cpp"], 0);
    assert_eq!(text["entries"][1]["profile"], "cpp");
    assert_eq!(text["entries"][0]["descendants"]["equivalent"], 1);
    assert_eq!(text["entries"][1]["status"], "equivalent");
    let stopped = report(dir, &["--timeout-ms", "0"], 2);
    assert_eq!(stopped["inventory_complete"], false);
    assert!(
        stopped["interrupted"]
            .as_str()
            .unwrap()
            .contains("timed out")
    );
}

#[test]
fn folder_cli_missing_root_reports_error() {
    let root = tempfile::tempdir().unwrap();
    let r = report(root.path(), &[], 2);
    assert_eq!(r["counts"]["error"], 1);
    assert_eq!(r["entries"][0]["path"], ".");
    assert_eq!(r["inventory_complete"], false);
}

#[test]
fn folder_rules_follow_both_encodings_even_for_identical_bytes() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    for side in ["a", "b"] {
        fs::create_dir(dir.join(side)).unwrap();
        fs::write(dir.join(side).join("price.txt"), [0x80]).unwrap();
    }
    let doc = report(
        dir,
        &[
            "--left-encoding",
            "windows-1252",
            "--right-encoding",
            "iso-8859-1",
        ],
        1,
    );
    assert_eq!(
        doc["input_encodings"],
        serde_json::json!(["windows_1252", "iso_8859_1"])
    );
    assert_eq!(doc["mode"], "text");
    assert_eq!(doc["counts"]["different"], 1);
    fs::write(dir.join("b/price.txt"), "€").unwrap();
    let doc = report(
        dir,
        &["--left-encoding", "windows-1252", "--ignore-unimportant"],
        0,
    );
    assert_eq!(
        doc["input_encodings"],
        serde_json::json!(["windows_1252", null])
    );
}
