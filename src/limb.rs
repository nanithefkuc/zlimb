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

/// Converts a `bool` to `u64` (`0` or `1`) in `const` context without `as`.
#[inline]
pub(crate) const fn bool_u64(b: bool) -> u64 {
    if b { 1 } else { 0 }
}

/// Returns `&s[start..end]` in `const` context (MSRV 1.89 compatible).
#[inline]
pub(crate) const fn subslice(s: &[u64], start: usize, end: usize) -> &[u64] {
    s.split_at(end).0.split_at(start).1
}

/// Returns `&mut s[start..end]` in `const` context (MSRV 1.89 compatible).
#[inline]
pub(crate) const fn subslice_mut(s: &mut [u64], start: usize, end: usize) -> &mut [u64] {
    s.split_at_mut(end).0.split_at_mut(start).1
}

/// Minimum limb width at which Karatsuba multiplication beats schoolbook.
pub(crate) const KARATSUBA_MUL_THRESHOLD: usize = 33;

/// Minimum limb width at which Karatsuba squaring beats schoolbook.
pub(crate) const KARATSUBA_SQ_THRESHOLD: usize = 96;

/// Computes the Möller–Granlund 2-by-1 reciprocal
/// `v = floor((2^128 - 1) / d) - 2^64` for a normalized divisor `d >= 2^63`,
/// without hardware division instructions (Möller–Granlund Algorithm 2).
#[inline]
#[must_use]
#[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
pub(crate) const fn reciprocal_2by1(d: u64) -> u64 {
    // Compile-time 256-entry lookup table centered at each bucket midpoint:
    // floor((2^20 - 1) / (2 * (256 + i) + 1)) for i in 0..256.
    const LUT: [u16; 256] = {
        let mut table = [0u16; 256];
        let mut i = 0usize;
        while i < 256 {
            let denom = 2u32 * (256u32 + (i as u32)) + 1u32;
            table[i] = (((1u32 << 20) - 1) / denom) as u16;
            i += 1;
        }
        table
    };
    debug_assert!(d >= (1u64 << 63));
    let d0 = d & 1;
    let d9 = d >> 55;
    let d40 = (d >> 24) + 1;
    let d63 = (d >> 1) + d0;
    let v0 = LUT[(d9 - 256) as usize] as u64;
    // Newton step 1 (pure u64): v1 ~ 2^20 / x, strictly <= 2^84 / d so v1 * d40 < 2^60.
    let v1 = (v0 << 11)
        .wrapping_sub((v0 * v0 * d40) >> 40)
        .wrapping_sub(1);
    // Newton step 2 (pure u64): v2 ~ 2^33 / x, fitting in 34 bits.
    let v2 = (v1 << 13)
        .wrapping_add((v1.wrapping_mul((1u64 << 60).wrapping_sub(v1.wrapping_mul(d40)))) >> 47);
    // e = 2^96 - v2 * d63 + floor(v2 / 2) * d0 (mod 2^64).
    let e = (v2 >> 1)
        .wrapping_mul(d0)
        .wrapping_sub(v2.wrapping_mul(d63));
    // Newton step 3 (single u128 mul): v3 = v2 * 2^31 + floor(v2 * e / 2^65) ~ 2^128 / d.
    let corr = high_u64(widen_u64(v2) * widen_u64(e)) >> 1;
    let (v_lo, c_v) = (v2 << 31).overflowing_add(corr);
    let v_hi = (v2 >> 33).wrapping_add(bool_u64(c_v));
    let mut v = if v_hi == 0 {
        0u64
    } else if v_hi >= 2 {
        u64::MAX
    } else {
        v_lo
    };
    // Single exactness check against target = (2^128 - 1) - d * 2^64.
    let d128 = widen_u64(d);
    let target = (widen_u64(u64::MAX - d) << 64) | widen_u64(u64::MAX);
    let prod = widen_u64(v) * d128;
    if prod > target {
        v = v.wrapping_sub(1);
    } else if v != u64::MAX && target - prod >= d128 {
        v = v.wrapping_add(1);
    }
    v
}

/// Computes the Möller–Granlund 3-by-2 reciprocal
/// `v = floor((2^192 - 1) / (d1 * 2^64 + d0)) - 2^64` for a normalized
/// two-limb divisor `d1 >= 2^63` (Möller–Granlund Algorithm 5).
#[inline]
#[must_use]
pub(crate) const fn reciprocal_3by2(d1: u64, d0: u64) -> u64 {
    debug_assert!(d1 >= (1u64 << 63));
    let mut v = reciprocal_2by1(d1);
    // Since (B + v) * d1 = B^2 - 1 - r with 0 <= r < d1 < B, p0 = v * d1 mod B = B - 1 - r.
    // Hence (B + v) * (B * d1 + d0) = B^3 - B^2 + B * (p0 + d0) + v * d0,
    // which is <= B^3 - 1 iff ov == 0.
    let p0 = d1.wrapping_mul(v);
    let (p1, c_d0) = p0.overflowing_add(d0);
    let t = widen_u64(v) * widen_u64(d0);
    let (mut t_hi, c_hi) = high_u64(t).overflowing_add(p1);
    let mut t_lo = low_u64(t);
    let mut ov = bool_u64(c_d0) + bool_u64(c_hi);
    // Runs at most 3 iterations (e.g., d1 = 2^63, d0 = u64::MAX).
    while ov > 0 {
        v = v.wrapping_sub(1);
        let (nlo, b0) = sbb(t_lo, d0, false);
        let (nhi, b1) = sbb(t_hi, d1, b0);
        t_lo = nlo;
        t_hi = nhi;
        ov = ov.wrapping_sub(bool_u64(b1));
    }
    v
}

/// Computes `floor((u2 * 2^128 + u1 * 2^64 + u0) / (d1 * 2^64 + d0))` and
/// two-limb remainder `(r1, r0)` for normalized `d1 >= 2^63`, `(u2, u1) < (d1, d0)`,
/// and `v = reciprocal_3by2(d1, d0)` (Möller–Granlund Algorithm 6).
#[inline]
#[must_use]
pub(crate) const fn div_rem_3by2(
    u2: u64,
    u1: u64,
    u0: u64,
    d1: u64,
    d0: u64,
    v: u64,
) -> (u64, u64, u64) {
    debug_assert!(d1 >= (1u64 << 63));
    debug_assert!(u2 < d1 || (u2 == d1 && u1 < d0));
    let q_wide = widen_u64(v) * widen_u64(u2) + (widen_u64(u2) << 64) + widen_u64(u1);
    let mut q1 = high_u64(q_wide);
    let p0 = widen_u64(q1) * widen_u64(d0);
    let p1 = widen_u64(q1) * widen_u64(d1);
    let (qd1, c_qd) = adc(low_u64(p1), high_u64(p0), false);
    let qd2 = high_u64(p1).wrapping_add(bool_u64(c_qd));
    let (mut r0, b0) = sbb(u0, low_u64(p0), false);
    let (mut r1, b1) = sbb(u1, qd1, b0);
    let (mut r2, _) = sbb(u2, qd2, b1);
    // Exact remainder U - q1 * D lies in [0, 3 * D); subtract D at most twice.
    while r2 != 0 || r1 > d1 || (r1 == d1 && r0 >= d0) {
        let (nr0, nb0) = sbb(r0, d0, false);
        let (nr1, nb1) = sbb(r1, d1, nb0);
        let (nr2, _) = sbb(r2, 0, nb1);
        r0 = nr0;
        r1 = nr1;
        r2 = nr2;
        q1 = q1.wrapping_add(1);
    }
    (q1, r1, r0)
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
    let mut quot = [0u64; L];
    let shift = divisor.leading_zeros();
    let d_norm = divisor << shift;
    let inv = reciprocal_2by1(d_norm);
    let mut rem: u64;
    if shift == 0 {
        let top = a[a_len - 1];
        if top >= d_norm {
            quot[a_len - 1] = 1;
            rem = top - d_norm;
        } else {
            rem = top;
        }
        let mut idx = a_len - 1;
        while idx > 0 {
            idx -= 1;
            let (qi, ri) = div_rem_2by1(rem, a[idx], d_norm, inv);
            quot[idx] = qi;
            rem = ri;
        }
        Some((quot, rem))
    } else {
        let rshift = 64 - shift;
        rem = a[a_len - 1] >> rshift;
        let mut idx = a_len;
        while idx > 0 {
            idx -= 1;
            let lo_part = if idx > 0 { a[idx - 1] >> rshift } else { 0 };
            let cur = (a[idx] << shift) | lo_part;
            let (qi, ri) = div_rem_2by1(rem, cur, d_norm, inv);
            quot[idx] = qi;
            rem = ri;
        }
        Some((quot, rem >> shift))
    }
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
/// Off-diagonal products `a[i] * a[j]` (`i < j`) are computed once, then
/// doubled (`<< 1`) and combined with diagonal squares `a[i]^2` without inner
/// branches.
#[inline]
#[must_use]
#[allow(clippy::too_many_lines)]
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
    // 1. Accumulate strictly upper-triangular cross products a[i] * a[j] (j > i)
    //    in two provably in-bounds phases with zero inner branches.
    let half = L / 2;
    // 1a. Rows i in 0..half touch both `lo` and `hi` (i + 1 < L - i).
    let mut i = 0;
    while i < half {
        let ai = a[i];
        let mut carry = 0u64;
        let split = L - i;
        let mut j = i + 1;
        while j < split {
            let (sum, next_carry) = mac(lo[i + j], ai, a[j], carry);
            lo[i + j] = sum;
            carry = next_carry;
            j += 1;
        }
        let mut hi_idx = 0;
        while hi_idx < i {
            let (sum, next_carry) = mac(hi[hi_idx], ai, a[split + hi_idx], carry);
            hi[hi_idx] = sum;
            carry = next_carry;
            hi_idx += 1;
        }
        hi[i] = carry;
        i += 1;
    }
    // 1b. Rows i in half..(L - 1) touch `hi` only (2*i + 1 >= L).
    while i + 1 < L {
        let ai = a[i];
        let mut carry = 0u64;
        let split = L - i;
        let mut hi_idx = 2 * i + 1 - L;
        while hi_idx < i {
            let (sum, next_carry) = mac(hi[hi_idx], ai, a[split + hi_idx], carry);
            hi[hi_idx] = sum;
            carry = next_carry;
            hi_idx += 1;
        }
        hi[i] = carry;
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
    // 3. Add diagonal squares a[i]^2 split cleanly across `lo` and `hi`
    //    using u128 widening carry with zero inner branches.
    let mut carry = 0u64;
    let mut i = 0;
    while i < half {
        let idx = 2 * i;
        let sq = widen_u64(a[i]) * widen_u64(a[i]);
        let s0 = widen_u64(lo[idx]) + widen_u64(low_u64(sq)) + widen_u64(carry);
        lo[idx] = low_u64(s0);
        let s1 = widen_u64(lo[idx + 1]) + widen_u64(high_u64(sq)) + widen_u64(high_u64(s0));
        lo[idx + 1] = low_u64(s1);
        carry = high_u64(s1);
        i += 1;
    }
    if L % 2 == 1 {
        let sq = widen_u64(a[half]) * widen_u64(a[half]);
        let s0 = widen_u64(lo[L - 1]) + widen_u64(low_u64(sq)) + widen_u64(carry);
        lo[L - 1] = low_u64(s0);
        let s1 = widen_u64(hi[0]) + widen_u64(high_u64(sq)) + widen_u64(high_u64(s0));
        hi[0] = low_u64(s1);
        carry = high_u64(s1);
        let mut k = 0;
        while k < half {
            let ai = a[half + 1 + k];
            let sq = widen_u64(ai) * widen_u64(ai);
            let idx = 2 * k + 1;
            let s0 = widen_u64(hi[idx]) + widen_u64(low_u64(sq)) + widen_u64(carry);
            hi[idx] = low_u64(s0);
            let s1 = widen_u64(hi[idx + 1]) + widen_u64(high_u64(sq)) + widen_u64(high_u64(s0));
            hi[idx + 1] = low_u64(s1);
            carry = high_u64(s1);
            k += 1;
        }
    } else {
        let mut k = 0;
        while k < half {
            let ai = a[half + k];
            let sq = widen_u64(ai) * widen_u64(ai);
            let idx = 2 * k;
            let s0 = widen_u64(hi[idx]) + widen_u64(low_u64(sq)) + widen_u64(carry);
            hi[idx] = low_u64(s0);
            let s1 = widen_u64(hi[idx + 1]) + widen_u64(high_u64(sq)) + widen_u64(high_u64(s0));
            hi[idx + 1] = low_u64(s1);
            carry = high_u64(s1);
            k += 1;
        }
    }
    (lo, hi)
}

/// Computes the exact `2 * a.len()`-limb schoolbook square of `a` into `out`.
///
/// Requires `out.len() >= 2 * a.len()`.
pub(crate) const fn schoolbook_square_into(a: &[u64], out: &mut [u64]) {
    let len = a.len();
    let needed = 2 * len;
    let mut zero_idx = 0;
    while zero_idx < needed {
        out[zero_idx] = 0;
        zero_idx += 1;
    }
    let mut i = 0;
    while i + 1 < len {
        let ai = a[i];
        if ai != 0 {
            let mut carry = 0u64;
            let mut j = i + 1;
            while j < len {
                let (sum, next_carry) = mac(out[i + j], ai, a[j], carry);
                out[i + j] = sum;
                carry = next_carry;
                j += 1;
            }
            out[i + len] = carry;
        }
        i += 1;
    }
    let mut shift_bit = 0u64;
    let mut carry = false;
    let mut i = 0;
    while i < len {
        let idx = 2 * i;
        let (sq_lo, sq_hi) = widening_mul(a[i], a[i]);
        let w0 = out[idx];
        let (s0, c0) = adc((w0 << 1) | shift_bit, sq_lo, carry);
        out[idx] = s0;
        shift_bit = w0 >> 63;
        let w1 = out[idx + 1];
        let (s1, c1) = adc((w1 << 1) | shift_bit, sq_hi, c0);
        out[idx + 1] = s1;
        shift_bit = w1 >> 63;
        carry = c1;
        i += 1;
    }
}

/// Reads index `idx` from the logical concatenation `[lo, hi]`.
#[inline]
const fn read_lh(lo: &[u64], hi: &[u64], idx: usize) -> u64 {
    if idx < lo.len() {
        lo[idx]
    } else {
        hi[idx - lo.len()]
    }
}

/// Writes `val` at index `idx` in the logical concatenation `[lo, hi]`.
#[inline]
const fn write_lh(lo: &mut [u64], hi: &mut [u64], idx: usize, val: u64) {
    if idx < lo.len() {
        lo[idx] = val;
    } else {
        hi[idx - lo.len()] = val;
    }
}

/// Computes `out = |a - b|` for equal-length slices, returning `true` iff `a < b`.
const fn abs_diff_slice(a: &[u64], b: &[u64], out: &mut [u64]) -> bool {
    let len = a.len();
    let mut idx = len;
    let mut a_lt_b = false;
    while idx > 0 {
        idx -= 1;
        if a[idx] != b[idx] {
            a_lt_b = a[idx] < b[idx];
            break;
        }
    }
    let (hi, lo) = if a_lt_b { (b, a) } else { (a, b) };
    let mut borrow = false;
    let mut pos = 0;
    while pos < len {
        let (diff, br) = sbb(hi[pos], lo[pos], borrow);
        out[pos] = diff;
        borrow = br;
        pos += 1;
    }
    a_lt_b
}

/// Combines `z0 = out[0..2m]`, `z2 = out[2m..4m]`, and `zd = zd[0..2m]` stored
/// across `(lo, hi)` (where `lo.len() >= 2m` and `lo.len() + hi.len() >= 4m`)
/// into `z0 + (z0 + z2 + sigma * zd) * B^m + z2 * B^(2m)`.
///
/// Uses the identity `mid + (Z0H + Z2L * B^m) = (S + Z0L) + (S + Z2H) * B^m + sigma * zd`
/// where `S = Z0H + Z2L`, preserving all intermediate 1-bit/2-bit carries without
/// extra scratch memory.
const fn karatsuba_combine_split(
    lo: &mut [u64],
    hi: &mut [u64],
    zd: &[u64],
    m: usize,
    add_zd: bool,
) {
    // Pass 1: S = Z0H + Z2L -> out[m..2m], carry c_s.
    let mut c_s = false;
    let mut i = 0;
    while i < m {
        let (sum, c) = adc(lo[m + i], read_lh(lo, hi, 2 * m + i), c_s);
        lo[m + i] = sum;
        c_s = c;
        i += 1;
    }
    // Pass 2: duplicate S into out[2m..3m].
    let mut i = 0;
    while i < m {
        write_lh(lo, hi, 2 * m + i, lo[m + i]);
        i += 1;
    }
    // Pass 3: add Z0L into out[m..2m] (carry c_lo), then Z2H + c_s + c_lo into out[2m..3m].
    let mut c_lo = false;
    let mut i = 0;
    while i < m {
        let (sum, c) = adc(lo[m + i], lo[i], c_lo);
        lo[m + i] = sum;
        c_lo = c;
        i += 1;
    }
    let (s0, c0) = adc(read_lh(lo, hi, 2 * m), read_lh(lo, hi, 3 * m), c_s);
    let (s1, c1) = adc(s0, bool_u64(c_lo), false);
    write_lh(lo, hi, 2 * m, s1);
    let mut c_hi = c0 || c1;
    let mut i = 1;
    while i < m {
        let (sum, c) = adc(read_lh(lo, hi, 2 * m + i), read_lh(lo, hi, 3 * m + i), c_hi);
        write_lh(lo, hi, 2 * m + i, sum);
        c_hi = c;
        i += 1;
    }
    let c_top = bool_u64(c_s) + bool_u64(c_hi);
    // Pass 4: add or subtract zd into out[m..3m], then propagate exact carry into out[3m..4m].
    let adj: u64 = if add_zd {
        let mut c = false;
        let mut i = 0;
        while i < 2 * m {
            let cur = read_lh(lo, hi, m + i);
            let (sum, nc) = adc(cur, zd[i], c);
            write_lh(lo, hi, m + i, sum);
            c = nc;
            i += 1;
        }
        c_top + bool_u64(c)
    } else {
        let mut br = false;
        let mut i = 0;
        while i < 2 * m {
            let cur = read_lh(lo, hi, m + i);
            let (diff, nb) = sbb(cur, zd[i], br);
            write_lh(lo, hi, m + i, diff);
            br = nb;
            i += 1;
        }
        // Proven: (Z0H + Z2L * B^m) + (z0 + z2 - zd) = (Z0H + Z2L * B^m) + a0*b1 + a1*b0 >= 0,
        // so c_top >= bool_u64(br).
        c_top - bool_u64(br)
    };
    if adj != 0 {
        let mut carry = adj;
        let mut i = 0;
        while carry != 0 && i < m {
            let cur = read_lh(lo, hi, 3 * m + i);
            let (sum, nc) = cur.overflowing_add(carry);
            write_lh(lo, hi, 3 * m + i, sum);
            carry = bool_u64(nc);
            i += 1;
        }
    }
}

/// Adds peeled odd top-limb terms `a_top * b_lo + b_top * a_lo + a_top * b_top * B^even`
/// into `out[even..2*even + 2]` where `even = a_lo.len() == b_lo.len()`.
const fn peel_mul_add(out: &mut [u64], a_top: u64, b_top: u64, a_lo: &[u64], b_lo: &[u64]) {
    let even = a_lo.len();
    out[2 * even] = 0;
    out[2 * even + 1] = 0;
    if a_top != 0 {
        let mut carry = 0u64;
        let mut j = 0;
        while j < even {
            let (sum, nc) = mac(out[even + j], a_top, b_lo[j], carry);
            out[even + j] = sum;
            carry = nc;
            j += 1;
        }
        out[2 * even] = carry;
    }
    if b_top != 0 {
        let mut carry = 0u64;
        let mut j = 0;
        while j < even {
            let (sum, nc) = mac(out[even + j], b_top, a_lo[j], carry);
            out[even + j] = sum;
            carry = nc;
            j += 1;
        }
        let (sum, c) = adc(out[2 * even], carry, false);
        out[2 * even] = sum;
        out[2 * even + 1] = bool_u64(c);
    }
    if a_top != 0 && b_top != 0 {
        let (p_lo, p_hi) = widening_mul(a_top, b_top);
        let (s0, c0) = adc(out[2 * even], p_lo, false);
        out[2 * even] = s0;
        out[2 * even + 1] = out[2 * even + 1]
            .wrapping_add(p_hi)
            .wrapping_add(bool_u64(c0));
    }
}

/// Adds peeled odd top-limb terms `2 * top * a_lo + top^2 * B^even` into
/// `out[even..2*even + 2]` where `even = a_lo.len()`.
const fn peel_square_add(out: &mut [u64], top: u64, a_lo: &[u64]) {
    let even = a_lo.len();
    out[2 * even] = 0;
    out[2 * even + 1] = 0;
    if top != 0 {
        let mut mul_carry = 0u64;
        let mut shift_bit = 0u64;
        let mut add_carry = false;
        let mut j = 0;
        while j < even {
            let (p_lo, p_hi) = mac(0, top, a_lo[j], mul_carry);
            mul_carry = p_hi;
            let doubled = (p_lo << 1) | shift_bit;
            shift_bit = p_lo >> 63;
            let (sum, c) = adc(out[even + j], doubled, add_carry);
            out[even + j] = sum;
            add_carry = c;
            j += 1;
        }
        let d_top = (mul_carry << 1) | shift_bit;
        let (s_e, c_e) = adc(d_top, bool_u64(add_carry), false);
        let (sq_lo, sq_hi) = widening_mul(top, top);
        let (f0, cf0) = adc(s_e, sq_lo, false);
        out[2 * even] = f0;
        out[2 * even + 1] = sq_hi
            .wrapping_add(mul_carry >> 63)
            .wrapping_add(bool_u64(c_e))
            .wrapping_add(bool_u64(cf0));
    }
}

/// Subtractive Karatsuba multiplication for equal-length slices `a` and `b`,
/// writing `2 * n` limbs into `out`.
///
/// Requires `a.len() == b.len() == n`, `out.len() >= 2 * n`, and
/// `scratch.len() >= S(n)` where `S(n) = 0` for `n < KARATSUBA_MUL_THRESHOLD`
/// and `S(n) <= 2 * n - KARATSUBA_MUL_THRESHOLD < 2 * n` generally.
pub(crate) const fn karatsuba_mul_into(a: &[u64], b: &[u64], out: &mut [u64], scratch: &mut [u64]) {
    let n = a.len();
    if n < KARATSUBA_MUL_THRESHOLD {
        schoolbook_mul_into(a, b, out.split_at_mut(2 * n).0);
        return;
    }
    let m = n / 2;
    let even = 2 * m;
    let (zd, rec) = scratch.split_at_mut(even);
    let (a0, a1_full) = a.split_at(m);
    let (b0, b1_full) = b.split_at(m);
    let a1 = a1_full.split_at(m).0;
    let b1 = b1_full.split_at(m).0;
    let (out_m, out_rest) = out.split_at_mut(m);
    let sa = abs_diff_slice(a1, a0, out_m);
    let sb = abs_diff_slice(b1, b0, out_rest.split_at_mut(m).0);
    let (da, db_full) = out.split_at(m);
    karatsuba_mul_into(da, db_full.split_at(m).0, zd, rec);
    let (lo, hi_full) = out.split_at_mut(even);
    let hi = hi_full.split_at_mut(even).0;
    karatsuba_mul_into(a0, b0, lo, rec);
    karatsuba_mul_into(a1, b1, hi, rec);
    karatsuba_combine_split(lo, hi, zd, m, sa != sb);
    if n % 2 == 1 {
        peel_mul_add(
            out,
            a[even],
            b[even],
            a.split_at(even).0,
            b.split_at(even).0,
        );
    }
}

/// Subtractive Karatsuba squaring for slice `a`, writing `2 * n` limbs into `out`.
///
/// Requires `out.len() >= 2 * n` and `scratch.len() >= S(n) < 2 * n`.
pub(crate) const fn karatsuba_square_into(a: &[u64], out: &mut [u64], scratch: &mut [u64]) {
    let n = a.len();
    if n < KARATSUBA_SQ_THRESHOLD {
        schoolbook_square_into(a, out.split_at_mut(2 * n).0);
        return;
    }
    let m = n / 2;
    let even = 2 * m;
    let (zd, rec) = scratch.split_at_mut(even);
    let (a0, a1_full) = a.split_at(m);
    let a1 = a1_full.split_at(m).0;
    let _ = abs_diff_slice(a1, a0, out.split_at_mut(m).0);
    let da = out.split_at(m).0;
    karatsuba_square_into(da, zd, rec);
    let (lo, hi_full) = out.split_at_mut(even);
    let hi = hi_full.split_at_mut(even).0;
    karatsuba_square_into(a0, lo, rec);
    karatsuba_square_into(a1, hi, rec);
    karatsuba_combine_split(lo, hi, zd, m, false);
    if n % 2 == 1 {
        peel_square_add(out, a[even], a.split_at(even).0);
    }
}

/// Fixed-width subtractive Karatsuba multiplication returning `(lo, hi)`.
///
/// Uses `[u64; L]` stack scratch (`S(floor(L/2)) < L`, zero `generic_const_exprs`).
#[must_use]
pub(crate) const fn karatsuba_mul_limbs<const L: usize>(
    a: [u64; L],
    b: [u64; L],
) -> ([u64; L], [u64; L]) {
    if L < KARATSUBA_MUL_THRESHOLD {
        return widening_mul_limbs(a, b);
    }
    let half = L / 2;
    let even = 2 * half;
    let mut lo = [0u64; L];
    let mut hi = [0u64; L];
    let mut zd = [0u64; L];
    let mut scratch = [0u64; L];
    let (a0, a1_full) = a.split_at(half);
    let (b0, b1_full) = b.split_at(half);
    let a1 = a1_full.split_at(half).0;
    let b1 = b1_full.split_at(half).0;
    let (lo_m, lo_rest) = lo.split_at_mut(half);
    let sa = abs_diff_slice(a1, a0, lo_m);
    let sb = abs_diff_slice(b1, b0, lo_rest.split_at_mut(half).0);
    let (da, db_full) = lo.split_at(half);
    karatsuba_mul_into(
        da,
        db_full.split_at(half).0,
        zd.split_at_mut(even).0,
        &mut scratch,
    );
    karatsuba_mul_into(a0, b0, lo.split_at_mut(even).0, &mut scratch);
    karatsuba_mul_into(a1, b1, hi.split_at_mut(even).0, &mut scratch);
    if L % 2 == 1 {
        // Shift z2 down by 1 limb from hi[0..even] into (lo[even], hi[0..even - 1]).
        lo[even] = hi[0];
        let mut idx = 0;
        while idx + 1 < even {
            hi[idx] = hi[idx + 1];
            idx += 1;
        }
        hi[even - 1] = 0;
        hi[even] = 0;
    }
    karatsuba_combine_split(&mut lo, &mut hi, zd.split_at(even).0, half, sa != sb);
    if L % 2 == 1 {
        let a_top = a[even];
        let b_top = b[even];
        if a_top != 0 {
            let mut carry = 0u64;
            let (sum, nc) = mac(lo[even], a_top, b[0], carry);
            lo[even] = sum;
            carry = nc;
            let mut idx = 1;
            while idx < even {
                let (sum, nc) = mac(hi[idx - 1], a_top, b[idx], carry);
                hi[idx - 1] = sum;
                carry = nc;
                idx += 1;
            }
            hi[even - 1] = carry;
        }
        if b_top != 0 {
            let mut carry = 0u64;
            let (sum, nc) = mac(lo[even], b_top, a[0], carry);
            lo[even] = sum;
            carry = nc;
            let mut idx = 1;
            while idx < even {
                let (sum, nc) = mac(hi[idx - 1], b_top, a[idx], carry);
                hi[idx - 1] = sum;
                carry = nc;
                idx += 1;
            }
            let (sum, carry_out) = adc(hi[even - 1], carry, false);
            hi[even - 1] = sum;
            hi[even] = bool_u64(carry_out);
        }
        if a_top != 0 && b_top != 0 {
            let (p_lo, p_hi) = widening_mul(a_top, b_top);
            let (s0, c0) = adc(hi[even - 1], p_lo, false);
            hi[even - 1] = s0;
            hi[even] = hi[even].wrapping_add(p_hi).wrapping_add(bool_u64(c0));
        }
    }
    (lo, hi)
}

/// Fixed-width subtractive Karatsuba squaring returning `(lo, hi)`.
///
/// Uses `[u64; L]` stack scratch (`S(floor(L/2)) < L`, zero `generic_const_exprs`).
#[must_use]
pub(crate) const fn karatsuba_square_limbs<const L: usize>(a: [u64; L]) -> ([u64; L], [u64; L]) {
    if L < KARATSUBA_SQ_THRESHOLD {
        return widening_square_limbs(a);
    }
    let m = L / 2;
    let even = 2 * m;
    let mut lo = [0u64; L];
    let mut hi = [0u64; L];
    let mut zd = [0u64; L];
    let mut scratch = [0u64; L];
    let (a0, a1_full) = a.split_at(m);
    let a1 = a1_full.split_at(m).0;
    let _ = abs_diff_slice(a1, a0, lo.split_at_mut(m).0);
    let da = lo.split_at(m).0;
    karatsuba_square_into(da, zd.split_at_mut(even).0, &mut scratch);
    karatsuba_square_into(a0, lo.split_at_mut(even).0, &mut scratch);
    karatsuba_square_into(a1, hi.split_at_mut(even).0, &mut scratch);
    if L % 2 == 1 {
        lo[even] = hi[0];
        let mut k = 0;
        while k + 1 < even {
            hi[k] = hi[k + 1];
            k += 1;
        }
        hi[even - 1] = 0;
        hi[even] = 0;
    }
    karatsuba_combine_split(&mut lo, &mut hi, zd.split_at(even).0, m, false);
    if L % 2 == 1 {
        let top = a[even];
        if top != 0 {
            let mut mul_carry = 0u64;
            let mut shift_bit = 0u64;
            let mut add_carry = false;
            let (p_lo0, p_hi0) = mac(0, top, a[0], mul_carry);
            mul_carry = p_hi0;
            let doubled0 = (p_lo0 << 1) | shift_bit;
            shift_bit = p_lo0 >> 63;
            let (sum0, c0) = adc(lo[even], doubled0, add_carry);
            lo[even] = sum0;
            add_carry = c0;
            let mut j = 1;
            while j < even {
                let (p_lo, p_hi) = mac(0, top, a[j], mul_carry);
                mul_carry = p_hi;
                let doubled = (p_lo << 1) | shift_bit;
                shift_bit = p_lo >> 63;
                let (sum, c) = adc(hi[j - 1], doubled, add_carry);
                hi[j - 1] = sum;
                add_carry = c;
                j += 1;
            }
            let d_top = (mul_carry << 1) | shift_bit;
            let (s_e, c_e) = adc(d_top, bool_u64(add_carry), false);
            let (sq_lo, sq_hi) = widening_mul(top, top);
            let (f0, cf0) = adc(s_e, sq_lo, false);
            hi[even - 1] = f0;
            hi[even] = sq_hi
                .wrapping_add(mul_carry >> 63)
                .wrapping_add(bool_u64(c_e))
                .wrapping_add(bool_u64(cf0));
        }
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
        for k in 0u64..256 {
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
        // Exhaustively sweep all 256 LUT bucket boundaries + top end near u64::MAX.
        for bucket in 0u64..256 {
            for off in [0u64, (1u64 << 24) - 1, 1u64 << 24, (1u64 << 55) - 1] {
                let d = ((256 + bucket) << 55) + off;
                let v = reciprocal_2by1(d);
                let target = (widen_u64(u64::MAX - d) << 64) | widen_u64(u64::MAX);
                assert_eq!(
                    v,
                    low_u64(target / widen_u64(d)),
                    "bucket={bucket} d={d:#x}"
                );
            }
        }
        for k in 0u64..256 {
            let d = u64::MAX - k;
            let v = reciprocal_2by1(d);
            let target = (widen_u64(u64::MAX - d) << 64) | widen_u64(u64::MAX);
            assert_eq!(v, low_u64(target / widen_u64(d)), "top d={d:#x}");
        }
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            state
        };
        for _ in 0..8192 {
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

    fn verify_3by2(u2: u64, u1: u64, u0: u64, d1: u64, d0: u64) {
        let v = reciprocal_3by2(d1, d0);
        // Check v via exact 4-limb product (B + v) * (B * d1 + d0) <= B^3 - 1 < (B + v + 1) * D.
        let (p0_lo, p0_hi) = widening_mul(v, d0);
        let (p1_lo, p1_hi) = widening_mul(v, d1);
        let (m1a, c1a) = adc(p0_hi, p1_lo, false);
        let (m1, c1b) = adc(m1a, d0, false);
        let carry1 = bool_u64(c1a) + bool_u64(c1b);
        let (m2a, c2a) = adc(p1_hi, d1, false);
        let (m2, c2b) = adc(m2a, carry1, false);
        assert!(
            !(c2a || c2b),
            "reciprocal_3by2 too large for ({d1:#x}, {d0:#x})"
        );
        // Adding D = B * d1 + d0 must overflow B^3.
        let (_, a0) = adc(p0_lo, d0, false);
        let (_, a1) = adc(m1, d1, a0);
        let (_, a2) = adc(m2, 0, a1);
        assert!(a2, "reciprocal_3by2 too small for ({d1:#x}, {d0:#x})");

        let (q, r1, r0) = div_rem_3by2(u2, u1, u0, d1, d0, v);
        assert!(r1 < d1 || (r1 == d1 && r0 < d0), "r >= d");
        // Verify q * D + R == U exactly.
        let (qd0_lo, qd0_hi) = widening_mul(q, d0);
        let (qd1_lo, qd1_hi) = widening_mul(q, d1);
        let (t1, tc1) = adc(qd0_hi, qd1_lo, false);
        let t2 = qd1_hi.wrapping_add(bool_u64(tc1));
        let (s0, sc0) = adc(qd0_lo, r0, false);
        let (s1, sc1) = adc(t1, r1, sc0);
        let (s2, sc2) = adc(t2, 0, sc1);
        assert!(!sc2);
        assert_eq!((s2, s1, s0), (u2, u1, u0));
    }

    #[test]
    fn reciprocal_and_div_rem_3by2_exact() {
        let ds = [
            (1u64 << 63, 0u64),
            (1u64 << 63, 1u64),
            (1u64 << 63, u64::MAX - 1),
            (1u64 << 63, u64::MAX),
            ((1u64 << 63) + 1, u64::MAX),
            (0xc000_0000_0000_0000, 0x8000_0000_0000_0000),
            (u64::MAX - 1, u64::MAX),
            (u64::MAX, 0),
            (u64::MAX, u64::MAX - 1),
            (u64::MAX, u64::MAX),
        ];
        for (d1, d0) in ds {
            let us = [
                (0u64, 0u64, 0u64),
                (0, d1, d0),
                (d1 - 1, u64::MAX, u64::MAX),
                (d1 - 1, 0, 0),
                (d1 - 1, 0, u64::MAX),
            ];
            for (u2, u1, u0) in us {
                verify_3by2(u2, u1, u0, d1, d0);
            }
            if d0 > 0 {
                verify_3by2(d1, d0 - 1, u64::MAX, d1, d0);
                verify_3by2(d1, d0 - 1, 0, d1, d0);
            }
        }
        let mut state = 0x517c_c1b7_2722_0a95u64;
        let mut next = || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            state
        };
        for _ in 0..4096 {
            let d1 = next() | (1u64 << 63);
            let d0 = next();
            let u2 = next() % d1;
            verify_3by2(u2, next(), next(), d1, d0);
        }
    }

    #[test]
    fn karatsuba_and_schoolbook_square_match_schoolbook() {
        macro_rules! check_width {
            ($L:expr) => {{
                let mut a = [0u64; $L];
                let mut b = [0u64; $L];
                let mut state = 0x1234_5678_9abc_def1u64 ^ u64::try_from($L).unwrap();
                for i in 0..$L {
                    state = state
                        .wrapping_mul(6_364_136_223_846_793_005)
                        .wrapping_add(1);
                    a[i] = state;
                    state = state
                        .wrapping_mul(6_364_136_223_846_793_005)
                        .wrapping_add(1);
                    b[i] = state;
                }
                assert_eq!(karatsuba_mul_limbs(a, b), widening_mul_limbs(a, b));
                assert_eq!(karatsuba_square_limbs(a), widening_square_limbs(a));
                assert_eq!(widening_square_limbs(a), widening_mul_limbs(a, a));
                let mut sq_out = [0u64; 2 * $L];
                schoolbook_square_into(&a, &mut sq_out);
                let (slo, shi) = widening_square_limbs(a);
                assert_eq!(&sq_out[..$L], &slo);
                assert_eq!(&sq_out[$L..], &shi);
                let max = [u64::MAX; $L];
                assert_eq!(karatsuba_mul_limbs(max, max), widening_mul_limbs(max, max));
                assert_eq!(karatsuba_square_limbs(max), widening_square_limbs(max));
                // Odd top-limb zero branches.
                let mut az = a;
                let mut bz = b;
                az[$L - 1] = 0;
                assert_eq!(karatsuba_mul_limbs(az, b), widening_mul_limbs(az, b));
                assert_eq!(karatsuba_square_limbs(az), widening_square_limbs(az));
                bz[$L - 1] = 0;
                assert_eq!(karatsuba_mul_limbs(a, bz), widening_mul_limbs(a, bz));
                assert_eq!(karatsuba_mul_limbs(az, bz), widening_mul_limbs(az, bz));
                // Slice helpers with odd/even recursion and equal halves.
                let mut out = [0u64; 2 * $L];
                let mut scratch = [0u64; 2 * $L];
                karatsuba_mul_into(&a, &a, &mut out, &mut scratch);
                assert_eq!(out, sq_out);
                karatsuba_square_into(&a, &mut out, &mut scratch);
                assert_eq!(out, sq_out);
                // Force both sa == sb and sa != sb across halves.
                let mut a_sw = a;
                a_sw[0] = 0;
                a_sw[$L / 2 - 1] = u64::MAX;
                a_sw[$L / 2] = 0;
                let mut b_sw = b;
                b_sw[$L / 2 - 1] = 0;
                b_sw[$L / 2] = u64::MAX;
                assert_eq!(
                    karatsuba_mul_limbs(a_sw, b_sw),
                    widening_mul_limbs(a_sw, b_sw)
                );
                assert_eq!(
                    karatsuba_mul_limbs(a_sw, a_sw),
                    widening_mul_limbs(a_sw, a_sw)
                );
            }};
        }
        check_width!(2);
        check_width!(3);
        check_width!(4);
        check_width!(5);
        check_width!(16);
        check_width!(17);
        check_width!(32);
        check_width!(33);
        check_width!(64);
        check_width!(65);
        check_width!(96);
        check_width!(97);
        // Also cover subslice / subslice_mut directly and schoolbook_square_into n=0,1.
        let mut s = [1u64, 2, 3, 4];
        assert_eq!(subslice(&s, 1, 3), &[2, 3]);
        subslice_mut(&mut s, 1, 3)[0] = 9;
        assert_eq!(s, [1, 9, 3, 4]);
        let mut empty = [];
        schoolbook_square_into(&[], &mut empty);
        let mut one = [0u64; 2];
        schoolbook_square_into(&[u64::MAX], &mut one);
        assert_eq!(one, [1, u64::MAX - 1]);
        // div_rem_word shift == 0 with top >= d_norm and top < d_norm.
        let (q1, r1) = div_rem_word([u64::MAX, u64::MAX, u64::MAX, 0], 1u64 << 63).unwrap();
        assert_eq!(q1, [u64::MAX, u64::MAX, 1, 0]);
        assert_eq!(r1, (1u64 << 63) - 1);
        let (q2, r2) = div_rem_word([1, 2, 1, 0], 1u64 << 63).unwrap();
        assert_eq!(q2, [4, 2, 0, 0]);
        assert_eq!(r2, 1);
    }
}
