//! Near-duplicate clustering on top of `MinHash`/LSH or `SimHash`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::DedupError;
use crate::lsh::LshIndex;
use crate::minhash::{MAX_ITEMS, MinHasher};
use crate::simhash::{hamming, simhash};

const NUM_PERM: usize = 128;
const BANDS: usize = 32;
const ROWS: usize = 4;

/// How documents are compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// 128-permutation `MinHash`, 32 bands of 4 rows, verified with the threshold.
    MinHash,
    /// 64-bit `SimHash` compared pairwise (quadratic) with a Hamming distance.
    SimHash,
}

impl Method {
    /// Parses `minhash` or `simhash`.
    ///
    /// # Errors
    ///
    /// `invalid_argument` for any other text.
    pub fn parse(text: &str) -> Result<Self, DedupError> {
        match text {
            "minhash" => Ok(Self::MinHash),
            "simhash" => Ok(Self::SimHash),
            _ => Err(DedupError::invalid(&format!(
                "method must be 'minhash' or 'simhash', got '{text}'"
            ))),
        }
    }
}

/// A group of at least two documents that are near duplicates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateCluster {
    /// Sorted ids of the members.
    pub ids: Vec<String>,
}

struct DisjointSets {
    parent: Vec<usize>,
}

impl DisjointSets {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            self.parent[rb] = ra;
        }
    }
}

type Docs = [(String, BTreeSet<String>)];

fn link_minhash(
    docs: &Docs,
    threshold: f64,
    seed: i128,
    sets: &mut DisjointSets,
) -> Result<(), DedupError> {
    let hasher = MinHasher::new(NUM_PERM, seed)?;
    let mut index = LshIndex::new(NUM_PERM, BANDS, ROWS, docs.len().max(1))?;
    let mut position: HashMap<&str, usize> = HashMap::new();
    let mut signatures: Vec<Vec<u64>> = Vec::with_capacity(docs.len());
    for (i, (id, shingle_set)) in docs.iter().enumerate() {
        if shingle_set.is_empty() {
            signatures.push(Vec::new());
            continue;
        }
        let signature = hasher.signature(shingle_set)?;
        for candidate in index.query(&signature)? {
            let j = position[candidate.as_str()];
            if MinHasher::similarity(&signature, &signatures[j])? >= threshold {
                sets.union(i, j);
            }
        }
        index.add(id, signature.clone())?;
        position.insert(id.as_str(), i);
        signatures.push(signature);
    }
    Ok(())
}

fn link_simhash(docs: &Docs, max_hamming: u32, sets: &mut DisjointSets) -> Result<(), DedupError> {
    let mut prints: Vec<(usize, u64)> = Vec::new();
    for (i, (_, shingle_set)) in docs.iter().enumerate() {
        if !shingle_set.is_empty() {
            prints.push((i, simhash(shingle_set, 64)?));
        }
    }
    for (x, (i, hi)) in prints.iter().enumerate() {
        for (j, hj) in &prints[x + 1..] {
            if hamming(*hi, *hj) <= max_hamming {
                sets.union(*i, *j);
            }
        }
    }
    Ok(())
}

/// Clusters documents (`id`, shingle set). Clusters are sorted by their ids, hold at least two
/// members and never include documents with an empty shingle set.
///
/// # Errors
///
/// `invalid_argument` for a threshold outside `0..=1`, `max_hamming` above 64 or repeated ids
/// (`duplicate_id`); `input_too_large` for more than 10 million documents.
pub fn find_duplicates(
    docs: &Docs,
    method: Method,
    threshold: f64,
    seed: i128,
    max_hamming: u32,
) -> Result<Vec<DuplicateCluster>, DedupError> {
    if !(0.0..=1.0).contains(&threshold) {
        return Err(DedupError::invalid("threshold must be between 0 and 1"));
    }
    if max_hamming > 64 {
        return Err(DedupError::invalid("max_hamming must be at most 64"));
    }
    if docs.len() > MAX_ITEMS {
        return Err(DedupError::too_large("more than 10000000 documents"));
    }
    let mut used = HashSet::new();
    for (id, _) in docs {
        if !used.insert(id.as_str()) {
            return Err(DedupError::duplicate(id));
        }
    }
    let mut sets = DisjointSets::new(docs.len());
    match method {
        Method::MinHash => link_minhash(docs, threshold, seed, &mut sets)?,
        Method::SimHash => link_simhash(docs, max_hamming, &mut sets)?,
    }
    let mut groups: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for (i, (id, _)) in docs.iter().enumerate() {
        groups.entry(sets.find(i)).or_default().push(id.clone());
    }
    let mut clusters: Vec<DuplicateCluster> = groups
        .into_values()
        .filter(|group| group.len() > 1)
        .map(|mut ids| {
            ids.sort();
            DuplicateCluster { ids }
        })
        .collect();
    clusters.sort_by(|a, b| a.ids.cmp(&b.ids));
    Ok(clusters)
}
