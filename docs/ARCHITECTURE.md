# Architecture

`pyo3-minhash-accel` is a Rust library with a thin Python binding.

| Module | Role |
|---|---|
| `error` | `DedupError`, one enum with stable `code()` values; messages are clipped. |
| `minhash` | BLAKE2b item hash, coefficients from `{seed}:{i}`, `mod_p` and `MinHasher`. |
| `simhash` | Majority-vote fingerprint over the low `bits` bits of the item hash. |
| `shingles` | ASCII tokenizer, injectable tokenizer for already normalised text, windows. |
| `lsh` | Banded index with a `max_entries` cap. |
| `dedup` | Union-find clustering over LSH candidates (MinHash) or pairwise SimHash. |
| `python` | pyo3 bindings: type and error conversion only; `DedupError` gets a `code` attribute. |

All core functions are pure and free of Python types. Arithmetic uses `u128` products reduced modulo
`2**61 - 1`; `mod_p` folds the Mersenne prime and is tested against the `%` operator.

Non-ASCII normalisation is delegated to the interpreter (`unicodedata`, `str.casefold`, `str.isalnum`)
through `shingles::tokenize_with`, so the core never reimplements Unicode tables.

The extension is built with `cargo rustc --release --lib --crate-type cdylib` because the manifest is fixed.
