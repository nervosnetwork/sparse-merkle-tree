use crate::{
    error::{Error, Result},
    merge::{hash_base_node, merge, MergeValue},
    traits::Hasher,
    vec::Vec,
    H256, MAX_STACK_SIZE,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MerkleProof {
    // leaf bitmap, bitmap.get_bit(height) is true means there need a non zero sibling in this height
    leaves_bitmap: Vec<H256>,
    // needed sibling node hash
    merkle_path: Vec<MergeValue>,
}

impl MerkleProof {
    /// Create MerkleProof
    /// leaves_bitmap: leaf bitmap, bitmap.get_bit(height) is true means there need a non zero sibling in this height
    /// proof: needed sibling node hash
    pub fn new(leaves_bitmap: Vec<H256>, merkle_path: Vec<MergeValue>) -> Self {
        MerkleProof {
            leaves_bitmap,
            merkle_path,
        }
    }

    /// Destruct the structure, useful for serialization
    pub fn take(self) -> (Vec<H256>, Vec<MergeValue>) {
        let MerkleProof {
            leaves_bitmap,
            merkle_path,
        } = self;
        (leaves_bitmap, merkle_path)
    }

    /// number of leaves required by this merkle proof
    pub fn leaves_count(&self) -> usize {
        self.leaves_bitmap.len()
    }

    /// return the inner leaves_bitmap vector
    pub fn leaves_bitmap(&self) -> &Vec<H256> {
        &self.leaves_bitmap
    }

    /// return sibling node hashes
    pub fn merkle_path(&self) -> &Vec<MergeValue> {
        &self.merkle_path
    }

    pub fn compile(self, mut leaves_keys: Vec<H256>) -> Result<CompiledMerkleProof> {
        if leaves_keys.is_empty() {
            return Err(Error::EmptyKeys);
        } else if leaves_keys.len() != self.leaves_count() {
            return Err(Error::IncorrectNumberOfLeaves {
                expected: self.leaves_count(),
                actual: leaves_keys.len(),
            });
        }
        // sort leaves keys
        leaves_keys.sort_unstable();
        if leaves_keys.windows(2).any(|keys| keys[0] == keys[1]) {
            return Err(Error::CorruptedProof);
        }

        let (leaves_bitmap, merkle_path) = self.take();

        let mut proof: Vec<u8> = Vec::with_capacity(merkle_path.len() * 33 + leaves_keys.len());
        let mut stack_fork_height = [0u8; MAX_STACK_SIZE]; // store fork height
        let mut stack_top = 0;
        let mut leaf_index = 0;
        let mut merkle_path_index = 0;
        while leaf_index < leaves_keys.len() {
            let leaf_key = leaves_keys[leaf_index];
            let is_last = leaf_index + 1 >= leaves_keys.len();
            let fork_height = if !is_last {
                leaf_key.fork_height(&leaves_keys[leaf_index + 1])
            } else {
                u8::MAX
            };
            let limit: u16 = if is_last { 256 } else { fork_height as u16 };
            let bitmap = &leaves_bitmap[leaf_index];
            proof.push(0x4C);
            let mut height = 0u16;
            while height < limit {
                let stack_h =
                    if stack_top > 0 && (stack_fork_height[stack_top - 1] as u16) >= height {
                        stack_fork_height[stack_top - 1] as u16
                    } else {
                        256
                    };
                let next_bit = bitmap
                    .next_set_bit(height as u8)
                    .map(|b| b as u16)
                    .unwrap_or(256);
                let next_h = limit.min(stack_h).min(next_bit);
                if next_h > height {
                    proof.push(0x4F);
                    // A run of 256 zeros encodes as 0u8.
                    proof.push((next_h - height) as u8);
                    height = next_h;
                    if height == limit {
                        break;
                    }
                }
                if stack_h == height {
                    stack_top -= 1;
                    proof.push(0x48);
                } else {
                    if merkle_path_index >= merkle_path.len() {
                        return Err(Error::CorruptedProof);
                    }
                    let node = &merkle_path[merkle_path_index];
                    merkle_path_index += 1;
                    match node {
                        MergeValue::Value(v) => {
                            proof.push(0x50);
                            proof.extend_from_slice(v.as_slice());
                        }
                        MergeValue::MergeWithZero {
                            base_node,
                            zero_bits,
                            zero_count,
                        } => {
                            proof.push(0x51);
                            proof.push(*zero_count);
                            proof.extend_from_slice(base_node.as_slice());
                            proof.extend_from_slice(zero_bits.as_slice());
                        }
                        #[cfg(feature = "trie")]
                        _ => unreachable!(),
                    }
                }
                height += 1;
            }
            debug_assert!(stack_top < MAX_STACK_SIZE);
            stack_fork_height[stack_top] = fork_height;
            stack_top += 1;
            leaf_index += 1;
        }

        if stack_top != 1 {
            return Err(Error::CorruptedProof);
        }
        if leaf_index != leaves_keys.len() {
            return Err(Error::CorruptedProof);
        }
        if merkle_path_index != merkle_path.len() {
            return Err(Error::CorruptedProof);
        }
        Ok(CompiledMerkleProof(proof))
    }

    /// Compute root from proof
    /// leaves: a vector of (key, value)
    ///
    /// return EmptyProof error when proof is empty
    /// return CorruptedProof error when proof is invalid
    pub fn compute_root<H: Hasher + Default>(self, leaves: Vec<(H256, H256)>) -> Result<H256> {
        self.compile(leaves.iter().map(|(key, _value)| *key).collect())?
            .compute_root::<H>(leaves)
    }

    /// Verify merkle proof
    /// see compute_root_from_proof
    pub fn verify<H: Hasher + Default>(
        self,
        root: &H256,
        leaves: Vec<(H256, H256)>,
    ) -> Result<bool> {
        let calculated_root = self.compute_root::<H>(leaves)?;
        Ok(&calculated_root == root)
    }
}

/// An structure optimized for verify merkle proof
#[derive(Debug, Clone)]
pub struct CompiledMerkleProof(pub Vec<u8>);

// A op code context passing to the callback function
enum OpCodeContext<'a> {
    L {
        key: &'a H256,
    },
    P {
        key: &'a H256,
        height: u8,
        program_index: usize,
    },
    Q {
        key: &'a H256,
        height: u8,
        program_index: usize,
    },
    H {
        key_a: &'a H256,
        key_b: &'a H256,
        height: u8,
        value_a: &'a MergeValue,
        value_b: &'a MergeValue,
    },
    O {
        key: &'a H256,
        height: u8,
        n: u8,
    },
}

impl CompiledMerkleProof {
    fn compute_root_inner<H: Hasher + Default, F: FnMut(OpCodeContext) -> Result<()>>(
        &self,
        mut leaves: Vec<(H256, H256)>,
        mut callback: F,
    ) -> Result<H256> {
        leaves.sort_unstable_by_key(|(k, _v)| *k);
        let mut program_index = 0;
        let mut leaf_index = 0;
        let mut stack: Vec<(u16, H256, MergeValue)> = Vec::new();
        while program_index < self.0.len() {
            let code = self.0[program_index];
            program_index += 1;
            match code {
                // L : push leaf value
                0x4C => {
                    if leaf_index >= leaves.len() {
                        return Err(Error::CorruptedStack);
                    }
                    let (k, v) = leaves[leaf_index];
                    callback(OpCodeContext::L { key: &k })?;
                    stack.push((0, k, MergeValue::from_h256(v)));
                    leaf_index += 1;
                }
                // P : hash stack top item with sibling node in proof
                0x50 => {
                    if stack.is_empty() {
                        return Err(Error::CorruptedStack);
                    }
                    if program_index + 32 > self.0.len() {
                        return Err(Error::CorruptedProof);
                    }
                    let mut data = [0u8; 32];
                    data.copy_from_slice(&self.0[program_index..program_index + 32]);
                    program_index += 32;
                    let sibling_node = MergeValue::from_h256(H256::from(data));
                    let (height_u16, key, value) = stack.pop().unwrap();
                    if height_u16 > 255 {
                        return Err(Error::CorruptedProof);
                    }
                    let height = height_u16 as u8;
                    let parent_key = key.parent_path(height);
                    callback(OpCodeContext::P {
                        key: &key,
                        height,
                        program_index,
                    })?;
                    let parent = if key.get_bit(height) {
                        merge::<H>(height, &parent_key, &sibling_node, &value)
                    } else {
                        merge::<H>(height, &parent_key, &value, &sibling_node)
                    };
                    stack.push((height_u16 + 1, parent_key, parent));
                }
                // Q : hash stack top item with sibling node in proof,
                // this is similar to P except that proof comes in using
                // MergeWithZero format.
                0x51 => {
                    if stack.is_empty() {
                        return Err(Error::CorruptedStack);
                    }
                    if program_index + 65 > self.0.len() {
                        return Err(Error::CorruptedProof);
                    }
                    let zero_count = self.0[program_index];
                    let base_node = {
                        let mut data = [0u8; 32];
                        data.copy_from_slice(&self.0[program_index + 1..program_index + 33]);
                        H256::from(data)
                    };
                    let zero_bits = {
                        let mut data = [0u8; 32];
                        data.copy_from_slice(&self.0[program_index + 33..program_index + 65]);
                        H256::from(data)
                    };
                    program_index += 65;
                    let sibling_node = MergeValue::MergeWithZero {
                        base_node,
                        zero_bits,
                        zero_count,
                    };
                    let (height_u16, key, value) = stack.pop().unwrap();
                    if height_u16 > 255 {
                        return Err(Error::CorruptedProof);
                    }
                    let height = height_u16 as u8;
                    if zero_count == 0 || zero_count > height {
                        return Err(Error::CorruptedProof);
                    }
                    for bit in height..=u8::MAX {
                        if zero_bits.get_bit(bit) {
                            return Err(Error::CorruptedProof);
                        }
                    }
                    let parent_key = key.parent_path(height);
                    callback(OpCodeContext::Q {
                        key: &key,
                        height,
                        program_index,
                    })?;
                    let parent = if key.get_bit(height) {
                        merge::<H>(height, &parent_key, &sibling_node, &value)
                    } else {
                        merge::<H>(height, &parent_key, &value, &sibling_node)
                    };
                    stack.push((height_u16 + 1, parent_key, parent));
                }
                // H : pop 2 items in stack hash them then push the result
                0x48 => {
                    if stack.len() < 2 {
                        return Err(Error::CorruptedStack);
                    }
                    let (height_b, key_b, value_b) = stack.pop().unwrap();
                    let (height_a, key_a, value_a) = stack.pop().unwrap();
                    if height_a != height_b {
                        return Err(Error::CorruptedProof);
                    }
                    if height_a > 255 {
                        return Err(Error::CorruptedProof);
                    }
                    let height_u16 = height_a;
                    let height = height_u16 as u8;
                    let parent_key_a = key_a.parent_path(height);
                    let parent_key_b = key_b.parent_path(height);
                    if parent_key_a != parent_key_b
                        || key_a.get_bit(height) == key_b.get_bit(height)
                    {
                        return Err(Error::CorruptedProof);
                    }
                    callback(OpCodeContext::H {
                        key_a: &key_a,
                        key_b: &key_b,
                        height,
                        value_a: &value_a,
                        value_b: &value_b,
                    })?;
                    let parent = if key_a.get_bit(height) {
                        merge::<H>(height, &parent_key_a, &value_b, &value_a)
                    } else {
                        merge::<H>(height, &parent_key_a, &value_a, &value_b)
                    };
                    stack.push((height_u16 + 1, parent_key_a, parent));
                }
                // O : hash stack top item with n zero values
                0x4F => {
                    if stack.is_empty() {
                        return Err(Error::CorruptedStack);
                    }
                    if program_index >= self.0.len() {
                        return Err(Error::CorruptedProof);
                    }
                    let n = self.0[program_index];
                    program_index += 1;
                    let zero_count: u16 = if n == 0 { 256 } else { n as u16 };
                    let (base_height, key, value) = stack.pop().unwrap();
                    if base_height > 255 {
                        return Err(Error::CorruptedProof);
                    }
                    callback(OpCodeContext::O {
                        key: &key,
                        height: base_height as u8,
                        n,
                    })?;
                    if base_height + zero_count > 256 {
                        return Err(Error::CorruptedProof);
                    }
                    let end_height = (base_height + zero_count - 1) as u8;
                    let parent_key = key.parent_path(end_height);
                    let merged = match value {
                        MergeValue::Value(v) if v.is_zero() => MergeValue::zero(),
                        MergeValue::Value(v) => {
                            let first_h = base_height as u8;
                            let base_node =
                                hash_base_node::<H>(first_h, &key.parent_path(first_h), &v);
                            let mut zero_bits = H256::zero();
                            zero_bits.or_bit_range(&key, first_h, zero_count);
                            MergeValue::MergeWithZero {
                                base_node,
                                zero_bits,
                                zero_count: zero_count as u8,
                            }
                        }
                        MergeValue::MergeWithZero {
                            base_node,
                            mut zero_bits,
                            zero_count: prev_zero_count,
                        } => {
                            zero_bits.or_bit_range(&key, base_height as u8, zero_count);
                            MergeValue::MergeWithZero {
                                base_node,
                                zero_bits,
                                zero_count: prev_zero_count.wrapping_add(zero_count as u8),
                            }
                        }
                        #[cfg(feature = "trie")]
                        MergeValue::ShortCut { .. } => unreachable!(),
                    };
                    stack.push((base_height + zero_count, parent_key, merged));
                }
                _ => return Err(Error::InvalidCode(code)),
            }
            debug_assert!(stack.len() <= MAX_STACK_SIZE);
        }
        if stack.len() != 1 {
            return Err(Error::CorruptedStack);
        }
        if stack[0].0 != 256 {
            return Err(Error::CorruptedProof);
        }
        if leaf_index != leaves.len() {
            return Err(Error::CorruptedProof);
        }
        Ok(stack[0].2.hash::<H>())
    }

    /// Extract sub compiled proof for certain sub leaves from current compiled proof.
    ///
    /// The argument must include all leaves. The 3rd item of every tuple
    /// indicate if the sub key is selected.
    pub fn extract_proof<H: Hasher + Default>(
        &self,
        all_leaves: Vec<(H256, H256, bool)>,
    ) -> Result<CompiledMerkleProof> {
        let mut leaves = Vec::with_capacity(all_leaves.len());
        let mut sub_keys = Vec::new();
        for (key, value, included) in all_leaves {
            leaves.push((key, value));
            if included {
                sub_keys.push(key);
            }
        }

        fn match_any_sub_key(key: &H256, height: u8, sub_keys: &[H256]) -> bool {
            sub_keys.iter().any(|sub_key| {
                if height == 0 {
                    key == sub_key
                } else {
                    key == &sub_key.parent_path(height - 1)
                }
            })
        }

        let mut sub_proof = Vec::default();
        let mut is_last_merge_zero = false;
        let mut callback = |ctx: OpCodeContext| {
            match ctx {
                OpCodeContext::L { key } => {
                    if sub_keys.contains(key) {
                        sub_proof.push(0x4C);
                        is_last_merge_zero = false;
                    }
                }
                OpCodeContext::P {
                    key,
                    height,
                    program_index,
                } => {
                    if match_any_sub_key(key, height, &sub_keys) {
                        sub_proof.push(0x50);
                        sub_proof.extend(&self.0[program_index - 32..program_index]);
                        is_last_merge_zero = false;
                    }
                }
                OpCodeContext::Q {
                    key,
                    height,
                    program_index,
                } => {
                    if match_any_sub_key(key, height, &sub_keys) {
                        sub_proof.push(0x51);
                        sub_proof.extend(&self.0[program_index - 65..program_index]);
                        is_last_merge_zero = false;
                    }
                }
                OpCodeContext::H {
                    key_a,
                    key_b,
                    height,
                    value_a,
                    value_b,
                } => {
                    let key_a_included = match_any_sub_key(key_a, height, &sub_keys);
                    let key_b_included = match_any_sub_key(key_b, height, &sub_keys);
                    if key_a_included && key_b_included {
                        sub_proof.push(0x48);
                        is_last_merge_zero = false;
                    } else if key_a_included || key_b_included {
                        let sibling_value = if key_a_included { &value_b } else { &value_a };
                        match sibling_value {
                            MergeValue::Value(hash) => {
                                if hash.is_zero() {
                                    if is_last_merge_zero {
                                        let last_n = *sub_proof.last().unwrap();
                                        if last_n == 0 {
                                            return Err(Error::CorruptedProof);
                                        }
                                        *sub_proof.last_mut().unwrap() = last_n.wrapping_add(1);
                                    } else {
                                        sub_proof.push(0x4F);
                                        sub_proof.push(1);
                                        is_last_merge_zero = true;
                                    }
                                } else {
                                    sub_proof.push(0x50);
                                    sub_proof.extend(hash.as_slice());
                                    is_last_merge_zero = false;
                                }
                            }
                            MergeValue::MergeWithZero {
                                base_node,
                                zero_bits,
                                zero_count,
                            } => {
                                sub_proof.push(0x51);
                                sub_proof.push(*zero_count);
                                sub_proof.extend(base_node.as_slice());
                                sub_proof.extend(zero_bits.as_slice());
                                is_last_merge_zero = false;
                            }
                            #[cfg(feature = "trie")]
                            _ => {}
                        };
                    }
                }
                OpCodeContext::O { key, height, n } => {
                    if match_any_sub_key(key, height, &sub_keys) {
                        if is_last_merge_zero {
                            let last_n = *sub_proof.last().unwrap();
                            if last_n == 0 || (last_n as u16 + n as u16) > 256 {
                                return Err(Error::CorruptedProof);
                            }
                            *sub_proof.last_mut().unwrap() = last_n.wrapping_add(n);
                        } else {
                            sub_proof.push(0x4F);
                            sub_proof.push(n);
                            is_last_merge_zero = true;
                        }
                    }
                }
            }
            Ok(())
        };
        self.compute_root_inner::<H, _>(leaves, &mut callback)?;
        Ok(CompiledMerkleProof(sub_proof))
    }

    pub fn compute_root<H: Hasher + Default>(&self, leaves: Vec<(H256, H256)>) -> Result<H256> {
        self.compute_root_inner::<H, _>(leaves, |_| Ok(()))
    }

    pub fn verify<H: Hasher + Default>(
        &self,
        root: &H256,
        leaves: Vec<(H256, H256)>,
    ) -> Result<bool> {
        let calculated_root = self.compute_root::<H>(leaves)?;
        Ok(&calculated_root == root)
    }
}

impl From<CompiledMerkleProof> for Vec<u8> {
    fn from(proof: CompiledMerkleProof) -> Vec<u8> {
        proof.0
    }
}
