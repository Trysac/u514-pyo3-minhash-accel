//! `MinHash` signatures over the Mersenne prime `2**61 - 1`.

use blake2::digest::consts::{U8, U16};
use blake2::{Blake2b, Digest};

use crate::DedupError;

/// The modulus `2**61 - 1`.
pub const P: u64 = (1 << 61) - 1;
/// Maximum number of permutations.
pub const MAX_PERM: usize = 65_536;
/// Maximum number of items accepted by one call.
pub const MAX_ITEMS: usize = 10_000_000;

const MIN_SEED: i128 = -(1_i128 << 63);
const MAX_SEED: i128 = (1_i128 << 64) - 1;

pub(crate) trait Width {
    fn run(data: &[u8]) -> Vec<u8>;
}

impl Width for [u8; 8] {
    fn run(data: &[u8]) -> Vec<u8> {
        Blake2b::<U8>::digest(data).as_slice().to_vec()
    }
}

impl Width for [u8; 16] {
    fn run(data: &[u8]) -> Vec<u8> {
        Blake2b::<U16>::digest(data).as_slice().to_vec()
    }
}

pub(crate) fn blake2b<const N: usize>(data: &[u8]) -> Result<[u8; N], DedupError>
where
    [u8; N]: Width,
{
    let v = <[u8; N] as Width>::run(data);
    <[u8; N]>::try_from(v).map_err(|_| DedupError::invalid("digest buffer mismatch"))
}

/// Little-endian 64-bit `BLAKE2b` digest (8 bytes) of the UTF-8 item.
///
/// # Errors
///
/// Returns an error only if the hash backend rejects the digest size.
pub fn item_hash(item: &str) -> Result<u64, DedupError> {
    Ok(u64::from_le_bytes(blake2b::<8>(item.as_bytes())?))
}

/// Reduces any `u128` modulo `2**61 - 1` with folds instead of a division.
#[must_use]
pub fn mod_p(x: u128) -> u64 {
    let p = u128::from(P);
    let mut r = (x & p) + (x >> 61);
    r = (r & p) + (r >> 61);
    if r >= p {
        r -= p;
    }
    u64::try_from(r).unwrap_or(0)
}

/// A family of permutations `(a * h(x) + b) % p` derived from a seed.
#[derive(Debug, Clone)]
pub struct MinHasher {
    seed: i128,
    coeffs: Vec<(u64, u64)>,
}

impl MinHasher {
    /// Builds `num_perm` permutations from `seed` (`-2**63 ..= 2**64 - 1`).
    ///
    /// # Errors
    ///
    /// `invalid_argument` for zero permutations or a seed out of range;
    /// `input_too_large` for more than 65536 permutations.
    pub fn new(num_perm: usize, seed: i128) -> Result<Self, DedupError> {
        if num_perm == 0 {
            return Err(DedupError::invalid("num_perm must be at least 1"));
        }
        if num_perm > MAX_PERM {
            return Err(DedupError::too_large("num_perm exceeds 65536"));
        }
        if !(MIN_SEED..=MAX_SEED).contains(&seed) {
            return Err(DedupError::invalid("seed must be in -2**63 ..= 2**64 - 1"));
        }
        let mut coeffs = Vec::with_capacity(num_perm);
        for i in 0..num_perm {
            let digest = blake2b::<16>(format!("{seed}:{i}").as_bytes())?;
            let mut low = [0_u8; 8];
            let mut high = [0_u8; 8];
            low.copy_from_slice(&digest[..8]);
            high.copy_from_slice(&digest[8..]);
            coeffs.push((
                u64::from_le_bytes(low) % (P - 1) + 1,
                u64::from_le_bytes(high) % P,
            ));
        }
        Ok(Self { seed, coeffs })
    }

    /// Number of permutations (signature length).
    #[must_use]
    pub fn num_perm(&self) -> usize {
        self.coeffs.len()
    }

    /// The seed the coefficients came from.
    #[must_use]
    pub fn seed(&self) -> i128 {
        self.seed
    }

    /// Signature of a set of items: component `i` is the minimum over the items.
    /// An empty input gives `2**61 - 1` in every component.
    ///
    /// # Errors
    ///
    /// `input_too_large` for more than 10 million items.
    pub fn signature<I, S>(&self, items: I) -> Result<Vec<u64>, DedupError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut mins = vec![P; self.coeffs.len()];
        let mut count = 0_usize;
        for item in items {
            count += 1;
            if count > MAX_ITEMS {
                return Err(DedupError::too_large("more than 10000000 items"));
            }
            let h = u128::from(item_hash(item.as_ref())?);
            for (slot, (a, b)) in mins.iter_mut().zip(&self.coeffs) {
                let v = mod_p(u128::from(*a) * h + u128::from(*b));
                if v < *slot {
                    *slot = v;
                }
            }
        }
        Ok(mins)
    }

    /// Fraction of equal components of two signatures.
    ///
    /// # Errors
    ///
    /// `invalid_argument` when a signature is empty or the lengths differ.
    pub fn similarity(first: &[u64], second: &[u64]) -> Result<f64, DedupError> {
        if first.is_empty() || first.len() != second.len() {
            return Err(DedupError::invalid(
                "signatures must be non-empty and of equal length",
            ));
        }
        let equal = first.iter().zip(second).filter(|(x, y)| x == y).count();
        let equal = f64::from(u32::try_from(equal).unwrap_or(u32::MAX));
        let total = f64::from(u32::try_from(first.len()).unwrap_or(u32::MAX));
        Ok(equal / total)
    }
}
