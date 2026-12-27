//! Tokenisation and shingle windows.

use std::collections::BTreeSet;

use crate::DedupError;

/// Maximum text size in bytes.
pub const MAX_TEXT_BYTES: usize = 16 * 1024 * 1024;
/// Maximum shingle size.
pub const MAX_K: usize = 10_000;

/// What a shingle is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// Windows of `k` words joined by a space.
    Word,
    /// Windows of `k` characters of the normalised text.
    Char,
}

impl Unit {
    /// Parses `word` or `char`.
    ///
    /// # Errors
    ///
    /// `invalid_argument` for any other text.
    pub fn parse(text: &str) -> Result<Self, DedupError> {
        match text {
            "word" => Ok(Self::Word),
            "char" => Ok(Self::Char),
            _ => Err(DedupError::invalid(&format!(
                "unit must be 'word' or 'char', got '{text}'"
            ))),
        }
    }
}

/// Rejects texts above [`MAX_TEXT_BYTES`].
///
/// # Errors
///
/// `input_too_large` when the text is too long.
pub fn check_text(text: &str) -> Result<(), DedupError> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(DedupError::too_large("text exceeds 16777216 bytes"));
    }
    Ok(())
}

/// Splits ASCII text into lower-case alphanumeric words.
#[must_use]
pub fn tokenize_ascii(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

/// Splits already normalised text into runs of characters for which `is_alnum` is true.
///
/// # Errors
///
/// Propagates the error of the classifier.
pub fn tokenize_with<E>(
    text: &str,
    mut is_alnum: impl FnMut(char) -> Result<bool, E>,
) -> Result<Vec<String>, E> {
    let mut words = Vec::new();
    let mut current = String::new();
    for c in text.chars() {
        if is_alnum(c)? {
            current.push(c);
        } else if !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    Ok(words)
}

/// Windows of `k` tokens joined by `sep`. Fewer than `k` tokens give one shingle with all of them;
/// no tokens give an empty set.
///
/// # Errors
///
/// `invalid_argument` unless `1 <= k <= 10000`.
pub fn windows(tokens: &[String], k: usize, sep: &str) -> Result<BTreeSet<String>, DedupError> {
    if k == 0 || k > MAX_K {
        return Err(DedupError::invalid("k must be between 1 and 10000"));
    }
    if tokens.is_empty() {
        return Ok(BTreeSet::new());
    }
    if tokens.len() < k {
        return Ok(BTreeSet::from([tokens.join(sep)]));
    }
    Ok(tokens.windows(k).map(|w| w.join(sep)).collect())
}

/// Shingles of words that were already tokenised and normalised.
///
/// # Errors
///
/// See [`windows`].
pub fn shingles_from_tokens(
    tokens: &[String],
    k: usize,
    unit: Unit,
) -> Result<BTreeSet<String>, DedupError> {
    match unit {
        Unit::Word => windows(tokens, k, " "),
        Unit::Char => {
            let chars: Vec<String> = tokens.join(" ").chars().map(|c| c.to_string()).collect();
            windows(&chars, k, "")
        }
    }
}

/// Shingles of an ASCII text, normalised in Rust.
///
/// # Errors
///
/// `input_too_large` for long texts, `invalid_argument` for a bad `k`.
pub fn shingles_ascii(text: &str, k: usize, unit: Unit) -> Result<BTreeSet<String>, DedupError> {
    check_text(text)?;
    shingles_from_tokens(&tokenize_ascii(text), k, unit)
}
