//! Lossless text comparison. All positions in an edit are zero-based line offsets.

mod alignment;
pub mod binary;
mod comparison;
mod document;
mod encoding;
mod error;
mod grammar;
pub mod merge;
mod myers;
mod operation;
mod prepare;
pub mod table;
mod weighted;

pub use alignment::{Edit, EditKind, Pairing, diff, diff_in};
pub use comparison::{Class, Comparison, Outcome, Row, View, inline_diff};
pub use document::{Document, Ending, TextError};
pub use encoding::{Encoding, InputEncoding};
pub use error::ComparisonError;
pub use grammar::{Element, Grammar, GrammarRegistry, GrammarRule, Profile};
pub use operation::{Cancellation, Operation, Stage, Stop};
pub use prepare::{Options, Prepared, PreparedLine, Priority, Rules, Span, Substitution, crc32};
pub use weighted::{Algorithm, AlignmentOptions, Decision, Diagnostics, Settings, line_score};

/// Exact comparison works for arbitrary input, including non-text files.
pub fn identical(left: &[u8], right: &[u8]) -> bool {
    left == right
}
