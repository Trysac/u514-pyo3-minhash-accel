//! Registers the extension module in an embedded interpreter and drives it from Python code.

use std::ffi::CString;

use pyo3::prelude::*;
use pyo3::types::PyDict;

const SCRIPT: &str = r"
import pyo3_minhash_accel as m

assert m.MinHasher(3, 1).signature({'a', 'b'}) == (195814214256583273, 176035017007785131, 553596664185966134)
assert m.MinHasher(2, 7).signature(set()) == (2305843009213693951, 2305843009213693951)
assert m.MinHasher(3, 1).num_perm == 3 and m.MinHasher(3, 1).seed == 1
assert m.MinHasher.similarity((1, 2, 3, 4), (1, 2, 0, 4)) == 0.75
assert m.simhash(['a']) == 3405396810240292928
assert m.simhash(['a'], bits=8) == 64

idx = m.LSHIndex(num_perm=4, bands=2, rows=2)
sig = (1, 2, 3, 4)
idx.add('d1', sig)
assert idx.query(sig) == {'d1'}
assert len(idx) == 1 and 'd1' in idx
assert idx.remove('d1') is True and idx.remove('d1') is False

assert m.shingles('Hello, World foo', k=2) == {'hello world', 'world foo'}
assert m.shingles('Ab', k=1, unit='char') == {'a', 'b'}
assert m.shingles('one', k=5) == {'one'}
assert m.shingles('', k=2) == set()
assert m.shingles('\uff28ello w\u00dfa', k=1) == {'hello', 'wssa'}

text = 'the quick brown fox jumps over the lazy dog'
docs = {'b': text, 'a': text, 'c': 'completely different words here'}
for method in ('minhash', 'simhash'):
    found = m.find_duplicates(docs, threshold=0.8, method=method, k=2, seed=1, max_hamming=3)
    assert len(found) == 1 and found[0].ids == ('a', 'b')
    assert 'DuplicateCluster' in repr(found[0])
pairs = [('x', text), ('y', text)]
assert m.find_duplicates(dict(pairs))[0].ids == ('x', 'y')

def code(call):
    try:
        call()
    except m.DedupError as err:
        return err.code

assert code(lambda: m.MinHasher(0, 1)) == 'invalid_argument'
assert code(lambda: m.MinHasher(65537, 1)) == 'invalid_argument'
assert code(lambda: m.find_duplicates(pairs)) == 'invalid_argument'
assert code(lambda: m.find_duplicates({str(i): f'doc{i} alpha{i} beta{i}' for i in range(100001)})) == 'input_too_large'
assert code(lambda: m.MinHasher.similarity((), ())) == 'invalid_argument'
assert code(lambda: m.simhash('abc')) == 'invalid_argument'
assert code(lambda: m.shingles('x', k=0)) == 'invalid_argument'
assert code(lambda: m.shingles('x', unit='bad')) == 'invalid_argument'
assert code(lambda: m.find_duplicates(docs, method='bad')) == 'invalid_argument'
idx.add('x', sig)
assert code(lambda: idx.add('x', sig)) == 'duplicate_id'
small = m.LSHIndex(2, 1, 2, 1)
small.add('a', (1, 2))
assert code(lambda: small.add('b', (3, 4))) == 'index_full'
assert code(lambda: m.LSHIndex(num_perm=4, bands=3, rows=2)) == 'invalid_argument'
";

// The module can be registered with append_to_inittab! or wrap_pymodule!.
// Also: find_duplicates(docs, method='simhash') is run below through the method loop.
#[test]
fn module_works_in_an_embedded_interpreter() {
    use pyo3_minhash_accel::python::pyo3_minhash_accel;
    pyo3::append_to_inittab!(pyo3_minhash_accel);
    Python::initialize();
    Python::attach(|py| {
        let globals = PyDict::new(py);
        let code = CString::new(SCRIPT).unwrap();
        py.run(code.as_c_str(), Some(&globals), None)
            .unwrap_or_else(|err| panic!("python script failed: {err}"));
    });
}
