use crabwise_core::{Operation, Outcome};
use crabwise_gui::{
    Diff, Request,
    review::{MergeRequest, Review},
    tree,
};
use crabwise_io::{
    folders::{self, Config, Status},
    grammars::Library,
};
use std::{fs, path::Path};

fn compare(req: &Request, root: &Path) -> Vec<u8> {
    let op = Operation::default();
    let diff = Diff::compute(req, &op).unwrap();
    assert_eq!(diff.profile, "notes");
    assert_eq!(diff.outcome, Outcome::Equivalent);

    let mut merge = MergeRequest::files(
        root.join("base.notes"),
        req.paths[0].clone(),
        req.paths[1].clone(),
    );
    merge.diff = req.clone();
    let review = Review::compute(&merge, &op).unwrap();
    assert_eq!(review.profile(), "notes");
    assert_eq!(review.unresolved(), 0);

    let mut config = Config::new(root.join("left"), root.join("right"));
    config.text = Some(tree::rules(req));
    let report = folders::compare(&config, &op, |_| {}).unwrap();
    assert_eq!(report.entries.len(), 1);
    assert_eq!(report.entries[0].profile.as_deref(), Some("notes"));
    assert_eq!(report.entries[0].status, Status::Equivalent);
    review.bytes(false, &op).unwrap()
}

#[test]
fn copying_importing_and_explicit_json_use_identical_rules_for_all_text_sessions() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/grammars/notes.json");
    let manual = Library::at(root.join("manual"));
    let imported = Library::at(root.join("imported"));
    assert!(manual.scan().errors.is_empty());
    let file = manual.path().join("notes.json");
    fs::copy(&source, &file).unwrap();
    imported.import(&source).unwrap();

    let mut request = Request::files(root.join("left/test.notes"), root.join("right/test.notes"));
    request.ignore_unimportant = true;
    fs::create_dir(root.join("left")).unwrap();
    fs::create_dir(root.join("right")).unwrap();
    fs::write(root.join("base.notes"), "section one # before\n").unwrap();
    fs::write(&request.paths[0], "section one # after\n").unwrap();
    fs::write(&request.paths[1], "section one # before\n").unwrap();

    let mut explicit = request.clone();
    explicit.grammars.push(source);
    let expected = compare(&explicit, root);
    request.library = imported.session();
    assert_eq!(compare(&request, root), expected);
    request.library = manual.session();
    assert_eq!(compare(&request, root), expected);

    // Recomputing an existing comparison keeps its rules. Opening a file starts a new session.
    fs::remove_file(file).unwrap();
    assert_eq!(compare(&request, root), expected);
    request.open(0, request.paths[0].clone());
    let reloaded = Diff::compute(&request, &Operation::default()).unwrap();
    assert!(!reloaded.profiles.iter().any(|name| name == "notes"));
    assert_eq!(reloaded.outcome, Outcome::Different);
}
