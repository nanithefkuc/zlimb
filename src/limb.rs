//! Stateless `const fn` unsigned limb primitives over `u64` words, fixed
//! `[u64; L]` arrays, and slices.
//!
//! All arithmetic uses portable `u128` widening (compatible with Rust 1.89
//! without `carrying_add` / `borrowing_sub` / `carrying_mul` intrinsics) and
//! contains no `unsafe` code.

use core::cmp::Ordering;

/// Widens a `u64` to `u128` in `const` context.
#[inline]
#[allow(clippy::as_conversions)]
pub(crate) const fn widen_u64(x: u64) -> u128 {
    x as u128
}

/// Extracts the low 64 bits of a `u128` in `const` context.
#[inline]
#[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
pub(crate) const fn low_u64(x: u128) -> u64 {
    x as u64
}

/// Extracts the high 64 bits of a `u128` in `const` context.
#[inline]
#[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
pub(crate) const fn high_u64(x: u128) -> u64 {
    (x >> 64) as u64
}

/// Adds two `u64` limbs and a carry-in bit, returning `(sum, carry_out)`.
///
/// Computes `a + b + carry` in exact arithmetic. Implemented via chained
/// `overflowing_add` so LLVM lowers multi-limb chains to native `add`/`adc`
/// instructions while remaining `const fn` on Rust 1.89.
#[inline]
#[must_use]
pub const fn adc(a: u64, b: u64, carry: bool) -> (u64, bool) {
    let (s1, c1) = a.overflowing_add(b);
    let (s2, c2) = s1.overflowing_add(if carry { 1 } else { 0 });
    (s2, c1 | c2)
}

/// Subtracts `b` and a borrow-in bit from `a`, returning `(diff, borrow_out)`.
///
/// Computes `a - b - borrow` modulo `2^64`, with `borrow_out == true` iff
/// `a < b + borrow`. Implemented via chained `overflowing_sub` so LLVM lowers
/// multi-limb chains to native `sub`/`sbb` instructions while remaining
/// `const fn` on Rust 1.89.
#[inline]
#[must_use]
pub const fn sbb(a: u64, b: u64, borrow: bool) -> (u64, bool) {
    let (d1, b1) = a.overflowing_sub(b);
    let (d2, b2) = d1.overflowing_sub(if borrow { 1 } else { 0 });
    (d2, b1 | b2)
}

/// Computes `a * b` as `(lo, hi)` where `a * b = lo + hi * 2^64`.
#[inline]
#[must_use]
pub const fn widening_mul(a: u64, b: u64) -> (u64, u64) {
    let prod = widen_u64(a) * widen_u64(b);
    (low_u64(prod), high_u64(prod))
}

/// Multiply-accumulate with carry: computes `acc + a * b + carry` as `(lo, hi)`.
///
/// For any four `u64` inputs, `acc + a * b + carry <= 2^128 - 1`, so this never
/// overflows `u128`.
#[inline]
#[must_use]
pub const fn mac(acc: u64, a: u64, b: u64, carry: u64) -> (u64, u64) {
    let prod = widen_u64(acc) + widen_u64(a) * widen_u64(b) + widen_u64(carry);
    (low_u64(prod), high_u64(prod))
}

/// Adds two `L`-limb little-endian arrays with a carry-in bit, returning
/// `(sum, carry_out)`.
#[must_use]
pub const fn add_with_carry<const L: usize>(
    a: [u64; L],
    b: [u64; L],
    mut carry: bool,
) -> ([u64; L], bool) {
    let mut out = [0u64; L];
    let mut i = 0;
    while i < L {
        let (sum, c) = adc(a[i], b[i], carry);
        out[i] = sum;
        carry = c;
        i += 1;
    }
    (out, carry)
}

/// Subtracts `b` and a borrow-in bit from `a` (little-endian `L`-limb arrays),
/// returning `(diff, borrow_out)`.
#[must_use]
pub const fn sub_with_borrow<const L: usize>(
    a: [u64; L],
    b: [u64; L],
    mut borrow: bool,
) -> ([u64; L], bool) {
    let mut out = [0u64; L];
    let mut i = 0;
    while i < L {
        let (diff, b_out) = sbb(a[i], b[i], borrow);
        out[i] = diff;
        borrow = b_out;
        i += 1;
    }
    (out, borrow)
}

/// Multiplies a little-endian `L`-limb array by `word` and adds an initial
/// `carry`, returning `(product_lo, carry_out)`.
#[must_use]
pub const fn mul_word_with_carry<const L: usize>(
    a: [u64; L],
    word: u64,
    mut carry: u64,
) -> ([u64; L], u64) {
    let mut out = [0u64; L];
    let mut i = 0;
    while i < L {
        let (lo, hi) = mac(0, a[i], word, carry);
        out[i] = lo;
        carry = hi;
        i += 1;
    }
    (out, carry)
}

/// Computes the Möller–Granlund 2-by-1 reciprocal
/// `v = floor((2^128 - 1) / d) - 2^64` for a normalized divisor `d >= 2^63`,
/// without hardware division instructions.
#[inline]
#[must_use]
#[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
pub(crate) const fn reciprocal_2by1(d: u64) -> u64 {
    // Compile-time 256-entry lookup table: floor((2^19 - 1) / (256 + i)).
    const LUT: [u16; 256] = {
        let mut table = [0u16; 256];
        let mut i = 0usize;
        while i < 256 {
            let denom = 256u32 + (i as u32);
            table[i] = (((1u32 << 19) - 1) / denom) as u16;
            i += 1;
        }
        table
    };
    debug_assert!(d >= (1u64 << 63));
    let d9 = d >> 55;
    let d40 = (d >> 24) + 1;
    // z0 ~ 2^10 / x in [1024, 2047] (10 bits, since x = d / 2^64 in [0.5, 1)).
    let z0 = LUT[(d9 - 256) as usize] as u64;
    // Newton step 1 (10 -> 20 bits): z1 = z0 * (2^11 - z0 * d40 / 2^40) ~ 2^20 / x.
    // Max value: z0^2 * d40 < 2^22 * 2^40 = 2^62 (fits in u64).
    let z1 = (z0 << 11).wrapping_sub((z0 * z0 * d40) >> 40);
    // Newton step 2 (20 -> 32+ bits): z2 = floor(z1 * (2^61 - z1 * d40) / 2^48) ~ 2^32 / x.
    let prod1 = widen_u64(z1) * widen_u64(d40);
    let corr1 = (1u128 << 61).wrapping_sub(prod1);
    let z2 = low_u64((widen_u64(z1) * corr1) >> 48);
    // Newton step 3 (32 -> 64 bits): z3 = floor(z2 * (2^97 - z2 * d) / 2^64) ~ 2^128 / d.
    let d128 = widen_u64(d);
    let prod2 = widen_u64(z2) * d128;
    let corr2 = (1u128 << 97).wrapping_sub(prod2);
    let z3 = widen_u64(z2) * widen_u64(high_u64(corr2))
        + ((widen_u64(z2) * widen_u64(low_u64(corr2))) >> 64);
    let mut v = if z3 <= (1u128 << 64) {
        0u64
    } else if z3 >= (1u128 << 65) {
        u64::MAX
    } else {
        low_u64(z3 - (1u128 << 64))
    };
    let target = (widen_u64(u64::MAX - d) << 64) | widen_u64(u64::MAX);
    let mut prod = widen_u64(v) * d128;
    while prod > target {
        v = v.wrapping_sub(1);
        prod -= d128;
    }
    while target - prod >= d128 {
        if v == u64::MAX {
            break;
        }
        v = v.wrapping_add(1);
        prod += d128;
    }
    v
}

/// Computes `floor((u1 * 2^64 + u0) / d)` and remainder for normalized
/// `d >= 2^63`, `u1 < d`, and `v = reciprocal_2by1(d)` (Möller–Granlund
/// Algorithm 4, zero division instructions).
#[inline]
#[must_use]
pub(crate) const fn div_rem_2by1(u1: u64, u0: u64, d: u64, v: u64) -> (u64, u64) {
    let q = widen_u64(v) * widen_u64(u1) + (widen_u64(u1) << 64) + widen_u64(u0);
    let q0 = low_u64(q);
    let mut q1 = high_u64(q).wrapping_add(1);
    let mut r = u0.wrapping_sub(q1.wrapping_mul(d));
    if r > q0 {
        q1 = q1.wrapping_sub(1);
        r = r.wrapping_add(d);
    }
    if r >= d {
        q1 = q1.wrapping_add(1);
        r = r.wrapping_sub(d);
    }
    (q1, r)
}

/// Divides a little-endian `L`-limb array by a non-zero `u64`, returning
/// `Some((quotient, remainder))` or `None` when `divisor == 0`.
#[must_use]
pub const fn div_rem_word<const L: usize>(a: [u64; L], divisor: u64) -> Option<([u64; L], u64)> {
    if divisor == 0 {
        return None;
    }
    let a_len = active_limbs(&a);
    if a_len == 0 {
        return Some(([0u64; L], 0));
    }
    if a_len == 1 {
        let mut q = [0u64; L];
        q[0] = a[0] / divisor;
        return Some((q, a[0] % divisor));
    }
    let d = widen_u64(divisor);
    if a_len == 2 {
        let wide = widen_u64(a[0]) | (widen_u64(a[1]) << 64);
        let mut q = [0u64; L];
        let qv = wide / d;
        q[0] = low_u64(qv);
        q[1] = high_u64(qv);
        return Some((q, low_u64(wide % d)));
    }
    let mut q = [0u64; L];
    let mut rem: u128 = 0;
    let mut i = a_len;
    while i > 0 {
        i -= 1;
        let cur = (rem << 64) | widen_u64(a[i]);
        q[i] = low_u64(cur / d);
        rem = cur % d;
    }
    Some((q, low_u64(rem)))
}

/// Computes the exact `2L`-limb schoolbook product of two `L`-limb
/// little-endian arrays, returning `(lo, hi)`.
#[must_use]
pub const fn widening_mul_limbs<const L: usize>(a: [u64; L], b: [u64; L]) -> ([u64; L], [u64; L]) {
    let mut lo = [0u64; L];
    let mut hi = [0u64; L];
    let mut i = 0;
    while i < L {
        let ai = a[i];
        if ai != 0 {
            let mut carry = 0u64;
            let split = L - i;
            let mut j = 0;
            while j < split {
                let (sum, next_carry) = mac(lo[i + j], ai, b[j], carry);
                lo[i + j] = sum;
                carry = next_carry;
                j += 1;
            }
            let mut hi_idx = 0;
            while j < L {
                let (sum, next_carry) = mac(hi[hi_idx], ai, b[j], carry);
                hi[hi_idx] = sum;
                carry = next_carry;
                j += 1;
                hi_idx += 1;
            }
            hi[i] = carry;
        }
        i += 1;
    }
    (lo, hi)
}

/// Computes the exact `2L`-limb symmetric square of an `L`-limb
/// little-endian array, returning `(lo, hi)`.
///
/// Off-diagonal products `a[i] * a[j]` (`i < j`) are computed once, doubled by
/// a 1-bit left shift, and combined with the diagonal terms `a[i]^2`.
#[inline]
#[must_use]
pub(crate) const fn widening_square_limbs<const L: usize>(a: [u64; L]) -> ([u64; L], [u64; L]) {
    if L == 2 {
        let mut lo = [0u64; L];
        let mut hi = [0u64; L];
        let p00 = widen_u64(a[0]) * widen_u64(a[0]);
        let p01 = widen_u64(a[0]) * widen_u64(a[1]);
        let p11 = widen_u64(a[1]) * widen_u64(a[1]);
        let cross_lo = low_u64(p01);
        let cross_hi = high_u64(p01);
        let mid = widen_u64(high_u64(p00)) + widen_u64(cross_lo) + widen_u64(cross_lo);
        let top = p11 + widen_u64(cross_hi) + widen_u64(cross_hi) + widen_u64(high_u64(mid));
        lo[0] = low_u64(p00);
        lo[1] = low_u64(mid);
        hi[0] = low_u64(top);
        hi[1] = high_u64(top);
        return (lo, hi);
    }
    let mut lo = [0u64; L];
    let mut hi = [0u64; L];
    // 1. Accumulate strictly upper-triangular cross products a[i] * a[j] (j > i).
    let mut i = 0;
    while i + 1 < L {
        let ai = a[i];
        let mut carry = 0u64;
        let mut j = i + 1;
        while j < L {
            let idx = i + j;
            if idx < L {
                let (sum, next_carry) = mac(lo[idx], ai, a[j], carry);
                lo[idx] = sum;
                carry = next_carry;
            } else {
                let (sum, next_carry) = mac(hi[idx - L], ai, a[j], carry);
                hi[idx - L] = sum;
                carry = next_carry;
            }
            j += 1;
        }
        let end = i + L;
        let (sum, mut prop_carry) = adc(hi[end - L], carry, false);
        hi[end - L] = sum;
        let mut hi_idx = end + 1 - L;
        while prop_carry && hi_idx < L {
            let (s2, c2) = adc(hi[hi_idx], 0, true);
            hi[hi_idx] = s2;
            prop_carry = c2;
            hi_idx += 1;
        }
        i += 1;
    }
    // 2. Double the cross-product accumulator (shift left by 1 bit).
    let mut shift_bit = 0u64;
    let mut k = 0;
    while k < L {
        let w = lo[k];
        lo[k] = (w << 1) | shift_bit;
        shift_bit = w >> 63;
        k += 1;
    }
    let mut k = 0;
    while k < L {
        let w = hi[k];
        hi[k] = (w << 1) | shift_bit;
        shift_bit = w >> 63;
        k += 1;
    }
    // 3. Add diagonal squares a[i]^2 at positions (2*i, 2*i + 1) with carry propagation.
    let mut carry = 0u64;
    let mut i = 0;
    while i < L {
        let sq = widen_u64(a[i]) * widen_u64(a[i]);
        let idx0 = 2 * i;
        let idx1 = idx0 + 1;
        let w0 = if idx0 < L { lo[idx0] } else { hi[idx0 - L] };
        let s0 = widen_u64(w0) + widen_u64(low_u64(sq)) + widen_u64(carry);
        if idx0 < L {
            lo[idx0] = low_u64(s0);
        } else {
            hi[idx0 - L] = low_u64(s0);
        }
        let w1 = if idx1 < L { lo[idx1] } else { hi[idx1 - L] };
        let s1 = widen_u64(w1) + widen_u64(high_u64(sq)) + widen_u64(high_u64(s0));
        if idx1 < L {
            lo[idx1] = low_u64(s1);
        } else {
            hi[idx1 - L] = low_u64(s1);
        }
        carry = high_u64(s1);
        i += 1;
    }
    (lo, hi)
}

/// Computes the exact schoolbook product of little-endian limb slices `a` and
/// `b`, writing `a.len() + b.len()` limbs into `out` and zeroing any remaining
/// tail of `out`.
///
/// # Panics
///
/// Panics if `out.len() < a.len() + b.len()` (or if `a.len() + b.len()`
/// overflows `usize`).
pub const fn schoolbook_mul_into(a: &[u64], b: &[u64], out: &mut [u64]) {
    let Some(needed) = a.len().checked_add(b.len()) else {
        panic!("limb::schoolbook_mul_into: limb count overflow");
    };
    assert!(
        out.len() >= needed,
        "limb::schoolbook_mul_into: output slice too short"
    );
    let mut zero_idx = 0;
    while zero_idx < out.len() {
        out[zero_idx] = 0;
        zero_idx += 1;
    }
    let mut i = 0;
    while i < a.len() {
        let ai = a[i];
        if ai != 0 {
            let mut carry = 0u64;
            let mut j = 0;
            while j < b.len() {
                let (sum, next_carry) = mac(out[i + j], ai, b[j], carry);
                out[i + j] = sum;
                carry = next_carry;
                j += 1;
            }
            out[i + b.len()] = carry;
        }
        i += 1;
    }
}

/// Compares two little-endian `L`-limb unsigned arrays.
#[inline]
#[must_use]
pub const fn cmp_limbs<const L: usize>(a: &[u64; L], b: &[u64; L]) -> Ordering {
    let mut i = L;
    while i > 0 {
        i -= 1;
        if a[i] < b[i] {
            return Ordering::Less;
        }
        if a[i] > b[i] {
            return Ordering::Greater;
        }
    }
    Ordering::Equal
}

/// Returns the number of active limbs (the index after the highest nonzero
/// limb, or `0` if all limbs are zero).
#[inline]
#[must_use]
pub(crate) const fn active_limbs<const L: usize>(a: &[u64; L]) -> usize {
    let mut i = L;
    while i > 0 {
        if a[i - 1] != 0 {
            return i;
        }
        i -= 1;
    }
    0
}

/// Computes the modular inverse of an odd `u64` modulo `2^64` via five
/// Newton–Raphson steps.
#[inline]
pub(crate) const fn inv_mod_2_64(odd: u64) -> u64 {
    debug_assert!(odd & 1 == 1);
    let mut inv = odd;
    // Each iteration doubles the number of correct bits: 3 -> 6 -> 12 -> 24 -> 48 -> 64.
    inv = inv.wrapping_mul(2u64.wrapping_sub(odd.wrapping_mul(inv)));
    inv = inv.wrapping_mul(2u64.wrapping_sub(odd.wrapping_mul(inv)));
    inv = inv.wrapping_mul(2u64.wrapping_sub(odd.wrapping_mul(inv)));
    inv = inv.wrapping_mul(2u64.wrapping_sub(odd.wrapping_mul(inv)));
    inv = inv.wrapping_mul(2u64.wrapping_sub(odd.wrapping_mul(inv)));
    inv
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference_div_rem_2by1(u1: u64, u0: u64, d: u64) -> (u64, u64) {
        let u = (widen_u64(u1) << 64) | widen_u64(u0);
        let d128 = widen_u64(d);
        (low_u64(u / d128), low_u64(u % d128))
    }

    #[test]
    fn reciprocal_and_div_rem_2by1_exact() {
        let ten19 = 10_000_000_000_000_000_000u64;
        let all_d = [
            1u64 << 63,
            (1u64 << 63) + 1,
            (1u64 << 63) | 0x7fff_ffff,
            ten19 << ten19.leading_zeros(),
            0xc000_0000_0000_0000u64,
            0xdead_beef_cafe_babeu64,
            u64::MAX - 1,
            u64::MAX,
        ];
        for d in all_d {
            let v = reciprocal_2by1(d);
            let target = (widen_u64(u64::MAX - d) << 64) | widen_u64(u64::MAX);
            assert_eq!(v, low_u64(target / widen_u64(d)));
            for u1 in [0u64, 1, d / 2, d - 1] {
                for u0 in [
                    0u64,
                    1,
                    (1u64 << 63) - 1,
                    1u64 << 63,
                    u64::MAX - 1,
                    u64::MAX,
                ] {
                    assert_eq!(
                        div_rem_2by1(u1, u0, d, v),
                        reference_div_rem_2by1(u1, u0, d)
                    );
                }
            }
        }
        for k in 0u64..16 {
            let d = (1u64 << 63) + k;
            let v = reciprocal_2by1(d);
            let target = (widen_u64(u64::MAX - d) << 64) | widen_u64(u64::MAX);
            assert_eq!(v, low_u64(target / widen_u64(d)));
            for (u1, u0) in [(d - 1, u64::MAX), (d - 1, 0), (d - 1, d - 1), (1, u64::MAX)] {
                assert_eq!(
                    div_rem_2by1(u1, u0, d, v),
                    reference_div_rem_2by1(u1, u0, d)
                );
            }
        }
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            state
        };
        for _ in 0..2048 {
            let d = next() | (1u64 << 63);
            let v = reciprocal_2by1(d);
            let target = (widen_u64(u64::MAX - d) << 64) | widen_u64(u64::MAX);
            assert_eq!(v, low_u64(target / widen_u64(d)));
            let (u1, u0) = (next() % d, next());
            assert_eq!(
                div_rem_2by1(u1, u0, d, v),
                reference_div_rem_2by1(u1, u0, d)
            );
        }
    }
}
