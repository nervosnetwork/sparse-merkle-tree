use crate::{vec::Vec, H256};
use core::convert::TryFrom;

// Match enum SMTErrorCode in c/ckb_smt.h.
const ERROR_INSUFFICIENT_CAPACITY: i32 = 80;
const ERROR_INVALID_PROOF: i32 = 84;

fn checked_len(len: usize, error: i32) -> Result<u32, i32> {
    u32::try_from(len).map_err(|_| error)
}

#[repr(C)]
struct smt_pair_t {
    key: [u8; 32],
    value: [u8; 32],
    order: u32,
}

#[repr(C)]
struct smt_state_t {
    pairs: *mut smt_pair_t,
    len: u32,
    capacity: u32,
}

#[link(name = "smt-c-impl", kind = "static")]
extern "C" {
    fn smt_state_normalize(state: *mut smt_state_t) -> i32;
    fn smt_verify(
        hash: *const u8,
        state: *const smt_state_t,
        proof: *const u8,
        proof_length: u32,
    ) -> i32;
}

#[derive(Default)]
pub struct SMTBuilder {
    data: Vec<smt_pair_t>,
}

pub struct SMT {
    data: Vec<smt_pair_t>,
}

impl SMTBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(mut self, key: &H256, value: &H256) -> Result<Self, i32> {
        self.data
            .try_reserve(1)
            .map_err(|_| ERROR_INSUFFICIENT_CAPACITY)?;
        self.data.push(smt_pair_t {
            key: (*key).into(),
            value: (*value).into(),
            order: 0,
        });
        Ok(self)
    }

    /// Sort proof leaves and reject duplicate keys, even for equal values.
    pub fn build(mut self) -> Result<SMT, i32> {
        let len = checked_len(self.data.len(), ERROR_INSUFFICIENT_CAPACITY)?;
        let mut state = smt_state_t {
            pairs: self.data.as_mut_ptr(),
            len,
            capacity: len,
        };
        // SAFETY: C only sorts the initialized pairs during this exclusive borrow.
        let ret = unsafe { smt_state_normalize(&mut state) };
        if ret != 0 {
            return Err(ret);
        }
        Ok(SMT { data: self.data })
    }
}

impl SMT {
    pub fn verify(&self, root: &H256, proof: &[u8]) -> Result<(), i32> {
        let len = checked_len(self.data.len(), ERROR_INSUFFICIENT_CAPACITY)?;
        let proof_len = checked_len(proof.len(), ERROR_INVALID_PROOF)?;
        let state = smt_state_t {
            pairs: self.data.as_ptr().cast_mut(),
            len,
            capacity: len,
        };
        // SAFETY: smt_verify only reads the pairs, root and proof and retains no pointers.
        let ret =
            unsafe { smt_verify(root.as_slice().as_ptr(), &state, proof.as_ptr(), proof_len) };
        if ret != 0 {
            return Err(ret);
        }
        Ok(())
    }
}

#[cfg(all(test, target_pointer_width = "64"))]
#[test]
fn ffi_lengths_must_fit_u32() {
    let max = u32::MAX as usize;
    for error in [ERROR_INSUFFICIENT_CAPACITY, ERROR_INVALID_PROOF] {
        assert_eq!(checked_len(max, error), Ok(u32::MAX));
        assert_eq!(checked_len(max + 1, error), Err(error));
    }
}
