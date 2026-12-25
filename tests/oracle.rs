//! Independent reference oracle, property tests, and boundary fixtures for
//! `zlimb`.
//!
//! Contains a self-contained bit-serial arbitrary-width unsigned oracle that
//! shares zero limb arithmetic code with `zlimb`, plus exact `u128`/`i128`
//! comparisons at `L = 2` and `proptest` algebraic identity checks across
//! `L = 2, 3, 4, 5, 8, 16, 33`.

use core::cmp::Ordering;
use proptest::prelude::*;
use zlimb::limb;
use zlimb::{Sint, Uint};

// ---------------------------------------------------------------------------
// Independent bit-serial reference oracle (shares NO code with `zlimb`)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
struct BitInt {
    /// Little-endian bits (`false` = 0, `true` = 1), trimmed of trailing `false`.
    bits: Vec<bool>,
}

impl BitInt {
    fn zero() -> Self {
        Self { bits: Vec::new() }
    }

    fn trim(&mut self) {
        while self.bits.last() == Some(&false) {
            self.bits.pop();
        }
    }

    fn from_limbs(limbs: &[u64]) -> Self {
        let mut bits = Vec::with_capacity(limbs.len() * 64);
        for &w in limbs {
            for b in 0..64 {
                bits.push(((w >> b) & 1) != 0);
            }
        }
        let mut out = Self { bits };
        out.trim();
        out
    }

    fn to_limbs<const L: usize>(&self) -> Option<[u64; L]> {
        if self.bits.len() > L * 64 {
            return None;
        }
        let mut limbs = [0u64; L];
        for (i, &bit) in self.bits.iter().enumerate() {
            if bit {
                limbs[i / 64] |= 1u64 << (i % 64);
            }
        }
        Some(limbs)
    }

    fn cmp_val(&self, other: &Self) -> Ordering {
        match self.bits.len().cmp(&other.bits.len()) {
            Ordering::Equal => {
                for i in (0..self.bits.len()).rev() {
                    match self.bits[i].cmp(&other.bits[i]) {
                        Ordering::Equal => {}
                        ord => return ord,
                    }
                }
                Ordering::Equal
            }
            ord => ord,
        }
    }

    fn add(&self, other: &Self) -> Self {
        let n = self.bits.len().max(other.bits.len());
        let mut out = Vec::with_capacity(n + 1);
        let mut carry = false;
        for i in 0..n {
            let a = self.bits.get(i).copied().unwrap_or(false);
            let b = other.bits.get(i).copied().unwrap_or(false);
            let s = u8::from(a) + u8::from(b) + u8::from(carry);
            out.push((s & 1) != 0);
            carry = s >= 2;
        }
        if carry {
            out.push(true);
        }
        let mut res = Self { bits: out };
        res.trim();
        res
    }

    fn sub(&self, other: &Self) -> Option<Self> {
        if self.cmp_val(other) == Ordering::Less {
            return None;
        }
        let mut out = Vec::with_capacity(self.bits.len());
        let mut borrow = false;
        for (i, &bit) in self.bits.iter().enumerate() {
            let a = i8::from(bit);
            let b = i8::from(other.bits.get(i).copied().unwrap_or(false));
            let br = i8::from(borrow);
            let diff = a - b - br;
            if diff < 0 {
                out.push(((diff + 2) & 1) != 0);
                borrow = true;
            } else {
                out.push((diff & 1) != 0);
                borrow = false;
            }
        }
        let mut res = Self { bits: out };
        res.trim();
        Some(res)
    }

    fn mul(&self, other: &Self) -> Self {
        let mut acc = Self::zero();
        for (i, &bit) in other.bits.iter().enumerate() {
            if bit {
                let mut shifted = vec![false; i];
                shifted.extend_from_slice(&self.bits);
                let mut s = Self { bits: shifted };
                s.trim();
                acc = acc.add(&s);
            }
        }
        acc
    }

    /// Independent restoring binary long division.
    fn div_rem(&self, divisor: &Self) -> Option<(Self, Self)> {
        if divisor.bits.is_empty() {
            return None;
        }
        let mut q_bits = vec![false; self.bits.len()];
        let mut rem = Self::zero();
        for i in (0..self.bits.len()).rev() {
            // rem = (rem << 1) | self.bits[i]
            if !rem.bits.is_empty() || self.bits[i] {
                rem.bits.insert(0, self.bits[i]);
            }
            if rem.cmp_val(divisor) != Ordering::Less {
                rem = rem.sub(divisor).unwrap();
                q_bits[i] = true;
            }
        }
        let mut q = Self { bits: q_bits };
        q.trim();
        rem.trim();
        Some((q, rem))
    }
}

fn arb_limbs<const L: usize>() -> impl Strategy<Value = [u64; L]> {
    prop_oneof![
        // Fully uniform random limbs.
        prop::array::uniform(any::<u64>()),
        // Sparse / boundary limbs (0, 1, 2^63, MAX, small values).
        prop::array::uniform(prop_oneof![
            Just(0u64),
            Just(1u64),
            Just(2u64),
            Just(u64::MAX),
            Just(u64::MAX - 1),
            Just(1u64 << 63),
            Just((1u64 << 63) - 1),
            any::<u64>(),
        ]),
    ]
}

// ---------------------------------------------------------------------------
// L = 2 exact comparisons against native u128 / i128
// ---------------------------------------------------------------------------

proptest! {
    #[test]
    fn uint2_matches_u128_exactly(a in any::<u128>(), b in any::<u128>(), shift in 0u32..160u32, word in any::<u64>()) {
        let ua = Uint::<2>::from_u128(a);
        let ub = Uint::<2>::from_u128(b);

        prop_assert_eq!(ua.try_to_u128(), Some(a));
        prop_assert_eq!(ua.try_to_u64(), u64::try_from(a).ok());
        prop_assert_eq!(ua.cmp(&ub), a.cmp(&b));
        prop_assert_eq!(ua.is_zero(), a == 0);
        prop_assert_eq!(ua.is_one(), a == 1);
        prop_assert_eq!(ua.is_even(), a % 2 == 0);
        prop_assert_eq!(ua.is_odd(), a % 2 == 1);
        prop_assert_eq!(ua.leading_zeros(), a.leading_zeros());
        prop_assert_eq!(ua.trailing_zeros(), a.trailing_zeros());
        prop_assert_eq!(ua.bit_len(), 128 - a.leading_zeros());
        prop_assert_eq!(ua.count_ones(), a.count_ones());

        prop_assert_eq!(ua.bitand(ub).try_to_u128(), Some(a & b));
        prop_assert_eq!(ua.bitor(ub).try_to_u128(), Some(a | b));
        prop_assert_eq!(ua.bitxor(ub).try_to_u128(), Some(a ^ b));
        prop_assert_eq!(ua.bitnot().try_to_u128(), Some(!a));

        let expected_shl = if shift >= 128 { 0 } else { a << shift };
        let expected_shr = if shift >= 128 { 0 } else { a >> shift };
        prop_assert_eq!(ua.shl(shift).try_to_u128(), Some(expected_shl));
        prop_assert_eq!(ua.shr(shift).try_to_u128(), Some(expected_shr));
        prop_assert_eq!(ua.checked_shl(shift).and_then(Uint::try_to_u128), a.checked_shl(shift));
        prop_assert_eq!(ua.checked_shr(shift).and_then(Uint::try_to_u128), a.checked_shr(shift));

        prop_assert_eq!(ua.checked_add(ub).and_then(Uint::try_to_u128), a.checked_add(b));
        prop_assert_eq!(ua.checked_sub(ub).and_then(Uint::try_to_u128), a.checked_sub(b));
        prop_assert_eq!(ua.checked_mul(ub).and_then(Uint::try_to_u128), a.checked_mul(b));
        prop_assert_eq!(ua.wrapping_add(ub).try_to_u128(), Some(a.wrapping_add(b)));
        prop_assert_eq!(ua.wrapping_sub(ub).try_to_u128(), Some(a.wrapping_sub(b)));
        prop_assert_eq!(ua.wrapping_mul(ub).try_to_u128(), Some(a.wrapping_mul(b)));
        prop_assert_eq!(ua.checked_mul_word(word).and_then(Uint::try_to_u128), a.checked_mul(u128::from(word)));

        prop_assert_eq!(ua.checked_div(ub).and_then(Uint::try_to_u128), a.checked_div(b));
        prop_assert_eq!(ua.checked_rem(ub).and_then(Uint::try_to_u128), a.checked_rem(b));
        if let (Some(eq), Some(er)) = (a.checked_div(b), a.checked_rem(b)) {
            let (q, r) = ua.checked_div_rem(ub).unwrap();
            prop_assert_eq!(q.try_to_u128(), Some(eq));
            prop_assert_eq!(r.try_to_u128(), Some(er));
            let expected_exact = if er == 0 { Some(eq) } else { None };
            prop_assert_eq!(ua.checked_div_exact(ub).and_then(Uint::try_to_u128), expected_exact);
        } else {
            prop_assert!(ua.checked_div_rem(ub).is_none());
            prop_assert!(ua.checked_div_exact(ub).is_none());
        }

        if let (Some(eqw), Some(erw)) = (a.checked_div(u128::from(word)), a.checked_rem(u128::from(word))) {
            let (qw, rw) = ua.checked_div_rem_word(word).unwrap();
            prop_assert_eq!(qw.try_to_u128(), Some(eqw));
            prop_assert_eq!(u128::from(rw), erw);
        } else {
            prop_assert!(ua.checked_div_rem_word(0).is_none());
        }

        // Exact IEEE-754 bit-for-bit match against `a as f64`.
        #[allow(clippy::as_conversions, clippy::cast_precision_loss)]
        let native_f64 = a as f64;
        prop_assert_eq!(ua.to_f64_lossy().to_bits(), native_f64.to_bits());

        // Formatting match.
        prop_assert_eq!(format!("{ua}"), format!("{a}"));
        prop_assert_eq!(format!("{ua:?}"), format!("{a:?}"));
        prop_assert_eq!(format!("{ua:x}"), format!("{a:x}"));
        prop_assert_eq!(format!("{ua:#x}"), format!("{a:#x}"));
        prop_assert_eq!(format!("{ua:X}"), format!("{a:X}"));
        prop_assert_eq!(format!("{ua:#X}"), format!("{a:#X}"));

        // Little-endian bytes roundtrip.
        let mut buf = [0u8; 16];
        ua.to_le_bytes_into(&mut buf);
        prop_assert_eq!(buf, a.to_le_bytes());
        prop_assert_eq!(Uint::<2>::from_le_bytes(&buf), ua);
        prop_assert_eq!(Uint::<2>::from_le_slice(&buf), Some(ua));

        // Integer square root.
        let s = ua.isqrt();
        let sv = s.try_to_u128().unwrap();
        prop_assert!(sv.checked_mul(sv).unwrap() <= a);
        if let Some(next_sq) = (sv + 1).checked_mul(sv + 1) {
            prop_assert!(a < next_sq);
        }
    }

    #[test]
    fn sint2_matches_i128_exactly(a in any::<i128>(), b in any::<i128>(), w in any::<i64>()) {
        let sa = Sint::<2>::from_i128(a);
        let sb = Sint::<2>::from_i128(b);

        prop_assert_eq!(sa.try_to_i128(), Some(a));
        prop_assert_eq!(sa.try_to_i64(), i64::try_from(a).ok());
        prop_assert_eq!(sa.try_to_u64(), u64::try_from(a).ok());
        prop_assert_eq!(sa.try_to_u128(), u128::try_from(a).ok());
        prop_assert_eq!(sa.cmp(&sb), a.cmp(&b));
        prop_assert_eq!(sa.is_zero(), a == 0);
        prop_assert_eq!(sa.is_one(), a == 1);
        prop_assert_eq!(sa.is_negative(), a < 0);
        prop_assert_eq!(sa.is_positive(), a > 0);
        prop_assert_eq!(sa.is_even(), a % 2 == 0);
        prop_assert_eq!(sa.is_odd(), a % 2 != 0);
        prop_assert_eq!(sa.signum(), i8::try_from(a.signum()).unwrap());
        prop_assert_eq!(sa.unsigned_abs().try_to_u128(), Some(a.unsigned_abs()));
        prop_assert_eq!(sa.bit_len(), 128 - a.unsigned_abs().leading_zeros());

        prop_assert_eq!(sa.checked_add(sb).and_then(Sint::try_to_i128), a.checked_add(b));
        prop_assert_eq!(sa.checked_sub(sb).and_then(Sint::try_to_i128), a.checked_sub(b));
        prop_assert_eq!(sa.checked_neg().and_then(Sint::try_to_i128), a.checked_neg());
        prop_assert_eq!(sa.checked_abs().and_then(Sint::try_to_i128), a.checked_abs());
        prop_assert_eq!(sa.checked_mul(sb).and_then(Sint::try_to_i128), a.checked_mul(b));
        prop_assert_eq!(sa.checked_mul_i64(w).and_then(Sint::try_to_i128), a.checked_mul(i128::from(w)));

        prop_assert_eq!(sa.checked_div_trunc(sb).and_then(Sint::try_to_i128), a.checked_div(b));
        prop_assert_eq!(sa.checked_rem_trunc(sb).and_then(Sint::try_to_i128), a.checked_rem(b));

        // Floor division matches checked_div_trunc/rem_trunc adjusted toward -infinity.
        if let (Some(qt), Some(rt)) = (a.checked_div(b), a.checked_rem(b)) {
            let (qf, rf) = if rt != 0 && (rt < 0) != (b < 0) {
                (qt - 1, rt + b)
            } else {
                (qt, rt)
            };
            let (got_q, got_r) = sa.checked_div_rem_floor(sb).unwrap();
            prop_assert_eq!(got_q.try_to_i128(), Some(qf));
            prop_assert_eq!(got_r.try_to_i128(), Some(rf));
            prop_assert_eq!(sa.checked_div_floor(sb), Some(got_q));
            prop_assert_eq!(sa.checked_rem_floor(sb), Some(got_r));

            let expected_exact = if rt == 0 { Some(qt) } else { None };
            prop_assert_eq!(sa.checked_div_exact(sb).and_then(Sint::try_to_i128), expected_exact);
        } else {
            prop_assert!(sa.checked_div_rem_trunc(sb).is_none());
            prop_assert!(sa.checked_div_rem_floor(sb).is_none());
            prop_assert!(sa.checked_div_exact(sb).is_none());
        }

        // Exact IEEE-754 bit-for-bit match against `a as f64`.
        #[allow(clippy::as_conversions, clippy::cast_precision_loss)]
        let native_f64 = a as f64;
        prop_assert_eq!(sa.to_f64_lossy().to_bits(), native_f64.to_bits());

        prop_assert_eq!(format!("{sa}"), format!("{a}"));
        prop_assert_eq!(format!("{sa:+}"), format!("{a:+}"));
        prop_assert_eq!(format!("{sa:?}"), format!("{a:?}"));

        let mut buf = [0u8; 16];
        sa.to_le_bytes_into(&mut buf);
        prop_assert_eq!(buf, a.to_le_bytes());
        prop_assert_eq!(Sint::<2>::from_le_bytes(&buf), sa);
        prop_assert_eq!(Sint::<2>::from_le_slice(&buf), Some(sa));

        // Checked isqrt.
        if a < 0 {
            prop_assert!(sa.checked_isqrt().is_none());
        } else {
            let r = sa.checked_isqrt().unwrap().try_to_i128().unwrap();
            prop_assert!(r >= 0);
            prop_assert!(r * r <= a);
            if let Some(next_sq) = (r + 1).checked_mul(r + 1) {
                prop_assert!(a < next_sq);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Multi-limb differential oracle tests at L = 3, 4, 5 (including odd widths!)
// ---------------------------------------------------------------------------

macro_rules! oracle_uint_tests {
    ($mod_name:ident, $L:expr, $W:expr) => {
        mod $mod_name {
            use super::*;

            proptest! {
                #![proptest_config(ProptestConfig::with_cases(128))]

                #[test]
                fn add_sub_mul_div_against_bit_oracle(
                    al in arb_limbs::<$L>(),
                    bl in arb_limbs::<$L>(),
                ) {
                    let a = Uint::<$L>::from_limbs(al);
                    let b = Uint::<$L>::from_limbs(bl);
                    let ba = BitInt::from_limbs(&al);
                    let bb = BitInt::from_limbs(&bl);

                    // Comparison
                    prop_assert_eq!(a.cmp(&b), ba.cmp_val(&bb));

                    // Addition
                    let sum_oracle = ba.add(&bb);
                    prop_assert_eq!(
                        a.checked_add(b).map(Uint::to_limbs),
                        sum_oracle.to_limbs::<$L>(),
                    );

                    // Subtraction
                    let diff_oracle = ba.sub(&bb);
                    prop_assert_eq!(
                        a.checked_sub(b).map(Uint::to_limbs),
                        diff_oracle.and_then(|d| d.to_limbs::<$L>()),
                    );

                    // Widening & checked multiplication
                    let prod_oracle = ba.mul(&bb);
                    let wide: Uint<$W> = a.widening_mul_to(b);
                    prop_assert_eq!(Some(wide.to_limbs()), prod_oracle.to_limbs::<$W>());
                    prop_assert_eq!(
                        a.checked_mul(b).map(Uint::to_limbs),
                        prod_oracle.to_limbs::<$L>(),
                    );

                    // Wrapping mul equals low L limbs of widening mul
                    let (wlo, _whi) = a.widening_mul(b);
                    prop_assert_eq!(a.wrapping_mul(b), wlo);

                    // Division and remainder
                    match ba.div_rem(&bb) {
                        None => {
                            prop_assert!(a.checked_div_rem(b).is_none());
                            prop_assert!(a.checked_div_exact(b).is_none());
                        }
                        Some((oq, or)) => {
                            let (q, r) = a.checked_div_rem(b).unwrap();
                            prop_assert_eq!(Some(q.to_limbs()), oq.to_limbs::<$L>());
                            prop_assert_eq!(Some(r.to_limbs()), or.to_limbs::<$L>());

                            // Algebraic identity: q * b + r == a && r < b
                            prop_assert!(r < b);
                            let qb: Uint<$W> = q.widening_mul_to(b);
                            let r_wide: Uint<$W> = r.widen();
                            let a_wide: Uint<$W> = a.widen();
                            prop_assert_eq!(qb.checked_add(r_wide), Some(a_wide));

                            // Exact division agrees with remainder == 0
                            let exact = a.checked_div_exact(b);
                            if r.is_zero() {
                                prop_assert_eq!(exact, Some(q));
                            } else {
                                prop_assert!(exact.is_none());
                            }
                        }
                    }

                    // Narrowing exact division on exact product (a * b) / b == a
                    if !b.is_zero() {
                        let b_wide: Uint<$W> = b.widen();
                        prop_assert_eq!(wide.checked_div_exact_narrow::<$L>(b_wide), Some(a));
                        // Perturbing the product by +1 must fail exact division when b > 1
                        if b > Uint::<$L>::ONE {
                            if let Some(perturbed) = wide.checked_add(Uint::<$W>::ONE) {
                                prop_assert!(perturbed.checked_div_exact_narrow::<$L>(b_wide).is_none());
                            }
                        }
                    }
                }

                #[test]
                fn isqrt_and_gcd_identities(
                    al in arb_limbs::<$L>(),
                    bl in arb_limbs::<$L>(),
                ) {
                    let a = Uint::<$L>::from_limbs(al);
                    let b = Uint::<$L>::from_limbs(bl);

                    // isqrt identity: s^2 <= a < (s + 1)^2
                    let s = a.isqrt();
                    let s_sq: Uint<$W> = s.widening_mul_to(s);
                    let a_wide: Uint<$W> = a.widen();
                    prop_assert!(s_sq <= a_wide);
                    let s1: Uint<$W> = s.widen::<$W>().checked_add(Uint::<$W>::ONE).unwrap();
                    let s1_sq = s1.checked_mul(s1).unwrap();
                    prop_assert!(a_wide < s1_sq);

                    // gcd identities
                    let g = a.gcd(b);
                    prop_assert_eq!(g, b.gcd(a));
                    if a.is_zero() && b.is_zero() {
                        prop_assert!(g.is_zero());
                    } else {
                        prop_assert!(!g.is_zero());
                        let qa = a.checked_div_exact(g).unwrap();
                        let qb = b.checked_div_exact(g).unwrap();
                        prop_assert_eq!(qa.gcd(qb), Uint::<$L>::ONE);
                    }
                }
            }
        }
    };
}

oracle_uint_tests!(oracle_l3, 3, 6);
oracle_uint_tests!(oracle_l4, 4, 8);
oracle_uint_tests!(oracle_l5, 5, 10);
oracle_uint_tests!(oracle_l8, 8, 16);
oracle_uint_tests!(oracle_l9, 9, 18);

fn arb_wide_limbs<const L: usize>() -> impl Strategy<Value = [u64; L]> {
    let limb_strat = prop_oneof![
        Just(0u64),
        Just(1u64),
        Just(2u64),
        Just(u64::MAX),
        Just(u64::MAX - 1),
        Just(1u64 << 63),
        Just((1u64 << 63) - 1),
        any::<u64>(),
    ];
    prop_oneof![
        prop::collection::vec(any::<u64>(), L),
        prop::collection::vec(limb_strat, L),
    ]
    .prop_map(|v| {
        let mut out = [0u64; L];
        out.copy_from_slice(&v);
        out
    })
}

// Wide algebraic identity & cross-tier differential tests at L = 16, 17, 32, 33, 64.
macro_rules! oracle_wide_uint_tests {
    ($mod_name:ident, $L:expr, $W:expr) => {
        mod $mod_name {
            use super::*;

            proptest! {
                #![proptest_config(ProptestConfig::with_cases(32))]

                #[test]
                fn wide_mul_sq_div_isqrt_sint(
                    al in arb_wide_limbs::<$L>(),
                    bl in arb_wide_limbs::<$L>(),
                    d_pick in 0u8..5u8,
                ) {
                    let a = Uint::<$L>::from_limbs(al);
                    let mut b_limbs = bl;
                    // Exercise 1-limb, 2-limb, half-width (BZ), ~2/3-width (q_len < d_len), and full-width divisors.
                    match d_pick {
                        0 => {
                            for w in b_limbs.iter_mut().skip(1) {
                                *w = 0;
                            }
                        }
                        1 => {
                            for w in b_limbs.iter_mut().skip(2) {
                                *w = 0;
                            }
                        }
                        2 => {
                            let h = $L / 2;
                            for w in b_limbs.iter_mut().skip(h) {
                                *w = 0;
                            }
                        }
                        3 => {
                            let cut = ($L * 2) / 3;
                            for w in b_limbs.iter_mut().skip(cut) {
                                *w = 0;
                            }
                        }
                        _ => {}
                    }
                    let b = Uint::<$L>::from_limbs(b_limbs);

                    // Widening mul & square match limb schoolbook exactly.
                    let (mlo, mhi) = a.widening_mul(b);
                    let (slo, shi) = limb::widening_mul_limbs(al, b_limbs);
                    prop_assert_eq!((mlo.to_limbs(), mhi.to_limbs()), (slo, shi));
                    let (qlo, qhi) = a.widening_square();
                    let (qslo, qshi) = limb::widening_mul_limbs(al, al);
                    prop_assert_eq!((qlo.to_limbs(), qhi.to_limbs()), (qslo, qshi));

                    // Division identity q * b + r == a && r < b.
                    if b.is_zero() {
                        prop_assert!(a.checked_div_rem(b).is_none());
                    } else {
                        let (q, r) = a.checked_div_rem(b).unwrap();
                        prop_assert!(r < b);
                        let qb: Uint<$W> = q.widening_mul_to(b);
                        prop_assert_eq!(qb.checked_add(r.widen()), Some(a.widen()));
                        #[cfg(feature = "internals")]
                        prop_assert_eq!(zlimb::internals::div_rem_sbpi1(a, b), Some((q, r)));
                    }

                    // Narrowing exact division on (a_lo * b_lo) / b_lo.
                    let mut d_n_limbs = [0u64; $L];
                    let half = $L / 2;
                    d_n_limbs[..half].copy_from_slice(&b_limbs[..half]);
                    if d_n_limbs.iter().any(|&w| w != 0) {
                        let mut q_n_limbs = [0u64; $L];
                        q_n_limbs[..half].copy_from_slice(&al[..half]);
                        let q_n = Uint::<$L>::from_limbs(q_n_limbs);
                        let d_n = Uint::<$L>::from_limbs(d_n_limbs);
                        let prod_n = q_n.checked_mul(d_n).unwrap();
                        prop_assert_eq!(prod_n.checked_div_exact(d_n), Some(q_n));
                    }

                    // isqrt identity: s^2 <= a < (s + 1)^2.
                    let s = a.isqrt();
                    let s_sq: Uint<$W> = s.widening_mul_to(s);
                    let a_w: Uint<$W> = a.widen();
                    prop_assert!(s_sq <= a_w);
                    let s1 = s.widen::<$W>().checked_add(Uint::<$W>::ONE).unwrap();
                    prop_assert!(a_w < s1.checked_mul(s1).unwrap());

                    // Signed truncating division identity (all sign combos + MIN/0).
                    let sa = Sint::<$L>::from_twos_complement_limbs(al);
                    let sb = Sint::<$L>::from_twos_complement_limbs(b_limbs);
                    if let Some((qt, rt)) = sa.checked_div_rem_trunc(sb) {
                        let qb: Sint<$W> = qt.widening_mul(sb);
                        prop_assert_eq!(qb.checked_add(rt.widen()), Some(sa.widen()));
                        prop_assert!(rt.unsigned_abs() < sb.unsigned_abs());
                        if !rt.is_zero() {
                            prop_assert_eq!(rt.is_negative(), sa.is_negative());
                        }
                    } else {
                        prop_assert!(
                            sb.is_zero() || (sa == Sint::<$L>::MIN && sb == Sint::<$L>::NEG_ONE)
                        );
                    }
                }
            }
        }
    };
}

oracle_wide_uint_tests!(oracle_l16, 16, 32);
oracle_wide_uint_tests!(oracle_l17, 17, 34);
oracle_wide_uint_tests!(oracle_l32, 32, 64);
oracle_wide_uint_tests!(oracle_l33, 33, 66);
oracle_wide_uint_tests!(oracle_l64, 64, 128);

// Signed multi-limb algebraic identities at L = 3, 4, 5
macro_rules! oracle_sint_tests {
    ($mod_name:ident, $L:expr, $W:expr) => {
        mod $mod_name {
            use super::*;

            proptest! {
                #![proptest_config(ProptestConfig::with_cases(128))]

                #[test]
                fn sint_identities(
                    al in arb_limbs::<$L>(),
                    bl in arb_limbs::<$L>(),
                    w in any::<i64>(),
                ) {
                    let a = Sint::<$L>::from_twos_complement_limbs(al);
                    let b = Sint::<$L>::from_twos_complement_limbs(bl);

                    // Widening mul + narrowing div_exact roundtrip
                    let prod: Sint<$W> = a.widening_mul(b);
                    if !b.is_zero() {
                        let b_wide: Sint<$W> = b.widen();
                        prop_assert_eq!(prod.checked_div_exact_narrow::<$L>(b_wide), Some(a));
                    }
                    // checked_mul agrees with try_narrow of widening_mul
                    prop_assert_eq!(a.checked_mul(b), prod.try_narrow::<$L>());

                    // widening_mul_i64 agrees with full Sint<W> widening multiply
                    let (wlo, whi) = a.widening_mul_i64(w);
                    let prod_w: Sint<$W> = a.widen::<$W>().checked_mul(Sint::<$W>::from_i64(w)).unwrap();
                    let expected_lo_limbs: [u64; $L] = prod_w.to_twos_complement_limbs()[..$L].try_into().unwrap();
                    let expected_hi = prod_w.to_twos_complement_limbs()[$L].cast_signed();
                    prop_assert_eq!(wlo.to_limbs(), expected_lo_limbs);
                    prop_assert_eq!(whi, expected_hi);

                    // Truncating & floor division identities
                    if let Some((qt, rt)) = a.checked_div_rem_trunc(b) {
                        let qb: Sint<$W> = qt.widening_mul(b);
                        let rw: Sint<$W> = rt.widen();
                        let aw: Sint<$W> = a.widen();
                        prop_assert_eq!(qb.checked_add(rw), Some(aw));
                        prop_assert!(rt.unsigned_abs() < b.unsigned_abs());
                        if !rt.is_zero() {
                            prop_assert_eq!(rt.is_negative(), a.is_negative());
                        }
                        if rt.is_zero() {
                            prop_assert_eq!(a.checked_div_exact(b), Some(qt));
                        } else {
                            prop_assert!(a.checked_div_exact(b).is_none());
                        }
                    } else {
                        prop_assert!(b.is_zero() || (a == Sint::<$L>::MIN && b == Sint::<$L>::NEG_ONE));
                    }

                    if let Some((qf, rf)) = a.checked_div_rem_floor(b) {
                        let qb: Sint<$W> = qf.widening_mul(b);
                        let rw: Sint<$W> = rf.widen();
                        let aw: Sint<$W> = a.widen();
                        prop_assert_eq!(qb.checked_add(rw), Some(aw));
                        prop_assert!(rf.unsigned_abs() < b.unsigned_abs());
                        if !rf.is_zero() {
                            prop_assert_eq!(rf.is_negative(), b.is_negative());
                        }
                    } else {
                        prop_assert!(b.is_zero() || (a == Sint::<$L>::MIN && b == Sint::<$L>::NEG_ONE));
                    }

                    // Signed GCD identities
                    let ug = a.unsigned_gcd(b);
                    prop_assert_eq!(ug, b.unsigned_gcd(a));
                    prop_assert_eq!(a.checked_gcd(b), ug.try_into_signed());
                }
            }
        }
    };
}

oracle_sint_tests!(sint_l3, 3, 6);
oracle_sint_tests!(sint_l4, 4, 8);
oracle_sint_tests!(sint_l5, 5, 10);

// ---------------------------------------------------------------------------
// Targeted boundary and adversarial fixtures
// ---------------------------------------------------------------------------

#[test]
fn knuth_d_add_back_trigger_exact() {
    // Classic Knuth TAOCP Vol. 2 §4.3.1 Exercise 21 trigger for base 2^64:
    // u = (2^63 - 1) * 2^192, v = 2^63 * 2^128 + (2^64 - 1).
    // Trial quotient qhat = 2^64 - 2 with rhat = 0 passes the D3 check,
    // then D4 underflows and MUST invoke the D6 add-back path.
    let u = Uint::<4>::from_limbs([0, 0, 0, (1u64 << 63) - 1]);
    let v = Uint::<4>::from_limbs([u64::MAX, 0, 1u64 << 63, 0]);
    let (q, r) = u.checked_div_rem(v).unwrap();

    assert!(r < v);
    let prod: Uint<8> = q.widening_mul_to(v);
    let recon = prod.checked_add(r.widen()).unwrap();
    assert_eq!(recon, u.widen());
    assert_eq!(q, Uint::<4>::from_u64(u64::MAX - 2));

    // Also test a shifted variant where normalization shift != 0.
    let u2 = u.shr(7);
    let v2 = v.shr(7);
    let (q2, r2) = u2.checked_div_rem(v2).unwrap();
    assert!(r2 < v2);
    assert_eq!(
        q2.widening_mul_to::<8>(v2).checked_add(r2.widen()),
        Some(u2.widen())
    );

    // Also test equal-limb u2 == v1 branch in Knuth D3.
    let u3 = Uint::<4>::from_limbs([u64::MAX, u64::MAX, 1u64 << 63, 1u64 << 63]);
    let v3 = Uint::<4>::from_limbs([1, 0, 1u64 << 63, 0]);
    let (q3, r3) = u3.checked_div_rem(v3).unwrap();
    assert!(r3 < v3);
    assert_eq!(
        q3.widening_mul_to::<8>(v3).checked_add(r3.widen()),
        Some(u3.widen())
    );
}

#[test]
fn div_exact_edge_and_overflow_cases() {
    // Even divisors with large trailing zero counts across limb boundaries (74 trailing zeros).
    let d = Uint::<4>::from_limbs([0, 3 << 10, 0, 0]);
    let q_true = Uint::<2>::from_limbs([0x1234_5678_9abc_def1, 0xfedc_ba98_7654_3210]);
    let n: Uint<4> = q_true.widen::<4>().checked_mul(d).unwrap();
    assert_eq!(n.checked_div_exact_narrow::<2>(d), Some(q_true));
    assert_eq!(n.checked_div_exact(d), Some(q_true.widen()));

    // Dividend with fewer trailing zeros than divisor -> None immediately.
    let n_odd = n.bitor(Uint::<4>::ONE);
    assert!(n_odd.checked_div_exact_narrow::<2>(d).is_none());

    // Exact division where quotient does NOT fit in N limbs -> None.
    let big_q = Uint::<4>::from_limbs([1, 2, 1, 0]);
    let d_small = Uint::<4>::from_u64(17);
    let prod = big_q.checked_mul(d_small).unwrap();
    assert_eq!(prod.checked_div_exact(d_small), Some(big_q));
    assert!(prod.checked_div_exact_narrow::<2>(d_small).is_none());

    // Non-exact where Hensel lifting produces a large candidate q whose
    // product q * d overflows L limbs -> must return None (never wrap-match!).
    let n_wrap = Uint::<2>::from_u64(1);
    let d_large = Uint::<2>::from_limbs([3, u64::MAX]);
    assert!(n_wrap.checked_div_exact(d_large).is_none());

    // Signed narrowing exact division right at Sint::<2>::MIN and MAX+1 boundaries.
    let d_pos = Sint::<4>::from_i64(7);
    let min2_wide: Sint<4> = Sint::<2>::MIN.widen();
    let prod_min = min2_wide.checked_mul(d_pos).unwrap();
    assert_eq!(
        prod_min.checked_div_exact_narrow::<2>(d_pos),
        Some(Sint::<2>::MIN)
    );
    // Negating makes quotient +2^127 = Sint::<2>::MAX + 1 -> must fail narrowing to Sint<2>.
    let prod_over = prod_min.checked_neg().unwrap();
    assert!(prod_over.checked_div_exact_narrow::<2>(d_pos).is_none());
    assert_eq!(
        prod_over.checked_div_exact(d_pos),
        Some(Sint::<4>::from_twos_complement_limbs([0, 1u64 << 63, 0, 0]))
    );
}

#[test]
fn sint_min_and_zero_boundaries() {
    let min = Sint::<4>::MIN;
    let max = Sint::<4>::MAX;
    let neg1 = Sint::<4>::NEG_ONE;
    let zero = Sint::<4>::ZERO;
    let one = Sint::<4>::ONE;

    assert!(min.checked_neg().is_none());
    assert!(min.checked_abs().is_none());
    assert!(min.checked_sub(one).is_none());
    assert!(max.checked_add(one).is_none());
    assert!(zero.checked_sub(min).is_none());
    assert_eq!(min.checked_sub(min), Some(zero));
    assert_eq!(min.checked_add(max), Some(neg1));
    assert_eq!(min.checked_mul(one), Some(min));
    assert!(min.checked_mul(neg1).is_none());
    assert_eq!(min.checked_mul(zero), Some(zero));
    assert_eq!(min.checked_mul_i64(1), Some(min));
    assert!(min.checked_mul_i64(-1).is_none());

    assert!(min.checked_div_rem_trunc(neg1).is_none());
    assert!(min.checked_div_rem_floor(neg1).is_none());
    assert!(min.checked_div_exact(neg1).is_none());
    assert!(min.checked_div_rem_trunc(zero).is_none());
    assert!(min.checked_div_rem_floor(zero).is_none());
    assert!(min.checked_div_exact(zero).is_none());

    // Floor division on MIN by positive and negative divisors.
    let (qf, rf) = min.checked_div_rem_floor(Sint::<4>::from_i64(3)).unwrap();
    assert!(rf >= zero && rf < Sint::<4>::from_i64(3));
    assert_eq!(
        qf.widening_mul::<8>(Sint::<4>::from_i64(3))
            .checked_add(rf.widen()),
        Some(min.widen())
    );

    // GCD with MIN.
    assert!(min.checked_gcd(min).is_none());
    assert!(min.checked_gcd(zero).is_none());
    assert_eq!(min.unsigned_gcd(min), min.unsigned_abs());
    assert_eq!(
        min.checked_gcd(Sint::<4>::from_i64(6)),
        Some(Sint::<4>::from_i64(2))
    );
    assert_eq!(zero.checked_gcd(zero), Some(zero));
}

#[test]
fn display_recursive_wide_chunks_and_hex() {
    // L = 33 has 2112 bits (> 635 decimal digits), exercising the recursive
    // chunk path (> 32 base-10^19 chunks) in `fmt::fmt_nonzero_dec`.
    let ten_19 = Uint::<33>::from_u64(10_000_000_000_000_000_000);
    let mut val = Uint::<33>::ONE;
    for _ in 0..33 {
        val = val.checked_mul(ten_19).unwrap();
    }
    val = val.checked_add(Uint::<33>::from_u64(42)).unwrap();

    let s = format!("{val}");
    // 10^(19*33) + 42 = "1" + 625 zeros + "42" (628 digits total).
    assert_eq!(s.len(), 33 * 19 + 1);
    assert!(s.starts_with('1'));
    assert!(s.ends_with("00000000000000042"));
    assert!(s[1..s.len() - 2].bytes().all(|b| b == b'0'));

    // Negative L = 33 value.
    let neg_s = format!("{}", val.try_into_signed().unwrap().checked_neg().unwrap());
    assert_eq!(neg_s, format!("-{s}"));

    // Zero formatting.
    assert_eq!(format!("{}", Uint::<4>::ZERO), "0");
    assert_eq!(format!("{:x}", Uint::<4>::ZERO), "0");
    assert_eq!(format!("{:#x}", Uint::<4>::ZERO), "0x0");
    assert_eq!(format!("{:X}", Uint::<4>::ZERO), "0");
    assert_eq!(format!("{}", Sint::<4>::ZERO), "0");
    assert_eq!(format!("{:+}", Sint::<4>::ZERO), "+0");
}

#[test]
fn to_f64_lossy_rounding_and_infinity_boundaries() {
    // Exact 53-bit boundary and ties-to-even.
    let two_53 = Uint::<2>::ONE.shl(53);
    assert_eq!(
        two_53.to_f64_lossy().to_bits(),
        (1u64 << 53).to_bits_compat()
    );
    // 2^53 + 1: halfway between 2^53 (even) and 2^53 + 2 (odd) -> rounds to 2^53.
    let t_even = two_53.checked_add(Uint::<2>::ONE).unwrap();
    assert_eq!(
        t_even.to_f64_lossy().to_bits(),
        (1u64 << 53).to_bits_compat()
    );
    // 2^53 + 3: halfway between 2^53 + 2 (odd) and 2^53 + 4 (even) -> rounds to 2^53 + 4.
    let t_odd = two_53.checked_add(Uint::<2>::from_u64(3)).unwrap();
    assert_eq!(
        t_odd.to_f64_lossy().to_bits(),
        ((1u64 << 53) + 4).to_bits_compat()
    );
    // 2^53 + 2: exact.
    let t_exact = two_53.checked_add(Uint::<2>::from_u64(2)).unwrap();
    assert_eq!(
        t_exact.to_f64_lossy().to_bits(),
        ((1u64 << 53) + 2).to_bits_compat()
    );

    // Mantissa carry into exponent overflow: 2^1024 - 1 rounds up to +inf!
    let max_16 = Uint::<16>::MAX; // 2^1024 - 1
    assert!(max_16.to_f64_lossy().is_infinite() && max_16.to_f64_lossy().is_sign_positive());
    // Strict > 1024 bits -> +inf.
    let over_17 = Uint::<17>::ONE.shl(1024);
    assert!(over_17.to_f64_lossy().is_infinite() && over_17.to_f64_lossy().is_sign_positive());
    // Negative overflow -> -inf.
    let neg_over = Sint::<17>::MIN;
    assert!(neg_over.to_f64_lossy().is_infinite() && neg_over.to_f64_lossy().is_sign_negative());
    // Largest exact finite f64 = (2^53 - 1) * 2^971.
    let f64_max_int = Uint::<16>::from_u64((1u64 << 53) - 1).shl(971);
    assert_eq!(f64_max_int.to_f64_lossy().to_bits(), f64::MAX.to_bits());
}

trait F64BitsCompat {
    fn to_bits_compat(self) -> u64;
}
impl F64BitsCompat for u64 {
    #[allow(clippy::as_conversions, clippy::cast_precision_loss)]
    fn to_bits_compat(self) -> u64 {
        (self as f64).to_bits()
    }
}

#[test]
fn conversions_slices_and_limbs_module() {
    // Uint::from_le_slice edge cases.
    assert_eq!(Uint::<2>::from_le_slice(&[]), Some(Uint::<2>::ZERO));
    assert_eq!(
        Uint::<2>::from_le_slice(&[0x42]),
        Some(Uint::<2>::from_u8(0x42))
    );
    assert_eq!(
        Uint::<2>::from_le_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
        Some(Uint::<2>::ONE)
    );
    assert!(Uint::<2>::from_le_slice(&[0; 17].map(|_| 1)).is_none());

    // Sint::from_le_slice edge cases.
    assert!(Sint::<2>::from_le_slice(&[]).is_none());
    assert_eq!(Sint::<2>::from_le_slice(&[0xFF]), Some(Sint::<2>::NEG_ONE));
    assert_eq!(
        Sint::<2>::from_le_slice(&[0x7F]),
        Some(Sint::<2>::from_i8(127))
    );
    // 17-byte +2^127 must fail Sint<2> (sign bit mismatch on byte 15).
    let mut pos_2_127 = [0u8; 17];
    pos_2_127[15] = 0x80;
    assert!(Sint::<2>::from_le_slice(&pos_2_127).is_none());
    // 17-byte -2^127 (MIN) must succeed!
    let mut neg_2_127 = [0u8; 17];
    neg_2_127[15] = 0x80;
    neg_2_127[16] = 0xFF;
    assert_eq!(Sint::<2>::from_le_slice(&neg_2_127), Some(Sint::<2>::MIN));
    // 17-byte with non-sign-extension top byte must fail.
    let mut bad_ext = [0u8; 17];
    bad_ext[16] = 0x01;
    assert!(Sint::<2>::from_le_slice(&bad_ext).is_none());

    // Halves & widen/narrow.
    let lo = Uint::<2>::from_u128(0x0123_4567_89ab_cdef_fedc_ba98_7654_3210);
    let hi = Uint::<2>::from_u128(0xaaaa_bbbb_cccc_dddd_eeee_ffff_0000_1111);
    let joined = Uint::<4>::from_halves(lo, hi);
    assert_eq!(joined.split_halves::<2>(), (lo, hi));
    assert!(joined.try_narrow::<2>().is_none());
    assert_eq!(lo.widen::<4>().try_narrow::<2>(), Some(lo));

    // Sint widen/narrow & unsigned conversions.
    assert_eq!(
        Sint::<2>::MIN.widen::<4>().try_narrow::<2>(),
        Some(Sint::<2>::MIN)
    );
    assert_eq!(
        Sint::<2>::MAX.widen::<4>().try_narrow::<2>(),
        Some(Sint::<2>::MAX)
    );
    assert!(
        Sint::<4>::try_from_u128(u128::MAX)
            .unwrap()
            .try_narrow::<2>()
            .is_none()
    );
    assert!(Sint::<2>::try_from_u128(u128::MAX).is_none());
    assert_eq!(
        Sint::<2>::try_from_unsigned(Uint::<2>::ONE),
        Some(Sint::<2>::ONE)
    );
    assert_eq!(Sint::<2>::ONE.try_into_unsigned(), Some(Uint::<2>::ONE));
    assert!(Sint::<2>::NEG_ONE.try_into_unsigned().is_none());

    // From impls & Default.
    assert_eq!(Uint::<2>::default(), Uint::<2>::ZERO);
    assert_eq!(Sint::<2>::default(), Sint::<2>::ZERO);
    assert_eq!(Uint::<2>::from(7u8), Uint::<2>::from_u8(7));
    assert_eq!(Uint::<2>::from(7u16), Uint::<2>::from_u16(7));
    assert_eq!(Uint::<2>::from(7u32), Uint::<2>::from_u32(7));
    assert_eq!(Uint::<2>::from(7u64), Uint::<2>::from_u64(7));
    assert_eq!(Uint::<2>::from(7u128), Uint::<2>::from_u128(7));
    assert_eq!(Sint::<2>::from(-7i8), Sint::<2>::from_i8(-7));
    assert_eq!(Sint::<2>::from(-7i16), Sint::<2>::from_i16(-7));
    assert_eq!(Sint::<2>::from(-7i32), Sint::<2>::from_i32(-7));
    assert_eq!(Sint::<2>::from(-7i64), Sint::<2>::from_i64(-7));
    assert_eq!(Sint::<2>::from(-7i128), Sint::<2>::from_i128(-7));
    assert_eq!(Sint::<2>::from(7u8), Sint::<2>::from_u8(7));
    assert_eq!(Sint::<2>::from(7u16), Sint::<2>::from_u16(7));
    assert_eq!(Sint::<2>::from(7u32), Sint::<2>::from_u32(7));
    assert_eq!(Sint::<2>::from(7u64), Sint::<2>::from_u64(7));

    // Limb primitives.
    assert_eq!(limb::adc(u64::MAX, 1, false), (0, true));
    assert_eq!(limb::adc(u64::MAX, u64::MAX, true), (u64::MAX, true));
    assert_eq!(limb::sbb(0, 0, true), (u64::MAX, true));
    assert_eq!(limb::sbb(5, 3, false), (2, false));
    assert_eq!(limb::widening_mul(u64::MAX, u64::MAX), (1, u64::MAX - 1));
    assert_eq!(
        limb::mac(u64::MAX, u64::MAX, u64::MAX, u64::MAX),
        (u64::MAX, u64::MAX)
    );
    let mut out = [99u64; 6];
    limb::schoolbook_mul_into(&[u64::MAX, 2], &[3, 0, 5], &mut out);
    let expected = Uint::<3>::from_limbs([u64::MAX, 2, 0])
        .widening_mul_to::<6>(Uint::<3>::from_limbs([3, 0, 5]));
    assert_eq!(out, expected.to_limbs());

    // bit() out of range returns false.
    assert!(!Uint::<2>::MAX.bit(128));
    assert!(Uint::<2>::MAX.bit(127));

    // as_limbs / as_twos_complement_limbs.
    let x = Uint::<3>::from_limbs([11, 22, 33]);
    assert_eq!(x.as_limbs(), &[11, 22, 33]);
    let sx = Sint::<3>::from_i64(-5);
    assert_eq!(sx.as_twos_complement_limbs()[0], (-5i64).cast_unsigned());
}

#[test]
fn widening_square_and_isqrt_precision_doubling() {
    // widening_square across even and odd widths (incl. L = 2, 3, 4, 5, 8, 16, 33).
    let x = Uint::<3>::from_limbs([11, 22, 33]);
    assert_eq!(x.widening_square(), x.widening_mul(x));
    macro_rules! check_sq {
        ($L:expr) => {{
            let mut limbs = [0u64; $L];
            for (i, w) in limbs.iter_mut().enumerate() {
                *w = 0x9e37_79b9_7f4a_7c15u64.wrapping_mul(u64::try_from(i).unwrap() + 1)
                    ^ 0xdead_beef;
            }
            let u = Uint::<$L>::from_limbs(limbs);
            assert_eq!(u.widening_square(), u.widening_mul(u));
            assert_eq!(
                Uint::<$L>::MAX.widening_square(),
                Uint::<$L>::MAX.widening_mul(Uint::<$L>::MAX)
            );
        }};
    }
    check_sq!(2);
    check_sq!(3);
    check_sq!(4);
    check_sq!(5);
    check_sq!(8);
    check_sq!(9);
    check_sq!(16);
    check_sq!(17);
    check_sq!(32);
    check_sq!(33);
    check_sq!(64);
}

#[test]
fn isqrt_saturation_and_underflow_edges() {
    // Saturation (r' == 2*s'), s^2 - 1 underflow, and odd active widths across L = 2..=64.
    macro_rules! check_isqrt_edges {
        ($L:expr, $W:expr) => {{
            let max_u = Uint::<$L>::MAX;
            let sm = max_u.isqrt();
            let sm_sq: Uint<$W> = sm.widening_mul_to(sm);
            assert!(sm_sq <= max_u.widen());
            let sm1 = sm.widen::<$W>().checked_add(Uint::<$W>::ONE).unwrap();
            assert!(max_u.widen::<$W>() < sm1.checked_mul(sm1).unwrap());

            // Force s^2 - 1 underflow with high low half q = B^h - 1.
            let mut s_limbs = [u64::MAX; $L];
            for w in s_limbs.iter_mut().skip($L / 2) {
                *w = 0;
            }
            s_limbs[$L / 2 - 1] = u64::MAX;
            if $L >= 4 {
                s_limbs[$L / 2 - 1] = (1u64 << 63) | 0x1234;
            }
            let s_cand = Uint::<$L>::from_limbs(s_limbs);
            let sq_exact = s_cand.checked_mul(s_cand).unwrap();
            let sq_minus_1 = sq_exact.checked_sub(Uint::<$L>::ONE).unwrap();
            assert_eq!(sq_exact.isqrt(), s_cand);
            assert_eq!(
                sq_minus_1.isqrt(),
                s_cand.checked_sub(Uint::<$L>::ONE).unwrap()
            );
        }};
    }
    check_isqrt_edges!(2, 4);
    check_isqrt_edges!(3, 6);
    check_isqrt_edges!(4, 8);
    check_isqrt_edges!(5, 10);
    check_isqrt_edges!(8, 16);
    check_isqrt_edges!(9, 18);
    check_isqrt_edges!(16, 32);
    check_isqrt_edges!(17, 34);
    check_isqrt_edges!(32, 64);
    check_isqrt_edges!(33, 66);
    check_isqrt_edges!(64, 128);

    // Regression: isqrt on L = 4, 9, 16, 33 (covers full-width Newton and active >= 9 precision doubling).
    for val in [
        Uint::<4>::from_limbs([u64::MAX, u64::MAX, u64::MAX, u64::MAX]),
        Uint::<4>::from_limbs([0, 0, u64::MAX, u64::MAX]),
        Uint::<4>::from_limbs([1, 0, 0, 1u64 << 63]),
        Uint::<4>::from_limbs([u64::MAX, u64::MAX, 0, 1u64 << 62]),
    ] {
        let s = val.isqrt();
        let s_sq: Uint<8> = s.widening_mul_to(s);
        let v_wide: Uint<8> = val.widen();
        assert!(s_sq <= v_wide);
        let s1 = s.widen::<8>().checked_add(Uint::<8>::ONE).unwrap();
        assert!(v_wide < s1.checked_mul(s1).unwrap());
    }
    let mut hi_9 = [0u64; 9];
    hi_9[8] = 1u64 << 63;
    hi_9[0] = 3;
    for val in [Uint::<9>::MAX, Uint::<9>::from_limbs(hi_9)] {
        let s = val.isqrt();
        assert!(s.widening_mul_to::<18>(s) <= val.widen());
        let s1 = s.widen::<18>().checked_add(Uint::<18>::ONE).unwrap();
        assert!(val.widen::<18>() < s1.checked_mul(s1).unwrap());
    }
    let mut hi_16 = [0u64; 16];
    hi_16[15] = 1u64 << 62;
    hi_16[0] = 7;
    for val in [Uint::<16>::MAX, Uint::<16>::from_limbs(hi_16)] {
        let s = val.isqrt();
        assert!(s.widening_mul_to::<32>(s) <= val.widen());
        let s1 = s.widen::<32>().checked_add(Uint::<32>::ONE).unwrap();
        assert!(val.widen::<32>() < s1.checked_mul(s1).unwrap());
    }
    let mut hi_33 = [0u64; 33];
    hi_33[32] = 1u64 << 61;
    hi_33[0] = 9;
    for val in [Uint::<33>::MAX, Uint::<33>::from_limbs(hi_33)] {
        let s = val.isqrt();
        assert!(s.widening_mul_to::<66>(s) <= val.widen());
        let s1 = s.widen::<66>().checked_add(Uint::<66>::ONE).unwrap();
        assert!(val.widen::<66>() < s1.checked_mul(s1).unwrap());
    }
}

#[test]
fn uint_sint_helper_edges() {
    assert_eq!(Uint::<4>::from_u64(42).try_to_u64(), Some(42));
    assert_eq!(Uint::<4>::from_limbs([0, 1, 0, 0]).try_to_u64(), None);
    assert_eq!(Uint::<4>::from_u128(12345).try_to_u128(), Some(12345));
    assert_eq!(Uint::<4>::from_limbs([0, 0, 1, 0]).try_to_u128(), None);
    assert_eq!(Uint::<4>::from_u64(7).cast_signed(), Sint::<4>::from_i64(7));
    assert!(Uint::<4>::ZERO.is_zero());
    assert!(!Uint::<4>::ONE.is_zero());
    assert!(Uint::<4>::ONE.is_one());
    assert!(!Uint::<4>::from_u64(2).is_one());
    assert!(!Uint::<4>::from_limbs([1, 0, 1, 0]).is_one());
    assert!(Uint::<4>::from_u64(2).is_even());
    assert!(!Uint::<4>::ONE.is_even());
    assert!((Uint::<4>::from_u64(1u64 << 53).to_f64_lossy() - 9_007_199_254_740_992.0).abs() < 1.0);
    assert!(Uint::<4>::from_limbs([5, 0, 2, 0]).to_f64_lossy() > 0.0);
    assert_eq!(
        Uint::<4>::from_limbs([0, 0, 1, 0]).checked_mul(Uint::<4>::from_limbs([0, 0, 1, 0])),
        None
    );
    assert_eq!(Uint::<4>::MAX.checked_mul(Uint::<4>::from_u64(2)), None);
    assert_eq!(Sint::<4>::from_i64(-99).try_to_i64(), Some(-99));
    assert_eq!(Sint::<4>::MAX.try_to_i64(), None);
    assert_eq!(Sint::<4>::from_i128(-12345).try_to_i128(), Some(-12345));
    assert_eq!(Sint::<4>::MIN.try_to_i128(), None);
    assert_eq!(Sint::<4>::MIN.checked_neg(), None);
    assert_eq!(Sint::<4>::MIN.checked_abs(), None);
    assert_eq!(Sint::<4>::MAX.checked_add(Sint::<4>::ONE), None);
    assert_eq!(Sint::<4>::MIN.checked_sub(Sint::<4>::ONE), None);
    assert_eq!(limb::div_rem_word([1u64, 2, 3, 4], 0), None);
    assert_eq!(limb::div_rem_word([0u64; 4], 7), Some(([0u64; 4], 0)));
    assert_eq!(
        limb::div_rem_word([17u64, 0, 0, 0], 5),
        Some(([3, 0, 0, 0], 2))
    );
    assert_eq!(
        limb::div_rem_word([0u64, 1, 0, 0], 4),
        Some(([1u64 << 62, 0, 0, 0], 0))
    );
    let (q, r) = limb::div_rem_word([u64::MAX, u64::MAX, 1, 0], 3).unwrap();
    assert!(r < 3 && q[2] == 0);
}

#[cfg(feature = "internals")]
#[test]
fn internals_variants_match_public_api() {
    use zlimb::internals;

    let pairs = [
        (Uint::<4>::ZERO, Uint::<4>::ZERO),
        (Uint::<4>::from_u64(48), Uint::<4>::from_u64(18)),
        (
            Uint::<4>::from_limbs([0x1234_5678, 0x9abc_def0, 0xdead_beef, 0x0102_0304]),
            Uint::<4>::from_limbs([0xfeed_face, 0xcafe_babe, 0x0bad_f00d, 0x0001_0002]),
        ),
        (
            Uint::<4>::from_limbs([0, 0, 12, 0]),
            Uint::<4>::from_limbs([0, 0, 18, 0]),
        ),
    ];
    for (a, b) in pairs {
        let g = a.gcd(b);
        assert_eq!(internals::gcd_binary(a, b), g);
        assert_eq!(internals::gcd_euclid(a, b), g);
    }

    let q = Uint::<2>::from_limbs([0xaaaa_bbbb_cccc_dddd, 0x1111_2222_3333_4444]);
    let d = Uint::<4>::from_limbs([0x0000_0000_ffff_ff00, 0x1234_5678, 0, 0]);
    let n = q.widen::<4>().checked_mul(d).unwrap();
    assert_eq!(internals::div_exact_hensel::<4, 2>(n, d), Some(q));
    assert_eq!(internals::div_exact_knuth::<4, 2>(n, d), Some(q));
    let n_bad = n.checked_add(Uint::<4>::ONE).unwrap();
    assert!(internals::div_exact_hensel::<4, 2>(n_bad, d).is_none());
    assert!(internals::div_exact_knuth::<4, 2>(n_bad, d).is_none());
    assert!(internals::div_exact_knuth::<4, 2>(n, Uint::<4>::ZERO).is_none());
    let wide_q = Uint::<4>::from_limbs([1, 2, 3, 0]);
    let wide_n = wide_q.checked_mul(Uint::<4>::from_u64(5)).unwrap();
    assert!(internals::div_exact_knuth::<4, 2>(wide_n, Uint::<4>::from_u64(5)).is_none());

    let a16 = Uint::<16>::from_limbs([0x1234_5678_9abc_def1; 16]);
    let b16 = Uint::<16>::from_limbs([0xfedc_ba98_7654_3211; 16]);
    assert_eq!(
        internals::widening_mul_schoolbook(a16, b16),
        a16.widening_mul(b16)
    );
    assert_eq!(
        internals::widening_square_schoolbook(a16),
        a16.widening_square()
    );
    assert_eq!(internals::div_rem_sbpi1(a16, Uint::<16>::ZERO), None);
    assert_eq!(
        internals::div_rem_sbpi1(Uint::<16>::ONE, a16),
        Some((Uint::<16>::ZERO, Uint::<16>::ONE))
    );
    assert_eq!(
        internals::div_rem_sbpi1(a16, Uint::<16>::from_u64(7)),
        a16.checked_div_rem(Uint::<16>::from_u64(7))
    );
    let d2 = Uint::<16>::from_limbs({
        let mut l = [0u64; 16];
        l[0] = 5;
        l[1] = 1u64 << 63;
        l
    });
    assert_eq!(
        internals::div_rem_sbpi1(d2, d2),
        Some((Uint::<16>::ONE, Uint::<16>::ZERO))
    );
    assert_eq!(internals::div_rem_sbpi1(a16, d2), a16.checked_div_rem(d2));
    let mut u2_only = [0u64; 16];
    u2_only[0] = 9;
    u2_only[1] = 3;
    let mut d2_small = [0u64; 16];
    d2_small[0] = 2;
    d2_small[1] = 1;
    assert_eq!(
        internals::div_rem_sbpi1(
            Uint::<16>::from_limbs(u2_only),
            Uint::<16>::from_limbs(d2_small)
        ),
        Uint::<16>::from_limbs(u2_only).checked_div_rem(Uint::<16>::from_limbs(d2_small))
    );
}

#[test]
#[should_panic(expected = "Uint::from_le_bytes")]
fn uint_from_le_bytes_panics_on_wrong_len() {
    let _ = Uint::<2>::from_le_bytes(&[0u8; 15]);
}

#[test]
#[should_panic(expected = "Uint::to_le_bytes_into")]
fn uint_to_le_bytes_into_panics_on_wrong_len() {
    let mut buf = [0u8; 17];
    Uint::<2>::ZERO.to_le_bytes_into(&mut buf);
}

#[test]
#[should_panic(expected = "Sint::from_le_bytes")]
fn sint_from_le_bytes_panics_on_wrong_len() {
    let _ = Sint::<2>::from_le_bytes(&[0u8; 8]);
}

#[test]
#[should_panic(expected = "Sint::to_le_bytes_into")]
fn sint_to_le_bytes_into_panics_on_wrong_len() {
    let mut buf = [0u8; 8];
    Sint::<2>::ZERO.to_le_bytes_into(&mut buf);
}

#[test]
#[should_panic(expected = "limb::schoolbook_mul_into")]
fn schoolbook_mul_into_panics_on_short_out() {
    let mut out = [0u64; 3];
    limb::schoolbook_mul_into(&[1, 2], &[3, 4], &mut out);
}
