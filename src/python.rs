//! Python bindings: this module only converts types and errors; the logic lives in the core modules.

use std::collections::{BTreeSet, HashMap};

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyString, PyTuple};

use crate::DedupError as CoreError;
use crate::dedup::{self, Method};
use crate::lsh::LshIndex;
use crate::minhash::{MAX_ITEMS, MinHasher};
use crate::shingles::{self, Unit};
use crate::simhash::simhash;

const MESSAGE_CHARS: usize = 200;
const DEFAULT_MAX_CHARS: usize = 1_000_000;
const MAX_DOCUMENTS: usize = 100_000;
const MAX_ID_CHARS: usize = 1024;

/// Error raised by the library. `code` is the stable machine-readable error code.
#[pyclass(extends = PyValueError, name = "DedupError", module = "pyo3_minhash_accel", frozen)]
pub struct PyDedupError {
    #[pyo3(get)]
    code: String,
    message: String,
}

#[pymethods]
impl PyDedupError {
    #[new]
    fn new(code: String, message: &str) -> Self {
        Self {
            code,
            message: message.chars().take(MESSAGE_CHARS).collect(),
        }
    }

    fn __str__(&self) -> &str {
        &self.message
    }

    fn __reduce__<'py>(slf: &Bound<'py, Self>) -> (Bound<'py, PyAny>, (String, String)) {
        let this = slf.get();
        (
            slf.get_type().into_any(),
            (this.code.clone(), this.message.clone()),
        )
    }
}

fn to_py(err: &CoreError) -> PyErr {
    Python::attach(|py| {
        let built = py
            .get_type::<PyDedupError>()
            .call1((err.code(), err.to_string()));
        match built {
            Ok(instance) => PyErr::from_value(instance),
            Err(e) => e,
        }
    })
}

fn py_err<T>(result: Result<T, CoreError>) -> PyResult<T> {
    result.map_err(|e| to_py(&e))
}

fn invalid<T>(message: &str) -> PyResult<T> {
    py_err(Err(CoreError::invalid(message)))
}

/// Extracts an integer argument; `bool` and out-of-range or non-integer values are `invalid_argument`.
fn int_arg<'py, T>(obj: &Bound<'py, PyAny>, name: &str) -> PyResult<T>
where
    T: for<'a> FromPyObject<'a, 'py>,
{
    if obj.is_instance_of::<PyBool>() {
        return invalid(&format!("{name} must be an int"));
    }
    match obj.extract::<T>() {
        Ok(value) => Ok(value),
        Err(_) => invalid(&format!("{name} must be an int in range")),
    }
}

/// Uses `default` when the optional argument is absent.
fn or_default<'py, T>(obj: Option<&Bound<'py, PyAny>>, name: &str, default: T) -> PyResult<T>
where
    T: for<'a> FromPyObject<'a, 'py>,
{
    match obj {
        Some(obj) => int_arg(obj, name),
        None => Ok(default),
    }
}

/// Extracts a float argument; `bool`, strings and other non-numbers are `invalid_argument`.
fn float_arg(obj: &Bound<'_, PyAny>, name: &str) -> PyResult<f64> {
    if obj.is_instance_of::<PyBool>() || obj.is_instance_of::<PyString>() {
        return invalid(&format!("{name} must be a number"));
    }
    match obj.extract::<f64>() {
        Ok(value) => Ok(value),
        Err(_) => invalid(&format!("{name} must be a number")),
    }
}

fn strings_from(items: &Bound<'_, PyAny>) -> PyResult<Vec<String>> {
    if items.is_instance_of::<PyString>() {
        return invalid("expected an iterable of str, not a single str");
    }
    let mut out = Vec::new();
    for item in items.try_iter()? {
        if out.len() >= MAX_ITEMS {
            return py_err(Err(CoreError::too_large("more than 10000000 items")));
        }
        match item?.extract::<String>() {
            Ok(text) => out.push(text),
            Err(_) => return invalid("every item must be a str"),
        }
    }
    Ok(out)
}

fn ints_from(obj: &Bound<'_, PyAny>) -> PyResult<Vec<u64>> {
    let Ok(values) = obj.extract::<Vec<u64>>() else {
        return invalid("signature must be a sequence of unsigned 64-bit ints");
    };
    // `Vec<u64>` extraction accepts `bool` (a subclass of int); signatures must not.
    for item in obj.try_iter()? {
        if item?.is_instance_of::<PyBool>() {
            return invalid("signature must be a sequence of unsigned 64-bit ints");
        }
    }
    Ok(values)
}

fn id_from(obj: &Bound<'_, PyAny>) -> PyResult<String> {
    match obj.extract::<String>() {
        Ok(id) if id.is_empty() => invalid("id must be a non-empty str"),
        Ok(id) if id.chars().count() > MAX_ID_CHARS => py_err(Err(CoreError::too_large(
            "document id exceeds 1024 characters",
        ))),
        Ok(id) => Ok(id),
        Err(_) => invalid("id must be a str"),
    }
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
    #[pyo3(signature = (num_perm=None, seed=None))]
    fn new(num_perm: Option<&Bound<'_, PyAny>>, seed: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let num_perm: usize = or_default(num_perm, "num_perm", 128)?;
        let seed: i128 = or_default(seed, "seed", 1)?;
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
        let first = ints_from(first)?;
        let second = ints_from(second)?;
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

    fn add(&mut self, id: &Bound<'_, PyAny>, signature: &Bound<'_, PyAny>) -> PyResult<()> {
        let id = id_from(id)?;
        let signature = ints_from(signature)?;
        py_err(self.inner.add(&id, signature))
    }

    fn query(&self, signature: &Bound<'_, PyAny>) -> PyResult<BTreeSet<String>> {
        let signature = ints_from(signature)?;
        py_err(self.inner.query(&signature))
    }

    fn candidates(&self, signature: &Bound<'_, PyAny>) -> PyResult<BTreeSet<String>> {
        let signature = ints_from(signature)?;
        py_err(self.inner.candidates(&signature))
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
#[pyclass(name = "DuplicateCluster", frozen, eq)]
#[derive(Debug, Clone, PartialEq)]
pub struct PyDuplicateCluster {
    ids: Vec<String>,
    representative: String,
    min_similarity: f64,
}

#[pymethods]
impl PyDuplicateCluster {
    #[new]
    fn new(ids: Vec<String>, representative: String, min_similarity: f64) -> Self {
        Self {
            ids,
            representative,
            min_similarity,
        }
    }

    #[getter]
    fn ids<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, &self.ids)
    }

    #[getter]
    fn representative(&self) -> &str {
        &self.representative
    }

    #[getter]
    fn min_similarity(&self) -> f64 {
        self.min_similarity
    }

    fn __repr__(&self) -> String {
        format!(
            "DuplicateCluster(ids={:?}, representative={:?}, min_similarity={})",
            self.ids, self.representative, self.min_similarity
        )
    }
}

/// Python `simhash`.
///
/// # Errors
///
/// Raises `DedupError` for invalid arguments.
#[pyfunction]
#[pyo3(name = "simhash", signature = (tokens, bits=None))]
pub fn simhash_py(
    py: Python<'_>,
    tokens: &Bound<'_, PyAny>,
    bits: Option<&Bound<'_, PyAny>>,
) -> PyResult<u64> {
    let tokens = strings_from(tokens)?;
    let bits: u32 = or_default(bits, "bits", 64)?;
    py_err(py.detach(|| simhash(&tokens, bits)))
}

/// Python `shingles`.
///
/// # Errors
///
/// Raises `DedupError` for invalid arguments.
#[pyfunction]
#[pyo3(name = "shingles", signature = (text, k=None, unit="word", max_chars=None))]
pub fn shingles_py(
    py: Python<'_>,
    text: &Bound<'_, PyAny>,
    k: Option<&Bound<'_, PyAny>>,
    unit: &str,
    max_chars: Option<&Bound<'_, PyAny>>,
) -> PyResult<BTreeSet<String>> {
    let Ok(text) = text.extract::<String>() else {
        return invalid("text must be a str");
    };
    let k: usize = or_default(k, "k", 5)?;
    let max_chars: usize = or_default(max_chars, "max_chars", DEFAULT_MAX_CHARS)?;
    if max_chars == 0 {
        return invalid("max_chars must be at least 1");
    }
    if text.chars().count() > max_chars {
        return py_err(Err(CoreError::too_large(&format!(
            "text exceeds {max_chars} characters"
        ))));
    }
    let unit = py_err(Unit::parse(unit))?;
    shingle_set(py, &text, k, unit)
}

/// Python `find_duplicates`.
///
/// # Errors
///
/// Raises `DedupError` for invalid arguments.
#[pyfunction]
#[pyo3(
    name = "find_duplicates",
    signature = (docs, threshold=None, method="minhash", k=None, seed=None, max_hamming=None)
)]
pub fn find_duplicates_py(
    py: Python<'_>,
    docs: &Bound<'_, PyAny>,
    threshold: Option<&Bound<'_, PyAny>>,
    method: &str,
    k: Option<&Bound<'_, PyAny>>,
    seed: Option<&Bound<'_, PyAny>>,
    max_hamming: Option<&Bound<'_, PyAny>>,
) -> PyResult<Vec<PyDuplicateCluster>> {
    let threshold = match threshold {
        Some(t) => float_arg(t, "threshold")?,
        None => 0.8,
    };
    let method = py_err(Method::parse(method))?;
    let k: usize = or_default(k, "k", 5)?;
    if k == 0 {
        return invalid("k must be at least 1");
    }
    let seed: i128 = or_default(seed, "seed", 1)?;
    let max_hamming: u32 = or_default(max_hamming, "max_hamming", 3)?;
    if !docs.hasattr("items")? {
        return invalid("docs must be a mapping of id to text");
    }
    if docs.len()? > MAX_DOCUMENTS {
        return py_err(Err(CoreError::too_large(&format!(
            "more than {MAX_DOCUMENTS} documents"
        ))));
    }
    let mut prepared: Vec<(String, BTreeSet<String>)> = Vec::new();
    for pair in docs.call_method0("items")?.try_iter()? {
        if prepared.len() >= MAX_ITEMS {
            return py_err(Err(CoreError::too_large("more than 10000000 documents")));
        }
        let (id, text): (Bound<'_, PyAny>, Bound<'_, PyAny>) = pair?.extract()?;
        let id = id_from(&id)?;
        let Ok(text) = text.extract::<String>() else {
            return invalid("every document must be a string");
        };
        if text.chars().count() > DEFAULT_MAX_CHARS {
            return py_err(Err(CoreError::too_large(
                "document exceeds 1000000 characters",
            )));
        }
        prepared.push((id, shingle_set(py, &text, k, Unit::Word)?));
    }
    let document_count = prepared.len();
    let clusters =
        py.detach(|| dedup::find_duplicates(&prepared, method, threshold, seed, max_hamming));
    let clusters = py_err(clusters)?;
    // Same logger and message as the pure Python library; never logs document text.
    let logger = py
        .import("logging")?
        .call_method1("getLogger", ("near_dup_detector.dedup",))?;
    logger.call_method1(
        "debug",
        (
            "find_duplicates: %d documents, %d clusters",
            document_count,
            clusters.len(),
        ),
    )?;
    Ok(clusters
        .into_iter()
        .map(|c| PyDuplicateCluster {
            ids: c.ids,
            representative: c.representative,
            min_similarity: c.min_similarity,
        })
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
        module.add("__version__", "0.1.0")?;
        module.add("DedupError", module.py().get_type::<super::PyDedupError>())
    }
}
