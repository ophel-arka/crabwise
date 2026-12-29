use crabwise_core::{
    Algorithm, Element, Encoding, Operation,
    merge::{ConflictPolicy, Resolution},
};
use crabwise_gui::review::{Choice, MergeRequest, Review};
use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const ALGORITHMS: [(Algorithm, &str); 4] = [
    (Algorithm::Standard, "standard"),
    (Algorithm::Myers, "myers"),
    (Algorithm::Patience, "patience"),
    (Algorithm::Position, "position"),
];

struct Inputs {
    _dir: tempfile::TempDir,
    paths: [PathBuf; 3],
}

impl Inputs {
    fn new(data: [&[u8]; 3]) -> Self {
        Self::with_extension(data, "txt")
    }

    fn with_extension(data: [&[u8]; 3], ext: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let paths = ["base", "before café", "after café"]
            .map(|name| dir.path().join(format!("{name}.{ext}")));
        for (path, bytes) in paths.iter().zip(data) {
            fs::write(path, bytes).unwrap();
        }
        Self { _dir: dir, paths }
    }

    fn request(&self) -> MergeRequest {
        let [base, left, right] = self.paths.clone();
        MergeRequest::files(base, left, right)
    }

    fn cli(&self, cli: &Path) -> Command {
        let mut command = Command::new(cli);
        command
            .args(["merge", "--format", "json", "--base"])
            .args(&self.paths);
        command
    }
}

fn verify(review: &Review, output: Output, markers: bool, context: &str) {
    let unresolved = review.unresolved();
    assert_eq!(
        output.status.code(),
        Some(i32::from(unresolved != 0)),
        "{context}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(report["schema_version"], 1, "{context}");
    assert_eq!(report["kind"], "merge", "{context}");
    assert_eq!(report["unresolved"], unresolved, "{context}");
    let conflicts = report["conflicts"].as_array().unwrap();
    assert_eq!(review.conflicts().len(), conflicts.len(), "{context}");
    for (model, expected) in review.conflicts().iter().zip(conflicts) {
        let mut actual = serde_json::to_value(model).unwrap();
        let block = review.block_for_conflict(model.id).unwrap();
        actual["resolution"] = match review.blocks()[block].choice() {
            Choice::Pick(pick) => serde_json::to_value(pick).unwrap(),
            Choice::Pending => Value::Null,
            other => panic!("unexpected choice {other:?}"),
        };
        assert_eq!(actual, *expected, "{context}");
    }
    let result = review.bytes(markers, &Operation::default());
    if unresolved != 0 && !markers {
        assert!(result.is_err(), "{context}: unresolved render");
        assert!(output.stdout.is_empty(), "{context}: unresolved stdout");
    } else {
        assert_eq!(result.unwrap(), output.stdout, "{context}: merged bytes");
    }
}

fn check(
    cli: &Path,
    inputs: &Inputs,
    req: &MergeRequest,
    options: &[&str],
    choices: &[(usize, Resolution)],
    context: &str,
) {
    let mut review = Review::compute(req, &Operation::default())
        .unwrap_or_else(|error| panic!("{context}: {error:?}"));
    for &(id, resolution) in choices {
        review.choose(id, Choice::Pick(resolution)).unwrap();
    }
    for markers in [false, true] {
        let mut command = inputs.cli(cli);
        command.args(options);
        for &(id, resolution) in choices {
            let name = match resolution {
                Resolution::Left => "left",
                Resolution::Right => "right",
                Resolution::Base => "base",
                Resolution::Both => "both",
                Resolution::Combine => "combine",
            };
            command.arg("--resolve").arg(format!("{id}={name}"));
        }
        if markers {
            command.arg("--markers");
        }
        verify(
            &review,
            command.output().unwrap(),
            markers,
            &format!("{context}, {options:?}, {choices:?}, markers={markers}"),
        );
    }
}

fn utf16_le(text: &str) -> Vec<u8> {
    [0xff, 0xfe]
        .into_iter()
        .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
        .collect()
}

/// Explicit release-CLI parity check: set CRABWISE_CLI to an absolute path and
/// run `cargo test --manifest-path crates/crabwise-gui/Cargo.toml --test merge_parity -- --ignored`.
#[test]
#[ignore = "requires an independently built release CLI (CRABWISE_CLI)"]
fn merge_cli_parity() {
    let cli =
        PathBuf::from(env::var_os("CRABWISE_CLI").expect("set CRABWISE_CLI to the release CLI"));
    assert!(
        cli.is_absolute() && cli.is_file(),
        "invalid CRABWISE_CLI path"
    );

    for (ext, name, template) in [
        ("rs", "rust", "pub fn hello() {} // ~\n"),
        ("xml", "xml", "<item id='1'/> <!-- ~ -->\n"),
        ("cs", "csharp", "public record Item(int Id); // ~\n"),
        ("ts", "typescript", "export type Name = string; // ~\n"),
        ("css", "css", ".title { color: red; } /* ~ */\n"),
    ] {
        let sources = ["base", "left", "right"].map(|label| template.replace('~', label));
        let inputs = Inputs::with_extension(sources.each_ref().map(String::as_bytes), ext);
        let req = inputs.request();
        let review = Review::compute(&req, &Operation::default()).unwrap();
        assert_eq!(review.profile(), name);
        for side in 0..3 {
            let spans = review.input_spans(side, 0);
            for role in [Element::Keyword, Element::Comment] {
                assert!(
                    spans.iter().any(|span| span.element == role),
                    "{name}/{side}: {role:?}"
                );
            }
        }
        check(&cli, &inputs, &req, &[], &[], name);
    }

    let m04 = Inputs::new([b"a\nb\n", b"a\nX\n", b"a\nY\n"]);
    let m09 = Inputs::new([b"a\nc\n", b"a\nX\nZ\nc\n", b"a\nX\nW\nc\n"]);
    for (name, inputs) in [("M04", &m04), ("M09", &m09)] {
        for (algorithm, arg) in ALGORITHMS {
            let mut req = inputs.request();
            req.diff.alignment.algorithm = algorithm;
            check(&cli, inputs, &req, &["--algorithm", arg], &[], name);
        }
    }
    let mut req = m09.request();
    req.diff.separate = true;
    check(
        &cli,
        &m09,
        &req,
        &["--never-align-diffs"],
        &[],
        "M09 separate",
    );

    let nearby = Inputs::new([b"a\nb\nc\n", b"X\nb\nc\n", b"a\nb\nY\n"]);
    let mut req = nearby.request();
    check(&cli, &nearby, &req, &[], &[], "M06 default proximity");
    check(
        &cli,
        &nearby,
        &req,
        &[],
        &[(1, Resolution::Combine)],
        "M06 combine",
    );
    req.policy = ConflictPolicy::Direct;
    check(
        &cli,
        &nearby,
        &req,
        &["--conflicts", "direct"],
        &[],
        "M06 direct",
    );

    let partial = Inputs::new([b"a\nb\nc", b"X\nb\nY", b"U\nb\nV"]);
    let mut req = partial.request();
    req.policy = ConflictPolicy::Direct;
    for choices in [
        &[][..],
        &[(1, Resolution::Left)][..],
        &[(1, Resolution::Left), (2, Resolution::Right)][..],
        &[(1, Resolution::Base), (2, Resolution::Both)][..],
    ] {
        check(
            &cli,
            &partial,
            &req,
            &["--conflicts", "direct"],
            choices,
            "partial EOF",
        );
    }

    for (name, data) in [
        ("empty", [b"".as_slice(), b"", b""]),
        ("empty conflict", [b"".as_slice(), b"a\n", b"b\n"]),
        ("delete EOF", [b"a\nb".as_slice(), b"a\n", b"a\nX"]),
    ] {
        let inputs = Inputs::new(data);
        check(&cli, &inputs, &inputs.request(), &[], &[], name);
    }

    let utf16_base = utf16_le("naïve\r\n");
    let utf16_left = utf16_le("🦀\r\n");
    let utf16_right = utf16_le("雪\r\n");
    let inputs = Inputs::new([&utf16_base, &utf16_left, &utf16_right]);
    check(
        &cli,
        &inputs,
        &inputs.request(),
        &[],
        &[],
        "UTF-16 consensus",
    );
    let inputs = Inputs::new([b"na\xc3\xafve\r\n", &utf16_left, b"na\xc3\xafve\r\n"]);
    check(
        &cli,
        &inputs,
        &inputs.request(),
        &[],
        &[],
        "UTF-16 unilateral",
    );

    let legacy = Inputs::new([b"old\r\nz", b"\x80\r\nz", b"old\r\nz"]);
    let mut req = legacy.request();
    req.diff.encodings[0] = Some(Encoding::Windows1252);
    req.encoding = Some(Encoding::Latin9);
    check(
        &cli,
        &legacy,
        &req,
        &[
            "--left-encoding",
            "windows-1252",
            "--output-encoding",
            "iso-8859-15",
        ],
        &[],
        "euro conversion",
    );

    let mixed = Inputs::new([b"a\n", b"\xef\xbb\xbfX\n", &utf16_right]);
    let mut req = mixed.request();
    assert!(Review::compute(&req, &Operation::default()).is_err());
    let output = mixed.cli(&cli).output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    // Markers include the unrepresentable right side (雪). Both front ends
    // must stop at the very same character, with no partial output.
    req.encoding = Some(Encoding::Windows1252);
    let review = Review::compute(&req, &Operation::default()).unwrap();
    let error = review.bytes(true, &Operation::default()).unwrap_err();
    let failure = mixed
        .cli(&cli)
        .args(["--output-encoding", "windows-1252", "--markers"])
        .output()
        .unwrap();
    assert_eq!(failure.status.code(), Some(2));
    assert!(failure.stdout.is_empty());
    assert!(
        error.contains("U+96EA") && String::from_utf8_lossy(&failure.stderr).contains(&error),
        "{error}"
    );
    for (encoding, arg) in [
        (Encoding::Utf8, "utf8"),
        (Encoding::Utf8Bom, "utf8-bom"),
        (Encoding::Utf16Le, "utf16-le"),
        (Encoding::Utf16Be, "utf16-be"),
        (Encoding::Utf16LeNoBom, "utf16-le-no-bom"),
        (Encoding::Utf16BeNoBom, "utf16-be-no-bom"),
        (Encoding::Gb18030, "gb18030"),
    ] {
        req.encoding = Some(encoding);
        check(
            &cli,
            &mixed,
            &req,
            &["--output-encoding", arg],
            &[],
            "mixed BOM",
        );
        check(
            &cli,
            &mixed,
            &req,
            &["--output-encoding", arg],
            &[(1, Resolution::Both)],
            "mixed BOM",
        );
    }
}

#[test]
fn recovery_actions_follow_failure_kinds_even_when_a_filename_contains_a_flag() {
    use crabwise_core::ComparisonError;
    let inputs = Inputs::new([b"a\nb\nc\n", b"d\ne\nf\n", b"g\nh\ni\n"]);
    let mut req = inputs.request();
    req.diff.alignment.max_work = 1;
    assert!(matches!(
        Review::compute(&req, &Operation::bounded()),
        Err(ComparisonError::AlignmentWorkLimit(1))
    ));
    req.base.set_file_name("missing--output-encoding.txt");
    assert!(matches!(
        Review::compute(&req, &Operation::bounded()),
        Err(ComparisonError::Message(message)) if message.contains("--output-encoding")
    ));

    let utf16 = Encoding::Utf16Le.encode("right\n").unwrap();
    let mixed = Inputs::new([b"base\n", b"\xef\xbb\xbfleft\n", &utf16]);
    assert!(matches!(
        Review::compute(&mixed.request(), &Operation::bounded()),
        Err(ComparisonError::OutputEncodingRequired)
    ));
}
