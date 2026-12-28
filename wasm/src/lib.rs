use blake2b_ref::{Blake2b, Blake2bBuilder};
use js_sys::{Array, ArrayBuffer, Object, Reflect, Uint8Array};
use sparse_merkle_tree::{
    CompiledMerkleProof, H256, SparseMerkleTree, default_store::DefaultStore, traits::Hasher,
};
use wasm_bindgen::prelude::*;

pub struct CkbBlake2bHasher(Blake2b);
impl Default for CkbBlake2bHasher {
    fn default() -> Self {
        let blake2b = Blake2bBuilder::new(32)
            .personal(b"ckb-default-hash")
            .build();
        CkbBlake2bHasher(blake2b)
    }
}

impl Hasher for CkbBlake2bHasher {
    fn write_byte(&mut self, b: u8) {
        self.0.update(&[b][..]);
    }
    fn write_h256(&mut self, h: &H256) {
        self.0.update(h.as_slice());
    }
    fn finish(self) -> H256 {
        let mut hash = [0u8; 32];
        self.0.finalize(&mut hash);
        hash.into()
    }
}
impl CkbBlake2bHasher {
    pub fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }
}

type Smt = SparseMerkleTree<CkbBlake2bHasher, H256, DefaultStore<H256>>;

fn error(message: &str) -> JsValue {
    js_sys::Error::new(message).into()
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = Uint8Array, extends = Uint8Array)]
    type ByteSnapshot;

    #[wasm_bindgen(constructor, js_class = "Uint8Array", catch)]
    fn new(source: &JsValue) -> Result<ByteSnapshot, JsValue>;

    #[wasm_bindgen(js_namespace = Array, js_name = isArray, catch)]
    fn is_array(value: &JsValue) -> Result<bool, JsValue>;
}

fn bytes(value: &JsValue, expected: Option<u32>) -> Result<Uint8Array, JsValue> {
    if !ArrayBuffer::is_view(value) || !value.is_instance_of::<Uint8Array>() {
        return Err(error("Expected Uint8Array"));
    }
    let len = length(value)?;
    if expected.is_some_and(|n| len != n) {
        return Err(error("Expected a 32-byte Uint8Array"));
    }
    if len as usize > isize::MAX as usize {
        return Err(error("Uint8Array too large"));
    }
    // js-sys copies based on .length, which a caller can shadow. Only copy
    // from an owned, fixed-length typed array with the actual byte count.
    let snapshot: Uint8Array = ByteSnapshot::new(value)?.into();
    if length(&snapshot)? != len {
        return Err(error("Invalid Uint8Array length"));
    }
    Ok(snapshot)
}

fn u8a_to_h256(value: &JsValue) -> Result<H256, JsValue> {
    let mut hash = [0; 32];
    bytes(value, Some(32))?.copy_to(&mut hash);
    Ok(hash.into())
}

fn byte_vec(value: &JsValue) -> Result<Vec<u8>, JsValue> {
    let input = bytes(value, None)?;
    let len = input.length() as usize;
    let mut result = Vec::new();
    result
        .try_reserve_exact(len)
        .map_err(|_| error("Uint8Array too large"))?;
    result.resize(len, 0);
    input.copy_to(&mut result);
    Ok(result)
}

fn length(value: &JsValue) -> Result<u32, JsValue> {
    let len = Reflect::get(value, &"length".into())?;
    len.as_f64()
        .filter(|n| *n == (*n as u32) as f64)
        .map(|n| n as u32)
        .ok_or_else(|| error("Invalid array length"))
}

fn array_item(array: &Object, index: u32) -> Result<JsValue, JsValue> {
    // An inherited property must not fill a hole in a proof or leaf pair.
    if Reflect::get_own_property_descriptor(array, &index.into())?.is_undefined() {
        return Err(error("Expected a dense array"));
    }
    Reflect::get_u32(array, index)
}

// Validate each entry before growing the vector. A sparse JS array can have
// a very large length even when it contains no elements.
fn read_array<T>(
    array: &Array,
    parse: impl Fn(&JsValue) -> Result<T, JsValue>,
) -> Result<Vec<T>, JsValue> {
    if !is_array(array)? {
        return Err(error("Expected an array"));
    }
    let len = length(array)?;
    if (len as usize) > isize::MAX as usize / size_of::<T>() {
        return Err(error("Array too large"));
    }
    let mut result = Vec::new();
    for i in 0..len {
        let entry = parse(&array_item(array, i)?)?;
        result
            .try_reserve(1)
            .map_err(|_| error("Array too large"))?;
        result.push(entry);
    }
    Ok(result)
}

#[wasm_bindgen]
pub fn ckb_blake2b_256(d: JsValue) -> Result<Uint8Array, JsValue> {
    let mut hasher = CkbBlake2bHasher::default();
    if let Some(text) = d.as_string() {
        hasher.update(text.as_bytes());
    } else {
        hasher.update(&byte_vec(&d)?);
    }
    Ok(Uint8Array::from(hasher.finish().as_slice()))
}

#[wasm_bindgen]
#[derive(Default)]
pub struct CkbSmt {
    smt: Smt,
}

#[wasm_bindgen]
impl CkbSmt {
    #[wasm_bindgen(constructor)]
    pub fn new() -> CkbSmt {
        Default::default()
    }

    pub fn root(&self) -> Uint8Array {
        Uint8Array::from(self.smt.root().as_slice())
    }

    pub fn update(&mut self, key: &Uint8Array, val: &Uint8Array) -> Result<(), JsValue> {
        self.smt
            .update(u8a_to_h256(key)?, u8a_to_h256(val)?)
            .map_err(|err| error(&err.to_string()))?;
        Ok(())
    }

    pub fn get_proof(
        &self,
        #[wasm_bindgen(unchecked_param_type = "Uint8Array[]")] keys: &Array,
    ) -> Result<Uint8Array, JsValue> {
        let keys = read_array(keys, u8a_to_h256)?;
        let proof = self
            .smt
            .merkle_proof(keys.clone())
            .and_then(|proof| proof.compile(keys))
            .map_err(|err| error(&err.to_string()))?;
        Ok(Uint8Array::from(proof.0.as_slice()))
    }
}

#[wasm_bindgen]
pub fn verify_proof(
    root: &Uint8Array,
    proof: &Uint8Array,
    leaves: &Array,
) -> Result<bool, JsValue> {
    let root = u8a_to_h256(root)?;
    let proof = CompiledMerkleProof(byte_vec(proof)?);
    let leaves = read_array(leaves, |pair| {
        if !is_array(pair)? || length(pair)? != 2 {
            return Err(error("Expected a [key, value] pair"));
        }
        let pair = pair
            .dyn_ref::<Object>()
            .ok_or_else(|| error("Invalid pair"))?;
        Ok((
            u8a_to_h256(&array_item(pair, 0)?)?,
            u8a_to_h256(&array_item(pair, 1)?)?,
        ))
    })?;
    proof
        .verify::<CkbBlake2bHasher>(&root, leaves)
        .map_err(|err| error(&err.to_string()))
}
