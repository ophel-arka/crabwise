use crabwise_core::{Document, Element, GrammarRegistry, Options, Profile, Rules};
use crabwise_io::grammars::Library;
use std::fs;

const NOTES: &[u8] = include_bytes!("../../../examples/grammars/notes.json");

#[test]
fn first_run_is_idempotent_and_sessions_are_isolated() {
    let root = tempfile::tempdir().unwrap();
    let lib = Library::at(root.path().to_owned());
    let before = lib.session();
    let catalog = before.catalog().unwrap();
    assert!(catalog.errors.is_empty(), "{:?}", catalog.errors);
    assert_eq!(catalog.names.len(), 19);
    assert_eq!(fs::read_dir(lib.path()).unwrap().count(), 19);
    let mut reg = GrammarRegistry::default();
    for spec in GrammarRegistry::originals() {
        let data = fs::read_to_string(lib.path().join(format!("{}.json", spec.name))).unwrap();
        reg.replace_original(&spec.name, &data).unwrap();
    }
    let file = lib.path().join("cpp.json");
    let edit = br#"{"name":"cpp","extensions":["mycpp"],"ignore":[]}"#;
    fs::write(&file, edit).unwrap();
    fs::write(lib.path().join("notes.json"), NOTES).unwrap();
    let after = before.fresh();
    let reg = after.load(&[]).unwrap();
    assert_eq!(reg.for_extension("mycpp"), Profile::Cpp);
    assert_eq!(reg.for_extension("notes").name(), "notes");
    assert_eq!(reg.get("c++").unwrap().ignore.as_ref().unwrap().len(), 0);
    assert_eq!(
        before.load(&[]).unwrap().for_extension("mycpp"),
        Profile::Plain
    );
    assert_eq!(
        before.load(&[]).unwrap().for_extension("notes"),
        Profile::Plain
    );
    assert_eq!(after.catalog().unwrap().modified, 1);
    assert_eq!(after.catalog().unwrap().additions(), 1);
    assert_eq!(lib.scan().modified, 1);
    assert_eq!(fs::read(file).unwrap(), edit);
}

#[test]
fn invalid_originals_fall_back_and_restore_preserves_every_replaced_byte() {
    let root = tempfile::tempdir().unwrap();
    let lib = Library::at(root.path().to_owned());
    lib.scan();
    let cpp = lib.path().join("cpp.json");
    let rust = lib.path().join("rust.json");
    let new = lib.path().join("notes.json");
    let corrupt = br#"{"name":"oops"}"#;
    let customized = br#"{"name":"rust","extensions":["rs","myrs"]}"#;
    fs::write(&cpp, corrupt).unwrap();
    fs::write(&rust, customized).unwrap();
    fs::write(&new, NOTES).unwrap();
    let s = lib.session();
    let reg = s.load(&[]).unwrap();
    assert_eq!(s.catalog().unwrap().errors.len(), 1);
    assert!(s.catalog().unwrap().errors[0].contains("cpp.json"));
    assert_eq!(reg.for_extension("c"), Profile::Cpp);
    assert_eq!(reg.for_extension("myrs"), Profile::Rust);
    let rules = Rules::with_registry(
        Options {
            profile: Profile::Rust,
            ..Default::default()
        },
        &reg,
    )
    .unwrap();
    let d = Document::decode(b"/* a /* b */ still comment */".to_vec()).unwrap();
    let prepared = rules.prepare(&d);
    assert!(
        prepared.lines[0]
            .spans
            .iter()
            .all(|span| span.element == Element::Comment)
    );
    let backup = lib.restore().unwrap().unwrap();
    assert!(!backup.starts_with(lib.path()));
    assert_eq!(fs::read(backup.join("cpp.json")).unwrap(), corrupt);
    assert_eq!(fs::read(backup.join("rust.json")).unwrap(), customized);
    assert_eq!(fs::read(&new).unwrap(), NOTES);
    assert_eq!(fs::read_dir(backup).unwrap().count(), 2);
    assert_eq!(lib.scan().modified, 0);
    assert!(lib.scan().errors.is_empty());
    assert_eq!(
        lib.session().load(&[]).unwrap().for_extension("myrs"),
        Profile::Plain
    );
    assert!(lib.restore().unwrap().is_none());
}

#[test]
fn mixed_bundles_dependencies_and_cycles_do_not_break_other_files() {
    let root = tempfile::tempdir().unwrap();
    let lib = Library::at(root.path().to_owned());
    lib.scan();
    for (name, data) in [
        (
            "a.JSON",
            r#"{"name":"child","extends":"parent","extensions":["child"]}"#,
        ),
        ("z.json", r#"{"name":"parent","extends":"cpp","ignore":[]}"#),
        ("cycle-a.json", r#"{"name":"a","extends":"b"}"#),
        ("cycle-b.json", r#"{"name":"b","extends":"a"}"#),
        (
            "mixed.json",
            r#"[{"name":"ghost","extends":"cpp"},{"name":"oops","extends":"unknown"}]"#,
        ),
        (
            "bad.json",
            r#"[{"name":"ghost2"},{"name":"bad","rules":[{"kind":"token","element":"text","pattern":"["}]}]"#,
        ),
        ("skip.json.bak", "not a grammar"),
    ] {
        fs::write(lib.path().join(name), data).unwrap();
    }
    let s = lib.session();
    let reg = s.load(&[]).unwrap();
    let errors = &s.catalog().unwrap().errors;
    assert_eq!(errors.len(), 4, "{errors:?}");
    assert!(reg.get("ghost").is_err() && reg.get("ghost2").is_err());
    assert_eq!(
        reg.get("child").unwrap().rules.len(),
        reg.get("cpp").unwrap().rules.len()
    );
    assert_eq!(reg.get("child").unwrap().ignore.as_ref().unwrap().len(), 0);
}

#[test]
fn import_validates_before_publish_and_refuses_clobbering() {
    let root = tempfile::tempdir().unwrap();
    let lib = Library::at(root.path().to_owned());
    let notes = root.path().join("notes.json");
    let mut bom = b"\xef\xbb\xbf".to_vec();
    bom.extend_from_slice(NOTES);
    fs::write(&notes, &bom).unwrap();
    let active = lib.import(&notes).unwrap();
    assert_eq!(fs::read(&active).unwrap(), bom);
    fs::write(&notes, br#"{"name":"other"}"#).unwrap();
    assert!(lib.import(&notes).is_err());
    assert_eq!(fs::read(active).unwrap(), bom);
    let attempt = root.path().join("bad.json");
    for data in [
        "{",
        "[]",
        r#"{"name":"cpp"}"#,
        r#"{"name":"rs"}"#,
        r#"{"name":"no","extends":"rust"}"#,
        r#"{"name":"bad","extends":"missing"}"#,
        r#"{"name":"no","unknown":true}"#,
        r#"{"name":"no","weights":[["wp3","["]]}"#,
        r#"{"name":"no","extensions":["memoMore"]}"#,
        r#"{"name":"no","extensions":["x","X"]}"#,
        r#"{"name":"no","rules":[{"kind":"words","element":"keyword","pattern":"a","words":[]}]}"#,
        r#"{"name":"no","rules":[{"kind":"token","element":"comment","pattern":"a*"}]}"#,
    ] {
        fs::write(&attempt, data).unwrap();
        let err = lib.import(&attempt).unwrap_err();
        assert!(err.contains("bad.json"), "{err}");
        assert!(!lib.path().join("bad.json").exists());
    }
    fs::write(&attempt, vec![b' '; 1024 * 1024 + 1]).unwrap();
    assert!(lib.import(&attempt).unwrap_err().contains("1 MiB"));
    fs::write(&attempt, [0xff, 0xff]).unwrap();
    assert!(lib.import(&attempt).is_err());
    for name in ["cpp.json", "Rust.JSON", "not.txt", "NOTES.JSON"] {
        let file = root.path().join(name);
        fs::write(&file, br#"{"name":"other"}"#).unwrap();
        assert!(lib.import(&file).is_err());
    }
    assert_eq!(fs::read_dir(lib.path()).unwrap().count(), 20);
    assert!(lib.scan().errors.is_empty());
}

#[test]
fn failed_backup_preserves_customizations_and_deleted_originals_return() {
    let root = tempfile::tempdir().unwrap();
    let lib = Library::at(root.path().to_owned());
    lib.scan();
    let rust = lib.path().join("rust.json");
    let cpp = lib.path().join("cpp.json");
    let sample = lib.path().join("extra.json");
    fs::remove_file(&cpp).unwrap();
    fs::write(&rust, b"broken").unwrap();
    fs::write(&sample, NOTES).unwrap();
    let backup = root.path().join("grammar-backups");
    fs::write(&backup, b"not a directory").unwrap();
    assert!(lib.restore().is_err());
    assert_eq!(fs::read(&rust).unwrap(), b"broken");
    let catalog = lib.scan();
    assert_eq!(catalog.errors.len(), 1);
    assert!(cpp.is_file());
    assert_eq!(fs::read(&sample).unwrap(), NOTES);
    assert_eq!(fs::read(backup).unwrap(), b"not a directory");
}

#[test]
fn original_filenames_are_recognized_case_insensitively_on_restore() {
    let root = tempfile::tempdir().unwrap();
    let lib = Library::at(root.path().to_owned());
    fs::create_dir(lib.path()).unwrap();
    let cpp = lib.path().join("Cpp.JSON");
    fs::write(&cpp, br#"{"name":"cpp","extensions":["mycpp"]}"#).unwrap();
    assert_eq!(lib.scan().modified, 1);
    assert!(lib.restore().unwrap().is_some());
    assert_eq!(lib.scan().modified, 0);
    assert_eq!(fs::read_dir(lib.path()).unwrap().count(), 19);
    assert!(fs::read_to_string(cpp).unwrap().contains("\"cpp\""));
}
