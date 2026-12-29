use crabwise_core::{Operation, binary::Alignment};
use crabwise_gui::hex::{Hex, ascii};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

#[test]
fn seek_navigation_and_gaps_are_in_physical_coordinates() {
    let dir = tempfile::tempdir().unwrap();
    let paths = ["a", "b"].map(|s| dir.path().join(s));
    fs::write(&paths[0], b"ABCDEFGH0IJ").unwrap();
    fs::write(&paths[1], b"AB\x00CDEFGHIJ").unwrap();
    let mut m = Hex::open(&paths, Alignment::Auto, &Operation::default()).unwrap();
    assert_eq!((m.column, m.side), (2, 1));
    assert_eq!(m.current().unwrap().offsets, [None, Some(2)]);
    assert!(m.seek(0, "0X02"));
    assert_eq!(m.column, 3);
    m.navigate(true);
    assert_eq!(m.current().unwrap().offsets, [Some(8), None]);
    assert!(!m.seek(1, "B"));
    assert!(!m.seek(1, "-FF"));
    assert_eq!(m.column, 9);
    m.navigate(true);
    assert_eq!(m.column, 2);
    m.navigate(false);
    assert_eq!(m.column, 9);
    assert_eq!(m.overview.len(), 2);
    assert_eq!(ascii(0), '·');
    assert_eq!(ascii(255), '·');
    assert_eq!(ascii(65), 'A');
}

fn check(paths: &[PathBuf; 2], cli: &Path) {
    for mode in [Alignment::Auto, Alignment::Position] {
        let m = Hex::open(paths, mode, &Operation::default()).unwrap();
        let name = if mode == Alignment::Auto {
            "auto"
        } else {
            "position"
        };
        let out = Command::new(cli)
            .args(["hex", "--format", "json", "--alignment", name])
            .args(paths)
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(i32::from(m.pair.data[0] != m.pair.data[1]))
        );
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        let model = json!(&m.pair.diff);
        for (k, v) in model.as_object().unwrap() {
            assert_eq!(v, &report[k]);
        }
        for width in [4, 8, 16] {
            let mut cursor = [0, 0];
            let mut expected = vec![None; report["columns"].as_u64().unwrap() as usize];
            for (i, c) in report["changes"].as_array().unwrap().iter().enumerate() {
                let first = c["column"].as_u64().unwrap() as usize;
                let len = ["left", "right"]
                    .map(|s| c[s]["end"].as_u64().unwrap() - c[s]["start"].as_u64().unwrap());
                let end = first + len[0].max(len[1]) as usize;
                expected[first..end].fill(Some(i));
            }
            for n in 0..expected.len().div_ceil(width) {
                for (i, cell) in m.row(n, width).iter().enumerate() {
                    assert_eq!(cell.change, expected[n * width + i]);
                    for (s, k) in cell.offsets.iter().enumerate() {
                        if let Some(at) = k {
                            assert_eq!(*at, cursor[s]);
                            cursor[s] += 1;
                        }
                    }
                }
            }
            assert_eq!(cursor, m.pair.diff.sizes);
        }
    }
}

#[test]
#[ignore = "uses the release CLI and optional verified hex corpus"]
fn all_highlights_match_cli_ranges() {
    let cli = PathBuf::from(env::var_os("CRABWISE_CLI").unwrap());
    let dir = tempfile::tempdir().unwrap();
    let paths = ["left-à", "right-右"].map(|s| dir.path().join(s));
    let bytes = (0..65555).map(|k| k as u8).collect::<Vec<_>>();
    for (a, b) in [
        (&[][..], &[][..]),
        (&[][..], &bytes[..]),
        (&bytes[..], &bytes[..65536]),
        (&bytes[..], &bytes[..]),
    ] {
        fs::write(&paths[0], a).unwrap();
        fs::write(&paths[1], b).unwrap();
        check(&paths, &cli);
    }
    if let Some(base) = env::var_os("CRABWISE_HEX_CASES") {
        let base = PathBuf::from(base);
        let doc: Value =
            serde_json::from_slice(&fs::read(base.join("manifest.json")).unwrap()).unwrap();
        for i in 0..doc["cases"].as_array().unwrap().len() {
            check(&["L", "R"].map(|s| base.join(format!("{i}-{s}.bin"))), &cli);
        }
    }
}
