//! Near-duplicate clustering on top of `MinHash`/LSH or `SimHash`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::DedupError;
use crate::lsh::LshIndex;
use crate::minhash::{MAX_ITEMS, MinHasher};
use crate::simhash::{hamming, simhash};

const NUM_PERM: usize = 128;
const SIMHASH_BITS: u32 = 64;

/// How documents are compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// 128-permutation `MinHash`, banded LSH candidates verified with the threshold.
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
#[derive(Debug, Clone, PartialEq)]
pub struct DuplicateCluster {
    /// Sorted ids of the members.
    pub ids: Vec<String>,
    /// The smallest id of the cluster.
    pub representative: String,
    /// The smallest verified edge similarity inside the cluster.
    pub min_similarity: f64,
}

struct DisjointSets {
    parent: Vec<usize>,
    weakest: Vec<f64>,
}

impl DisjointSets {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
            weakest: vec![f64::INFINITY; n],
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    /// Links two documents verified with `similarity`, tracking the weakest edge per cluster.
    fn link(&mut self, a: usize, b: usize, similarity: f64) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra == rb {
            self.weakest[ra] = self.weakest[ra].min(similarity);
            return;
        }
        self.parent[rb] = ra;
        self.weakest[ra] = self.weakest[ra].min(self.weakest[rb]).min(similarity);
    }
}

type Docs = [(String, BTreeSet<String>)];

/// Number of `(bands, rows)` whose LSH threshold is the largest one not above `threshold`.
///
/// # Panics
///
/// Panics if `num_perm` does not fit in `u32` (the caller bounds it to 65536).
#[must_use]
pub fn choose_banding(num_perm: usize, threshold: f64) -> (usize, usize) {
    let mut best: Option<(f64, usize, usize)> = None;
    for rows in 1..=num_perm {
        if !num_perm.is_multiple_of(rows) {
            continue;
        }
        let bands = num_perm / rows;
        // num_perm is at most 65536, so both counts fit in u32 and convert to f64 exactly.
        let bands_f = f64::from(u32::try_from(bands).expect("num_perm fits in u32"));
        let rows_f = f64::from(u32::try_from(rows).expect("num_perm fits in u32"));
        let estimate = (1.0 / bands_f).powf(1.0 / rows_f);
        if estimate <= threshold && best.is_none_or(|(b, _, _)| estimate > b) {
            best = Some((estimate, bands, rows));
        }
    }
    best.map_or((num_perm, 1), |(_, bands, rows)| (bands, rows))
}

fn link_minhash(
    docs: &Docs,
    threshold: f64,
    seed: i128,
    sets: &mut DisjointSets,
) -> Result<(), DedupError> {
    let hasher = MinHasher::new(NUM_PERM, seed)?;
    let (bands, rows) = choose_banding(NUM_PERM, threshold);
    let mut index = LshIndex::new(NUM_PERM, bands, rows, docs.len().max(1))?;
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
            let similarity = MinHasher::similarity(&signature, &signatures[j])?;
            if similarity >= threshold {
                sets.link(i, j, similarity);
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
            prints.push((i, simhash(shingle_set, SIMHASH_BITS)?));
        }
    }
    for (x, (i, hi)) in prints.iter().enumerate() {
        for (j, hj) in &prints[x + 1..] {
            let distance = hamming(*hi, *hj);
            if distance <= max_hamming {
                sets.link(*i, *j, 1.0 - f64::from(distance) / f64::from(SIMHASH_BITS));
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
/// `invalid_argument` for a threshold outside `(0, 1]`, `max_hamming` above 63 or repeated ids
/// (`duplicate_id`); `input_too_large` for more than 10 million documents.
pub fn find_duplicates(
    docs: &Docs,
    method: Method,
    threshold: f64,
    seed: i128,
    max_hamming: u32,
) -> Result<Vec<DuplicateCluster>, DedupError> {
    if !(threshold > 0.0 && threshold <= 1.0) {
        return Err(DedupError::invalid("threshold must be in (0, 1]"));
    }
    if max_hamming >= SIMHASH_BITS {
        return Err(DedupError::invalid("max_hamming must be between 0 and 63"));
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
    let mut clusters: Vec<DuplicateCluster> = Vec::new();
    for (root, mut ids) in groups {
        if ids.len() < 2 {
            continue;
        }
        ids.sort();
        let min_similarity = sets.weakest[root];
        clusters.push(DuplicateCluster {
            representative: ids[0].clone(),
            ids,
            min_similarity,
        });
    }
    clusters.sort_by(|a, b| a.ids.cmp(&b.ids));
    Ok(clusters)
}
