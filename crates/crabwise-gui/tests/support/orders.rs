use crabwise_gui::Request;
use std::path::Path;

pub fn pair() -> Request {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/diff");
    Request::files(dir.join("before/orders.py"), dir.join("after/orders.py"))
}
