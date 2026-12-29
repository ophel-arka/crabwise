use crabwise_core::{
    Operation,
    table::{Config, Rows, Status},
};
use crabwise_gui::table::Grid;
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

#[test]
fn selection_uses_logical_rows_and_columns_after_filtering() {
    let dir = tempfile::tempdir().unwrap();
    let paths = ["a.csv", "b.csv"].map(|s| dir.path().join(s));
    fs::write(&paths[0], "id,v\n1,a\n2,b\n3,c\n4,").unwrap();
    fs::write(&paths[1], "v,id\nx,1\nb,2\ny,3\n,4").unwrap();
    let cfg = Config {
        keys: vec!["id".into()],
        ..Default::default()
    };
    let mut m = Grid::open(&paths, &cfg, &Operation::default()).unwrap();
    assert_eq!(m.column, 1);
    m.navigate(true);
    assert_eq!(m.selected(), Some(2));
    m.filter(true);
    assert_eq!((m.slot, m.count()), (1, 2));
    m.navigate(true);
    assert_eq!(m.selected(), Some(0));
    m.navigate(false);
    m.filter(false);
    assert_eq!(m.slot, 2);
    m.select(99, 99, 1);
    assert_eq!(
        m.data
            .cell(m.selected().unwrap(), m.column, m.side)
            .unwrap()
            .value,
        ""
    );
}
fn check(paths: &[PathBuf; 2], cli: &Path, cfg: Config) {
    let mut m = Grid::open(paths, &cfg, &Operation::default()).unwrap();
    let mut cmd = Command::new(cli);
    cmd.arg("table").args(paths).args(["--format", "json"]);
    for (arg, enc) in ["--left-encoding", "--right-encoding"]
        .into_iter()
        .zip(cfg.encodings)
    {
        if let Some(enc) = enc {
            cmd.arg(arg).arg(enc.label());
        }
    }
    if cfg.rows == Rows::Position {
        cmd.args(["--rows", "position"]);
    }
    for k in cfg.keys {
        cmd.args(["--key", &k]);
    }
    let out = cmd.output().unwrap();
    assert_eq!(out.status.code(), Some(i32::from(m.data.different())));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["columns"], json!(m.data.columns));
    assert_eq!(report["rows"], json!(m.data.rows));
    assert_eq!(report["keys"], json!(m.data.keys));
    for filtered in [true, false] {
        m.filter(filtered);
        for slot in 0..m.count() {
            let i = m.index(slot).unwrap();
            assert!(!filtered || m.data.rows[i].status != Status::Same);
            for j in 0..m.data.columns.len() {
                for s in 0..2 {
                    let a = report["rows"][i]["indices"][s].as_u64();
                    let b = report["columns"][j]["indices"][s].as_u64();
                    let expected = a.zip(b).map_or(Value::Null, |(a, b)| {
                        report["tables"][s]["records"][a as usize]["cells"][b as usize].clone()
                    });
                    assert_eq!(json!(m.data.cell(i, j, s)), expected);
                }
            }
        }
    }
}

#[test]
#[ignore = "uses the release CLI and optional verified table inputs"]
fn visible_cells_match_cli() {
    let cli = PathBuf::from(env::var_os("CRABWISE_CLI").unwrap());
    let dir = tempfile::tempdir().unwrap();
    let paths = ["a.csv", "b.tsv"].map(|s| dir.path().join(s));
    fs::write(&paths[0], "id,v\n1,a\n2,\"b\nc\"\n3,\n3").unwrap();
    fs::write(&paths[1], "v\tid\nx\t1\n\"b\nc\"\t2\ny\t3").unwrap();
    for cfg in [
        Config::default(),
        Config {
            rows: Rows::Position,
            ..Default::default()
        },
        Config {
            keys: vec!["id".into()],
            ..Default::default()
        },
    ] {
        check(&paths, &cli, cfg);
    }
    fs::write(&paths[0], b"id,v\n1,\x80").unwrap();
    fs::write(&paths[1], b"id\tv\n1\t\xa4").unwrap();
    check(
        &paths,
        &cli,
        Config {
            encodings: [
                Some(crabwise_core::Encoding::Windows1252),
                Some(crabwise_core::Encoding::Latin9),
            ],
            ..Default::default()
        },
    );
    if let Some(base) = env::var_os("CRABWISE_TABLE_CASES") {
        let base = PathBuf::from(base);
        let doc: Value =
            serde_json::from_slice(&fs::read(base.join("manifest.json")).unwrap()).unwrap();
        for case in doc["cases"].as_array().unwrap() {
            check(
                &[0, 1].map(|i| base.join(case["files"][i].as_str().unwrap())),
                &cli,
                Config::default(),
            );
        }
    }
}

#[test]
fn explicit_table_encodings_preserve_cell_source_offsets() {
    use crabwise_core::{Encoding, table::Headers};
    let root = tempfile::tempdir().unwrap();
    let paths = ["a.csv", "b.csv"].map(|s| root.path().join(s));
    fs::write(&paths[0], b"id,v\n1,\x80").unwrap();
    fs::write(
        &paths[1],
        Encoding::Utf16LeNoBom.encode("id,v\n1,€").unwrap(),
    )
    .unwrap();
    let config = Config {
        headers: Headers::Yes,
        encodings: [Some(Encoding::Windows1252), Some(Encoding::Utf16Le)],
        ..Default::default()
    };
    assert!(Grid::open(&paths, &Config::default(), &Operation::default()).is_err());
    let grid = Grid::open(&paths, &config, &Operation::default()).unwrap();
    for (side, range) in [(0, 7..8), (1, 14..16)] {
        let cell = grid.data.cell(0, 1, side).unwrap();
        assert_eq!(cell.value, "€");
        assert_eq!(cell.source_bytes, range);
    }
}
