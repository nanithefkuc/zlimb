//! Comparative algorithm benchmarks for `zlimb`:
//! - Binary (Stein) vs Euclidean (Knuth/tiered) GCD across L = 2..=64.
//! - Hensel (2-adic) vs tiered `div_rem` exact division (narrowing).
//! - Karatsuba vs schoolbook `widening_mul` and `widening_square`.
//! - Burnikel–Ziegler vs schoolbook preinverted `div_rem`.

use core::hint::black_box;
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use zlimb::Uint;
use zlimb::internals::{
    div_exact_hensel, div_exact_knuth, div_rem_sbpi1, gcd_binary, gcd_euclid,
    widening_mul_schoolbook, widening_square_schoolbook,
};

/// Deterministic `SplitMix64` generator for reproducible inputs without `rand`.
struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn uint<const L: usize>(&mut self) -> Uint<L> {
        let mut limbs = [0u64; L];
        for limb in &mut limbs {
            *limb = self.next();
        }
        Uint::from_limbs(limbs)
    }
}

fn bench_gcd_width<const L: usize>(c: &mut Criterion, label: &str) {
    let mut rng = SplitMix64(0x5eed_cafe_1234_5678);
    let pairs: Vec<(Uint<L>, Uint<L>)> = (0..16).map(|_| (rng.uint(), rng.uint())).collect();

    let mut group = c.benchmark_group(format!("gcd/{label}"));
    group.bench_function(BenchmarkId::new("binary", label), |b| {
        b.iter(|| {
            let mut acc = Uint::<L>::ZERO;
            for &(x, y) in &pairs {
                acc = acc.bitxor(gcd_binary(black_box(x), black_box(y)));
            }
            black_box(acc)
        });
    });
    group.bench_function(BenchmarkId::new("euclid", label), |b| {
        b.iter(|| {
            let mut acc = Uint::<L>::ZERO;
            for &(x, y) in &pairs {
                acc = acc.bitxor(gcd_euclid(black_box(x), black_box(y)));
            }
            black_box(acc)
        });
    });
    group.finish();
}

fn bench_div_exact_narrow<const L: usize, const N: usize>(c: &mut Criterion, label: &str) {
    let mut rng = SplitMix64(0x1234_9876_abcd_ef01);
    let cases: Vec<(Uint<L>, Uint<L>)> = (0..16)
        .map(|i| {
            let q: Uint<N> = rng.uint();
            let d_narrow: Uint<N> = rng.uint();
            let d_narrow = if d_narrow.is_zero() {
                Uint::<N>::from_u64(3)
            } else if i % 2 == 0 {
                // Mix odd and even divisors.
                d_narrow.bitor(Uint::<N>::ONE)
            } else {
                d_narrow.shl(3)
            };
            let d: Uint<L> = d_narrow.widen();
            let n: Uint<L> = q.widening_mul_to(d_narrow);
            (n, d)
        })
        .collect();

    let mut group = c.benchmark_group(format!("div_exact/{label}"));
    group.bench_function(BenchmarkId::new("hensel", label), |b| {
        b.iter(|| {
            let mut acc = Uint::<N>::ZERO;
            for &(n, d) in &cases {
                if let Some(q) = div_exact_hensel::<L, N>(black_box(n), black_box(d)) {
                    acc = acc.bitxor(q);
                }
            }
            black_box(acc)
        });
    });
    group.bench_function(BenchmarkId::new("knuth", label), |b| {
        b.iter(|| {
            let mut acc = Uint::<N>::ZERO;
            for &(n, d) in &cases {
                if let Some(q) = div_exact_knuth::<L, N>(black_box(n), black_box(d)) {
                    acc = acc.bitxor(q);
                }
            }
            black_box(acc)
        });
    });
    group.finish();
}

fn bench_mul_sq_width<const L: usize>(c: &mut Criterion, label: &str) {
    let mut rng = SplitMix64(0xfeed_face_5678_1234 ^ u64::try_from(L).unwrap());
    let pairs: Vec<(Uint<L>, Uint<L>)> = (0..16).map(|_| (rng.uint(), rng.uint())).collect();

    let mut mul_group = c.benchmark_group(format!("widening_mul_algo/{label}"));
    mul_group.bench_function(BenchmarkId::new("karatsuba", label), |b| {
        b.iter(|| {
            let mut acc = 0u64;
            for &(x, y) in &pairs {
                let (lo, hi) = black_box(x).widening_mul(black_box(y));
                acc ^= lo.as_limbs()[0] ^ hi.as_limbs()[L - 1];
            }
            black_box(acc)
        });
    });
    mul_group.bench_function(BenchmarkId::new("schoolbook", label), |b| {
        b.iter(|| {
            let mut acc = 0u64;
            for &(x, y) in &pairs {
                let (lo, hi) = widening_mul_schoolbook(black_box(x), black_box(y));
                acc ^= lo.as_limbs()[0] ^ hi.as_limbs()[L - 1];
            }
            black_box(acc)
        });
    });
    mul_group.finish();

    let mut sq_group = c.benchmark_group(format!("widening_square_algo/{label}"));
    sq_group.bench_function(BenchmarkId::new("karatsuba", label), |b| {
        b.iter(|| {
            let mut acc = 0u64;
            for &(x, _) in &pairs {
                let (lo, hi) = black_box(x).widening_square();
                acc ^= lo.as_limbs()[0] ^ hi.as_limbs()[L - 1];
            }
            black_box(acc)
        });
    });
    sq_group.bench_function(BenchmarkId::new("schoolbook", label), |b| {
        b.iter(|| {
            let mut acc = 0u64;
            for &(x, _) in &pairs {
                let (lo, hi) = widening_square_schoolbook(black_box(x));
                acc ^= lo.as_limbs()[0] ^ hi.as_limbs()[L - 1];
            }
            black_box(acc)
        });
    });
    sq_group.finish();
}

fn bench_div_rem_width<const L: usize>(c: &mut Criterion, label: &str) {
    let mut rng = SplitMix64(0x3333_4444_5555_6666 ^ u64::try_from(L).unwrap());
    let half = L / 2;
    let pairs: Vec<(Uint<L>, Uint<L>)> = (0..16)
        .map(|_| {
            let mut a = rng.uint::<L>().to_limbs();
            a[L - 1] |= 1u64 << 62;
            let mut b = [0u64; L];
            for limb in b.iter_mut().take(half) {
                *limb = rng.next();
            }
            b[half - 1] |= 1u64 << 61;
            (Uint::from_limbs(a), Uint::from_limbs(b))
        })
        .collect();

    let mut group = c.benchmark_group(format!("div_rem_algo/{label}"));
    group.bench_function(BenchmarkId::new("tiered", label), |b| {
        b.iter(|| {
            let mut acc = 0u64;
            for &(x, y) in &pairs {
                if let Some((q, r)) = black_box(x).checked_div_rem(black_box(y)) {
                    acc ^= q.as_limbs()[0] ^ r.as_limbs()[0];
                }
            }
            black_box(acc)
        });
    });
    group.bench_function(BenchmarkId::new("sbpi1", label), |b| {
        b.iter(|| {
            let mut acc = 0u64;
            for &(x, y) in &pairs {
                if let Some((q, r)) = div_rem_sbpi1(black_box(x), black_box(y)) {
                    acc ^= q.as_limbs()[0] ^ r.as_limbs()[0];
                }
            }
            black_box(acc)
        });
    });
    group.finish();
}

fn benches(c: &mut Criterion) {
    bench_gcd_width::<2>(c, "L2_128b");
    bench_gcd_width::<4>(c, "L4_256b");
    bench_gcd_width::<8>(c, "L8_512b");
    bench_gcd_width::<16>(c, "L16_1024b");
    bench_gcd_width::<32>(c, "L32_2048b");
    bench_gcd_width::<64>(c, "L64_4096b");

    bench_div_exact_narrow::<4, 2>(c, "L4_to_L2");
    bench_div_exact_narrow::<8, 4>(c, "L8_to_L4");
    bench_div_exact_narrow::<16, 8>(c, "L16_to_L8");
    bench_div_exact_narrow::<32, 16>(c, "L32_to_L16");
    bench_div_exact_narrow::<64, 32>(c, "L64_to_L32");

    bench_mul_sq_width::<16>(c, "L16_1024b");
    bench_mul_sq_width::<32>(c, "L32_2048b");
    bench_mul_sq_width::<64>(c, "L64_4096b");

    bench_div_rem_width::<16>(c, "L16_1024b");
    bench_div_rem_width::<32>(c, "L32_2048b");
    bench_div_rem_width::<64>(c, "L64_4096b");
}

criterion_group!(algos, benches);
criterion_main!(algos);
