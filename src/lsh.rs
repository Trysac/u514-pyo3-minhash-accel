//! Banded locality-sensitive hashing index.

use std::collections::{BTreeSet, HashMap};

use crate::DedupError;
use crate::minhash::{MAX_ITEMS, MAX_PERM};

const MAX_ID_BYTES: usize = 4096;
const MAX_ID_CHARS: usize = 1024;

type Bucket = HashMap<Vec<u64>, BTreeSet<String>>;

/// An in-memory index of signatures with a maximum number of entries.
#[derive(Debug, Clone)]
pub struct LshIndex {
    rows: usize,
    num_perm: usize,
    max_entries: usize,
    signatures: HashMap<String, Vec<u64>>,
    buckets: Vec<Bucket>,
}

impl LshIndex {
    /// Creates an index; `bands * rows` must equal `num_perm`.
    ///
    /// # Errors
    ///
    /// `invalid_argument` for zero or inconsistent sizes, or `max_entries` above 10 million;
    /// `input_too_large` for `num_perm` above 65536.
    pub fn new(
        num_perm: usize,
        bands: usize,
        rows: usize,
        max_entries: usize,
    ) -> Result<Self, DedupError> {
        if num_perm == 0 || bands == 0 || rows == 0 {
            return Err(DedupError::invalid(
                "num_perm, bands and rows must be at least 1",
            ));
        }
        if num_perm > MAX_PERM {
            return Err(DedupError::too_large("num_perm exceeds 65536"));
        }
        if bands.checked_mul(rows) != Some(num_perm) {
            return Err(DedupError::invalid("bands * rows must equal num_perm"));
        }
        if max_entries == 0 || max_entries > MAX_ITEMS {
            return Err(DedupError::invalid(
                "max_entries must be between 1 and 10000000",
            ));
        }
        Ok(Self {
            rows,
            num_perm,
            max_entries,
            signatures: HashMap::new(),
            buckets: vec![Bucket::new(); bands],
        })
    }

    fn check_signature(&self, signature: &[u64]) -> Result<(), DedupError> {
        if signature.len() == self.num_perm {
            Ok(())
        } else {
            Err(DedupError::invalid("signature length must equal num_perm"))
        }
    }

    /// Adds a signature under `id`.
    ///
    /// # Errors
    ///
    /// `duplicate_id`, `index_full`, `input_too_large` (id above 4096 bytes) or
    /// `invalid_argument` (wrong signature length).
    pub fn add(&mut self, id: &str, signature: Vec<u64>) -> Result<(), DedupError> {
        if id.is_empty() {
            return Err(DedupError::invalid("id must be a non-empty str"));
        }
        if id.chars().count() > MAX_ID_CHARS {
            return Err(DedupError::too_large("document id exceeds 1024 characters"));
        }
        if id.len() > MAX_ID_BYTES {
            return Err(DedupError::too_large("id exceeds 4096 bytes"));
        }
        self.check_signature(&signature)?;
        if self.signatures.contains_key(id) {
            return Err(DedupError::duplicate(id));
        }
        if self.signatures.len() >= self.max_entries {
            return Err(DedupError::IndexFull(self.max_entries));
        }
        for (band, chunk) in signature.chunks(self.rows).enumerate() {
            self.buckets[band]
                .entry(chunk.to_vec())
                .or_default()
                .insert(id.to_string());
        }
        self.signatures.insert(id.to_string(), signature);
        Ok(())
    }

    /// Alias of [`LshIndex::query`] with the Python name `candidates`.
    ///
    /// # Errors
    ///
    /// `invalid_argument` for a wrong signature length.
    pub fn candidates(&self, signature: &[u64]) -> Result<BTreeSet<String>, DedupError> {
        self.query(signature)
    }

    /// Ids that share at least one band with `signature`.
    ///
    /// # Errors
    ///
    /// `invalid_argument` for a wrong signature length.
    pub fn query(&self, signature: &[u64]) -> Result<BTreeSet<String>, DedupError> {
        self.check_signature(signature)?;
        let mut found = BTreeSet::new();
        for (band, chunk) in signature.chunks(self.rows).enumerate() {
            if let Some(ids) = self.buckets[band].get(chunk) {
                found.extend(ids.iter().cloned());
            }
        }
        Ok(found)
    }

    /// Removes `id`; returns whether it was present.
    pub fn remove(&mut self, id: &str) -> bool {
        let Some(signature) = self.signatures.remove(id) else {
            return false;
        };
        for (band, chunk) in signature.chunks(self.rows).enumerate() {
            let bucket = &mut self.buckets[band];
            if let Some(ids) = bucket.get_mut(chunk) {
                ids.remove(id);
                if !ids.is_empty() {
                    continue;
                }
            }
            bucket.remove(chunk);
        }
        true
    }

    /// Number of indexed ids.
    #[must_use]
    pub fn len(&self) -> usize {
        self.signatures.len()
    }

    /// Whether the index is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.signatures.is_empty()
    }

    /// Whether `id` is indexed.
    #[must_use]
    pub fn contains(&self, id: &str) -> bool {
        self.signatures.contains_key(id)
    }
}
