# AGENTS.md — `zlimb`

Crate-local operating guide for `zlimb` (shared ecosystem rules live in root
`AGENTS.md`, `RULES.md`, and `CONTRIBUTING.md`). User-facing scope and examples
live in `README.md`; this file does not repeat them.

---

## Scope & Tooling Quick Start

`zlimb` owns bounded fixed-width unsigned (`Uint<L>`) and two's-complement
signed (`Sint<L>`) multi-limb integer arithmetic over uniform little-endian
`[u64; L]` storage for every `L >= 2`, together with stateless `const fn` limb
primitives. Arbitrary precision, finite-field/Montgomery arithmetic, primality
validators, lattice linear algebra, and SIMD dispatch are out of scope.

Run all build, test, and benchmark commands on a remote compute node (`U1`):

- `just doctor` — verify required tools and MSRV (`1.89`, Edition 2024).
- `just test [ARGS]` — run unit, oracle, const-eval, and zero-alloc tests.
- `just validate` / `just validate <check>` — full PR gate or one check
  (`lint`, `doc`, `deps`, `features`, `coverage`, `msrv`, `cross`, `package`).
- `just bench <mode> [ARGS]` — Criterion algorithm benchmarks (run under
  `etale-bench`, pinned to `ETALE_CORE`, per `B2`).

---

## Closed Public Module Surface (`A1`, `A2`)

| Module | Holds |
| --- | --- |
| crate root | Re-exports `Uint` and `Sint` (canonical paths `zlimb::Uint`, `zlimb::Sint`) |
| `limb` | Stateless `const fn` unsigned limb primitives (`adc`, `sbb`, `mac`, `widening_mul`, fixed-array carry/borrow/word-mul/div helpers, `schoolbook_mul_into`) |
| `internals` | Feature-gated (`internals`), visibility-only facade (`K5`) exposing alternative algorithm variants for benchmarking; no stability guarantee |

- Stable APIs expose no algorithm-selection flags, thresholds, or backend facts (`A2`).
- Neither `Uint<L>` nor `Sint<L>` implements `core::ops` arithmetic or bitwise
  operator traits.

---

## Error Classification (`A3`)

| Check | Class |
| --- | --- |
| Invalid type-level limb width (`L < 2`, `L > u32::MAX / 64`, `W != 2 * L`, `W < L`, `N > L`) | Compile-time `const` assertion |
| Exact-width byte buffer length mismatch (`from_le_bytes`, `to_le_bytes_into`) or undersized slice output (`limb::schoolbook_mul_into`) | Panic naming the operation and offending length |
| Arithmetic overflow, underflow, negation/abs of `Sint::MIN`, shift count `>= BITS` on `checked_shl`/`checked_shr`, division by zero, `Sint::MIN / -1`, inexact division, failed narrowing/conversion, negative `checked_isqrt`, `Sint::checked_gcd(MIN, MIN | 0)` | `Option::None` |

---

## Domain Invariants

- **Uniform storage, no cap:** `Uint<L>` and `Sint<L>` store `[u64; L]` in
  little-endian limb order for every `L >= 2`, with no internal upper cap and
  no power-of-two restriction. Width sets are consumer policy.
- **Portable MSRV 1.89:** No `carrying_add`/`borrowing_sub`/`carrying_mul`
  intrinsics (1.91+), no `const trait`, no `generic_const_exprs`. Use portable
  `u128` widening.
- **No `unsafe`, `no_std`, zero runtime deps:** Library root uses
  `#![no_std]` and `#![forbid(unsafe_code)]`; `[dependencies]` is empty.
- **Variable-time:** Operations are variable-time and unsuitable for secret
  data.
- **Zero allocation (`A4`):** Verified by `tests/zero_alloc.rs` under a
  counting global allocator (including canonical decimal `Display` across wide
  widths).
- **Independent oracle:** `tests/oracle.rs` verifies arithmetic against an
  independent bit-serial reference implementation and `u128`/`i128` at `L = 2`
  plus `proptest` algebraic identities (`q * d + r == n && r < d`).
- **Coverage (`U7`):** `COV_IGNORE` is empty; every library line counts toward
  the `>= 95%` line coverage gate.
