> [!WARNING]
> This library was made with the help of AI. Audit the code yourself, or with
> your own agent before using.

> [!WARNING]
> `zlimb` arithmetic is **variable-time** and makes no constant-time
> guarantee. Do not use it for secret or cryptographic data.

# zlimb

`zlimb` provides fixed-width unsigned (`Uint<L>`) and two's-complement signed
(`Sint<L>`) multi-limb integers over uniform little-endian `[u64; L]` storage
for every limb count `L >= 2`.

| Property | Contract |
| --- | --- |
| Storage | Uniform little-endian `[u64; L]` for every `L >= 2`, with no upper width cap and no power-of-two restriction. |
| Posture | `#![no_std]`, zero runtime dependencies, zero heap allocation, `#![forbid(unsafe_code)]`, Edition 2024, MSRV 1.89. |
| Checked arithmetic | No arithmetic or bitwise operators (`+`, `-`, `*`, `/`, etc.). Fallible operations return `Option`; division by zero and `Sint::MIN / -1` return `None`. |
| Division & number theory | Single-pass checked quotient+remainder (unsigned, signed truncating, signed floor), verified narrowing exact division, integer square root (`isqrt`), and `gcd`. |
| Transient primitives | `const fn` carry chains, widening multiplication (`L×L → 2L`), word multiplication with carry, and signed `L`-limb × `i64` widening products. |
| Conversions & formatting | Checked primitive and width conversions, little-endian byte encode/decode, IEEE-754 round-to-nearest-ties-to-even `to_f64_lossy`, and allocation-free canonical decimal `Display`. |

## Out of Scope

`zlimb` is strictly a bounded, fixed-width integer foundation:

- No arbitrary-precision or heap-allocating integer types.
- No finite-field arithmetic, Montgomery reduction, modular inverses, or prime
  validators.
- No SIMD dispatch or target-specific `unsafe` kernels.
- No lattice linear algebra or coding-theory structures.

## Installation

The minimum supported Rust version is **1.89** (Edition 2024). Add as a Cargo
dependency:

```toml
[dependencies]
zlimb = "0.1.0"
```

## Quick Start

```rust
use zlimb::{Sint, Uint};

// 256-bit unsigned arithmetic in const context.
const A: Uint<4> = Uint::from_u128(1u128 << 100);
const B: Uint<4> = Uint::from_u64(3);
const Q_AND_R: (Uint<4>, Uint<4>) = A.checked_div_rem(B).unwrap();

assert_eq!(Q_AND_R.1, Uint::from_u64(1));

// Exact widening multiply and verified narrowing exact division.
let x = Sint::<2>::from_i128(i128::MAX);
let y = Sint::<2>::from_i128(-7);
let prod: Sint<4> = x.widening_mul(y);
let back: Sint<2> = prod.checked_div_exact_narrow(Sint::<4>::from_i128(-7)).unwrap();
assert_eq!(back, x);
```

## Features

| Feature | Effect |
| --- | --- |
| default | Empty (`#![no_std]`, zero runtime dependencies). |
| `internals` | Visibility-only facade of internal algorithm variants for benchmarking and verification. No stability guarantee. |

## Performance

[BENCHMARKS.md](BENCHMARKS.md) records public-API timings against non-copyleft
in-process Rust competitors (`ruint`, `bnum`, `crypto-bigint`, `ethnum`) and an
out-of-process GMP reference, including input contracts and reproduction steps.

## Building & Validation

Use `just` for verification (`just --list` shows every recipe):

```sh
just test            # run the full test suite (including independent oracle)
just validate        # run lint, deps, doc, features, coverage (>=95%), msrv
just validate msrv   # verify compilation and const-eval tests on rustc 1.89
```

Contributor rules and error classification live in [AGENTS.md](AGENTS.md).

## License

MIT — see [LICENSE](LICENSE).
