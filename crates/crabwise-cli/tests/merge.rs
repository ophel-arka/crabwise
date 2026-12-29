use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
use tempfile::{TempDir, tempdir};

fn files(base: &[u8], left: &[u8], right: &[u8]) -> TempDir {
    let dir = tempdir().unwrap();
    for (name, data) in [("base", base), ("left", left), ("right", right)] {
        fs::write(dir.path().join(name), data).unwrap();
    }
    dir
}

fn run(folder: &Path, options: &[&str], code: i32) -> Output {
    let before = ["base", "left", "right"].map(|p| fs::read(folder.join(p)).unwrap());
    let result = Command::new(env!("CARGO_BIN_EXE_crabwise-cli"))
        .current_dir(folder)
        .args(["merge", "--base", "base", "left", "right"])
        .args(options)
        .output()
        .unwrap();
    assert_eq!(
        result.status.code(),
        Some(code),
        "{options:?} {}",
        String::from_utf8_lossy(&result.stderr)
    );
    for (p, bytes) in ["base", "left", "right"].into_iter().zip(before) {
        assert_eq!(fs::read(folder.join(p)).unwrap(), bytes);
    }
    if code == 2 {
        assert!(result.stdout.is_empty());
        assert!(result.stderr.starts_with(b"crabwise-cli: "));
    }
    result
}

#[test]
fn s01_unresolved_output_is_opt_in_and_markers_are_lossless() {
    let dir = files(b"a\nb\nc\n", b"a\nc\n", b"a\nX\nc\n");
    let path = dir.path();
    let result = run(path, &[], 1);
    assert!(result.stdout.is_empty());
    assert!(String::from_utf8_lossy(&result.stderr).contains("conflict 1 (Direct)"));
    let out = path.join("result");
    run(path, &["-o", "result"], 1);
    assert!(!out.exists());
    fs::write(&out, b"unchanged").unwrap();
    run(path, &["-o", "result", "--overwrite"], 1);
    assert_eq!(fs::read(&out).unwrap(), b"unchanged");
    let expected = b"a\n<<<<<<< left\n=======\nX\n>>>>>>> right\nc\n";
    let result = run(path, &["--markers", "--format", "json"], 1);
    assert_eq!(result.stdout, expected);
    let json: serde_json::Value = serde_json::from_slice(&result.stderr).unwrap();
    assert_eq!(json["unresolved"], 1);
    assert_eq!(
        json["conflicts"][0]["base"],
        serde_json::json!({"start":1,"end":2})
    );
    assert_eq!(json["sections"][1]["cause"], "delete_modify");
    assert!(
        run(path, &["--markers", "-o", "result", "--overwrite"], 1)
            .stdout
            .is_empty()
    );
    assert_eq!(fs::read(out).unwrap(), expected);
}

#[test]
fn s02_output_cannot_reference_any_input() {
    let d = files(b"a", b"x", b"a");
    let p = d.path();
    fs::create_dir(p.join("dir")).unwrap();
    fs::hard_link(p.join("right"), p.join("hard")).unwrap();
    for alias in ["base", "./left", "right", "dir/../base", "hard", "dir"] {
        run(p, &["--overwrite", "-o", alias], 2);
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(p.join("base"), p.join("sym")).unwrap();
        run(p, &["--overwrite", "-o", "sym"], 2);
    }
    #[cfg(windows)]
    {
        run(p, &["--overwrite", "-o", "LEFT"], 2);
        run(p, &["--overwrite", "-o", "base:stream"], 2);
        if std::os::windows::fs::symlink_file(p.join("left"), p.join("sym")).is_ok() {
            run(p, &["--overwrite", "-o", "sym"], 2);
        }
    }
}

#[test]
fn s03_publish_only_complete_authorized_results() {
    let d = files(b"a\nb", b"l\nb", b"a\nr");
    let path = d.path();
    let out = path.join("result");
    let result = run(path, &["--conflicts", "direct", "-o", "result"], 0);
    assert!(result.stdout.is_empty());
    assert_eq!(fs::read(&out).unwrap(), b"l\nr");
    fs::write(&out, b"old").unwrap();
    run(path, &["--conflicts", "direct", "-o", "result"], 2);
    for args in [["--max-output-bytes", "2"], ["--max-work", "1"]] {
        run(
            path,
            &[
                "--overwrite",
                "--conflicts",
                "direct",
                "-o",
                "result",
                args[0],
                args[1],
            ],
            2,
        );
        assert_eq!(fs::read(&out).unwrap(), b"old");
    }
    run(
        path,
        &["-o", "result", "--overwrite", "--resolve", "1=combine"],
        0,
    );
    assert_eq!(fs::read(out).unwrap(), b"l\nr");
    assert_eq!(fs::read_dir(path).unwrap().count(), 4);
}

#[test]
fn s04_ambiguous_encoding_requires_explicit_choice() {
    let d = files(b"a", b"\xef\xbb\xbfx", b"\xff\xfea\0");
    let p = d.path();
    run(p, &["-o", "new"], 2);
    assert!(!p.join("new").exists());
    assert_eq!(
        run(p, &["--output-encoding", "utf16-be"], 0).stdout,
        b"\xfe\xff\0x"
    );
    assert_eq!(run(p, &["--output-encoding", "utf8"], 0).stdout, b"x");
    let bad = files(b"a", b"\0", b"b");
    run(bad.path(), &["--markers", "-o", "new"], 2);
    assert!(!bad.path().join("new").exists());
}

#[test]
fn merge_policies_and_resolution_errors_are_explicit() {
    let d = files(b"a\nb\nc\n", b"l\nb\nc\n", b"a\nb\nr\n");
    let p = d.path();
    assert!(run(p, &[], 1).stdout.is_empty());
    assert_eq!(run(p, &["--context-lines", "0"], 0).stdout, b"l\nb\nr\n");
    let expected = run(p, &["--resolve", "1=combine"], 0).stdout;
    assert_eq!(expected, b"l\nb\nr\n");
    for alg in ["standard", "myers", "position", "patience"] {
        assert_eq!(
            run(p, &["--conflicts", "direct", "--algorithm", alg], 0).stdout,
            expected
        );
    }
    run(p, &["--conflicts", "direct", "--context-lines", "1"], 2);
    run(p, &["--overwrite"], 2);
    run(p, &["--resolve", "2=right"], 2);
    run(p, &["--resolve", "1=base", "--resolve", "1=left"], 2);
    let d = files(b"base", b"X", b"Y");
    let p = d.path();
    run(p, &["--resolve", "1=combine"], 2);
    assert_eq!(run(p, &["--resolve", "1=right"], 0).stdout, b"Y");
    assert_eq!(run(p, &["--resolve", "1=both"], 0).stdout, b"X\r\nY");
}

#[test]
fn exact_output_or_no_publication_for_mixed_input_encodings() {
    let dir = files(b"old\r\nz", b"\x80\r\nz", b"old\r\nz");
    let path = dir.path();
    let call = |output: &str, extra: &[&str], code| {
        let mut flags = vec![
            "--encoding",
            "windows-1252",
            "--base-encoding",
            "auto",
            "--right-encoding",
            "utf8",
            "--output-encoding",
            output,
        ];
        flags.extend_from_slice(extra);
        run(path, &flags, code)
    };
    for (name, expected) in [
        ("iso-8859-15", &b"\xa4\r\nz"[..]),
        ("windows-1252", b"\x80\r\nz"),
        ("utf8", "€\r\nz".as_bytes()),
        ("utf16-le-no-bom", b"\xac\x20\r\0\n\0z\0"),
        ("utf16-be", b"\xfe\xff\x20\xac\0\r\0\n\0z"),
    ] {
        assert_eq!(call(name, &[], 0).stdout, expected);
    }
    fs::write(path.join("result"), b"keep").unwrap();
    let failure = call("iso-8859-1", &["--output", "result", "--overwrite"], 2);
    let msg = String::from_utf8_lossy(&failure.stderr);
    assert!(
        msg.contains("U+20AC") && msg.contains("byte 0") && msg.contains("Choose UTF-8"),
        "{msg}"
    );
    assert_eq!(fs::read(path.join("result")).unwrap(), b"keep");
    assert_eq!(fs::read_dir(path).unwrap().count(), 4);
}
