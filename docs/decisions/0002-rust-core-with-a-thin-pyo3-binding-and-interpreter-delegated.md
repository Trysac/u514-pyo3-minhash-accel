# Rust core with a thin pyo3 binding and interpreter-delegated Unicode normalisation

Status: accepted (generated, pending human review)

## Context

MinHash signatures in pure Python are slow, and any replacement must reproduce the stored signatures and the text normalisation of the original library exactly.

## Decision

Keep all logic in pure Rust modules (minhash, simhash, shingles, lsh, dedup) with one typed error, and add a python module that only converts types and errors. Use u128 arithmetic with Mersenne folding and BLAKE2b exactly as specified. For non-ASCII text call the interpreter's unicodedata NFKC, str.casefold and str.isalnum, and keep a Rust fast path for pure ASCII. Release the interpreter around long loops.

## Consequences

Results equal the Python library, and the core is testable without an interpreter. Non-ASCII text pays for interpreter calls. The extension is built with cargo rustc as a cdylib and copied by hand until wheels are published.
