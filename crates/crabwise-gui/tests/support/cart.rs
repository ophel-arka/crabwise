use crabwise_gui::review::MergeRequest;
use std::path::Path;

pub fn inputs() -> MergeRequest {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/merge");
    MergeRequest::files(
        dir.join("base.py"),
        dir.join("store.py"),
        dir.join("online.py"),
    )
}
