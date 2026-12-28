import { CkbSmt, ckb_blake2b_256, verify_proof } from "sparse-merkle-tree-wasm";
import { ZERO_HASH } from "../src/misc";

beforeAll(async () => {
    // await init();
});

test("ckbs smt", () => {
    const smt = new CkbSmt();

    const k1 = ckb_blake2b_256("aaa");
    const v1 = ckb_blake2b_256("123aa");

    const k2 = ckb_blake2b_256("bbb");
    const v2 = ckb_blake2b_256(new Uint8Array([0xaa, 0xbb, 0xcc]));

    const k3 = ckb_blake2b_256("ccc");
    const v3 = ckb_blake2b_256("232cc");

    smt.update(k1, v1);

    smt.update(k2, v2);
    const root2 = smt.root();

    smt.update(k3, v3);
    const root3 = smt.root();

    let proof = smt.get_proof([k1, k3]);

    console.assert(verify_proof(root2, proof, [[k1, v1], [k3, ZERO_HASH]]));
    console.assert(verify_proof(root3, proof, [[k1, v1], [k3, v3]]));
});

test("invalid inputs leave the tree usable", () => {
    const smt = new CkbSmt();
    const key = ckb_blake2b_256("key");
    const value = ckb_blake2b_256("value");
    smt.update(key, value);
    const root = smt.root();
    const proof = smt.get_proof([key]);

    const wrongLength = Object.defineProperty(new Uint8Array(31), "length", { value: 32 });
    const invalid: any[] = [
        new Uint8Array(31), new Uint8Array(33), new Int8Array(32),
        wrongLength, { length: 32 }, null, undefined,
    ];
    for (const bad of invalid) {
        expect(() => smt.update(bad, value)).toThrow(/Uint8Array/);
        expect(() => smt.update(key, bad)).toThrow(/Uint8Array/);
        expect(() => smt.get_proof([bad])).toThrow(/Uint8Array/);
        expect(() => verify_proof(bad, proof, [[key, value]])).toThrow(/Uint8Array/);
        expect(() => verify_proof(root, proof, [[key, bad]])).toThrow(/Uint8Array/);
    }
    expect(() => ckb_blake2b_256({})).toThrow(/Uint8Array/);
    expect(() => verify_proof(root, {} as any, [])).toThrow(/Uint8Array/);
    for (const bad of [null, {}, [key], [key, value, key]]) {
        expect(() => verify_proof(root, proof, [bad])).toThrow(/array|pair/);
    }
    expect(() => smt.get_proof([])).toThrow(/Empty keys/);
    expect(() => smt.get_proof([key, value, key])).toThrow(/Corrupted proof/);
    expect(() => verify_proof(root, proof, [[key, value], [key, key]])).toThrow(/Corrupted proof/);
    expect(smt.root()).toEqual(root);
    expect(verify_proof(root, proof, [[key, value]])).toBe(true);
    expect(verify_proof(root, proof, [[key, key]])).toBe(false);
    smt.free();
});

test("sparse arrays and throwing accessors fail without invalidating the tree", () => {
    const smt = new CkbSmt();
    const key = new Uint8Array(32);
    const proof = smt.get_proof([key]);
    const huge = new Array(0xffffffff);
    expect(() => smt.get_proof(huge)).toThrow("Array too large");
    expect(() => verify_proof(key, proof, huge)).toThrow("Array too large");
    const sparse = new Array(100);
    sparse[0] = key;
    expect(() => smt.get_proof(sparse)).toThrow(/dense array/);
    sparse[0] = [key, key];
    expect(() => verify_proof(key, proof, sparse)).toThrow(/dense array/);
    const inherited = Object.setPrototypeOf([key, ,], [key, key]);
    expect(() => verify_proof(key, proof, [inherited])).toThrow(/dense array/);
    const keys = [key, key];
    Object.defineProperty(keys, 1, { get() { throw new Error("getter failed"); } });
    expect(() => smt.get_proof(keys)).toThrow("getter failed");
    smt.update(key, key);
    expect(verify_proof(smt.root(), proof, [[key, key]])).toBe(true);
    smt.free();
});
