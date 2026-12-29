use serde_json::{Value, json};
use std::{fs, process::Command};

#[test]
fn raw_binary_reports_use_half_open_physical_ranges() {
    let dir = tempfile::tempdir().unwrap();
    let run = |args: &[&str], code| {
        let p = Command::new(env!("CARGO_BIN_EXE_crabwise-cli"))
            .current_dir(dir.path())
            .args(["hex", "left", "right"])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(
            p.status.code(),
            Some(code),
            "{}",
            String::from_utf8_lossy(&p.stderr)
        );
        p
    };
    fs::write(dir.path().join("left"), b"\0\xffab").unwrap();
    fs::write(dir.path().join("right"), b"\0\xff\xfeab").unwrap();
    let p = run(&["--format", "json"], 1);
    let doc: Value = serde_json::from_slice(&p.stdout).unwrap();
    assert_eq!(doc["schema_version"], 1);
    assert_eq!(doc["kind"], "hex");
    assert_eq!(doc["sizes"], json!([4, 5]));
    assert_eq!(
        doc["changes"],
        json!([{"kind":"insert","left":{"start":2,"end":2},"right":{"start":2,"end":3},"column":2}])
    );
    let text = String::from_utf8(run(&[], 1).stdout).unwrap();
    assert!(text.contains("00000002..00000003") && text.contains("R FE"));
    let p = run(&["--alignment", "position", "--format", "json"], 1);
    let doc: Value = serde_json::from_slice(&p.stdout).unwrap();
    assert_eq!(doc["changes"][0]["kind"], "replace");
    assert!(
        run(&["--timeout-ms", "0", "--format", "json"], 2)
            .stdout
            .is_empty()
    );
    assert!(
        run(&["--format", "json", "--progress"], 2)
            .stdout
            .is_empty()
    );
    fs::write(dir.path().join("right"), b"\0\xffab").unwrap();
    assert!(
        String::from_utf8(run(&[], 0).stdout)
            .unwrap()
            .contains("0 changes")
    );
    fs::write(dir.path().join("left"), vec![0; 1024 * 1024]).unwrap();
    assert!(
        run(&["--max-memory-mib", "1", "--format", "json"], 2)
            .stdout
            .is_empty()
    );
    assert_eq!(fs::read(dir.path().join("right")).unwrap(), b"\0\xffab");
}
