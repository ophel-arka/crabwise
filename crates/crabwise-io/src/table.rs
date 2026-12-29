use crate::read_text_as;
use crabwise_core::{
    Operation,
    table::{Comparison, Config, compare},
};
use std::path::Path;

pub fn open(paths: [&Path; 2], config: &Config, op: &Operation) -> Result<Comparison, String> {
    let a = read_text_as(paths[0], config.encodings[0], op)?;
    let b = read_text_as(paths[1], config.encodings[1], op)?;
    let hints = paths.map(|p| p.extension().is_some_and(|v| v.eq_ignore_ascii_case("tsv")));
    compare([&a, &b], hints, config, op)
}
