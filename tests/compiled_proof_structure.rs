use sparse_merkle_tree::{
    blake2b::Blake2bHasher,
    default_store::DefaultStore,
    error::Error,
    merge::{hash_base_node, merge as merge_values, MergeValue},
    CompiledMerkleProof, MerkleProof, SparseMerkleTree, H256,
};

type SMT = SparseMerkleTree<Blake2bHasher, H256, DefaultStore<H256>>;

fn key(low_byte: u8) -> H256 {
    let mut bytes = [0u8; 32];
    bytes[0] = low_byte;
    bytes.into()
}

#[test]
fn rejects_same_side_merge_at_height_one() {
    // Both pairs fork at height 0 but have the same bit at height 1.
    for (left, right) in [(key(0), key(1)), (key(2), key(3))] {
        let value_left = [0xaa; 32].into();
        let value_right = [0xbb; 32].into();
        let leaves = vec![(left, value_left), (right, value_right)];
        let mut tree = SMT::default();
        tree.update(left, value_left).unwrap();
        tree.update(right, value_right).unwrap();

        let valid = tree
            .merkle_proof(vec![left, right])
            .unwrap()
            .compile(vec![left, right])
            .unwrap();
        assert_eq!(
            valid.compute_root::<Blake2bHasher>(leaves.clone()),
            Ok(*tree.root())
        );

        let malformed = CompiledMerkleProof(vec![
            0x4c, 0x4f, 0x01, // first leaf, then climb to height 1
            0x4c, 0x4f, 0x01, // second leaf, then climb to height 1
            0x48, // merge two nodes on the same side
            0x4f, 0xfe, // climb to root
        ]);
        assert_eq!(left.parent_path(1), right.parent_path(1));
        assert_eq!(left.get_bit(1), right.get_bit(1));
        assert_eq!(
            malformed.compute_root::<Blake2bHasher>(leaves.clone()),
            Err(Error::CorruptedProof)
        );
        assert_eq!(
            malformed.verify::<Blake2bHasher>(tree.root(), leaves),
            Err(Error::CorruptedProof)
        );
    }
}

#[test]
fn accepts_opposite_side_merge_at_height_one() {
    let left = key(0);
    let right = key(2);
    let value_left = [0xaa; 32].into();
    let value_right = [0xbb; 32].into();
    let mut tree = SMT::default();
    tree.update(left, value_left).unwrap();
    tree.update(right, value_right).unwrap();

    let proof = CompiledMerkleProof(vec![
        0x4c, 0x4f, 0x01, // first leaf, then climb to height 1
        0x4c, 0x4f, 0x01, // second leaf, then climb to height 1
        0x48, // merge opposite sides at height 1
        0x4f, 0xfe, // climb to root
    ]);
    assert_ne!(left.get_bit(1), right.get_bit(1));
    assert_eq!(
        proof.compute_root::<Blake2bHasher>(vec![(left, value_left), (right, value_right)]),
        Ok(*tree.root())
    );
}

#[test]
fn rejects_duplicate_keys_before_proof_generation() {
    let tree = SMT::default();
    for keys in [
        vec![key(0); 2],
        vec![key(1), key(2), key(1)],
        vec![key(0); 258],
    ] {
        assert_eq!(tree.merkle_proof(keys), Err(Error::CorruptedProof));
    }
    assert_eq!(tree.merkle_proof(vec![]), Err(Error::EmptyKeys));
    assert!(tree.merkle_proof(vec![key(1), key(0)]).is_ok());
}

#[test]
fn rejects_duplicate_leaf_keys() {
    let leaf = (key(0), [0xaa; 32].into());
    let leaves = vec![leaf, leaf];
    let malformed = CompiledMerkleProof(vec![
        0x4c, 0x4c, 0x48, // merge the same key with itself at height 0
        0x4f, 0xff, // climb to root
    ]);
    assert_eq!(
        malformed.compute_root::<Blake2bHasher>(leaves),
        Err(Error::CorruptedProof)
    );
}

#[test]
fn refuses_to_compile_duplicate_leaf_keys() {
    let key = key(0);
    assert_eq!(
        MerkleProof::new(vec![H256::zero(); 2], vec![])
            .compile(vec![key; 2])
            .unwrap_err(),
        Error::CorruptedProof
    );
}

#[test]
fn rejects_q_sibling_with_zero_bits_at_or_above_height() {
    let leaf_key = key(1);
    let value: H256 = [0xaa; 32].into();
    let mut tree = SMT::default();
    tree.update(leaf_key, value).unwrap();
    let base_node = hash_base_node::<Blake2bHasher>(0, &leaf_key.parent_path(0), &value);

    // Q at height 0 uses the real leaf's base node as a MergeWithZero sibling
    // whose zero_bits claims the leaf bit at height 0 was folded. A sibling
    // at height 0 cannot have zero_bits at or above height 0.
    let mut forged = vec![0x4c, 0x51, 0x00];
    forged.extend_from_slice(base_node.as_slice());
    forged.extend_from_slice(leaf_key.as_slice());
    forged.push(0x4f);
    forged.push(0xff);
    assert!(leaf_key.get_bit(0));
    assert_eq!(
        CompiledMerkleProof(forged)
            .verify::<Blake2bHasher>(tree.root(), vec![(leaf_key, H256::zero())]),
        Err(Error::CorruptedProof)
    );
}

#[test]
fn rejects_q_sibling_with_invalid_zero_count_after_wraparound() {
    let left = key(1);
    let right = key(2);
    let left_value: H256 = [0xaa; 32].into();
    let right_value: H256 = [0xbb; 32].into();
    let mut tree = SMT::default();
    tree.update(left, left_value).unwrap();
    tree.update(right, right_value).unwrap();

    // The honest compiled proof reaches the root through this MergeWithZero:
    // base height 2, zero_bits 0, zero_count 254.
    let left_node = merge_values::<Blake2bHasher>(
        0,
        &left.parent_path(0),
        &MergeValue::zero(),
        &MergeValue::from_h256(left_value),
    );
    let right_node = merge_values::<Blake2bHasher>(
        0,
        &right.parent_path(0),
        &MergeValue::from_h256(right_value),
        &MergeValue::zero(),
    );
    let merged = merge_values::<Blake2bHasher>(1, &left.parent_path(1), &left_node, &right_node);
    let base_node =
        hash_base_node::<Blake2bHasher>(2, &left.parent_path(2), &merged.hash::<Blake2bHasher>());

    // Q at height 0 supplies zero_count 254: it wraps back to 254 after the
    // remaining 255 zero merges, while zero_bits is zero and passes the
    // height bit check. The count is not in [1, height].
    let mut forged = vec![0x4c, 0x51, 0xfe];
    forged.extend_from_slice(base_node.as_slice());
    forged.extend_from_slice(&[0u8; 32]);
    forged.push(0x4f);
    forged.push(0xff);
    assert_eq!(
        CompiledMerkleProof(forged)
            .verify::<Blake2bHasher>(tree.root(), vec![(left, H256::zero())]),
        Err(Error::CorruptedProof)
    );
}

#[test]
fn rejects_q_sibling_with_high_zero_bits_and_valid_zero_count() {
    let leaf_key = key(0xaa);
    let value: H256 = [0xbb; 32].into();
    let mut tree = SMT::default();
    tree.update(leaf_key, value).unwrap();
    let base_node = hash_base_node::<Blake2bHasher>(0, &leaf_key.parent_path(0), &value);

    // At height 1 zero_count 1 is valid, but zero_bits has bits at or above
    // height 1. Both conditions are required to reject the forged sibling.
    let mut forged = vec![0x4c, 0x4f, 0x01, 0x51, 0x01];
    forged.extend_from_slice(base_node.as_slice());
    forged.extend_from_slice(leaf_key.as_slice());
    forged.push(0x4f);
    forged.push(0xfe);
    assert!(!leaf_key.get_bit(0));
    assert!(leaf_key.get_bit(1));
    assert_eq!(
        CompiledMerkleProof(forged)
            .verify::<Blake2bHasher>(tree.root(), vec![(leaf_key, H256::zero())]),
        Err(Error::CorruptedProof)
    );
}
