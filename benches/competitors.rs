//! In-process competitor benchmarks for `zlimb` against the top non-copyleft
//! Rust fixed-width integer libraries: `ruint`, `bnum`, `crypto-bigint`, and
//! `ethnum` (256-bit).
//!
//! Uses deterministic `SplitMix64` batches of `BATCH = 64` inputs so each
//! operation averages across realistic multi-limb bit distributions and can be
//! cross-checked bit-for-bit across all competitors.

use core::fmt::{self, Write};
use core::hint::black_box;
use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};

use bnum::{BInt, BUint};
use crypto_bigint::{CheckedAdd, Int as CbInt, NonZero as CbNonZero, Uint as CbUint};
use ethnum::{I256 as EthI256, U256 as EthU256};
use num_integer::{Integer as NumInteger, Roots as NumRoots};
use ruint::Uint as Ruint;
use zlimb::{Sint, Uint};

const BATCH: usize = 64;
const BATCH_U64: u64 = 64;

/// Deterministic `SplitMix64` generator for matched competitor input batches.
struct SplitMix64(u64);

impl SplitMix64 {
    const fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn limbs<const L: usize>(&mut self) -> [u64; L] {
        let mut out = [0u64; L];
        for limb in &mut out {
            *limb = self.next();
        }
        out
    }
}

/// Fixed stack buffer for allocation-free `Display` benchmarks.
struct StackFmt<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StackFmt<N> {
    const fn new() -> Self {
        Self {
            buf: [0u8; N],
            len: 0,
        }
    }

    fn clear(&mut self) {
        self.len = 0;
    }

    fn checksum(&self) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for &b in &self.buf[..self.len] {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h
    }
}

impl<const N: usize> Write for StackFmt<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let bytes = s.as_bytes();
        self.buf[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len();
        Ok(())
    }
}

fn limbs4_to_eth_u256(l: [u64; 4]) -> EthU256 {
    let lo = u128::from(l[0]) | (u128::from(l[1]) << 64);
    let hi = u128::from(l[2]) | (u128::from(l[3]) << 64);
    EthU256::from_words(hi, lo)
}

fn eth_u256_to_limbs4(v: EthU256) -> [u64; 4] {
    let (hi, lo) = v.into_words();
    #[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
    [lo as u64, (lo >> 64) as u64, hi as u64, (hi >> 64) as u64]
}

fn limbs4_to_eth_i256(l: [u64; 4]) -> EthI256 {
    let lo = (u128::from(l[0]) | (u128::from(l[1]) << 64)).cast_signed();
    let hi = (u128::from(l[2]) | (u128::from(l[3]) << 64)).cast_signed();
    EthI256::from_words(hi, lo)
}

fn eth_i256_to_limbs4(v: EthI256) -> [u64; 4] {
    let (hi, lo) = v.into_words();
    let lo_u = lo.cast_unsigned();
    let hi_u = hi.cast_unsigned();
    #[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
    [
        lo_u as u64,
        (lo_u >> 64) as u64,
        hi_u as u64,
        (hi_u >> 64) as u64,
    ]
}

// ---------------------------------------------------------------------------
// Generic unsigned suite across L = 2, 4, 8, 16
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_lines)]
fn bench_unsigned_suite<const L: usize, const BITS: usize, const W: usize, const WBITS: usize>(
    c: &mut Criterion,
    label: &str,
) {
    // 1. checked_add (clear top bit so sums do not overflow, exercising carry chain)
    {
        let mut rng = SplitMix64::new(0x1111_2222_3333_4444 ^ u64::try_from(L).unwrap());
        let pairs: Vec<([u64; L], [u64; L])> = (0..BATCH)
            .map(|_| {
                let mut a = rng.limbs::<L>();
                let mut b = rng.limbs::<L>();
                a[L - 1] &= u64::MAX >> 1;
                b[L - 1] &= u64::MAX >> 1;
                (a, b)
            })
            .collect();

        let z_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| (Uint::<L>::from_limbs(a), Uint::<L>::from_limbs(b)))
            .collect();
        let r_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| {
                (
                    Ruint::<BITS, L>::from_limbs(a),
                    Ruint::<BITS, L>::from_limbs(b),
                )
            })
            .collect();
        let b_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| (BUint::<L>::from_digits(a), BUint::<L>::from_digits(b)))
            .collect();
        let cb_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| (CbUint::<L>::from_words(a), CbUint::<L>::from_words(b)))
            .collect();

        // Cross-check answers before timing.
        for i in 0..BATCH {
            let z = z_in[i].0.checked_add(z_in[i].1).unwrap().to_limbs();
            let r = *r_in[i].0.checked_add(r_in[i].1).unwrap().as_limbs();
            let bm = *b_in[i].0.checked_add(b_in[i].1).unwrap().digits();
            let cb = cb_in[i].0.checked_add(&cb_in[i].1).unwrap().to_words();
            assert_eq!(z, r);
            assert_eq!(z, bm);
            assert_eq!(z, cb);
        }

        let mut group = c.benchmark_group(format!("checked_add/{label}"));
        group.throughput(Throughput::Elements(BATCH_U64));
        group.bench_function(BenchmarkId::new("zlimb", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &z_in {
                    if let Some(s) = black_box(a).checked_add(black_box(b)) {
                        acc ^= s.as_limbs()[0] ^ s.as_limbs()[L - 1];
                    }
                }
                black_box(acc)
            });
        });
        group.bench_function(BenchmarkId::new("ruint", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &r_in {
                    if let Some(s) = black_box(a).checked_add(black_box(b)) {
                        let sl = s.as_limbs();
                        acc ^= sl[0] ^ sl[L - 1];
                    }
                }
                black_box(acc)
            });
        });
        group.bench_function(BenchmarkId::new("bnum", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &b_in {
                    if let Some(s) = black_box(a).checked_add(black_box(b)) {
                        let sl = s.digits();
                        acc ^= sl[0] ^ sl[L - 1];
                    }
                }
                black_box(acc)
            });
        });
        group.bench_function(BenchmarkId::new("crypto-bigint", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &cb_in {
                    let s = black_box(a).checked_add(&black_box(b));
                    if bool::from(s.is_some()) {
                        let w = s.unwrap().to_words();
                        acc ^= w[0] ^ w[L - 1];
                    }
                }
                black_box(acc)
            });
        });
        group.finish();
    }

    // 2. widening_mul (L x L -> 2L)
    {
        let mut rng = SplitMix64::new(0x2222_3333_4444_5555 ^ u64::try_from(L).unwrap());
        let pairs: Vec<([u64; L], [u64; L])> = (0..BATCH)
            .map(|_| (rng.limbs::<L>(), rng.limbs::<L>()))
            .collect();

        let z_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| (Uint::<L>::from_limbs(a), Uint::<L>::from_limbs(b)))
            .collect();
        let r_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| {
                (
                    Ruint::<BITS, L>::from_limbs(a),
                    Ruint::<BITS, L>::from_limbs(b),
                )
            })
            .collect();
        let b_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| (BUint::<L>::from_digits(a), BUint::<L>::from_digits(b)))
            .collect();
        let cb_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| (CbUint::<L>::from_words(a), CbUint::<L>::from_words(b)))
            .collect();

        for i in 0..BATCH {
            let (zlo, zhi) = z_in[i].0.widening_mul(z_in[i].1);
            let rw = r_in[i].0.widening_mul::<BITS, L, WBITS, W>(r_in[i].1);
            let (blo, bhi) = b_in[i].0.widening_mul(b_in[i].1);
            let (cblo, cbhi) = cb_in[i].0.widening_mul(&cb_in[i].1);
            assert_eq!(zlo.as_limbs(), &rw.as_limbs()[..L]);
            assert_eq!(zhi.as_limbs(), &rw.as_limbs()[L..]);
            assert_eq!(zlo.as_limbs(), blo.digits());
            assert_eq!(zhi.as_limbs(), bhi.digits());
            assert_eq!(zlo.to_limbs(), cblo.to_words());
            assert_eq!(zhi.to_limbs(), cbhi.to_words());
        }

        let mut group = c.benchmark_group(format!("widening_mul/{label}"));
        group.throughput(Throughput::Elements(BATCH_U64));
        group.bench_function(BenchmarkId::new("zlimb", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &z_in {
                    let (lo, hi) = black_box(a).widening_mul(black_box(b));
                    acc ^= lo.as_limbs()[0] ^ hi.as_limbs()[L - 1];
                }
                black_box(acc)
            });
        });
        group.bench_function(BenchmarkId::new("ruint", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &r_in {
                    let w = black_box(a).widening_mul::<BITS, L, WBITS, W>(black_box(b));
                    let wl = w.as_limbs();
                    acc ^= wl[0] ^ wl[W - 1];
                }
                black_box(acc)
            });
        });
        group.bench_function(BenchmarkId::new("bnum", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &b_in {
                    let (lo, hi) = black_box(a).widening_mul(black_box(b));
                    acc ^= lo.digits()[0] ^ hi.digits()[L - 1];
                }
                black_box(acc)
            });
        });
        group.bench_function(BenchmarkId::new("crypto-bigint", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &cb_in {
                    let (lo, hi) = black_box(a).widening_mul(&black_box(b));
                    acc ^= lo.to_words()[0] ^ hi.to_words()[L - 1];
                }
                black_box(acc)
            });
        });
        group.finish();
    }

    // 2b. widening_square (L -> 2L)
    {
        let mut rng = SplitMix64::new(0x2222_3333_4444_5555 ^ u64::try_from(L).unwrap());
        let vals: Vec<[u64; L]> = (0..BATCH).map(|_| rng.limbs::<L>()).collect();
        let z_in: Vec<_> = vals.iter().map(|&a| Uint::<L>::from_limbs(a)).collect();
        let r_in: Vec<_> = vals
            .iter()
            .map(|&a| Ruint::<BITS, L>::from_limbs(a))
            .collect();
        let b_in: Vec<_> = vals.iter().map(|&a| BUint::<L>::from_digits(a)).collect();
        let cb_in: Vec<_> = vals.iter().map(|&a| CbUint::<L>::from_words(a)).collect();

        for i in 0..BATCH {
            let (zlo, zhi) = z_in[i].widening_square();
            let rw = r_in[i].widening_mul::<BITS, L, WBITS, W>(r_in[i]);
            let (blo, bhi) = b_in[i].widening_mul(b_in[i]);
            let (cblo, cbhi) = cb_in[i].widening_square();
            assert_eq!(zlo.as_limbs(), &rw.as_limbs()[..L]);
            assert_eq!(zhi.as_limbs(), &rw.as_limbs()[L..]);
            assert_eq!(zlo.as_limbs(), blo.digits());
            assert_eq!(zhi.as_limbs(), bhi.digits());
            assert_eq!(zlo.to_limbs(), cblo.to_words());
            assert_eq!(zhi.to_limbs(), cbhi.to_words());
        }

        let mut group = c.benchmark_group(format!("widening_square/{label}"));
        group.throughput(Throughput::Elements(BATCH_U64));
        group.bench_function(BenchmarkId::new("zlimb", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &a in &z_in {
                    let (lo, hi) = black_box(a).widening_square();
                    acc ^= lo.as_limbs()[0] ^ hi.as_limbs()[L - 1];
                }
                black_box(acc)
            });
        });
        group.bench_function(BenchmarkId::new("ruint", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &a in &r_in {
                    let a = black_box(a);
                    let w = a.widening_mul::<BITS, L, WBITS, W>(a);
                    let wl = w.as_limbs();
                    acc ^= wl[0] ^ wl[W - 1];
                }
                black_box(acc)
            });
        });
        group.bench_function(BenchmarkId::new("bnum", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &a in &b_in {
                    let a = black_box(a);
                    let (lo, hi) = a.widening_mul(a);
                    acc ^= lo.digits()[0] ^ hi.digits()[L - 1];
                }
                black_box(acc)
            });
        });
        group.bench_function(BenchmarkId::new("crypto-bigint", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &a in &cb_in {
                    let (lo, hi) = black_box(a).widening_square();
                    acc ^= lo.to_words()[0] ^ hi.to_words()[L - 1];
                }
                black_box(acc)
            });
        });
        group.finish();
    }

    // 3. div_rem: full L-limb dividend / (L/2)-limb divisor (non-trivial multi-limb quotient)
    {
        let mut rng = SplitMix64::new(0x3333_4444_5555_6666 ^ u64::try_from(L).unwrap());
        let half = L / 2;
        let pairs: Vec<([u64; L], [u64; L])> = (0..BATCH)
            .map(|_| {
                let mut a = rng.limbs::<L>();
                a[L - 1] |= 1u64 << 62;
                let mut b = [0u64; L];
                for limb in b.iter_mut().take(half) {
                    *limb = rng.next();
                }
                b[half - 1] |= 1u64 << 61;
                (a, b)
            })
            .collect();

        let z_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| (Uint::<L>::from_limbs(a), Uint::<L>::from_limbs(b)))
            .collect();
        let r_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| {
                (
                    Ruint::<BITS, L>::from_limbs(a),
                    Ruint::<BITS, L>::from_limbs(b),
                )
            })
            .collect();
        let b_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| (BUint::<L>::from_digits(a), BUint::<L>::from_digits(b)))
            .collect();
        let cb_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| {
                (
                    CbUint::<L>::from_words(a),
                    CbNonZero::new(CbUint::<L>::from_words(b)).unwrap(),
                )
            })
            .collect();

        for i in 0..BATCH {
            let (zq, zr) = z_in[i].0.checked_div_rem(z_in[i].1).unwrap();
            let (rq, rr) = r_in[i].0.div_rem(r_in[i].1);
            let (bq, br) = b_in[i].0.div_rem(&b_in[i].1);
            let (cbq, cbr) = cb_in[i].0.div_rem_vartime(&cb_in[i].1);
            assert_eq!(zq.as_limbs(), rq.as_limbs());
            assert_eq!(zr.as_limbs(), rr.as_limbs());
            assert_eq!(zq.as_limbs(), bq.digits());
            assert_eq!(zr.as_limbs(), br.digits());
            assert_eq!(zq.to_limbs(), cbq.to_words());
            assert_eq!(zr.to_limbs(), cbr.to_words());
        }

        let mut group = c.benchmark_group(format!("div_rem/{label}"));
        group.throughput(Throughput::Elements(BATCH_U64));
        group.bench_function(BenchmarkId::new("zlimb", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &z_in {
                    if let Some((q, r)) = black_box(a).checked_div_rem(black_box(b)) {
                        acc ^= q.as_limbs()[0] ^ r.as_limbs()[0];
                    }
                }
                black_box(acc)
            });
        });
        group.bench_function(BenchmarkId::new("ruint", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &r_in {
                    let (q, r) = black_box(a).div_rem(black_box(b));
                    acc ^= q.as_limbs()[0] ^ r.as_limbs()[0];
                }
                black_box(acc)
            });
        });
        group.bench_function(BenchmarkId::new("bnum", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &b_in {
                    let (q, r) = black_box(a).div_rem(&black_box(b));
                    acc ^= q.digits()[0] ^ r.digits()[0];
                }
                black_box(acc)
            });
        });
        group.bench_function(BenchmarkId::new("crypto-bigint-vt", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &cb_in {
                    let (q, r) = black_box(a).div_rem_vartime(&black_box(b));
                    acc ^= q.to_words()[0] ^ r.to_words()[0];
                }
                black_box(acc)
            });
        });
        group.finish();
    }

    // 4. isqrt (L-limb unsigned)
    {
        let mut rng = SplitMix64::new(0x4444_5555_6666_7777 ^ u64::try_from(L).unwrap());
        let vals: Vec<[u64; L]> = (0..BATCH).map(|_| rng.limbs::<L>()).collect();

        let z_in: Vec<_> = vals.iter().map(|&a| Uint::<L>::from_limbs(a)).collect();
        let r_in: Vec<_> = vals
            .iter()
            .map(|&a| Ruint::<BITS, L>::from_limbs(a))
            .collect();
        let b_in: Vec<_> = vals.iter().map(|&a| BUint::<L>::from_digits(a)).collect();
        let cb_in: Vec<_> = vals.iter().map(|&a| CbUint::<L>::from_words(a)).collect();

        for i in 0..BATCH {
            let zs = z_in[i].isqrt();
            let rs = r_in[i].root(2);
            let bs = b_in[i].sqrt();
            let cbs = cb_in[i].floor_sqrt_vartime();
            assert_eq!(zs.as_limbs(), rs.as_limbs());
            assert_eq!(zs.as_limbs(), bs.digits());
            assert_eq!(zs.to_limbs(), cbs.to_words());
        }

        let mut group = c.benchmark_group(format!("isqrt/{label}"));
        group.throughput(Throughput::Elements(BATCH_U64));
        group.bench_function(BenchmarkId::new("zlimb", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &a in &z_in {
                    acc ^= black_box(a).isqrt().as_limbs()[0];
                }
                black_box(acc)
            });
        });
        group.bench_function(BenchmarkId::new("ruint", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &a in &r_in {
                    acc ^= black_box(a).root(2).as_limbs()[0];
                }
                black_box(acc)
            });
        });
        group.bench_function(BenchmarkId::new("bnum", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &a in &b_in {
                    acc ^= black_box(a).sqrt().digits()[0];
                }
                black_box(acc)
            });
        });
        group.bench_function(BenchmarkId::new("crypto-bigint-vt", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &a in &cb_in {
                    acc ^= black_box(a).floor_sqrt_vartime().to_words()[0];
                }
                black_box(acc)
            });
        });
        group.finish();
    }

    // 5. gcd (L-limb unsigned)
    {
        let mut rng = SplitMix64::new(0x5555_6666_7777_8888 ^ u64::try_from(L).unwrap());
        let pairs: Vec<([u64; L], [u64; L])> = (0..BATCH)
            .map(|_| (rng.limbs::<L>(), rng.limbs::<L>()))
            .collect();

        let z_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| (Uint::<L>::from_limbs(a), Uint::<L>::from_limbs(b)))
            .collect();
        let r_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| {
                (
                    Ruint::<BITS, L>::from_limbs(a),
                    Ruint::<BITS, L>::from_limbs(b),
                )
            })
            .collect();
        let b_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| (BUint::<L>::from_digits(a), BUint::<L>::from_digits(b)))
            .collect();
        let cb_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| (CbUint::<L>::from_words(a), CbUint::<L>::from_words(b)))
            .collect();

        for i in 0..BATCH {
            let zg = z_in[i].0.gcd(z_in[i].1);
            let rg = r_in[i].0.gcd(r_in[i].1);
            let bg = b_in[i].0.gcd(&b_in[i].1);
            let cbg = cb_in[i].0.gcd_vartime(&cb_in[i].1);
            assert_eq!(zg.as_limbs(), rg.as_limbs());
            assert_eq!(zg.as_limbs(), bg.digits());
            assert_eq!(zg.to_limbs(), cbg.to_words());
        }

        let mut group = c.benchmark_group(format!("gcd/{label}"));
        group.throughput(Throughput::Elements(BATCH_U64));
        group.bench_function(BenchmarkId::new("zlimb", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &z_in {
                    acc ^= black_box(a).gcd(black_box(b)).as_limbs()[0];
                }
                black_box(acc)
            });
        });
        group.bench_function(BenchmarkId::new("ruint", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &r_in {
                    acc ^= black_box(a).gcd(black_box(b)).as_limbs()[0];
                }
                black_box(acc)
            });
        });
        group.bench_function(BenchmarkId::new("bnum", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &b_in {
                    acc ^= black_box(a).gcd(&black_box(b)).digits()[0];
                }
                black_box(acc)
            });
        });
        group.bench_function(BenchmarkId::new("crypto-bigint-vt", label), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &cb_in {
                    acc ^= black_box(a).gcd_vartime(&black_box(b)).to_words()[0];
                }
                black_box(acc)
            });
        });
        group.finish();
    }
}

// ---------------------------------------------------------------------------
// Narrowing exact division (2N -> N): zlimb Hensel vs competitors' div_rem
// ---------------------------------------------------------------------------

fn bench_div_exact_narrow<const L: usize, const BITS: usize, const N: usize, const NBITS: usize>(
    c: &mut Criterion,
    label: &str,
) {
    let mut rng = SplitMix64::new(0x6666_7777_8888_9999 ^ u64::try_from(L).unwrap());
    let cases: Vec<([u64; L], [u64; L], [u64; N])> = (0..BATCH)
        .map(|i| {
            let q = Uint::<N>::from_limbs(rng.limbs::<N>());
            let mut d_n = Uint::<N>::from_limbs(rng.limbs::<N>());
            if d_n.is_zero() {
                d_n = Uint::<N>::from_u64(3);
            } else if i % 2 == 0 {
                d_n = d_n.bitor(Uint::<N>::ONE);
            } else {
                d_n = d_n.shl(3).bitor(Uint::<N>::from_u64(8));
            }
            let n_wide: Uint<L> = q.widening_mul_to(d_n);
            let d_wide: Uint<L> = d_n.widen();
            (n_wide.to_limbs(), d_wide.to_limbs(), q.to_limbs())
        })
        .collect();

    let z_in: Vec<_> = cases
        .iter()
        .map(|&(n, d, _)| (Uint::<L>::from_limbs(n), Uint::<L>::from_limbs(d)))
        .collect();
    let r_in: Vec<_> = cases
        .iter()
        .map(|&(n, d, _)| {
            (
                Ruint::<BITS, L>::from_limbs(n),
                Ruint::<BITS, L>::from_limbs(d),
            )
        })
        .collect();
    let b_in: Vec<_> = cases
        .iter()
        .map(|&(n, d, _)| (BUint::<L>::from_digits(n), BUint::<L>::from_digits(d)))
        .collect();
    let cb_in: Vec<_> = cases
        .iter()
        .map(|&(n, d, _)| {
            (
                CbUint::<L>::from_words(n),
                CbNonZero::new(CbUint::<L>::from_words(d)).unwrap(),
            )
        })
        .collect();

    for i in 0..BATCH {
        let zq = z_in[i].0.checked_div_exact_narrow::<N>(z_in[i].1).unwrap();
        assert_eq!(zq.to_limbs(), cases[i].2);
    }

    let mut group = c.benchmark_group(format!("div_exact_narrow/{label}"));
    group.throughput(Throughput::Elements(BATCH_U64));
    group.bench_function(BenchmarkId::new("zlimb", label), |bencher| {
        bencher.iter(|| {
            let mut acc = 0u64;
            for &(n, d) in &z_in {
                if let Some(q) = black_box(n).checked_div_exact_narrow::<N>(black_box(d)) {
                    acc ^= q.as_limbs()[0];
                }
            }
            black_box(acc)
        });
    });
    group.bench_function(BenchmarkId::new("ruint-divrem", label), |bencher| {
        bencher.iter(|| {
            let mut acc = 0u64;
            for &(n, d) in &r_in {
                let (q, r) = black_box(n).div_rem(black_box(d));
                if r.is_zero() && q.as_limbs()[N..].iter().all(|&x| x == 0) {
                    acc ^= q.as_limbs()[0];
                }
            }
            black_box(acc)
        });
    });
    group.bench_function(BenchmarkId::new("bnum-divrem", label), |bencher| {
        bencher.iter(|| {
            let mut acc = 0u64;
            for &(n, d) in &b_in {
                let (q, r) = black_box(n).div_rem(&black_box(d));
                if r.is_zero() && q.digits()[N..].iter().all(|&x| x == 0) {
                    acc ^= q.digits()[0];
                }
            }
            black_box(acc)
        });
    });
    group.bench_function(BenchmarkId::new("crypto-bigint-vt", label), |bencher| {
        bencher.iter(|| {
            let mut acc = 0u64;
            for &(n, d) in &cb_in {
                let (q, r) = black_box(n).div_rem_vartime(&black_box(d));
                let rw = r.to_words();
                let qw = q.to_words();
                if rw.iter().all(|&x| x == 0) && qw[N..].iter().all(|&x| x == 0) {
                    acc ^= qw[0];
                }
            }
            black_box(acc)
        });
    });
    group.finish();
}

// ---------------------------------------------------------------------------
// 256-bit (L = 4) ethnum comparison + signed Sint<4> suite + Display
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_lines)]
fn bench_256_ethnum_and_signed(c: &mut Criterion) {
    // ethnum U256 checked_add, checked_mul, checked_div_rem on the exact same L=4 inputs.
    {
        let mut rng = SplitMix64::new(0x1111_2222_3333_4444 ^ 4);
        let add_in: Vec<([u64; 4], [u64; 4])> = (0..BATCH)
            .map(|_| {
                let mut a = rng.limbs::<4>();
                let mut b = rng.limbs::<4>();
                a[3] &= u64::MAX >> 1;
                b[3] &= u64::MAX >> 1;
                (a, b)
            })
            .collect();
        let e_add: Vec<_> = add_in
            .iter()
            .map(|&(a, b)| (limbs4_to_eth_u256(a), limbs4_to_eth_u256(b)))
            .collect();

        let mut group = c.benchmark_group("checked_add/L4_256b");
        group.throughput(Throughput::Elements(BATCH_U64));
        group.bench_function(BenchmarkId::new("ethnum", "L4_256b"), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &e_add {
                    if let Some(s) = black_box(a).checked_add(black_box(b)) {
                        let sl = eth_u256_to_limbs4(s);
                        acc ^= sl[0] ^ sl[3];
                    }
                }
                black_box(acc)
            });
        });
        group.finish();
    }

    // 256-bit checked_mul (128b x 128b -> 256b, non-overflowing): zlimb vs ruint vs bnum vs crypto-bigint vs ethnum
    {
        let mut rng = SplitMix64::new(0x7777_8888_9999_aaaa);
        let pairs: Vec<([u64; 4], [u64; 4])> = (0..BATCH)
            .map(|_| {
                let a = [rng.next(), rng.next(), 0, 0];
                let b = [rng.next(), rng.next(), 0, 0];
                (a, b)
            })
            .collect();

        let z_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| (Uint::<4>::from_limbs(a), Uint::<4>::from_limbs(b)))
            .collect();
        let r_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| {
                (
                    Ruint::<256, 4>::from_limbs(a),
                    Ruint::<256, 4>::from_limbs(b),
                )
            })
            .collect();
        let b_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| (BUint::<4>::from_digits(a), BUint::<4>::from_digits(b)))
            .collect();
        let e_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| (limbs4_to_eth_u256(a), limbs4_to_eth_u256(b)))
            .collect();

        for i in 0..BATCH {
            let zm = z_in[i].0.checked_mul(z_in[i].1).unwrap().to_limbs();
            let rm = *r_in[i].0.checked_mul(r_in[i].1).unwrap().as_limbs();
            let bm = *b_in[i].0.checked_mul(b_in[i].1).unwrap().digits();
            let em = eth_u256_to_limbs4(e_in[i].0.checked_mul(e_in[i].1).unwrap());
            assert_eq!(zm, rm);
            assert_eq!(zm, bm);
            assert_eq!(zm, em);
        }

        let mut group = c.benchmark_group("checked_mul/L4_256b");
        group.throughput(Throughput::Elements(BATCH_U64));
        group.bench_function("zlimb", |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &z_in {
                    if let Some(p) = black_box(a).checked_mul(black_box(b)) {
                        acc ^= p.as_limbs()[0] ^ p.as_limbs()[3];
                    }
                }
                black_box(acc)
            });
        });
        group.bench_function("ruint", |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &r_in {
                    if let Some(p) = black_box(a).checked_mul(black_box(b)) {
                        let pl = p.as_limbs();
                        acc ^= pl[0] ^ pl[3];
                    }
                }
                black_box(acc)
            });
        });
        group.bench_function("bnum", |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &b_in {
                    if let Some(p) = black_box(a).checked_mul(black_box(b)) {
                        let pl = p.digits();
                        acc ^= pl[0] ^ pl[3];
                    }
                }
                black_box(acc)
            });
        });
        group.bench_function("ethnum", |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &e_in {
                    if let Some(p) = black_box(a).checked_mul(black_box(b)) {
                        let pl = eth_u256_to_limbs4(p);
                        acc ^= pl[0] ^ pl[3];
                    }
                }
                black_box(acc)
            });
        });
        group.finish();
    }

    // ethnum U256 div_rem on exact same L=4 inputs.
    {
        let mut rng = SplitMix64::new(0x3333_4444_5555_6666 ^ 4);
        let e_div: Vec<_> = (0..BATCH)
            .map(|_| {
                let mut a = rng.limbs::<4>();
                a[3] |= 1u64 << 62;
                let mut b = [0u64; 4];
                b[0] = rng.next();
                b[1] = rng.next() | (1u64 << 61);
                (limbs4_to_eth_u256(a), limbs4_to_eth_u256(b))
            })
            .collect();

        let mut group = c.benchmark_group("div_rem/L4_256b");
        group.throughput(Throughput::Elements(BATCH_U64));
        group.bench_function(BenchmarkId::new("ethnum", "L4_256b"), |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &e_div {
                    if let Some((q, r)) = black_box(a).checked_div_rem(black_box(b)) {
                        acc ^= eth_u256_to_limbs4(q)[0] ^ eth_u256_to_limbs4(r)[0];
                    }
                }
                black_box(acc)
            });
        });
        group.finish();
    }

    // Signed 256-bit (L = 4) truncating div_rem: zlimb Sint<4> vs bnum BInt<4> vs crypto-bigint Int<4> vs ethnum I256
    {
        let mut rng = SplitMix64::new(0x8888_9999_aaaa_bbbb);
        let pairs: Vec<([u64; 4], [u64; 4])> = (0..BATCH)
            .map(|i| {
                let mut a = rng.limbs::<4>();
                let mut b_mag = [rng.next(), rng.next() | (1u64 << 60), 0, 0];
                if i % 2 == 1 {
                    let sb = Sint::<4>::from_twos_complement_limbs(b_mag)
                        .checked_neg()
                        .unwrap();
                    b_mag = sb.to_twos_complement_limbs();
                }
                if i % 3 == 0 {
                    a[3] |= 1u64 << 63;
                } else {
                    a[3] &= u64::MAX >> 1;
                }
                (a, b_mag)
            })
            .collect();

        let z_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| {
                (
                    Sint::<4>::from_twos_complement_limbs(a),
                    Sint::<4>::from_twos_complement_limbs(b),
                )
            })
            .collect();
        let b_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| {
                (
                    BInt::<4>::from_bits(BUint::<4>::from_digits(a)),
                    BInt::<4>::from_bits(BUint::<4>::from_digits(b)),
                )
            })
            .collect();
        let cb_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| {
                (
                    CbInt::<4>::from_words(a),
                    CbNonZero::new(CbInt::<4>::from_words(b)).unwrap(),
                )
            })
            .collect();
        let e_in: Vec<_> = pairs
            .iter()
            .map(|&(a, b)| (limbs4_to_eth_i256(a), limbs4_to_eth_i256(b)))
            .collect();

        for i in 0..BATCH {
            let (zq, zr) = z_in[i].0.checked_div_rem_trunc(z_in[i].1).unwrap();
            let (bq, br) = b_in[i].0.div_rem(&b_in[i].1);
            let (cbq_opt, cbr) = cb_in[i].0.checked_div_rem_vartime(&cb_in[i].1);
            let cbq = cbq_opt.unwrap();
            let (eq, er) = e_in[i].0.checked_div_rem(e_in[i].1).unwrap();
            assert_eq!(zq.as_twos_complement_limbs(), bq.to_bits().digits());
            assert_eq!(zr.as_twos_complement_limbs(), br.to_bits().digits());
            assert_eq!(zq.to_twos_complement_limbs(), cbq.to_words());
            assert_eq!(zr.to_twos_complement_limbs(), cbr.to_words());
            assert_eq!(zq.to_twos_complement_limbs(), eth_i256_to_limbs4(eq));
            assert_eq!(zr.to_twos_complement_limbs(), eth_i256_to_limbs4(er));
        }

        let mut group = c.benchmark_group("signed_div_rem_trunc/L4_256b");
        group.throughput(Throughput::Elements(BATCH_U64));
        group.bench_function("zlimb", |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &z_in {
                    if let Some((q, r)) = black_box(a).checked_div_rem_trunc(black_box(b)) {
                        acc ^= q.as_twos_complement_limbs()[0] ^ r.as_twos_complement_limbs()[0];
                    }
                }
                black_box(acc)
            });
        });
        group.bench_function("bnum", |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &b_in {
                    let (q, r) = black_box(a).div_rem(&black_box(b));
                    acc ^= q.to_bits().digits()[0] ^ r.to_bits().digits()[0];
                }
                black_box(acc)
            });
        });
        group.bench_function("crypto-bigint-vt", |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &cb_in {
                    let (q_opt, r) = black_box(a).checked_div_rem_vartime(&black_box(b));
                    if bool::from(q_opt.is_some()) {
                        let q = q_opt.unwrap();
                        acc ^= q.to_words()[0] ^ r.to_words()[0];
                    }
                }
                black_box(acc)
            });
        });
        group.bench_function("ethnum", |bencher| {
            bencher.iter(|| {
                let mut acc = 0u64;
                for &(a, b) in &e_in {
                    if let Some((q, r)) = black_box(a).checked_div_rem(black_box(b)) {
                        acc ^= eth_i256_to_limbs4(q)[0] ^ eth_i256_to_limbs4(r)[0];
                    }
                }
                black_box(acc)
            });
        });
        group.finish();
    }

    // Decimal Display formatting (L = 4 and L = 16) into a fixed stack buffer.
    {
        let mut rng = SplitMix64::new(0x9999_aaaa_bbbb_cccc);
        let vals4: Vec<[u64; 4]> = (0..BATCH).map(|_| rng.limbs::<4>()).collect();
        let z4: Vec<_> = vals4.iter().map(|&a| Uint::<4>::from_limbs(a)).collect();
        let r4: Vec<_> = vals4
            .iter()
            .map(|&a| Ruint::<256, 4>::from_limbs(a))
            .collect();
        let b4: Vec<_> = vals4.iter().map(|&a| BUint::<4>::from_digits(a)).collect();
        let e4: Vec<_> = vals4.iter().map(|&a| limbs4_to_eth_u256(a)).collect();

        for i in 0..BATCH {
            let zs = format!("{}", z4[i]);
            assert_eq!(zs, format!("{}", r4[i]));
            assert_eq!(zs, format!("{}", b4[i]));
            assert_eq!(zs, format!("{}", e4[i]));
        }

        let mut group = c.benchmark_group("display_dec/L4_256b");
        group.throughput(Throughput::Elements(BATCH_U64));
        group.bench_function("zlimb", |bencher| {
            let mut buf = StackFmt::<128>::new();
            bencher.iter(|| {
                let mut acc = 0u64;
                for &a in &z4 {
                    buf.clear();
                    let _ = write!(&mut buf, "{}", black_box(a));
                    acc ^= buf.checksum();
                }
                black_box(acc)
            });
        });
        group.bench_function("ruint", |bencher| {
            let mut buf = StackFmt::<128>::new();
            bencher.iter(|| {
                let mut acc = 0u64;
                for &a in &r4 {
                    buf.clear();
                    let _ = write!(&mut buf, "{}", black_box(a));
                    acc ^= buf.checksum();
                }
                black_box(acc)
            });
        });
        group.bench_function("bnum", |bencher| {
            let mut buf = StackFmt::<128>::new();
            bencher.iter(|| {
                let mut acc = 0u64;
                for &a in &b4 {
                    buf.clear();
                    let _ = write!(&mut buf, "{}", black_box(a));
                    acc ^= buf.checksum();
                }
                black_box(acc)
            });
        });
        group.bench_function("ethnum", |bencher| {
            let mut buf = StackFmt::<128>::new();
            bencher.iter(|| {
                let mut acc = 0u64;
                for &a in &e4 {
                    buf.clear();
                    let _ = write!(&mut buf, "{}", black_box(a));
                    acc ^= buf.checksum();
                }
                black_box(acc)
            });
        });
        group.finish();
    }

    {
        let mut rng = SplitMix64::new(0xaaaa_bbbb_cccc_dddd);
        let vals16: Vec<[u64; 16]> = (0..BATCH).map(|_| rng.limbs::<16>()).collect();
        let z16: Vec<_> = vals16.iter().map(|&a| Uint::<16>::from_limbs(a)).collect();
        let r16: Vec<_> = vals16
            .iter()
            .map(|&a| Ruint::<1024, 16>::from_limbs(a))
            .collect();
        let b16: Vec<_> = vals16
            .iter()
            .map(|&a| BUint::<16>::from_digits(a))
            .collect();

        for i in 0..BATCH {
            let zs = format!("{}", z16[i]);
            assert_eq!(zs, format!("{}", r16[i]));
            assert_eq!(zs, format!("{}", b16[i]));
        }

        let mut group = c.benchmark_group("display_dec/L16_1024b");
        group.throughput(Throughput::Elements(BATCH_U64));
        group.bench_function("zlimb", |bencher| {
            let mut buf = StackFmt::<512>::new();
            bencher.iter(|| {
                let mut acc = 0u64;
                for &a in &z16 {
                    buf.clear();
                    let _ = write!(&mut buf, "{}", black_box(a));
                    acc ^= buf.checksum();
                }
                black_box(acc)
            });
        });
        group.bench_function("ruint", |bencher| {
            let mut buf = StackFmt::<512>::new();
            bencher.iter(|| {
                let mut acc = 0u64;
                for &a in &r16 {
                    buf.clear();
                    let _ = write!(&mut buf, "{}", black_box(a));
                    acc ^= buf.checksum();
                }
                black_box(acc)
            });
        });
        group.bench_function("bnum", |bencher| {
            let mut buf = StackFmt::<512>::new();
            bencher.iter(|| {
                let mut acc = 0u64;
                for &a in &b16 {
                    buf.clear();
                    let _ = write!(&mut buf, "{}", black_box(a));
                    acc ^= buf.checksum();
                }
                black_box(acc)
            });
        });
        group.finish();
    }
}

fn bench_signed_div_rem_width<const L: usize>(c: &mut Criterion, label: &str) {
    let mut rng = SplitMix64::new(0x8888_9999_aaaa_bbbb ^ u64::try_from(L).unwrap());
    let half = L / 2;
    let pairs: Vec<([u64; L], [u64; L])> = (0..BATCH)
        .map(|i| {
            let mut a = rng.limbs::<L>();
            let mut b_mag = [0u64; L];
            for limb in b_mag.iter_mut().take(half) {
                *limb = rng.next();
            }
            b_mag[half - 1] |= 1u64 << 60;
            if i % 2 == 1 {
                let sb = Sint::<L>::from_twos_complement_limbs(b_mag)
                    .checked_neg()
                    .unwrap();
                b_mag = sb.to_twos_complement_limbs();
            }
            if i % 3 == 0 {
                a[L - 1] |= 1u64 << 63;
            } else {
                a[L - 1] &= u64::MAX >> 1;
            }
            (a, b_mag)
        })
        .collect();

    let z_in: Vec<_> = pairs
        .iter()
        .map(|&(a, b)| {
            (
                Sint::<L>::from_twos_complement_limbs(a),
                Sint::<L>::from_twos_complement_limbs(b),
            )
        })
        .collect();
    let b_in: Vec<_> = pairs
        .iter()
        .map(|&(a, b)| {
            (
                BInt::<L>::from_bits(BUint::<L>::from_digits(a)),
                BInt::<L>::from_bits(BUint::<L>::from_digits(b)),
            )
        })
        .collect();
    let cb_in: Vec<_> = pairs
        .iter()
        .map(|&(a, b)| {
            (
                CbInt::<L>::from_words(a),
                CbNonZero::new(CbInt::<L>::from_words(b)).unwrap(),
            )
        })
        .collect();

    for i in 0..BATCH {
        let (zq, zr) = z_in[i].0.checked_div_rem_trunc(z_in[i].1).unwrap();
        let (bq, br) = b_in[i].0.div_rem(&b_in[i].1);
        let (cbq_opt, cbr) = cb_in[i].0.checked_div_rem_vartime(&cb_in[i].1);
        let cbq = cbq_opt.unwrap();
        assert_eq!(zq.as_twos_complement_limbs(), bq.to_bits().digits());
        assert_eq!(zr.as_twos_complement_limbs(), br.to_bits().digits());
        assert_eq!(zq.to_twos_complement_limbs(), cbq.to_words());
        assert_eq!(zr.to_twos_complement_limbs(), cbr.to_words());
    }

    let mut group = c.benchmark_group(format!("signed_div_rem_trunc/{label}"));
    group.throughput(Throughput::Elements(BATCH_U64));
    group.bench_function("zlimb", |bencher| {
        bencher.iter(|| {
            let mut acc = 0u64;
            for &(a, b) in &z_in {
                if let Some((q, r)) = black_box(a).checked_div_rem_trunc(black_box(b)) {
                    acc ^= q.as_twos_complement_limbs()[0] ^ r.as_twos_complement_limbs()[0];
                }
            }
            black_box(acc)
        });
    });
    group.bench_function("bnum", |bencher| {
        bencher.iter(|| {
            let mut acc = 0u64;
            for &(a, b) in &b_in {
                let (q, r) = black_box(a).div_rem(&black_box(b));
                acc ^= q.to_bits().digits()[0] ^ r.to_bits().digits()[0];
            }
            black_box(acc)
        });
    });
    group.bench_function("crypto-bigint-vt", |bencher| {
        bencher.iter(|| {
            let mut acc = 0u64;
            for &(a, b) in &cb_in {
                let (q_opt, r) = black_box(a).checked_div_rem_vartime(&black_box(b));
                if bool::from(q_opt.is_some()) {
                    let q = q_opt.unwrap();
                    acc ^= q.to_words()[0] ^ r.to_words()[0];
                }
            }
            black_box(acc)
        });
    });
    group.finish();
}

fn benches(c: &mut Criterion) {
    bench_unsigned_suite::<2, 128, 4, 256>(c, "L2_128b");
    bench_unsigned_suite::<4, 256, 8, 512>(c, "L4_256b");
    bench_unsigned_suite::<8, 512, 16, 1024>(c, "L8_512b");
    bench_unsigned_suite::<16, 1024, 32, 2048>(c, "L16_1024b");
    bench_unsigned_suite::<32, 2048, 64, 4096>(c, "L32_2048b");
    bench_unsigned_suite::<64, 4096, 128, 8192>(c, "L64_4096b");

    bench_div_exact_narrow::<4, 256, 2, 128>(c, "L4_to_L2");
    bench_div_exact_narrow::<8, 512, 4, 256>(c, "L8_to_L4");
    bench_div_exact_narrow::<16, 1024, 8, 512>(c, "L16_to_L8");
    bench_div_exact_narrow::<32, 2048, 16, 1024>(c, "L32_to_L16");
    bench_div_exact_narrow::<64, 4096, 32, 2048>(c, "L64_to_L32");

    bench_signed_div_rem_width::<16>(c, "L16_1024b");
    bench_signed_div_rem_width::<32>(c, "L32_2048b");
    bench_signed_div_rem_width::<64>(c, "L64_4096b");

    bench_256_ethnum_and_signed(c);
}

criterion_group!(competitors, benches);
criterion_main!(competitors);
