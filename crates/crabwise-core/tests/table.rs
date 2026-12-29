use crabwise_core::{Document, Operation, table::*};
fn doc(s: &str) -> Document {
    Document::decode(s.as_bytes().to_vec()).unwrap()
}
fn diff(a: &str, b: &str, cfg: Config) -> Comparison {
    compare(
        [&doc(a), &doc(b)],
        [false, true],
        &cfg,
        &Operation::default(),
    )
    .unwrap()
}
fn keyed(keys: &[&str]) -> Config {
    Config {
        keys: keys.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    }
}

#[test]
fn raw_ranges_survive_quotes_bom_and_multiline() {
    let a = "id;note;end\r\n1;\"α;\"\"🦀\"\"\r\nnext\";\r2;z";
    let b = "id\tnote\tend\n1\t\"α;\"\"🦀\"\"\r\nnext\"\t\"\"\n2\tz\n";
    for big in [true, false] {
        let mut bytes = if big { vec![254, 255] } else { vec![255, 254] };
        bytes.extend(a.encode_utf16().flat_map(|x| {
            if big {
                x.to_be_bytes()
            } else {
                x.to_le_bytes()
            }
        }));
        let c = compare(
            [&Document::decode(bytes.clone()).unwrap(), &doc(b)],
            [false, true],
            &Config::default(),
            &Operation::default(),
        )
        .unwrap();
        assert!(!c.different());
        let v = c.cell(0, 1, 0).unwrap();
        assert_eq!(v.value, "α;\"🦀\"\r\nnext");
        assert!(v.quoted);
        assert_eq!(v.line, 2);
        assert_eq!(v.source_bytes.start, 2 + 2 * "id;note;end\r\n1;".len());
        assert_eq!(
            v.source_bytes.len(),
            2 * "\"α;\"\"🦀\"\"\r\nnext\"".encode_utf16().count()
        );
        assert_eq!(c.cell(0, 2, 0).unwrap().line, 3);
        assert_eq!(c.cell(1, 0, 0).unwrap().line, 4);
        assert!(c.cell(1, 2, 0).is_none());
    }
    let c = diff("\u{feff}a,b\n", "a,b", Config::default());
    assert_eq!(c.cell(0, 0, 0).unwrap().source_bytes, 3..4);
    assert!(!c.different());
}

#[test]
fn reordered_columns_and_rows_are_independent() {
    let a = "id,name,cost\n2,a,3\n1,b,8";
    let b = "cost,id,name\n8,1,b\n4,2,a";
    let c = diff(a, b, keyed(&["id"]));
    assert_eq!(c.different_columns, 3);
    assert_eq!(c.rows[0].indices, [Some(0), Some(1)]);
    assert_eq!(c.rows[0].changes, [2]);
    assert_eq!(c.cell(0, 2, 1).unwrap().value, "4");
    assert_eq!(c.different_rows, 1);
    let p = diff(
        a,
        b,
        Config {
            rows: Rows::Position,
            ..Default::default()
        },
    );
    assert_eq!(p.rows[0].changes, [0, 1, 2]);
    let h = diff(
        "x,y",
        "y,x",
        Config {
            headers: Headers::Yes,
            ..Default::default()
        },
    );
    assert!(h.different() && h.rows.is_empty());
    assert!(diff("", "", Config::default()).rows.is_empty());
}

#[test]
fn every_member_of_duplicate_or_incomplete_key_remains_visible() {
    let c = diff(
        "k,id\nx,1\nx,1\nq,\nz\nx,2",
        "k,id\nx,2\nx,1\nw,5",
        keyed(&["k", "id"]),
    );
    assert_eq!(c.ambiguous_rows, 5);
    assert_eq!(c.rows[2].reason, Some(Reason::EmptyKey));
    assert_eq!(c.rows[3].reason, Some(Reason::MissingKey));
    assert_eq!(c.rows[4].indices, [Some(4), Some(0)]);
    assert_eq!(c.rows[5].reason, Some(Reason::DuplicateKey));
    assert_eq!(c.rows[6].status, Status::RightOnly);
    for s in 0..2 {
        let mut ids: Vec<_> = c.rows.iter().filter_map(|r| r.indices[s]).collect();
        ids.sort();
        assert_eq!(ids, (0..c.tables[s].records.len()).collect::<Vec<_>>());
    }
    let c = diff("x,y\na,b|c\na|b,c", "x,y\na|b,c\na,b|c", keyed(&["x", "y"]));
    assert!(!c.different());
}
#[test]
fn anchors_and_literal_positions_differ_and_empty_is_present() {
    let a = "1,a\n2,b\n3,";
    let b = "1,a\n4,x\n2,b\n3";
    let c = diff(a, b, Config::default());
    assert_eq!(c.rows[1].status, Status::RightOnly);
    assert_eq!(c.rows[2].status, Status::Same);
    assert_eq!(c.rows[3].changes, [1]);
    let c = diff(
        a,
        b,
        Config {
            rows: Rows::Position,
            ..Default::default()
        },
    );
    assert_eq!(c.rows[1].status, Status::Changed);
    assert_eq!(c.different_rows, 3);
    let c = diff("\n\n", "\n", Config::default());
    assert_eq!(c.rows.len(), 2);
}
#[test]
fn inserts_next_to_edits_keep_their_unchanged_fields() {
    let c = diff(
        "path,size,hash\nlib.rs,5,a\noutput.rs,2,b",
        "path,size,hash\npair.rs,3,d\nlib.rs,8,c\noutput.rs,2,b",
        Config::default(),
    );
    assert_eq!(c.rows[0].status, Status::RightOnly);
    assert_eq!(c.rows[1].indices, [Some(0), Some(1)]);
    assert_eq!(c.rows[1].changes, [1, 2]);
    let c = diff("id,v\n1,x\n2,y", "id,v\n2,y\n1,x", Config::default());
    assert_eq!(c.rows[1].indices, [Some(1), Some(0)]);
}

#[test]
fn literal_column_positions_and_explicit_format() {
    let c = diff(
        "id^v\n1^\"a^b\"",
        "v^id\na^1",
        Config {
            delimiter: Delimiter::Char('^'),
            headers: Headers::Yes,
            columns: Columns::Position,
            ..Default::default()
        },
    );
    assert_eq!(c.columns[0].status, ColumnStatus::Renamed);
    assert_eq!(c.rows[0].changes, [0, 1]);
    let c = diff(
        "id^v\n1^\"a^b\"",
        "v^id\n\"a^b\"^1",
        Config {
            delimiter: Delimiter::Char('^'),
            ..keyed(&["id"])
        },
    );
    assert_eq!(c.rows[0].status, Status::Same);
    assert_eq!(c.alignment, Rows::Key);
}

#[test]
fn invalid_input_key_and_budget_fail_closed() {
    let test =
        |s: &str, cfg: Config, op: &Operation| compare([&doc(s), &doc(s)], [false; 2], &cfg, op);
    let op = Operation::default();
    for bad in ["\"a", "\"a\"b", "a\"b"] {
        assert!(test(bad, Config::default(), &op).is_err());
    }
    for k in ["x", "z", "#0", "#4"] {
        assert!(test("x,x\n1,2", keyed(&[k]), &op).is_err());
    }
    assert!(test("x,x\n1,2", keyed(&["#1"]), &op).is_ok());
    assert!(test("abc", Config::default(), &Operation::new(1, 1)).is_err());
    op.cancellation().cancel();
    assert!(test("abc", Config::default(), &op).is_err());
}
