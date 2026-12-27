//! Python bindings: this module only converts types and errors; the logic lives in the core modules.

use std::collections::{BTreeSet, HashMap};

use pyo3::create_exception;
use pyo3::exceptions::PyException;
use pyo3::prelude::*;
use pyo3::types::{PyString, PyTuple};

use crate::DedupError as CoreError;
use crate::dedup::{self, Method};
use crate::lsh::LshIndex;
use crate::minhash::{MAX_ITEMS, MinHasher};
use crate::shingles::{self, Unit};
use crate::simhash::simhash;

create_exception!(
    pyo3_minhash_accel,
    DedupError,
    PyException,
    "Error raised by the library; the `code` attribute is machine readable."
);

fn to_py(err: &CoreError) -> PyErr {
    Python::attach(|py| {
        let exc = PyErr::new::<DedupError, _>(err.to_string());
        // The stable code travels as an attribute of the exception instance.
        let _ = exc.value(py).setattr("code", err.code());
        exc
    })
}

fn py_err<T>(result: Result<T, CoreError>) -> PyResult<T> {
    result.map_err(|e| to_py(&e))
}

fn strings_from(items: &Bound<'_, PyAny>) -> PyResult<Vec<String>> {
    if items.is_instance_of::<PyString>() {
        return py_err(Err(CoreError::invalid(
            "expected an iterable of str, not a single str",
        )));
    }
    let mut out = Vec::new();
    for item in items.try_iter()? {
        if out.len() >= MAX_ITEMS {
            return py_err(Err(CoreError::too_large("more than 10000000 items")));
        }
        out.push(item?.extract::<String>()?);
    }
    Ok(out)
}

fn shingle_set(py: Python<'_>, text: &str, k: usize, unit: Unit) -> PyResult<BTreeSet<String>> {
    py_err(shingles::check_text(text))?;
    if text.is_ascii() {
        return py_err(shingles::shingles_ascii(text, k, unit));
    }
    // Non-ASCII text uses the interpreter so the result equals the pure Python library.
    let folded: String = py
        .import("unicodedata")?
        .call_method1("normalize", ("NFKC", text))?
        .call_method0("casefold")?
        .extract()?;
    let mut cache: HashMap<char, bool> = HashMap::new();
    let tokens = shingles::tokenize_with(&folded, |c| -> PyResult<bool> {
        if let Some(known) = cache.get(&c) {
            return Ok(*known);
        }
        let flag: bool = PyString::new(py, &c.to_string())
            .call_method0("isalnum")?
            .extract()?;
        cache.insert(c, flag);
        Ok(flag)
    })?;
    py_err(shingles::shingles_from_tokens(&tokens, k, unit))
}

/// Python `MinHasher`.
#[pyclass(name = "MinHasher", frozen)]
pub struct PyMinHasher {
    inner: MinHasher,
}

#[pymethods]
impl PyMinHasher {
    #[new]
    #[pyo3(signature = (num_perm=128, seed=1))]
    fn new(num_perm: usize, seed: i128) -> PyResult<Self> {
        Ok(Self {
            inner: py_err(MinHasher::new(num_perm, seed))?,
        })
    }

    #[getter]
    fn num_perm(&self) -> usize {
        self.inner.num_perm()
    }

    #[getter]
    fn seed(&self) -> i128 {
        self.inner.seed()
    }

    fn signature<'py>(
        &self,
        py: Python<'py>,
        items: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        let items = strings_from(items)?;
        let signature = py.detach(|| self.inner.signature(&items));
        PyTuple::new(py, py_err(signature)?)
    }

    #[staticmethod]
    fn similarity(first: &Bound<'_, PyAny>, second: &Bound<'_, PyAny>) -> PyResult<f64> {
        let first: Vec<u64> = first.extract()?;
        let second: Vec<u64> = second.extract()?;
        py_err(MinHasher::similarity(&first, &second))
    }
}

/// Python `LSHIndex`.
#[pyclass(name = "LSHIndex")]
pub struct PyLshIndex {
    inner: LshIndex,
}

#[pymethods]
impl PyLshIndex {
    #[new]
    #[pyo3(signature = (num_perm=128, bands=32, rows=4, max_entries=1_000_000))]
    fn new(num_perm: usize, bands: usize, rows: usize, max_entries: usize) -> PyResult<Self> {
        Ok(Self {
            inner: py_err(LshIndex::new(num_perm, bands, rows, max_entries))?,
        })
    }

    fn add(&mut self, id: &str, signature: Vec<u64>) -> PyResult<()> {
        py_err(self.inner.add(id, signature))
    }

    fn query(&self, signature: &Bound<'_, PyAny>) -> PyResult<BTreeSet<String>> {
        let signature: Vec<u64> = signature.extract()?;
        py_err(self.inner.query(&signature))
    }

    fn remove(&mut self, id: &str) -> bool {
        self.inner.remove(id)
    }

    fn __len__(&self) -> usize {
        self.inner.len()
    }

    fn __contains__(&self, id: &str) -> bool {
        self.inner.contains(id)
    }
}

/// Python `DuplicateCluster`.
#[pyclass(name = "DuplicateCluster", frozen, eq, get_all)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PyDuplicateCluster {
    ids: Vec<String>,
}

#[pymethods]
impl PyDuplicateCluster {
    fn __repr__(&self) -> String {
        format!("DuplicateCluster(ids={:?})", self.ids)
    }
}

/// Python `simhash`.
///
/// # Errors
///
/// Raises `DedupError` for invalid arguments.
#[pyfunction]
#[pyo3(name = "simhash", signature = (tokens, bits=64))]
pub fn simhash_py(py: Python<'_>, tokens: &Bound<'_, PyAny>, bits: u32) -> PyResult<u64> {
    let tokens = strings_from(tokens)?;
    py_err(py.detach(|| simhash(&tokens, bits)))
}

/// Python `shingles`.
///
/// # Errors
///
/// Raises `DedupError` for invalid arguments.
#[pyfunction]
#[pyo3(name = "shingles", signature = (text, k=5, unit="word"))]
pub fn shingles_py(py: Python<'_>, text: &str, k: usize, unit: &str) -> PyResult<BTreeSet<String>> {
    let unit = py_err(Unit::parse(unit))?;
    shingle_set(py, text, k, unit)
}

/// Python `find_duplicates`.
///
/// # Errors
///
/// Raises `DedupError` for invalid arguments.
#[pyfunction]
#[pyo3(
    name = "find_duplicates",
    signature = (docs, threshold=0.8, method="minhash", k=5, seed=1, max_hamming=3)
)]
pub fn find_duplicates_py(
    py: Python<'_>,
    docs: &Bound<'_, PyAny>,
    threshold: f64,
    method: &str,
    k: usize,
    seed: i128,
    max_hamming: u32,
) -> PyResult<Vec<PyDuplicateCluster>> {
    let method = py_err(Method::parse(method))?;
    let pairs = if docs.hasattr("items")? {
        docs.call_method0("items")?
    } else {
        docs.clone()
    };
    let mut prepared: Vec<(String, BTreeSet<String>)> = Vec::new();
    for pair in pairs.try_iter()? {
        if prepared.len() >= MAX_ITEMS {
            return py_err(Err(CoreError::too_large("more than 10000000 documents")));
        }
        let (id, text): (String, String) = pair?.extract()?;
        prepared.push((id, shingle_set(py, &text, k, Unit::Word)?));
    }
    let clusters =
        py.detach(|| dedup::find_duplicates(&prepared, method, threshold, seed, max_hamming));
    Ok(py_err(clusters)?
        .into_iter()
        .map(|c| PyDuplicateCluster { ids: c.ids })
        .collect())
}

/// The extension module `pyo3_minhash_accel`.
#[pymodule]
pub mod pyo3_minhash_accel {
    use pyo3::prelude::*;

    #[pymodule_export]
    use super::{
        PyDuplicateCluster, PyLshIndex, PyMinHasher, find_duplicates_py, shingles_py, simhash_py,
    };

    #[pymodule_init]
    fn init(module: &Bound<'_, PyModule>) -> PyResult<()> {
        module.add("DedupError", module.py().get_type::<super::DedupError>())
    }
}
