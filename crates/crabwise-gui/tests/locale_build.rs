#![cfg(feature = "desktop")]
#[path = "../build_locales.rs"]
mod build_locales;

#[test]
fn french_template_can_be_copied_into_a_checkout_without_registration() {
    use std::{fs, path::Path};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("locales");
    let from = Path::new(env!("CARGO_MANIFEST_DIR"));
    for code in ["en", "it", "fr"] {
        let dir = root.join(code);
        fs::create_dir_all(&dir).unwrap();
        let base = if code == "fr" {
            from.join("../../examples/locales")
        } else {
            from.join("locales")
        };
        for file in fs::read_dir(base.join(code)).unwrap() {
            let file = file.unwrap();
            if file.path().extension().is_some_and(|s| s == "ftl") {
                fs::copy(file.path(), dir.join(file.file_name())).unwrap();
            }
        }
    }
    let generated = temp.path().join("languages.rs");
    build_locales::generate(&root, &generated).unwrap();
    let data = fs::read_to_string(generated).unwrap();
    let template = include_str!("../../../examples/locales/fr/locale.ftl");
    for key in ["locale-name", "shell-settings"] {
        let value = template
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{key} = ")))
            .unwrap();
        assert!(data.contains(value), "missing translation for {key}");
    }
    let missing = fs::read_to_string(temp.path().join("fr-missing.txt")).unwrap();
    assert!(missing.lines().any(|id| id == "controls-cancel"));
    assert!(!missing.lines().any(|id| id == "count-lines"));
    assert!(!temp.path().join("it-missing.txt").exists());
}
