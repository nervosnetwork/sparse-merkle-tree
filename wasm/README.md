# Sparse Merkle Tree WASM

This project compiles the Rust implementation of a Sparse Merkle Tree into WebAssembly (WASM), making it accessible for JavaScript/TypeScript applications.

## Build

Currently, both Node.js and web environments are supported. Developers can choose the appropriate build target:

```sh
make build-nodejs
```

or

```sh
make build-web
```

## Run Web Example

```sh
make run-example
```

The demo page does not include a UI. Instead, it automatically runs SMT-related scripts after loading.

## Usage

Keys, values and roots must be 32-byte `Uint8Array` instances. Pass a dense
array of distinct keys to `get_proof`. For `verify_proof`, pass the proof as
a `Uint8Array` and the leaves as an array of `[key, value]` pairs with distinct
keys. Invalid inputs throw a JavaScript error. A well-formed proof that
computes a different root returns `false`.

* **Contract test example**: See line 48 in `tests/tests/smt-ckb.test.ts`
* **Web example**: See line 12 in `examples/index.html`
