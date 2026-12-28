use core::cmp::Ordering;
use core::convert::TryInto;

/// Represent 256 bits
#[derive(Eq, PartialEq, Debug, Default, Hash, Clone, Copy)]
pub struct H256([u8; 32]);

const ZERO: H256 = H256([0u8; 32]);
const BYTE_SIZE: u8 = 8;

#[inline]
fn read_u64(bytes: &[u8; 32], word: usize) -> u64 {
    let offset = word * 8;
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap())
}

impl H256 {
    pub const fn zero() -> Self {
        ZERO
    }

    pub fn is_zero(&self) -> bool {
        self == &ZERO
    }

    #[inline]
    pub fn get_bit(&self, i: u8) -> bool {
        let byte_pos = i / BYTE_SIZE;
        let bit_pos = i % BYTE_SIZE;
        let bit = (self.0[byte_pos as usize] >> bit_pos) & 1;
        bit != 0
    }

    #[inline]
    pub fn set_bit(&mut self, i: u8) {
        let byte_pos = i / BYTE_SIZE;
        let bit_pos = i % BYTE_SIZE;
        self.0[byte_pos as usize] |= 1 << bit_pos;
    }

    #[inline]
    pub fn clear_bit(&mut self, i: u8) {
        let byte_pos = i / BYTE_SIZE;
        let bit_pos = i % BYTE_SIZE;
        self.0[byte_pos as usize] &= !((1 << bit_pos) as u8);
    }

    #[inline]
    pub fn is_right(&self, height: u8) -> bool {
        self.get_bit(height)
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.0[..]
    }

    /// Treat H256 as a path in a tree
    /// fork height is the number of common bits(from heigher to lower: 255..=0) of two H256
    #[inline]
    pub fn fork_height(&self, key: &H256) -> u8 {
        for word in (0..4).rev() {
            let diff = read_u64(&self.0, word) ^ read_u64(&key.0, word);
            if diff != 0 {
                return (word as u8) * 64 + (63 - diff.leading_zeros() as u8);
            }
        }
        0
    }

    /// Return the lowest set bit index `>= from`, or `None` if no bits in `from..=255` are set.
    #[inline]
    pub(crate) fn next_set_bit(&self, from: u8) -> Option<u8> {
        let start_word = (from / 64) as usize;
        let start_bit = from % 64;
        let first = read_u64(&self.0, start_word) & (u64::MAX << start_bit);
        if first != 0 {
            return Some((start_word as u8) * 64 + first.trailing_zeros() as u8);
        }
        for word in (start_word + 1)..4 {
            let w = read_u64(&self.0, word);
            if w != 0 {
                return Some((word as u8) * 64 + w.trailing_zeros() as u8);
            }
        }
        None
    }

    /// OR bits in `[start, start + count)` from `src` into `self`.
    /// Caller ensures `start as u16 + count <= 256`.
    #[inline]
    pub(crate) fn or_bit_range(&mut self, src: &H256, start: u8, count: u16) {
        debug_assert!(start as u16 + count <= 256);
        let lo = start as u16;
        let hi = lo + count;
        for word in 0..4u16 {
            let w_lo = word * 64;
            let w_hi = w_lo + 64;
            if hi <= w_lo || lo >= w_hi {
                continue;
            }
            let bit_lo = lo.saturating_sub(w_lo);
            let bit_hi = hi.min(w_hi) - w_lo;
            let mask = (u64::MAX << bit_lo) & (u64::MAX >> (64 - bit_hi));
            let w_idx = word as usize;
            let offset = w_idx * 8;
            let dst = read_u64(&self.0, w_idx) | (read_u64(&src.0, w_idx) & mask);
            self.0[offset..offset + 8].copy_from_slice(&dst.to_le_bytes());
        }
    }

    /// Treat H256 as a path in a tree
    /// return parent_path of self
    pub fn parent_path(&self, height: u8) -> Self {
        if height == u8::MAX {
            H256::zero()
        } else {
            self.copy_bits(height + 1)
        }
    }

    /// Copy bits and return a new H256
    pub fn copy_bits(&self, start: u8) -> Self {
        let mut target = H256::zero();

        let start_byte = (start / BYTE_SIZE) as usize;
        // copy bytes
        target.0[start_byte..].copy_from_slice(&self.0[start_byte..]);

        // reset remain bytes
        let remain = start % BYTE_SIZE;
        if remain > 0 {
            target.0[start_byte] &= 0b11111111 << remain
        }

        target
    }
}

impl PartialOrd for H256 {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for H256 {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        // Compare bits from heigher to lower (255..0)
        for word in (0..4).rev() {
            let a = read_u64(&self.0, word);
            let b = read_u64(&other.0, word);
            if a != b {
                return a.cmp(&b);
            }
        }
        Ordering::Equal
    }
}

impl From<[u8; 32]> for H256 {
    fn from(v: [u8; 32]) -> H256 {
        H256(v)
    }
}

impl From<H256> for [u8; 32] {
    fn from(h256: H256) -> [u8; 32] {
        h256.0
    }
}
