# Benchmarks

Public API timings for `zlimb` alongside non-copyleft in-process Rust competitors (`ruint`, `bnum`, `crypto-bigint`, `ethnum`) and an out-of-tree external GMP 6.3.0 baseline.

## How to Read These Results

- Host order in every numeric cell: **Willow Cove / Golden Cove** (`-` means not measured or unsupported).
- Direction: lower `ns/op` is better. Units appear in column headers only.
- Cells report medians per operation from one exclusive `precision` session per host.
- All Rust implementations execute in-process in a single Criterion binary over identical deterministic 64-element batches (`SplitMix64`) with pre-timing answer equality checks.
- GMP 6.3.0 (`LGPL-3.0+` / `GPL-2.0+`) was built and timed strictly out-of-tree over the same deterministic batches in the same pinned exclusive session; no copyleft source code, bindings, APIs, or binaries live in this repository.

## Hosts & Provenance

| Microarchitecture | CPU Model | OS | Rust | Revision | C Compiler | Pinned Core |
| --- | --- | --- | --- | --- | --- | ---: |
| Tiger Lake (Willow Cove) | Intel Core i5-1135G7 | Linux 7.2.7 | 1.100.1 | `0.1.0` (`v0`) | GCC 16.2.1 | 3 |
| Alder Lake P-core (Golden Cove) | Intel Core i7-12700K | Linux 7.2.6 | 1.100.1 | `0.1.0` (`v0`) | GCC 16.2.1 | 8 |
| ARMv9-A (aarch64) | - | - | - | - | - | - |

| Competitor | Version | License | Scope |
| --- | --- | --- | --- |
| `ruint` | 1.17.2 | MIT | Const-generic unsigned (`Uint<BITS, LIMBS>`); `root` requires `std` |
| `bnum` | 0.13.0 | MIT OR Apache-2.0 | Const-generic unsigned (`BUint<L>`) and signed (`BInt<L>`); `div_rem`/`sqrt`/`gcd` via `numtraits` |
| `crypto-bigint` | 0.7.12 | MIT OR Apache-2.0 | Const-generic unsigned (`Uint<L>`) and signed (`Int<L>`); `_vartime` methods used for variable-time parity |
| `ethnum` | 1.5.3 | MIT OR Apache-2.0 | Fixed 256-bit only (`U256`, `I256`) |
| GMP | 6.3.0 | LGPL-3.0+ / GPL-2.0+ | Strictly out-of-tree external C reference only (never in repository or Cargo build) |

---

## Unsigned Arithmetic (`ns/op`)

### Checked Addition (`checked_add`)

Non-overflowing `L`-limb additions exercising the full carry chain.

| Width | `zlimb` (`ns/op`) | `ruint` (`ns/op`) | `bnum` (`ns/op`) | `crypto-bigint` (`ns/op`) | `ethnum` (`ns/op`) | GMP 6.3.0 (`ns/op`) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 128-bit (`L = 2`) | 2.24 / 1.11 | 2.29 / 1.11 | 2.35 / 1.13 | 2.86 / 1.34 | - / - | 4.44 / 1.56 |
| 256-bit (`L = 4`) | 4.32 / 2.12 | 4.30 / 2.11 | 4.30 / 2.05 | 4.68 / 2.08 | 4.16 / 1.72 | 4.16 / 1.92 |
| 512-bit (`L = 8`) | 8.38 / 3.73 | 8.35 / 3.80 | 9.74 / 4.40 | 9.91 / 3.71 | - / - | 4.83 / 2.52 |
| 1024-bit (`L = 16`) | 16.21 / 8.34 | 15.16 / 7.30 | 20.51 / 10.48 | 20.32 / 9.64 | - / - | 7.64 / 3.67 |

### Widening Multiplication (`L × L → 2L`)

| Width | `zlimb` (`ns/op`) | `ruint` (`ns/op`) | `bnum` (`ns/op`) | `crypto-bigint` (`ns/op`) | GMP 6.3.0 (`ns/op`) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 128-bit (`L = 2`) | 4.68 / 1.83 | 10.14 / 5.01 | 4.14 / 1.61 | 4.24 / 1.60 | 9.22 / 6.30 |
| 256-bit (`L = 4`) | 15.78 / 6.38 | 28.52 / 12.93 | 15.81 / 6.67 | 16.08 / 7.02 | 24.66 / 11.46 |
| 512-bit (`L = 8`) | 67.29 / 32.25 | 86.08 / 44.91 | 70.20 / 32.50 | 67.59 / 32.47 | 69.19 / 33.24 |
| 1024-bit (`L = 16`) | 267.03 / 125.55 | 306.56 / 135.45 | 282.89 / 127.31 | 291.02 / 133.62 | 231.11 / 115.18 |

### Widening Squaring (`L × L → 2L`)

Neither `ruint` nor `bnum` exposes a dedicated widening square API; both are measured as `widening_mul(x, x)`.

| Width | `zlimb` (`ns/op`) | `ruint` `widening_mul` (`ns/op`) | `bnum` `widening_mul` (`ns/op`) | `crypto-bigint` (`ns/op`) |
| --- | ---: | ---: | ---: | ---: |
| 128-bit (`L = 2`) | 3.69 / 1.23 | 9.53 / 5.01 | 3.26 / 1.29 | 3.22 / 1.14 |
| 256-bit (`L = 4`) | 10.37 / 4.02 | 27.45 / 12.74 | 14.29 / 6.16 | 9.39 / 3.60 |
| 512-bit (`L = 8`) | 50.72 / 25.96 | 83.63 / 44.49 | 66.69 / 31.17 | 33.26 / 16.01 |
| 1024-bit (`L = 16`) | 228.20 / 108.67 | 304.12 / 134.37 | 279.95 / 126.65 | 176.69 / 87.14 |

### 256-Bit Checked Multiplication (`128b × 128b → 256b`, non-overflowing)

| Width | `zlimb` (`ns/op`) | `ruint` (`ns/op`) | `bnum` (`ns/op`) | `ethnum` (`ns/op`) |
| --- | ---: | ---: | ---: | ---: |
| 256-bit (`L = 4`) | 9.25 / 4.09 | 14.35 / 6.78 | 11.17 / 4.98 | 12.79 / 5.15 |

### Single-Pass Division & Remainder (`L`-limb ÷ `L/2`-limb)

| Width | `zlimb` (`ns/op`) | `ruint` (`ns/op`) | `bnum` (`ns/op`) | `crypto-bigint` vt (`ns/op`) | `ethnum` (`ns/op`) | GMP 6.3.0 (`ns/op`) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 128b ÷ 64b (`L = 2`) | 5.26 / 3.33 | 18.53 / 7.72 | 7.54 / 4.27 | 70.75 / 33.31 | - / - | 15.69 / 8.41 |
| 256b ÷ 128b (`L = 4`) | 45.17 / 20.94 | 40.16 / 16.28 | 61.28 / 28.39 | 162.94 / 87.87 | 38.25 / 17.55 | 32.69 / 14.08 |
| 512b ÷ 256b (`L = 8`) | 102.31 / 50.62 | 98.09 / 48.28 | 150.94 / 70.83 | 275.83 / 145.79 | - / - | 79.33 / 35.59 |
| 1024b ÷ 512b (`L = 16`) | 267.77 / 127.19 | 234.14 / 131.12 | 440.28 / 224.11 | 547.23 / 307.81 | - / - | 168.51 / 86.55 |

### Verified Narrowing Exact Division (`2N`-limb ÷ `N`-limb → `N`-limb)

Mixed odd and even divisors. `zlimb` uses single-pass verified 2-adic/Hensel lifting; `ruint`, `bnum`, and `crypto-bigint` have no narrowing exact-division API and are measured as `div_rem` plus zero-remainder and upper-limb checks; GMP 6.3.0 uses its pre-allocated exact-division routine (**unverified**: assumes exact divisibility without checking remainder).

| Shape | `zlimb` (`ns/op`) | `ruint` `div_rem` (`ns/op`) | `bnum` `div_rem` (`ns/op`) | `crypto-bigint` vt (`ns/op`) | GMP 6.3.0 unverified (`ns/op`) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 256b ÷ 128b → 128b (`4 → 2`) | 29.79 / 13.85 | 41.42 / 17.33 | 62.31 / 29.28 | 166.84 / 87.53 | 38.55 / 19.84 |
| 512b ÷ 256b → 256b (`8 → 4`) | 68.45 / 32.27 | 97.01 / 45.84 | 153.37 / 71.42 | 271.25 / 147.01 | 52.47 / 25.94 |
| 1024b ÷ 512b → 512b (`16 → 8`) | 167.09 / 80.85 | 233.28 / 128.92 | 443.89 / 227.86 | 547.31 / 307.70 | 103.47 / 43.68 |

### Integer Square Root (`isqrt`)

| Width | `zlimb` (`ns/op`) | `ruint` `root(2)` (`ns/op`) | `bnum` `sqrt` (`ns/op`) | `crypto-bigint` vt (`ns/op`) | GMP 6.3.0 (`ns/op`) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 128-bit (`L = 2`) | 29.56 / 15.87 | 164.70 / 85.60 | 33.56 / 13.89 | 49.23 / 20.86 | 21.99 / 6.93 |
| 256-bit (`L = 4`) | 198.27 / 107.23 | 355.61 / 185.36 | 580.69 / 303.56 | 181.38 / 93.29 | 73.93 / 32.91 |
| 512-bit (`L = 8`) | 436.16 / 229.25 | 856.72 / 447.70 | 1,545.84 / 758.59 | 475.86 / 248.22 | 133.73 / 58.43 |
| 1024-bit (`L = 16`) | 1,142.27 / 583.70 | 2,512.03 / 1,319.62 | 4,819.69 / 2,509.22 | 1,030.33 / 531.91 | 286.60 / 134.38 |

### Greatest Common Divisor (`gcd`)

| Width | `zlimb` (`ns/op`) | `ruint` (`ns/op`) | `bnum` (`ns/op`) | `crypto-bigint` vt (`ns/op`) | GMP 6.3.0 (`ns/op`) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 128-bit (`L = 2`) | 398.50 / 221.52 | 498.34 / 272.11 | 617.50 / 341.33 | 1,619.84 / 963.17 | 313.98 / 182.36 |
| 256-bit (`L = 4`) | 1,401.00 / 694.42 | 1,176.78 / 673.83 | 1,858.44 / 1,084.16 | 3,469.69 / 2,131.88 | 1,175.80 / 574.26 |
| 512-bit (`L = 8`) | 3,545.00 / 1,755.78 | 3,066.09 / 1,762.03 | 8,451.41 / 4,621.25 | 7,798.91 / 4,620.00 | 3,158.54 / 1,793.16 |
| 1024-bit (`L = 16`) | 8,269.38 / 4,001.56 | 11,342.03 / 5,902.97 | 34,507.81 / 18,253.12 | 21,384.38 / 12,871.88 | 7,046.10 / 4,217.46 |

---

## Signed Arithmetic & Formatting (`ns/op`)

### Signed 256-Bit Truncating Division & Remainder (`256b ÷ 128b`)

| Width | `zlimb::Sint<4>` (`ns/op`) | `bnum::BInt<4>` (`ns/op`) | `crypto-bigint::Int<4>` vt (`ns/op`) | `ethnum::I256` (`ns/op`) |
| --- | ---: | ---: | ---: | ---: |
| 256-bit (`L = 4`) | 55.94 / 27.58 | 160.81 / 87.44 | 178.55 / 94.08 | 38.50 / 17.39 |

### Allocation-Free Canonical Decimal `Display`

Formatted into a fixed pre-allocated stack buffer (zero heap allocations). `crypto-bigint::Uint::Display` formats uppercase hexadecimal rather than decimal and is excluded. GMP 6.3.0 formats via its low-level base-10 limb conversion plus ASCII digit formatting.

| Width | `zlimb` (`ns/op`) | `ruint` (`ns/op`) | `bnum` (`ns/op`) | `ethnum` (`ns/op`) | GMP 6.3.0 (`ns/op`) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 256-bit (`L = 4`) | 203.03 / 113.56 | 311.23 / 151.52 | 350.97 / 167.22 | 602.67 / 314.80 | 233.17 / 130.16 |
| 1024-bit (`L = 16`) | 1,366.27 / 720.59 | 2,410.00 / 1,047.11 | 3,950.47 / 1,849.69 | - / - | 1,316.45 / 734.81 |

---

## Unstable Cells

| Host | Operation | Note |
| --- | --- | --- |
| Willow Cove | 128-bit GCD (`L = 2`) | Paired verification rounds exhibited elevated run-to-run drift; table reports the full-suite median. |
| Golden Cove | 128-bit GCD (`L = 2`) | Paired verification rounds exhibited elevated run-to-run drift; table reports the full-suite median. |

## Caveats & Measurement Details

- **Aggregation & sampling:** Rust benchmarks use Criterion 0.8 (`--sample-size 40`, 0.4 s warmup, 1.0 s measurement) reporting the middle estimate divided by batch size (`64`). External GMP 6.3.0 timings report the median of 11 timed rounds after 1 warmup round using monotonic raw clock timing.
- **Isolation:** Both harnesses ran sequentially inside one exclusive target-side benchmark lock session per host, pinned to isolated CPU core 3 (Willow Cove) or core 8 (Golden Cove) with ASLR disabled (`setarch -R`).
- **Compiler flags:** Rust compiled with `--profile bench` (`opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, default target-cpu). The out-of-tree C reference was compiled with GCC 16.2.1 (`-O3 -march=native -DNDEBUG`) against system GMP 6.3.0.
- **Contract differences:**
  - `zlimb` is variable-time and `#![forbid(unsafe_code)]`; `crypto-bigint` is constant-time by default (its `_vartime` methods were selected wherever available for variable-time parity).
  - GMP 6.3.0 uses target-specific x86-64 hand-written assembly and its exact-division baseline does not verify exact divisibility.
  - `ruint::Uint::root(2)` requires `std`; `zlimb::Uint::isqrt` is `no_std` and `const fn`.
  - `ARMv9-A (aarch64)` was unreachable during measurement and is listed as unverified (`-`).
- **Reproduction:**
  ```sh
  cargo bench --bench competitors --no-run
  # Run the built Criterion binary under the target benchmark lock with `setarch -R` and `taskset -c "$ETALE_CORE"`.
  ```
