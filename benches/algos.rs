//! Comparative algorithm benchmarks for `zlimb`:
//! - Binary (Stein) vs Euclidean (Knuth-D) GCD across L = 2, 4, 8, 16.
//! - Hensel (2-adic) vs Knuth `div_rem` exact division (same-width and narrowing).

use core::hint::black_box;
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use zlimb::Uint;
use zlimb::internals::{div_exact_hensel, div_exact_knuth, gcd_binary, gcd_euclid};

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

fn benches(c: &mut Criterion) {
    bench_gcd_width::<2>(c, "L2_128b");
    bench_gcd_width::<4>(c, "L4_256b");
    bench_gcd_width::<8>(c, "L8_512b");
    bench_gcd_width::<16>(c, "L16_1024b");

    bench_div_exact_narrow::<4, 2>(c, "L4_to_L2");
    bench_div_exact_narrow::<8, 4>(c, "L8_to_L4");
    bench_div_exact_narrow::<16, 8>(c, "L16_to_L8");
}

criterion_group!(algos, benches);
criterion_main!(algos);
