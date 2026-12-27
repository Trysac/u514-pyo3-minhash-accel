# pyo3-minhash-accel

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![CI](https://github.com/Trysac/u514-pyo3-minhash-accel/actions/workflows/ci.yml/badge.svg)](https://github.com/Trysac/u514-pyo3-minhash-accel/actions/workflows/ci.yml)

Speeds up MinHash signatures, LSH candidate search and SimHash for near-dup-detector with a Rust extension for Python and the same API

## Problem

Describe in two or three sentences the concrete problem this utility solves, who hits it, and what
they do today without it. Replace this paragraph when the first real feature lands.

## Install

```sh
cargo add trysac-pyo3-minhash-accel --git https://github.com/Trysac/u514-pyo3-minhash-accel
```

Requires Rust 1.88 or newer. No dependencies outside the standard library.

## Usage

```rust
use pyo3_minhash_accel::{Error, normalize};

// normalize trims surrounding whitespace and lower-cases the text.
assert_eq!(normalize("  Hello World ").as_deref(), Ok("hello world"));

// Blank input is rejected explicitly instead of returning an empty string.
assert_eq!(pyo3_minhash_accel::normalize("   "), Err(Error::Blank));
```

## Documentation

- [Architecture](docs/ARCHITECTURE.md) and [decisions](docs/decisions/)
- [Testing](docs/TESTING.md) and [security](docs/SECURITY.md)
- [Project record](docs/PROJECT.md) and [stack](docs/STACK.md)
- [Changelog](CHANGELOG.md) and [contributing guide](CONTRIBUTING.md)

## How to verify

Run `make ci` from the repository root. It runs the same gate as the factory and CI, and it must pass before a pull request.

## License

[MIT](LICENSE) (c) 2026 Miguel Gomez
