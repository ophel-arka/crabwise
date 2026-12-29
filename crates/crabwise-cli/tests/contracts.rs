use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn run(cwd: &Path, args: &[&str], code: i32) -> Output {
    let output = Command::new(env!("CARGO_BIN_EXE_crabwise-cli"))
        .current_dir(cwd)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(code),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    if code == 2 {
        assert!(output.stdout.is_empty());
        assert!(output.stderr.starts_with(b"crabwise-cli: "));
    }
    output
}

#[test]
fn v1_reports_keep_channels_structure_and_exit_codes() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    for command in ["compare", "diff"] {
        let r = run(
            &fixtures,
            &[
                command,
                "--format",
                "json",
                "--diagnostics",
                "--inline",
                "q01-left.txt",
                "q01-right.txt",
            ],
            1,
        );
        assert!(r.stderr.is_empty());
        let value: Value = serde_json::from_slice(&r.stdout).unwrap();
        assert_eq!(
            value,
            serde_json::from_str::<Value>(include_str!(
                "../../../fixtures/contracts/comparison-v1.json"
            ))
            .unwrap()
        );
    }
    let mut args = vec![
        "merge",
        "--format",
        "json",
        "--base",
        "m09-base.txt",
        "m09-left.txt",
        "m09-right.txt",
    ];
    let r = run(&fixtures, &args, 1);
    assert!(r.stdout.is_empty());
    let report: Value = serde_json::from_slice(&r.stderr).unwrap();
    assert_eq!(
        report,
        serde_json::from_str::<Value>(include_str!("../../../fixtures/contracts/merge-v1.json"))
            .unwrap()
    );
    args.extend(["--resolve", "1=both"]);
    let r = run(&fixtures, &args, 0);
    assert_eq!(r.stdout, b"a\nX\nZ\nW\nc\n");
    let resolved: Value = serde_json::from_slice(&r.stderr).unwrap();
    assert_eq!(resolved["unresolved"], 0);
    assert_eq!(resolved["conflicts"][0]["resolution"], "both");
    args.push("--progress");
    run(&fixtures, &args, 2);
}

#[test]
fn deadlines_and_budgets_are_errors_and_preserve_the_output() {
    let work = tempfile::tempdir().unwrap();
    let dir = work.path();
    for (name, data) in [
        ("a", "a\nsame\nb\n"),
        ("b", "x\nsame\ny\n"),
        ("out", "original"),
    ] {
        fs::write(dir.join(name), data).unwrap();
    }
    for command in ["compare", "diff", "merge"] {
        let mut args = vec!["--timeout-ms", "0", command, "a", "b"];
        if command == "merge" {
            args.extend(["--base", "a", "--overwrite", "-o", "out"]);
        }
        assert!(String::from_utf8_lossy(&run(dir, &args, 2).stderr).contains("timed out"));
    }
    for args in [
        vec!["diff", "--max-myers-work", "1", "a", "b"],
        vec![
            "merge",
            "--algorithm",
            "myers",
            "--base",
            "a",
            "a",
            "b",
            "--max-myers-work",
            "1",
            "-o",
            "out",
            "--overwrite",
        ],
    ] {
        assert!(String::from_utf8_lossy(&run(dir, &args, 2).stderr).contains("Myers work limit"));
    }
    fs::write(dir.join("b"), b"line\n".repeat(9000)).unwrap();
    let r = run(
        dir,
        &[
            "merge",
            "--base",
            "a",
            "a",
            "b",
            "--overwrite",
            "-o",
            "out",
            "--max-memory-mib",
            "1",
        ],
        2,
    );
    assert!(String::from_utf8_lossy(&r.stderr).contains("memory budget"));
    assert_eq!(fs::read(dir.join("out")).unwrap(), b"original");
    assert_eq!(fs::read_dir(dir).unwrap().count(), 3);
    let r = run(dir, &["compare", "--progress", "a", "b"], 1);
    assert_eq!(r.stdout, b"different\n");
    assert!(String::from_utf8_lossy(&r.stderr).contains("stage Reading"));
}
