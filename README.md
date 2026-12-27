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

- More than 65536 permutations: `input_too_large`. Zero permutations, a seed outside `-2**63 .. 2**64 - 1`, `bands * rows != num_perm`, a wrong signature length or `max_entries` above 10000000: `invalid_argument`.
- More than 10000000 items or tokens in one call: `input_too_large`. Text above 16 MiB and ids above 4096 bytes: `input_too_large`.
- A repeated id: `duplicate_id`. An index with `max_entries` entries: `index_full`.
- `find_duplicates` takes a dict of id to text, or an iterable of `(id, text)` pairs. `minhash` uses 128 permutations in 32 bands of 4 rows and verifies candidates with `threshold`; `simhash` compares fingerprints pairwise (quadratic) with `max_hamming`.

Text that is not ASCII is normalised by the interpreter (`unicodedata.normalize('NFKC', ...)`, `str.casefold`, `str.isalnum`) so results equal the Python library. ASCII text is normalised in Rust. Long loops release the interpreter with `Python::detach`.

## Performance

No speed figure is given: the gain was not measured. A measured table with machine and versions will be added.

## How to verify

```bash
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
cargo run --locked --manifest-path scripts/check/Cargo.toml
```

Tests use no network. `tests/embedded.rs` registers the module in an embedded interpreter and runs the acceptance examples from Python code. Conformance against the original Python library was not run.

## Out of scope

Publishing wheels, asynchronous use and sharing an index between processes.

## License

MIT.
