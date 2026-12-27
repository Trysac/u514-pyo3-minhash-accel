//! The single error type of the library.

use std::fmt;

const CLIP_MESSAGE: usize = 150;
const CLIP_ID: usize = 80;

fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// Why an operation was rejected. Every variant has a stable machine-readable [`DedupError::code`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DedupError {
    /// An argument has an invalid value or shape.
    InvalidArgument(String),
    /// The id is already present in the index.
    DuplicateId(String),
    /// The index holds its maximum number of entries.
    IndexFull(usize),
    /// The input exceeds a documented size limit.
    InputTooLarge(String),
}

impl DedupError {
    /// Stable machine-readable code: `invalid_argument`, `duplicate_id`, `index_full` or `input_too_large`.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidArgument(_) => "invalid_argument",
            Self::DuplicateId(_) => "duplicate_id",
            Self::IndexFull(_) => "index_full",
            Self::InputTooLarge(_) => "input_too_large",
        }
    }

    pub(crate) fn invalid(message: &str) -> Self {
        Self::InvalidArgument(clip(message, CLIP_MESSAGE))
    }

    pub(crate) fn too_large(message: &str) -> Self {
        Self::InputTooLarge(clip(message, CLIP_MESSAGE))
    }

    pub(crate) fn duplicate(id: &str) -> Self {
        Self::DuplicateId(clip(id, CLIP_ID))
    }
}

impl fmt::Display for DedupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", self.code())?;
        match self {
            Self::InvalidArgument(m) | Self::InputTooLarge(m) => f.write_str(m),
            Self::DuplicateId(id) => write!(f, "id '{id}' is already indexed"),
            Self::IndexFull(max) => write!(f, "the index already holds {max} entries"),
        }
    }
}

impl std::error::Error for DedupError {}
