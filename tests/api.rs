//! Tests of the public API, from outside the crate.

use std::collections::BTreeSet;

use blake2::digest::consts::{U8, U16};
use blake2::{Blake2b, Digest};

use proptest::prelude::*;

// Its own import group: the crate name varies per repository.
use pyo3_minhash_accel::dedup::{Method, find_duplicates};
use pyo3_minhash_accel::lsh::LshIndex;
use pyo3_minhash_accel::minhash::{MinHasher, P, mod_p};
use pyo3_minhash_accel::shingles::{Unit, shingles_ascii, windows};
use pyo3_minhash_accel::simhash::{hamming, simhash};

fn blake16(data: &[u8]) -> [u8; 16] {
    Blake2b::<U16>::digest(data).as_slice().try_into().unwrap()
}

fn blake8(data: &[u8]) -> [u8; 8] {
    Blake2b::<U8>::digest(data).as_slice().try_into().unwrap()
}

fn simple_signature(num_perm: usize, seed: i64, items: &[String]) -> Vec<u64> {
    let prime = u128::from(P);
    let mut out = Vec::new();
    for idx in 0..num_perm {
        let dig = blake16(format!("{seed}:{idx}").as_bytes());
        let mul = u128::from(u64::from_le_bytes(dig[..8].try_into().unwrap())) % (prime - 1) + 1;
        let add = u128::from(u64::from_le_bytes(dig[8..].try_into().unwrap())) % prime;
        let mut best = prime;
        for item in items {
            let hash = u128::from(u64::from_le_bytes(blake8(item.as_bytes())));
            best = best.min((mul * hash + add) % prime);
        }
        out.push(u64::try_from(best).unwrap());
    }
    out
}

fn set(text: &str) -> BTreeSet<String> {
    shingles_ascii(text, 3, Unit::Word).unwrap()
}

#[test]
fn specification_literals_hold() {
    // Component: (a_i * h(x) + b_i) % p with p = 2**61 - 1, coefficients from "{seed}:{i}":
    // a = first 8 bytes % (p - 1) + 1 and b = last 8 bytes % p; seeds -2**63 to 2**64 - 1.
    assert_eq!(P, (1_u64 << 61) - 1);
    let want: u64 = "2684713040007557120".parse().unwrap();
    assert_eq!(simhash(["a", "b"], 64).unwrap(), want);
    // bands * rows must equal num_perm; limits 65536 permutations and 10000000 items.
    assert_eq!(
        LshIndex::new(4, 3, 2, 1).unwrap_err().code(),
        "invalid_argument"
    );
    assert_eq!(
        MinHasher::new(65536, 1).map(|h| h.num_perm()).unwrap(),
        65536
    );
    assert_eq!(
        LshIndex::new(4, 2, 2, "10000000".parse().unwrap())
            .map(|i| i.len())
            .unwrap(),
        0
    );
    // find_duplicates with method='simhash' is covered in the embedded test.
}

#[test]
fn signature_matches_the_original() {
    let hasher = MinHasher::new(3, 1).unwrap();
    assert_eq!(
        hasher.signature(["a", "b"]).unwrap(),
        vec![
            195_814_214_256_583_273,
            176_035_017_007_785_131,
            553_596_664_185_966_134
        ]
    );
    assert_eq!(hasher.num_perm(), 3);
    assert_eq!(hasher.seed(), 1);
}

#[test]
fn signature_of_one_item_and_of_nothing() {
    assert_eq!(
        MinHasher::new(4, 1).unwrap().signature(["x"]).unwrap(),
        vec![
            1_018_921_862_751_254_283,
            748_565_502_936_801_385,
            73_014_925_886_879_643,
            725_193_287_154_893_926
        ]
    );
    let none: [&str; 0] = [];
    assert_eq!(
        MinHasher::new(2, 7).unwrap().signature(none).unwrap(),
        vec![2_305_843_009_213_693_951, 2_305_843_009_213_693_951]
    );
}

#[test]
fn seed_and_permutation_limits() {
    assert!(MinHasher::new(1, -(1_i128 << 63)).is_ok());
    assert!(MinHasher::new(1, (1_i128 << 64) - 1).is_ok());
    assert_eq!(
        MinHasher::new(1, 1_i128 << 64).unwrap_err().code(),
        "invalid_argument"
    );
    assert_eq!(MinHasher::new(0, 1).unwrap_err().code(), "invalid_argument");
    assert_eq!(
        MinHasher::new(65_537, 1).unwrap_err().code(),
        "invalid_argument"
    );
}

#[test]
fn similarity_counts_equal_components() {
    let sim = MinHasher::similarity(&[1, 2, 3, 4], &[1, 2, 0, 4]).unwrap();
    assert!((sim - 0.75).abs() < f64::EPSILON);
    for (a, b) in [(vec![], vec![]), (vec![1], vec![1, 2])] {
        let err = MinHasher::similarity(&a, &b).unwrap_err();
        assert_eq!(err.code(), "invalid_argument");
    }
}

#[test]
fn simhash_values() {
    assert_eq!(simhash(["a"], 64).unwrap(), 3_405_396_810_240_292_928);
    assert_eq!(simhash(["a", "b"], 64).unwrap(), 2_684_713_040_007_557_120);
    let none: [&str; 0] = [];
    assert_eq!(simhash(none, 64).unwrap(), 0);
    assert_eq!(simhash(["a"], 8).unwrap(), 64);
    assert_eq!(simhash(["a"], 0).unwrap_err().code(), "invalid_argument");
    assert_eq!(simhash(["a"], 65).unwrap_err().code(), "invalid_argument");
    assert_eq!(hamming(0b1010, 0b0110), 2);
}

#[test]
fn lsh_index_lifecycle() {
    let mut index = LshIndex::new(4, 2, 2, 10).unwrap();
    assert!(index.is_empty());
    index.add("d1", vec![1, 2, 3, 4]).unwrap();
    let found = index.query(&[1, 2, 3, 4]).unwrap();
    assert_eq!(found, BTreeSet::from(["d1".to_string()]));
    assert_eq!(index.len(), 1);
    assert!(index.contains("d1"));
    assert!(index.remove("d1"));
    assert!(!index.remove("d1"));
    assert!(index.query(&[1, 2, 3, 4]).unwrap().is_empty());
    assert!(!index.contains("d1"));
}

#[test]
fn lsh_keeps_other_ids_in_a_shared_bucket() {
    let mut index = LshIndex::new(4, 2, 2, 10).unwrap();
    index.add("a", vec![1, 2, 3, 4]).unwrap();
    index.add("b", vec![1, 2, 9, 9]).unwrap();
    assert!(index.remove("a"));
    assert_eq!(
        index.query(&[1, 2, 0, 0]).unwrap(),
        BTreeSet::from(["b".to_string()])
    );
}

#[test]
fn lsh_errors() {
    let mut index = LshIndex::new(4, 2, 2, 1).unwrap();
    index.add("a", vec![1, 2, 3, 4]).unwrap();
    assert_eq!(
        index.add("a", vec![1, 2, 3, 4]).unwrap_err().code(),
        "duplicate_id"
    );
    assert_eq!(
        index.add("b", vec![1, 2, 3, 4]).unwrap_err().code(),
        "index_full"
    );
    assert_eq!(
        index.add("c", vec![1]).unwrap_err().code(),
        "invalid_argument"
    );
    assert_eq!(index.query(&[1]).unwrap_err().code(), "invalid_argument");
    let long = "x".repeat(5000);
    assert_eq!(
        index.add(&long, vec![1, 2, 3, 4]).unwrap_err().code(),
        "input_too_large"
    );
    for (num_perm, bands, rows, max) in [
        (4, 3, 2, 1),
        (0, 1, 1, 1),
        (4, 2, 2, 0),
        (4, 2, 2, 10_000_001),
    ] {
        let err = LshIndex::new(num_perm, bands, rows, max).unwrap_err();
        assert_eq!(err.code(), "invalid_argument");
    }
    let err = LshIndex::new(65_538, 1, 65_538, 1).unwrap_err();
    assert_eq!(err.code(), "input_too_large");
}

#[test]
fn error_messages_are_short_and_stable() {
    let mut index = LshIndex::new(2, 1, 2, 5).unwrap();
    let id = "y".repeat(1000);
    index.add(&id, vec![1, 2]).unwrap();
    let err = index.add(&id, vec![1, 2]).unwrap_err();
    assert!(err.to_string().len() <= 200);
    let full = LshIndex::new(2, 1, 2, 1).unwrap();
    assert_eq!(full.len(), 0);
    let err = Unit::parse(&"z".repeat(500)).unwrap_err();
    assert!(err.to_string().len() <= 200);
    assert!(
        pyo3_minhash_accel::DedupError::IndexFull(3)
            .to_string()
            .contains('3')
    );
}

#[test]
fn shingles_cases() {
    let words = shingles_ascii("Hello, World foo", 2, Unit::Word).unwrap();
    let want: BTreeSet<String> = ["hello world", "world foo"].map(String::from).into();
    assert_eq!(words, want);
    let chars = shingles_ascii("Ab", 1, Unit::Char).unwrap();
    assert_eq!(chars, BTreeSet::from(["a".to_string(), "b".to_string()]));
    let short = shingles_ascii("one", 5, Unit::Word).unwrap();
    assert_eq!(short, BTreeSet::from(["one".to_string()]));
    assert!(shingles_ascii("", 2, Unit::Word).unwrap().is_empty());
    assert_eq!(
        shingles_ascii("a", 0, Unit::Word).unwrap_err().code(),
        "invalid_argument"
    );
    assert_eq!(
        windows(&[], 10_001, " ").unwrap_err().code(),
        "invalid_argument"
    );
    assert_eq!(Unit::parse("word").unwrap(), Unit::Word);
    assert_eq!(Unit::parse("nope").unwrap_err().code(), "invalid_argument");
}

#[test]
fn long_texts_are_rejected() {
    let text = "a ".repeat(9 * 1024 * 1024);
    let err = shingles_ascii(&text, 2, Unit::Word).unwrap_err();
    assert_eq!(err.code(), "input_too_large");
}

#[test]
fn clusters_are_ordered_and_skip_singletons() {
    let text = "the quick brown fox jumps over the lazy dog";
    let docs = vec![
        ("b".to_string(), set(text)),
        ("a".to_string(), set(text)),
        (
            "c".to_string(),
            set("completely different words are here today"),
        ),
        ("e".to_string(), BTreeSet::new()),
    ];
    for method in [Method::MinHash, Method::SimHash] {
        let clusters = find_duplicates(&docs, method, 0.8, 1, 3).unwrap();
        assert_eq!(clusters.len(), 1);
        assert_eq!(clusters[0].ids, vec!["a", "b"]);
    }
    assert_eq!(Method::parse("minhash").unwrap(), Method::MinHash);
    assert_eq!(Method::parse("simhash").unwrap(), Method::SimHash);
    assert_eq!(Method::parse("x").unwrap_err().code(), "invalid_argument");
}

#[test]
fn find_duplicates_validates_input() {
    let docs = vec![
        ("a".to_string(), set("one two three four")),
        ("a".to_string(), set("one two three four")),
    ];
    let err = find_duplicates(&docs, Method::MinHash, 0.8, 1, 3).unwrap_err();
    assert_eq!(err.code(), "duplicate_id");
    let err = find_duplicates(&docs, Method::MinHash, 1.5, 1, 3).unwrap_err();
    assert_eq!(err.code(), "invalid_argument");
    let err = find_duplicates(&docs, Method::MinHash, f64::NAN, 1, 3).unwrap_err();
    assert_eq!(err.code(), "invalid_argument");
    let err = find_duplicates(&docs, Method::SimHash, 0.8, 1, 65).unwrap_err();
    assert_eq!(err.code(), "invalid_argument");
}

proptest! {
    #[test]
    fn modular_reduction_matches_the_operator(x in any::<u128>()) {
        prop_assert_eq!(u128::from(mod_p(x)), x % u128::from(P));
    }

    #[test]
    fn signature_matches_the_simple_version(
        items in proptest::collection::vec("\\PC{0,8}", 0..6),
        num_perm in 1_usize..8,
        seed in any::<i64>(),
    ) {
        let hasher = MinHasher::new(num_perm, i128::from(seed)).unwrap();
        let fast = hasher.signature(&items).unwrap();
        prop_assert_eq!(fast, simple_signature(num_perm, seed, &items));
    }

    #[test]
    fn simhash_stays_within_the_requested_bits(
        tokens in proptest::collection::vec("\\PC{0,6}", 0..5),
        bits in 1_u32..=64,
    ) {
        let value = simhash(&tokens, bits).unwrap();
        if bits < 64 {
            prop_assert!(value < (1_u64 << bits));
        }
    }
}
