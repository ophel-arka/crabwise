//! Session state stays independent of the current UI language.
use super::{ComparisonError, tr};

#[derive(Default, Debug)]
pub(super) enum Feedback {
    #[default]
    Idle,
    Error(ComparisonError),
    Saved(String),
    CopySaved(String),
    Exported(String),
    Copied,
    PathCopied,
    Cancelled,
}

impl Feedback {
    pub(super) fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }

    pub(super) fn file_error(&self) -> &str {
        match self {
            Self::Error(ComparisonError::Message(message)) => message,
            _ => "",
        }
    }

    pub(super) fn text(&self) -> Option<String> {
        let saved = |title: &str, detail: &str| msg!(error_detail, title = title, detail = detail);
        Some(match self {
            Self::Idle => return None,
            Self::Error(ComparisonError::OutputEncodingRequired) => {
                tr("merge-different-encodings").into()
            }
            Self::Error(ComparisonError::AlignmentWorkLimit(limit)) => {
                msg!(error_alignment_limit, limit = limit.to_string())
            }
            Self::Error(error) => crate::i18n::diagnostic(&error.to_string()),
            Self::Saved(detail) => saved(tr("diff-saved"), detail),
            Self::CopySaved(detail) => saved(tr("merge-copy-saved"), detail),
            Self::Exported(detail) => saved(tr("merge-exported-with-markers"), detail),
            Self::Copied => tr("controls-copied").into(),
            Self::PathCopied => tr("controls-path-copied").into(),
            Self::Cancelled => tr("merge-merge-canceled-tooltip").into(),
        })
    }
}
