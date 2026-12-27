//! `SimHash` fingerprints.

use crate::DedupError;
use crate::minhash::{MAX_ITEMS, item_hash};

/// Fingerprint of a token list: bit `i` is set when more than half of the tokens have bit `i`
/// in their 64-bit `BLAKE2b` hash. Only the lowest `bits` bits are computed.
///
/// # Errors
///
/// `invalid_argument` unless `1 <= bits <= 64`; `input_too_large` for more than 10 million tokens.
pub fn simhash<I, S>(tokens: I, bits: u32) -> Result<u64, DedupError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    if bits == 0 || bits > 64 {
        return Err(DedupError::invalid("bits must be between 1 and 64"));
    }
    let width = usize::try_from(bits).unwrap_or(64);
    let mut counts = [0_u64; 64];
    let mut total = 0_u64;
    for token in tokens {
        total += 1;
        if total > u64::try_from(MAX_ITEMS).unwrap_or(u64::MAX) {
            return Err(DedupError::too_large("more than 10000000 tokens"));
        }
        let h = item_hash(token.as_ref())?;
        for (i, slot) in counts.iter_mut().enumerate().take(width) {
            *slot += (h >> i) & 1;
        }
    }
    let mut out = 0_u64;
    for (i, count) in counts.iter().enumerate().take(width) {
        if count * 2 > total {
            out |= 1 << i;
        }
    }
    Ok(out)
}

/// Number of differing bits between two fingerprints.
#[must_use]
pub fn hamming(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}
