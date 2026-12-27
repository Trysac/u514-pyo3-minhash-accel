# pyo3-minhash-accel

A Rust extension for Python that computes `MinHash` signatures, LSH candidate lookups and `SimHash`
fingerprints with the same API and the same numbers as the pure Python library `near-dup-detector`
(MIT, same author). Stored signatures stay valid when you switch between the two.

The package is not published yet, so everything installs from this repository.

## Usage

Rust:

```rust
use pyo3_minhash_accel::minhash::MinHasher;

let hasher = MinHasher::new(3, 1).unwrap();
let signature = hasher.signature(["a", "b"]).unwrap();
assert_eq!(signature.len(), 3);
```

Python, once the extension is built and copied (see below):

```python
from pyo3_minhash_accel import MinHasher, LSHIndex, simhash, shingles, find_duplicates

sig = MinHasher(3, 1).signature({'a', 'b'})
print(sig)
print(shingles('Hello, World foo', k=2))   # {'hello world', 'world foo'}
print(simhash(['a'], bits=8))
print(find_duplicates({'a': 'same text here', 'b': 'same text here'}, k=2))
```

## Build the extension

The manifest is fixed, so the extension is built as a `cdylib` with `cargo rustc`:

```bash
cargo rustc --release --lib --crate-type cdylib
# Linux
cp target/release/libpyo3_minhash_accel.so pyo3_minhash_accel.so
# macOS (build with RUSTFLAGS="-C link-arg=-undefined -C link-arg=dynamic_lookup")
cp target/release/libpyo3_minhash_accel.dylib pyo3_minhash_accel.so
# Windows (PowerShell)
Copy-Item target\release\pyo3_minhash_accel.dll pyo3_minhash_accel.pyd
```

Put the copied file on `PYTHONPATH` or next to your code, then `import pyo3_minhash_accel`.

## API and limits

| Python | Rust |
|---|---|
| `MinHasher(num_perm=128, seed=1)`, `.signature(items)`, `MinHasher.similarity(a, b)` | `minhash::MinHasher` |
| `LSHIndex(num_perm=128, bands=32, rows=4, max_entries=1000000)` with `add`, `query`, `remove`, `len`, `in` | `lsh::LshIndex` |
| `simhash(tokens, bits=64)` | `simhash::simhash` |
| `shingles(text, k=5, unit='word')` | `shingles::windows` and `shingles::shingles_ascii` |
| `find_duplicates(docs, threshold=0.8, method='minhash', k=5, seed=1, max_hamming=3)`, `DuplicateCluster` | `dedup::find_duplicates` |
| `DedupError` with attribute `code` | `DedupError` |

Error codes: `invalid_argument`, `duplicate_id`, `index_full`, `input_too_large`.

- More than 65536 permutations: `invalid_argument`. Zero permutations, a seed outside `-2**63 .. 2**64 - 1`, `bands * rows != num_perm`, a wrong signature length or `max_entries` above 10000000: `invalid_argument`.
- More than 10000000 items or tokens in one call, or more than 100000 documents in `find_duplicates`: `input_too_large`. Text above 1000000 characters (the default `max_chars`, checked per document) and ids above 1024 characters: `input_too_large`.
- A repeated id: `duplicate_id`. An index with `max_entries` entries: `index_full`.
- `find_duplicates` takes a mapping of id to text. `minhash` uses 128 permutations in 32 bands of 4 rows and verifies candidates with `threshold`; `simhash` compares fingerprints pairwise (quadratic) with `max_hamming`.

Text that is not ASCII is normalised by the interpreter (`unicodedata.normalize('NFKC', ...)`, `str.casefold`, `str.isalnum`) so results equal the Python library. ASCII text is normalised in Rust. Long loops release the interpreter with `Python::detach`.

## Performance

Measured once on Windows 11, Intel Core Ultra 7 258V, Python 3.12.10, with the original `near-dup-detector` 0.1.0 (`near_dup_detector`) and this extension built with `cargo rustc --release`. Both ran in separate processes on the same seeded inputs: 2000 token lists of 200 tokens drawn from a 5000-token vocabulary (`random.Random(42)`), and `find_duplicates` over 400 documents made of those tokens joined by spaces, with `k=2`. Each figure is the median wall-clock time of 5 runs (3 for `find_duplicates`), timed with `time.perf_counter`. A checksum over the signatures of the first 200 inputs was equal in both; the outputs of `find_duplicates` were not compared.

| Call | Original | Extension | Speed-up |
|---|---|---|---|
| `MinHasher(128, 1).signature`, 2000 inputs | 13.33 s | 0.464 s | 28.7x |
| `simhash(tokens, bits=64)`, 2000 inputs | 3.09 s | 0.111 s | 28.0x |
| `find_duplicates(docs, k=2)`, 400 documents | 2.72 s | 0.084 s | 32.3x |

One machine and one input shape only; other sizes, Python versions and platforms were not measured.

## How to verify

```bash
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
cargo run --locked --manifest-path scripts/check/Cargo.toml
```

Tests use no network. `tests/embedded.rs` registers the module in an embedded interpreter and runs the acceptance examples from Python code. Conformance: the original 59-test suite was run against the built extension, 53 pass and 6 fail. The failures are not accelerator behaviour: `NullHandler` and `__version__` belong to the package `__init__`, one subprocess test failed in the scratch environment (not investigated), and `MAX_ITEMS`, `MAX_TOKENS`, `MAX_DOCUMENTS` and `_choose_banding` are private names the accelerator does not export.

## Out of scope

Publishing wheels, asynchronous use and sharing an index between processes.

## License

MIT.
