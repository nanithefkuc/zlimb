# Benchmarks

Public API timings for `zlimb` alongside non-copyleft in-process Rust
competitors (`ruint`, `bnum`, `crypto-bigint`, `ethnum`) and an out-of-process
external GMP reference.

## How to Read These Results

- Direction: lower `ns/op` is better.
- Cells report medians per operation (`-` means the library does not provide
  that operation or width).
- All Rust implementations execute in-process in a single Criterion binary over
  identical deterministic 64-element batches (`SplitMix64`) with pre-timing
  answer equality checks.
- GMP executes in a separate C binary (`external/bench-gmp/gmp_compare.c`) over
  the same deterministic batches in the same pinned exclusive session; GMP is
  copyleft (`LGPL-3.0+` / `GPL-2.0+`) and never enters `zlimb`'s Cargo build or
  published package.

## Hosts & Provenance

| Host | Microarchitecture | CPU | OS | Rust | C Compiler | Pinned Core |
| --- | --- | --- | --- | --- | --- | ---: |
| Tiger Lake | Intel Tiger Lake (x86-64) | Intel Core i5-1135G7 | Linux 7.2.7 | 1.100.1 | GCC 16.2.1 | 3 |

| Competitor | Version | License | Scope |
| --- | --- | --- | --- |
| `ruint` | 1.17.2 | MIT | Const-generic unsigned (`Uint<BITS, LIMBS>`); `root` requires `std` |
| `bnum` | 0.13.0 | MIT OR Apache-2.0 | Const-generic unsigned (`BUint<L>`) and signed (`BInt<L>`); `div_rem`/`sqrt`/`gcd` via `numtraits` |
| `crypto-bigint` | 0.7.12 | MIT OR Apache-2.0 | Const-generic unsigned (`Uint<L>`) and signed (`Int<L>`); `_vartime` methods used for variable-time parity |
| `ethnum` | 1.5.3 | MIT OR Apache-2.0 | Fixed 256-bit only (`U256`, `I256`) |
| GMP (`mpn`/`mpz`) | 6.3.0 | LGPL-3.0+ / GPL-2.0+ | External C reference only (`external/bench-gmp/`, outside Cargo) |

---

## Unsigned Arithmetic (`ns/op`)

### Checked Addition (`checked_add`)

Non-overflowing `L`-limb additions exercising the full carry chain.

| Width | `zlimb` (`ns/op`) | `ruint` (`ns/op`) | `bnum` (`ns/op`) | `crypto-bigint` (`ns/op`) | `ethnum` (`ns/op`) | GMP `mpn` (`ns/op`) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 128-bit (`L = 2`) | 2.20 | 2.27 | 2.39 | 2.89 | - | 4.46 |
| 256-bit (`L = 4`) | 4.16 | 4.28 | 4.24 | 4.68 | 4.17 | 4.14 |
| 512-bit (`L = 8`) | 8.22 | 8.33 | 9.78 | 9.77 | - | 4.83 |
| 1024-bit (`L = 16`) | 17.43 | 15.08 | 20.39 | 20.11 | - | 7.68 |

### Widening Multiplication (`L × L → 2L`)

| Width | `zlimb` (`ns/op`) | `ruint` (`ns/op`) | `bnum` (`ns/op`) | `crypto-bigint` (`ns/op`) | `ethnum` (`ns/op`) | GMP `mpn` (`ns/op`) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 128-bit (`L = 2`) | 4.64 | 10.12 | 4.14 | 4.24 | - | 8.99 |
| 256-bit (`L = 4`) | 15.71 | 28.51 | 15.90 | 16.10 | - | 24.17 |
| 512-bit (`L = 8`) | 67.35 | 86.00 | 69.18 | 67.86 | - | 68.26 |
| 1024-bit (`L = 16`) | 268.05 | 306.56 | 282.94 | 290.61 | - | 230.93 |

### 256-Bit Checked Multiplication (`128b × 128b → 256b`, non-overflowing)

| Width | `zlimb` (`ns/op`) | `ruint` (`ns/op`) | `bnum` (`ns/op`) | `ethnum` (`ns/op`) |
| --- | ---: | ---: | ---: | ---: |
| 256-bit (`L = 4`) | 9.22 | 14.31 | 11.14 | 12.85 |

### Single-Pass Division & Remainder (`L`-limb ÷ `L/2`-limb)

| Width | `zlimb` (`ns/op`) | `ruint` (`ns/op`) | `bnum` (`ns/op`) | `crypto-bigint` vt (`ns/op`) | `ethnum` (`ns/op`) | GMP `mpn` (`ns/op`) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 128b ÷ 64b (`L = 2`) | 6.82 | 18.59 | 7.17 | 70.94 | - | 15.58 |
| 256b ÷ 128b (`L = 4`) | 44.93 | 40.76 | 61.26 | 164.13 | 38.42 | 32.84 |
| 512b ÷ 256b (`L = 8`) | 102.73 | 98.67 | 151.37 | 272.92 | - | 78.16 |
| 1024b ÷ 512b (`L = 16`) | 268.44 | 232.19 | 439.59 | 549.41 | - | 170.23 |

### Verified Narrowing Exact Division (`2N`-limb ÷ `N`-limb → `N`-limb)

Mixed odd and even divisors. `zlimb` uses verified 2-adic/Hensel lifting;
`ruint`, `bnum`, and `crypto-bigint` have no narrowing exact-division API and
are measured as `div_rem` plus zero-remainder and upper-limb checks; GMP uses
`mpz_divexact` on pre-allocated `mpz_t` (**unverified**: assumes exact
divisibility without checking remainder).

| Shape | `zlimb` (`ns/op`) | `ruint` `div_rem` (`ns/op`) | `bnum` `div_rem` (`ns/op`) | `crypto-bigint` vt (`ns/op`) | GMP `mpz_divexact` unverified (`ns/op`) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 256b ÷ 128b → 128b (`4 → 2`) | 32.59 | 41.73 | 62.27 | 168.08 | 37.80 |
| 512b ÷ 256b → 256b (`8 → 4`) | 76.17 | 96.11 | 154.01 | 271.23 | 53.57 |
| 1024b ÷ 512b → 512b (`16 → 8`) | 206.39 | 233.59 | 444.83 | 546.36 | 102.48 |

### Integer Square Root (`isqrt`)

| Width | `zlimb` (`ns/op`) | `ruint` `root(2)` (`ns/op`) | `bnum` `sqrt` (`ns/op`) | `crypto-bigint` vt (`ns/op`) | GMP `mpn_sqrtrem` (`ns/op`) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 128-bit (`L = 2`) | 29.55 | 161.31 | 33.55 | 47.93 | 21.73 |
| 256-bit (`L = 4`) | 199.31 | 363.69 | 575.31 | 181.67 | 73.92 |
| 512-bit (`L = 8`) | 447.64 | 861.69 | 1,553.55 | 471.53 | 142.16 |
| 1024-bit (`L = 16`) | 1,355.14 | 2,512.19 | 4,715.16 | 1,016.50 | 293.11 |

### Greatest Common Divisor (`gcd`)

| Width | `zlimb` (`ns/op`) | `ruint` (`ns/op`) | `bnum` (`ns/op`) | `crypto-bigint` vt (`ns/op`) | GMP `mpn_gcd` (`ns/op`) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 128-bit (`L = 2`) | 404.97 | 498.44 | 654.75 | 1,674.22 | 313.73 |
| 256-bit (`L = 4`) | 1,414.92 | 1,179.45 | 1,883.91 | 3,640.31 | 1,200.31 |
| 512-bit (`L = 8`) | 3,532.19 | 2,985.63 | 8,356.25 | 7,881.56 | 3,136.61 |
| 1024-bit (`L = 16`) | 8,252.81 | 11,573.91 | 34,559.38 | 20,904.69 | 7,054.09 |

---

## Signed Arithmetic & Formatting (`ns/op`)

### Signed 256-Bit Truncating Division & Remainder (`256b ÷ 128b`)

| Width | `zlimb::Sint<4>` (`ns/op`) | `bnum::BInt<4>` (`ns/op`) | `crypto-bigint::Int<4>` vt (`ns/op`) | `ethnum::I256` (`ns/op`) |
| --- | ---: | ---: | ---: | ---: |
| 256-bit (`L = 4`) | 55.96 | 161.83 | 178.78 | 38.00 |

### Allocation-Free Canonical Decimal `Display`

Formatted into a fixed pre-allocated stack buffer (zero heap allocations).
`crypto-bigint::Uint::Display` formats uppercase hexadecimal rather than decimal
and is excluded. GMP formats via `mpn_get_str` plus ASCII digit conversion.

| Width | `zlimb` (`ns/op`) | `ruint` (`ns/op`) | `bnum` (`ns/op`) | `ethnum` (`ns/op`) | GMP `mpn_get_str` (`ns/op`) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 256-bit (`L = 4`) | 301.19 | 311.73 | 351.03 | 602.55 | 233.18 |
| 1024-bit (`L = 16`) | 2,432.97 | 2,412.81 | 3,976.72 | - | 1,315.20 |

---

## Unstable Cells

None. All 40-sample Criterion estimates and 11-round GMP medians had tight
intervals under exclusive CPU pinning and ASLR disabled (`setarch -R`).

## Caveats & Measurement Details

- **Aggregation & sampling:** Rust benchmarks use Criterion 0.8 (`--sample-size
  40`, 0.4 s warmup, 1.0 s measurement) reporting the middle estimate divided
  by batch size (`64`). External GMP timings report the median of 11 timed
  rounds after 1 warmup round using `CLOCK_MONOTONIC_RAW`.
- **Isolation:** Both harnesses ran sequentially inside one exclusive
  target-side benchmark lock session, pinned to isolated CPU core 3 with ASLR
  disabled (`setarch -R`).
- **Compiler flags:** Rust compiled with `--profile bench` (`opt-level = 3`,
  `lto = "thin"`, `codegen-units = 1`, default target-cpu). GMP `gmp_compare.c`
  compiled with `gcc -O3 -march=native -DNDEBUG -lgmp` against system
  `libgmp 6.3.0`.
- **Contract differences:**
  - `zlimb` is variable-time and `#![forbid(unsafe_code)]`; `crypto-bigint` is
    constant-time by default (its `_vartime` methods were selected wherever
    available for variable-time parity).
  - `GMP mpn` uses target-specific x86-64 hand-written assembly (`mulx`/`adcx`/
    `adox`) and `mpz_divexact` does not verify exact divisibility.
  - `ruint::Uint::root(2)` requires `std`; `zlimb::Uint::isqrt` is `no_std` and
    `const fn`.
- **Reproduction:**
  ```sh
  cargo bench --bench competitors --no-run
  gcc -O3 -march=native -DNDEBUG external/bench-gmp/gmp_compare.c -lgmp -o target/gmp-compare
  # Run both binaries under the target benchmark lock with `setarch -R` and `taskset -c "$ETALE_CORE"`.
  ```
