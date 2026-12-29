//! Preserve recovery decisions independently of their presentation.
use crate::Stop;
use std::fmt;

#[derive(Debug, PartialEq, Eq)]
pub enum ComparisonError {
    AlignmentWorkLimit(u64),
    OutputEncodingRequired,
    Stopped(Stop),
    Message(String),
}

impl fmt::Display for ComparisonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlignmentWorkLimit(limit) => write!(f, "alignment work limit exceeded ({limit})"),
            Self::OutputEncodingRequired => f.write_str(
                "both revisions changed the encoding differently; choose --output-encoding",
            ),
            Self::Stopped(reason) => reason.fmt(f),
            Self::Message(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ComparisonError {}

impl From<Stop> for ComparisonError {
    fn from(reason: Stop) -> Self {
        Self::Stopped(reason)
    }
}

impl From<String> for ComparisonError {
    fn from(message: String) -> Self {
        Self::Message(message)
    }
}

impl From<&str> for ComparisonError {
    fn from(message: &str) -> Self {
        Self::Message(message.to_owned())
    }
}

impl From<ComparisonError> for String {
    fn from(error: ComparisonError) -> Self {
        match error {
            ComparisonError::Message(message) => message,
            other => other.to_string(),
        }
    }
}
