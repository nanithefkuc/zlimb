//! Multi-limb division, verified exact division, integer square root, and GCD.
//!
//! All routines are `const fn`, `#![no_std]`, zero-allocation, and portable to
//! Rust 1.89.

use core::cmp::Ordering;

use crate::limb::{
    active_limbs, adc, bool_u64, cmp_limbs, div_rem_2by1, div_rem_3by2, div_rem_word, high_u64,
    inv_mod_2_64, karatsuba_mul_into, karatsuba_square_into, low_u64, mac, reciprocal_2by1,
    reciprocal_3by2, sbb, schoolbook_mul_into, sub_with_borrow, subslice, subslice_mut, widen_u64,
    widening_mul,
};

/// Minimum normalized divisor and quotient limb count for Burnikel–Ziegler division.
pub(crate) const BZ_THRESHOLD: usize = 32;

/// Counts trailing zero bits in a little-endian `L`-limb array (`64 * L` if
/// all limbs are zero).
#[inline]
#[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
pub(crate) const fn trailing_zeros_limbs<const L: usize>(a: &[u64; L]) -> u32 {
    let mut i = 0;
    while i < L {
        if a[i] != 0 {
            return (i as u32) * 64 + a[i].trailing_zeros();
        }
        i += 1;
    }
    (L as u32) * 64
}

/// Counts leading zero bits in a little-endian `L`-limb array (`64 * L` if
/// all limbs are zero).
#[inline]
#[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
pub(crate) const fn leading_zeros_limbs<const L: usize>(a: &[u64; L]) -> u32 {
    let mut i = L;
    while i > 0 {
        i -= 1;
        if a[i] != 0 {
            return ((L - 1 - i) as u32) * 64 + a[i].leading_zeros();
        }
    }
    (L as u32) * 64
}

/// Logical right shift of a little-endian `L`-limb array by `bits` bits.
/// Shifts `>= 64 * L` return zero.
#[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
pub(crate) const fn shr_limbs<const L: usize>(a: [u64; L], bits: u32) -> [u64; L] {
    let total_bits = (L as u32) * 64;
    if bits == 0 {
        return a;
    }
    if bits >= total_bits {
        return [0u64; L];
    }
    let limb_shift = (bits / 64) as usize;
    let bit_shift = bits % 64;
    let mut out = [0u64; L];
    if bit_shift == 0 {
        let mut i = 0;
        while i + limb_shift < L {
            out[i] = a[i + limb_shift];
            i += 1;
        }
    } else {
        let inv_shift = 64 - bit_shift;
        let mut i = 0;
        while i + limb_shift < L {
            let lo = a[i + limb_shift] >> bit_shift;
            let hi = if i + limb_shift + 1 < L {
                a[i + limb_shift + 1] << inv_shift
            } else {
                0
            };
            out[i] = lo | hi;
            i += 1;
        }
    }
    out
}

/// Logical left shift of a little-endian `L`-limb array by `bits` bits.
/// Shifts `>= 64 * L` return zero.
#[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
pub(crate) const fn shl_limbs<const L: usize>(a: [u64; L], bits: u32) -> [u64; L] {
    let total_bits = (L as u32) * 64;
    if bits == 0 {
        return a;
    }
    if bits >= total_bits {
        return [0u64; L];
    }
    let limb_shift = (bits / 64) as usize;
    let bit_shift = bits % 64;
    let mut out = [0u64; L];
    if bit_shift == 0 {
        let mut i = limb_shift;
        while i < L {
            out[i] = a[i - limb_shift];
            i += 1;
        }
    } else {
        let inv_shift = 64 - bit_shift;
        let mut i = limb_shift;
        while i < L {
            let hi = a[i - limb_shift] << bit_shift;
            let lo = if i > limb_shift {
                a[i - limb_shift - 1] >> inv_shift
            } else {
                0
            };
            out[i] = hi | lo;
            i += 1;
        }
    }
    out
}

/// Logical right shift of a little-endian `L`-limb array restricted to its
/// `active` nonzero limbs. Shifts `>= 64 * active` return zero.
#[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
const fn shr_limbs_active<const L: usize>(a: [u64; L], active: usize, bits: u32) -> [u64; L] {
    if bits == 0 {
        return a;
    }
    let limb_shift = (bits / 64) as usize;
    if limb_shift >= active {
        return [0u64; L];
    }
    let bit_shift = bits % 64;
    let mut out = [0u64; L];
    let out_len = active - limb_shift;
    if bit_shift == 0 {
        let mut i = 0;
        while i < out_len {
            out[i] = a[i + limb_shift];
            i += 1;
        }
    } else {
        let inv_shift = 64 - bit_shift;
        let mut i = 0;
        while i < out_len {
            let lo = a[i + limb_shift] >> bit_shift;
            let hi = if i + limb_shift + 1 < active {
                a[i + limb_shift + 1] << inv_shift
            } else {
                0
            };
            out[i] = lo | hi;
            i += 1;
        }
    }
    out
}

#[inline]
const fn get_u_slice(u_lo: &[u64], u_hi: u64, idx: usize) -> u64 {
    if idx < u_lo.len() { u_lo[idx] } else { u_hi }
}

#[inline]
const fn set_u_slice(u_lo: &mut [u64], u_hi: &mut u64, idx: usize, val: u64) {
    if idx < u_lo.len() {
        u_lo[idx] = val;
    } else {
        *u_hi = val;
    }
}

/// Returns limb `idx` of `dividend[0..n_len] << shift` (for `0 < shift < 64`).
#[inline]
const fn norm_limb<const L: usize>(
    dividend: &[u64; L],
    n_len: usize,
    shift: u32,
    idx: usize,
) -> u64 {
    let rshift = 64 - shift;
    let hi = if idx < n_len {
        dividend[idx] << shift
    } else {
        0
    };
    let lo = if idx > 0 {
        dividend[idx - 1] >> rshift
    } else {
        0
    };
    hi | lo
}

/// Dedicated division by a two-limb divisor (`d_len == 2`, `n_len >= 3`) using
/// a single Möller–Granlund 3-by-2 reciprocal sweep with shift-on-the-fly.
const fn div_rem_nby2<const L: usize>(
    dividend: [u64; L],
    n_len: usize,
    d0: u64,
    d1: u64,
) -> ([u64; L], [u64; L]) {
    let shift = d1.leading_zeros();
    let (nd1, nd0) = if shift == 0 {
        (d1, d0)
    } else {
        let rshift = 64 - shift;
        ((d1 << shift) | (d0 >> rshift), d0 << shift)
    };
    let v = reciprocal_3by2(nd1, nd0);
    let mut quot = [0u64; L];
    let (mut r1, mut r0) = if shift == 0 {
        (0u64, dividend[n_len - 1])
    } else {
        (
            dividend[n_len - 1] >> (64 - shift),
            norm_limb(&dividend, n_len, shift, n_len - 1),
        )
    };
    let mut j = n_len - 1;
    if shift == 0 {
        while j > 0 {
            j -= 1;
            let (qi, nr1, nr0) = div_rem_3by2(r1, r0, dividend[j], nd1, nd0, v);
            quot[j] = qi;
            r1 = nr1;
            r0 = nr0;
        }
    } else {
        while j > 0 {
            j -= 1;
            let u0 = norm_limb(&dividend, n_len, shift, j);
            let (qi, nr1, nr0) = div_rem_3by2(r1, r0, u0, nd1, nd0, v);
            quot[j] = qi;
            r1 = nr1;
            r0 = nr0;
        }
    }
    let mut rem = [0u64; L];
    if shift == 0 {
        rem[0] = r0;
        rem[1] = r1;
    } else {
        rem[0] = (r0 >> shift) | (r1 << (64 - shift));
        rem[1] = r1 >> shift;
    }
    (quot, rem)
}

/// Computes one normalized schoolbook quotient digit `q[j]` for `d_len >= 3`,
/// updating `u[j..=j + d_len]` in place.
///
/// Precondition: `d[d_len - 1] >= 2^63` and `u[j + 1..=j + d_len] < d[0..d_len]`.
const fn sbpi1_step(
    u: &mut [u64],
    u_hi: &mut u64,
    j: usize,
    d: &[u64],
    d_len: usize,
    v: u64,
) -> u64 {
    let v1 = d[d_len - 1];
    let v0 = d[d_len - 2];
    let u2 = get_u_slice(u, *u_hi, j + d_len);
    let u1 = get_u_slice(u, *u_hi, j + d_len - 1);
    let u0 = u[j + d_len - 2];
    if u2 > v1 || (u2 == v1 && u1 >= v0) {
        // Clamp qhat = B - 1. Because u[j+1..=j+d_len] < d and d >= B^d_len / 2,
        // u[j..=j+d_len] - (B - 1) * d lies strictly in (0, d), so no add-back is needed.
        let qhat = u64::MAX;
        let mut borrow = 0u64;
        let mut idx = 0;
        while idx < d_len {
            let (p_lo, p_hi) = mac(0, qhat, d[idx], borrow);
            let (diff, br) = u[j + idx].overflowing_sub(p_lo);
            u[j + idx] = diff;
            borrow = p_hi.wrapping_add(bool_u64(br));
            idx += 1;
        }
        set_u_slice(u, u_hi, j + d_len, 0);
        return qhat;
    }
    let (mut qhat, r1, r0) = div_rem_3by2(u2, u1, u0, v1, v0, v);
    let mut borrow = 0u64;
    if qhat != 0 {
        let mut idx = 0;
        while idx < d_len - 2 {
            let (p_lo, p_hi) = mac(0, qhat, d[idx], borrow);
            let (diff, br) = u[j + idx].overflowing_sub(p_lo);
            u[j + idx] = diff;
            borrow = p_hi.wrapping_add(bool_u64(br));
            idx += 1;
        }
    }
    let (nr0, b0) = sbb(r0, borrow, false);
    let (nr1, underflow) = sbb(r1, 0, b0);
    u[j + d_len - 2] = nr0;
    set_u_slice(u, u_hi, j + d_len - 1, nr1);
    if underflow {
        // Rare D6 add-back (qhat was 1 too large).
        qhat -= 1;
        let mut carry = false;
        let mut add_idx = 0;
        while add_idx < d_len {
            let (sum, nc) = adc(u[j + add_idx], d[add_idx], carry);
            u[j + add_idx] = sum;
            carry = nc;
            add_idx += 1;
        }
    }
    set_u_slice(u, u_hi, j + d_len, 0);
    qhat
}

/// Already-normalized schoolbook preinverted division (`d_len >= 3`,
/// `d[d_len - 1] >= 2^63`), writing `q[0..n_len - d_len + 1]` and leaving
/// the normalized remainder in `u[0..d_len]`.
pub(crate) const fn div_rem_sbpi1_norm(
    num: &mut [u64],
    num_hi: &mut u64,
    n_len: usize,
    div: &[u64],
    d_len: usize,
    inv: u64,
    quot: &mut [u64],
) {
    let raw_q = n_len - d_len + 1;
    let mut j = if raw_q < quot.len() {
        raw_q
    } else {
        quot.len()
    };
    while j > 0 {
        j -= 1;
        quot[j] = sbpi1_step(num, num_hi, j, div, d_len, inv);
    }
}

/// Compares equal-length little-endian limb slices.
#[inline]
const fn cmp_slices(a: &[u64], b: &[u64]) -> Ordering {
    let mut i = a.len();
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

/// Subtracts `b` from `a` in place (equal length), returning borrow out.
#[inline]
const fn sub_slices(a: &mut [u64], b: &[u64]) -> bool {
    let mut borrow = false;
    let mut i = 0;
    while i < a.len() {
        let (diff, br) = sbb(a[i], b[i], borrow);
        a[i] = diff;
        borrow = br;
        i += 1;
    }
    borrow
}

/// Adds `b` into `a` in place (equal length), returning carry out.
#[inline]
const fn add_slices(a: &mut [u64], b: &[u64]) -> bool {
    let mut carry = false;
    let mut i = 0;
    while i < a.len() {
        let (sum, nc) = adc(a[i], b[i], carry);
        a[i] = sum;
        carry = nc;
        i += 1;
    }
    carry
}

/// Decrements a nonzero little-endian slice by 1 in place.
#[inline]
const fn dec_slice(a: &mut [u64]) {
    let mut borrow = true;
    let mut i = 0;
    while borrow && i < a.len() {
        let (diff, br) = a[i].overflowing_sub(1);
        a[i] = diff;
        borrow = br;
        i += 1;
    }
}

/// Subtracts `q[0..m] * b_lo[0..s]` from `(r_hi, a[0..m + s])`, performing at
/// most two Burnikel–Ziegler add-backs of `b_full[0..m + s]` while negative.
const fn sub_q_blo_and_add_back(
    num: &mut [u64],
    quot: &mut [u64],
    b_lo: &[u64],
    b_full: &[u64],
    r_hi: u64,
    prod: &mut [u64],
    scratch: &mut [u64],
) {
    let q_len = quot.len();
    let s_len = b_lo.len();
    let full_len = q_len + s_len;
    let br = if s_len == 1 {
        let b0 = b_lo[0];
        let mut borrow = 0u64;
        if b0 != 0 {
            let mut idx = 0;
            while idx < q_len {
                let (p_lo, p_hi) = mac(0, quot[idx], b0, borrow);
                let (diff, sub_br) = num[idx].overflowing_sub(p_lo);
                num[idx] = diff;
                borrow = p_hi.wrapping_add(bool_u64(sub_br));
                idx += 1;
            }
        }
        let (top_diff, b_top) = num[q_len].overflowing_sub(borrow);
        num[q_len] = top_diff;
        b_top
    } else {
        let prod_n = prod.split_at_mut(full_len).0;
        if s_len == q_len && q_len >= crate::limb::KARATSUBA_MUL_THRESHOLD {
            karatsuba_mul_into(quot, b_lo, prod_n, scratch);
        } else {
            schoolbook_mul_into(quot, b_lo, prod_n);
        }
        sub_slices(num.split_at_mut(full_len).0, prod_n)
    };
    let mut neg = if r_hi != 0 { !br } else { br };
    while neg {
        dec_slice(quot);
        if add_slices(num.split_at_mut(full_len).0, b_full) {
            neg = false;
        }
    }
}

/// Burnikel–Ziegler `DivThreeHalvesByTwo`: divides `a[0..3m]` by normalized
/// `b[0..2m]` (with `a[m..3m] < b[0..2m]`), writing `q[0..m]` and leaving the
/// remainder in `a[0..2m]`.
const fn div_3n_by_2n(
    num: &mut [u64],
    div: &[u64],
    quot: &mut [u64],
    b_inv: u64,
    scratch: &mut [u64],
) {
    let half = quot.len();
    let (b2, b1) = div.split_at(half);
    let r_hi = if matches!(
        cmp_slices(subslice(num, 2 * half, 3 * half), b1),
        Ordering::Less
    ) {
        div_2n_by_n(subslice_mut(num, half, 3 * half), b1, quot, b_inv, scratch);
        0u64
    } else {
        let mut idx = 0;
        while idx < half {
            quot[idx] = u64::MAX;
            idx += 1;
        }
        // a1 == b1, so (a1 * B^half + a2) - (B^half - 1) * b1 = a2 + b1.
        let mut carry = false;
        let mut idx = 0;
        while idx < half {
            let (sum, nc) = adc(num[half + idx], b1[idx], carry);
            num[half + idx] = sum;
            carry = nc;
            idx += 1;
        }
        bool_u64(carry)
    };
    let (prod, sub_scratch) = scratch.split_at_mut(2 * half);
    karatsuba_mul_into(quot, b2, prod, sub_scratch);
    let br = sub_slices(num.split_at_mut(2 * half).0, prod);
    let mut neg = if r_hi != 0 { !br } else { br };
    while neg {
        dec_slice(quot);
        if add_slices(num.split_at_mut(2 * half).0, div) {
            neg = false;
        }
    }
}

/// Burnikel–Ziegler `DivTwoDigitsByOne`: divides `a[0..2n]` by normalized
/// `b[0..n]` (with `a[n..2n] < b[0..n]`), writing `q[0..n]` and leaving the
/// remainder in `a[0..n]`.
///
/// Requires `scratch.len() >= 2 * n`.
const fn div_2n_by_n(
    num: &mut [u64],
    div: &[u64],
    quot: &mut [u64],
    b_inv: u64,
    scratch: &mut [u64],
) {
    let len = div.len();
    if len < BZ_THRESHOLD {
        let mut u_hi = 0u64;
        div_rem_sbpi1_norm(num, &mut u_hi, 2 * len, div, len, b_inv, quot);
        return;
    }
    if len % 2 == 1 {
        // Peel top quotient digit q[len - 1], then recurse on even width len - 1.
        let mut u_hi = 0u64;
        quot[len - 1] = sbpi1_step(num, &mut u_hi, len - 1, div, len, b_inv);
        let even = len - 1;
        let b_hi = div.split_at(1).1;
        let r_hi = if matches!(
            cmp_slices(subslice(num, len, 2 * len - 1), b_hi),
            Ordering::Less
        ) {
            div_2n_by_n(
                subslice_mut(num, 1, 2 * len - 1),
                b_hi,
                quot.split_at_mut(even).0,
                b_inv,
                scratch,
            );
            0u64
        } else {
            let mut idx = 0;
            while idx < even {
                quot[idx] = u64::MAX;
                idx += 1;
            }
            let carry = add_slices(subslice_mut(num, 1, len), b_hi);
            bool_u64(carry)
        };
        let b0 = div[0];
        let mut borrow = 0u64;
        if b0 != 0 {
            let mut idx = 0;
            while idx < even {
                let (p_lo, p_hi) = mac(0, quot[idx], b0, borrow);
                let (diff, br) = num[idx].overflowing_sub(p_lo);
                num[idx] = diff;
                borrow = p_hi.wrapping_add(bool_u64(br));
                idx += 1;
            }
        }
        let (top_diff, br_top) = num[even].overflowing_sub(borrow);
        num[even] = top_diff;
        let mut neg = if r_hi != 0 { !br_top } else { br_top };
        while neg {
            dec_slice(quot.split_at_mut(even).0);
            if add_slices(num.split_at_mut(len).0, div) {
                neg = false;
            }
        }
        return;
    }
    let half = len / 2;
    div_3n_by_2n(
        subslice_mut(num, half, 4 * half),
        div,
        subslice_mut(quot, half, 2 * half),
        b_inv,
        scratch,
    );
    div_3n_by_2n(
        num.split_at_mut(3 * half).0,
        div,
        quot.split_at_mut(half).0,
        b_inv,
        scratch,
    );
}

/// Already-normalized Burnikel–Ziegler division for arbitrary `n_len` and
/// `d_len >= BZ_THRESHOLD`, `q_len = n_len - d_len + 1 >= BZ_THRESHOLD`.
///
/// Requires `prod.len() >= d_len` and `scratch.len() >= 2 * min(d_len, q_len)`.
#[allow(clippy::too_many_arguments)]
const fn div_rem_dcpi1_norm(
    num: &mut [u64],
    num_hi: &mut u64,
    n_len: usize,
    div: &[u64],
    d_len: usize,
    inv: u64,
    quot: &mut [u64],
    prod: &mut [u64],
    scratch: &mut [u64],
) {
    let raw_q = n_len - d_len + 1;
    let mut q_rem = if raw_q < quot.len() {
        raw_q
    } else {
        quot.len()
    };
    // Ensure *num_hi == 0 and the active dividend fits inside `num[0..num.len()]`.
    if *num_hi != 0 || q_rem + d_len > num.len() {
        q_rem -= 1;
        quot[q_rem] = sbpi1_step(num, num_hi, q_rem, div, d_len, inv);
    }
    let top_rem = q_rem % d_len;
    if top_rem > 0 {
        let pos = q_rem - top_rem;
        if top_rem < BZ_THRESHOLD {
            let mut idx = q_rem;
            while idx > pos {
                idx -= 1;
                quot[idx] = sbpi1_step(num, num_hi, idx, div, d_len, inv);
            }
        } else {
            let shift_limbs = d_len - top_rem;
            let (b_lo, b_hi) = div.split_at(shift_limbs);
            let hi_off = pos + shift_limbs;
            let r_hi = if matches!(
                cmp_slices(subslice(num, hi_off + top_rem, hi_off + 2 * top_rem), b_hi),
                Ordering::Less
            ) {
                div_2n_by_n(
                    subslice_mut(num, hi_off, hi_off + 2 * top_rem),
                    b_hi,
                    subslice_mut(quot, pos, q_rem),
                    inv,
                    scratch,
                );
                0u64
            } else {
                let mut idx = pos;
                while idx < q_rem {
                    quot[idx] = u64::MAX;
                    idx += 1;
                }
                let carry = add_slices(subslice_mut(num, hi_off, hi_off + top_rem), b_hi);
                bool_u64(carry)
            };
            sub_q_blo_and_add_back(
                subslice_mut(num, pos, pos + d_len),
                subslice_mut(quot, pos, q_rem),
                b_lo,
                div,
                r_hi,
                prod,
                scratch,
            );
        }
        q_rem = pos;
    }
    while q_rem >= d_len {
        q_rem -= d_len;
        div_2n_by_n(
            subslice_mut(num, q_rem, q_rem + 2 * d_len),
            div,
            subslice_mut(quot, q_rem, q_rem + d_len),
            inv,
            scratch,
        );
    }
}

/// Normalizes `dividend[0..n_len]` and `divisor[0..d_len]`, writing `norm_d`,
/// `u_lo`, and `u_hi`, and returns the normalization shift in `0..64`.
const fn normalize_pair<const L: usize>(
    dividend: [u64; L],
    n_len: usize,
    divisor: [u64; L],
    d_len: usize,
) -> (u32, [u64; L], [u64; L], u64) {
    let shift = divisor[d_len - 1].leading_zeros();
    if shift == 0 {
        return (0, divisor, dividend, 0);
    }
    let mut norm_d = [0u64; L];
    let mut u_lo = [0u64; L];
    let mut u_hi = 0u64;
    let rshift = 64 - shift;
    let mut idx = 0;
    while idx < d_len {
        let lo_part = if idx > 0 {
            divisor[idx - 1] >> rshift
        } else {
            0
        };
        norm_d[idx] = (divisor[idx] << shift) | lo_part;
        idx += 1;
    }
    let mut idx = 0;
    while idx < n_len {
        let lo_part = if idx > 0 {
            dividend[idx - 1] >> rshift
        } else {
            0
        };
        u_lo[idx] = (dividend[idx] << shift) | lo_part;
        idx += 1;
    }
    let top_carry = dividend[n_len - 1] >> rshift;
    if n_len < L {
        u_lo[n_len] = top_carry;
    } else {
        u_hi = top_carry;
    }
    (shift, norm_d, u_lo, u_hi)
}

/// Unnormalizes `u_lo[0..d_len]` right by `shift` bits into `[u64; L]`.
const fn unnormalize_rem<const L: usize>(u_lo: &[u64; L], d_len: usize, shift: u32) -> [u64; L] {
    let mut rem = [0u64; L];
    if shift == 0 {
        let mut idx = 0;
        while idx < d_len {
            rem[idx] = u_lo[idx];
            idx += 1;
        }
    } else {
        let lshift = 64 - shift;
        let mut idx = 0;
        while idx < d_len {
            let hi_part = if idx + 1 < d_len {
                u_lo[idx + 1] << lshift
            } else {
                0
            };
            rem[idx] = (u_lo[idx] >> shift) | hi_part;
            idx += 1;
        }
    }
    rem
}

/// Unified tiered unsigned quotient and remainder (`const fn`, zero allocation).
///
/// - `d_len == 1`: `div_rem_word` (Möller–Granlund 2-by-1).
/// - `n_len == 2 && d_len == 2`: native `u128`.
/// - `d_len == 2, n_len >= 3`: `div_rem_nby2` (Möller–Granlund 3-by-2 sweep).
/// - `3 <= d_len < BZ_THRESHOLD` or `q_len < BZ_THRESHOLD`: `div_rem_sbpi1_norm`.
/// - `d_len >= BZ_THRESHOLD && q_len >= BZ_THRESHOLD`: Burnikel–Ziegler `div_rem_dcpi1_norm`.
///
/// Returns `None` iff `divisor == 0`.
pub(crate) const fn div_rem_limbs<const L: usize>(
    dividend: [u64; L],
    divisor: [u64; L],
) -> Option<([u64; L], [u64; L])> {
    let d_len = active_limbs(&divisor);
    if d_len == 0 {
        return None;
    }
    let n_len = active_limbs(&dividend);
    if n_len < d_len {
        return Some(([0u64; L], dividend));
    }
    if d_len == 1 {
        let Some((q, r)) = div_rem_word(dividend, divisor[0]) else {
            unreachable!();
        };
        let mut rem = [0u64; L];
        rem[0] = r;
        return Some((q, rem));
    }
    if n_len == 2 && d_len == 2 {
        let num = widen_u64(dividend[0]) | (widen_u64(dividend[1]) << 64);
        let den = widen_u64(divisor[0]) | (widen_u64(divisor[1]) << 64);
        let q_val = num / den;
        let r_val = num % den;
        let mut quot = [0u64; L];
        let mut rem = [0u64; L];
        quot[0] = low_u64(q_val);
        quot[1] = high_u64(q_val);
        rem[0] = low_u64(r_val);
        rem[1] = high_u64(r_val);
        return Some((quot, rem));
    }
    match cmp_limbs(&dividend, &divisor) {
        Ordering::Less => return Some(([0u64; L], dividend)),
        Ordering::Equal => {
            let mut q = [0u64; L];
            q[0] = 1;
            return Some((q, [0u64; L]));
        }
        Ordering::Greater => {}
    }
    if d_len == 2 {
        return Some(div_rem_nby2(dividend, n_len, divisor[0], divisor[1]));
    }
    let (shift, norm_d, mut u_lo, mut u_hi) = normalize_pair(dividend, n_len, divisor, d_len);
    let v = reciprocal_3by2(norm_d[d_len - 1], norm_d[d_len - 2]);
    let mut quot = [0u64; L];
    let q_len = n_len - d_len + 1;
    if d_len < BZ_THRESHOLD || q_len < BZ_THRESHOLD {
        div_rem_sbpi1_norm(
            &mut u_lo,
            &mut u_hi,
            n_len,
            norm_d.split_at(d_len).0,
            d_len,
            v,
            &mut quot,
        );
    } else {
        let mut prod = [0u64; L];
        let mut scratch = [0u64; L];
        div_rem_dcpi1_norm(
            &mut u_lo,
            &mut u_hi,
            n_len,
            norm_d.split_at(d_len).0,
            d_len,
            v,
            &mut quot,
            &mut prod,
            &mut scratch,
        );
    }
    Some((quot, unnormalize_rem(&u_lo, d_len, shift)))
}

/// Schoolbook preinverted division exposed under `internals` for comparative
/// benchmarking against Burnikel–Ziegler.
#[cfg(feature = "internals")]
pub(crate) const fn div_rem_sbpi1_limbs<const L: usize>(
    dividend: [u64; L],
    divisor: [u64; L],
) -> Option<([u64; L], [u64; L])> {
    let d_len = active_limbs(&divisor);
    if d_len == 0 {
        return None;
    }
    let n_len = active_limbs(&dividend);
    if n_len < d_len {
        return Some(([0u64; L], dividend));
    }
    if d_len == 1 {
        let Some((q, r)) = div_rem_word(dividend, divisor[0]) else {
            unreachable!();
        };
        let mut rem = [0u64; L];
        rem[0] = r;
        return Some((q, rem));
    }
    if d_len == 2 {
        return if n_len == 2 {
            div_rem_limbs(dividend, divisor)
        } else {
            Some(div_rem_nby2(dividend, n_len, divisor[0], divisor[1]))
        };
    }
    let (shift, norm_d, mut u_lo, mut u_hi) = normalize_pair(dividend, n_len, divisor, d_len);
    let v = reciprocal_3by2(norm_d[d_len - 1], norm_d[d_len - 2]);
    let mut quot = [0u64; L];
    div_rem_sbpi1_norm(
        &mut u_lo,
        &mut u_hi,
        n_len,
        norm_d.split_at(d_len).0,
        d_len,
        v,
        &mut quot,
    );
    Some((quot, unnormalize_rem(&u_lo, d_len, shift)))
}

/// Single-pass verified narrowing exact division using 2-adic / Hensel lifting.
///
/// Requires `N <= L` (checked at compile time). Returns `Some(q)` iff
/// `divisor != 0`, `divisor` divides `dividend` exactly, and the quotient fits
/// in `N` limbs.
pub(crate) const fn div_exact_hensel_narrow<const L: usize, const N: usize>(
    dividend: [u64; L],
    divisor: [u64; L],
) -> Option<[u64; N]> {
    const {
        assert!(N <= L, "narrowing exact division requires N <= L");
    }
    let d_len = active_limbs(&divisor);
    if d_len == 0 {
        return None;
    }
    let n_len = active_limbs(&dividend);
    if n_len == 0 {
        return Some([0u64; N]);
    }

    // Factor out common powers of two so the divisor becomes odd.
    let tz = trailing_zeros_limbs(&divisor);
    if trailing_zeros_limbs(&dividend) < tz {
        return None;
    }
    let shifted_n = shr_limbs_active(dividend, n_len, tz);
    let shifted_d = shr_limbs_active(divisor, d_len, tz);
    let n_active = active_limbs(&shifted_n);
    let d_active = active_limbs(&shifted_d);
    if n_active < d_active {
        return None;
    }
    let d0_inv = inv_mod_2_64(shifted_d[0]);

    // Single-pass Hensel lift over the full L-limb residual:
    // At step i < N, subtract qi * shifted_d from rem[i..L] directly.
    // Exactness in Z holds iff no step borrows past limb L-1 AND rem[N..L] == 0.
    let mut rem = shifted_n;
    let mut quot = [0u64; N];
    let mut i = 0;
    while i < N {
        let qi = rem[i].wrapping_mul(d0_inv);
        quot[i] = qi;
        if qi != 0 {
            if i + d_active > L {
                // Any nonzero product term past limb L-1 proves exactness is impossible.
                return None;
            }
            let mut borrow = 0u64;
            let mut j = 0;
            while j < d_active {
                let (p_lo, p_hi) = mac(0, qi, shifted_d[j], borrow);
                let (diff, borrowed) = rem[i + j].overflowing_sub(p_lo);
                rem[i + j] = diff;
                borrow = p_hi.wrapping_add(bool_u64(borrowed));
                j += 1;
            }
            let mut idx = i + d_active;
            let mut carry_b = borrow;
            while carry_b != 0 {
                if idx >= L {
                    return None;
                }
                let (diff, borrowed) = rem[idx].overflowing_sub(carry_b);
                rem[idx] = diff;
                carry_b = bool_u64(borrowed);
                idx += 1;
            }
        }
        i += 1;
    }

    let mut ck = N;
    while ck < L {
        if rem[ck] != 0 {
            return None;
        }
        ck += 1;
    }
    Some(quot)
}

/// Verified narrowing exact division implemented via full Knuth `div_rem`.
///
/// Exposed under `internals` for comparative benchmarking against Hensel
/// lifting.
#[cfg(feature = "internals")]
pub(crate) const fn div_exact_knuth_narrow<const L: usize, const N: usize>(
    dividend: [u64; L],
    divisor: [u64; L],
) -> Option<[u64; N]> {
    const {
        assert!(N <= L, "narrowing exact division requires N <= L");
    }
    let Some((q, rem)) = div_rem_limbs(dividend, divisor) else {
        return None;
    };
    if active_limbs(&rem) != 0 {
        return None;
    }
    let mut k = N;
    while k < L {
        if q[k] != 0 {
            return None;
        }
        k += 1;
    }
    let mut out = [0u64; N];
    let mut i = 0;
    while i < N {
        out[i] = q[i];
        i += 1;
    }
    Some(out)
}

/// Division-free integer square root with remainder for a normalized 128-bit
/// input `A = a1 * 2^64 + a0` with `a1 >= 2^62`.
///
/// Returns `(s, r_lo, r_hi)` such that `A == s^2 + r_lo + (r_hi as u128) * 2^64`
/// and `0 <= r <= 2 * s`.
#[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
pub(crate) const fn sqrtrem2(a1: u64, a0: u64) -> (u64, u64, bool) {
    // 256-entry inverse-square-root table covering x = A / 2^128 in [0.25, 1):
    // - Indices   0..128 cover [0.25, 0.5) in steps of 1/512 (midpoint (257 + 2*i)/1024).
    // - Indices 128..256 cover [0.5,  1.0) in steps of 1/256 (midpoint (257 + 2*(i-128))/512).
    // Each entry stores round(2^12 / sqrt(x_mid)) in [4096, 8192] via integer isqrt.
    const LUT: [u16; 256] = {
        let mut table = [0u16; 256];
        let mut i = 0usize;
        while i < 256 {
            let (num, denom) = if i < 128 {
                (1024u128 << 24, (257u128) + 2u128 * (i as u128))
            } else {
                (512u128 << 24, (257u128) + 2u128 * ((i - 128) as u128))
            };
            // floor(2^12 / sqrt(x_mid) + 0.5) = floor((isqrt(4 * num / denom) + 1) / 2).
            let q = ((4u128 * num) / denom).isqrt();
            table[i] = ((q + 1) >> 1) as u16;
            i += 1;
        }
        table
    };
    debug_assert!(a1 >= (1u64 << 62));
    let idx = if a1 >= (1u64 << 63) {
        (a1 >> 56) as usize
    } else {
        ((a1 >> 55) - 128) as usize
    };
    // y0 ~ 2^12 / sqrt(x) in [4096, 8192], relative error <= 1.25 * 2^-9.
    let y0 = LUT[idx] as u64;
    // Newton step 1 (pure u64): y1 = y0 * (3 - x * y0^2) / 2 at scale 2^16 / sqrt(x).
    let x24 = (a1 >> 40) + 1;
    let y0_sq_x = y0 * y0 * x24;
    let y1 = (y0 * ((3u64 << 48).wrapping_sub(y0_sq_x))) >> 45;
    // Newton step 2 (pure u64 residual): y2 = y1 + y1 * (1 - x * y1^2) / 2 at scale 2^32 / sqrt(x).
    // x34 = a1 >> 30 => x34 * y1^2 ~ 2^66 == 0 (mod 2^64).
    let x34 = a1 >> 30;
    let prod = (y1 * y1).wrapping_mul(x34);
    let y2 = if prod >= (1u64 << 63) {
        let diff = prod.wrapping_neg();
        let corr = (widen_u64(y1) * widen_u64(diff)) >> 51;
        (y1 << 16).wrapping_add(low_u64(corr))
    } else {
        let corr = (widen_u64(y1) * widen_u64(prod)) >> 51;
        (y1 << 16).wrapping_sub(low_u64(corr))
    };
    // Half-width seed s0_hi rounded to nearest sqrt(a1), clamped to u32::MAX, then one Karp–Markstein step.
    let s0_hi_raw = low_u64(((widen_u64(a1 >> 32) * widen_u64(y2)) + (1u128 << 31)) >> 32);
    let s0_hi = if s0_hi_raw >= (1u64 << 32) {
        (1u64 << 32) - 1
    } else {
        s0_hi_raw
    };
    let s0 = s0_hi << 32;
    let s0_sq = s0_hi * s0_hi;
    let mut s = if a1 >= s0_sq {
        let r = (widen_u64(a1 - s0_sq) << 32) | widen_u64(a0 >> 32);
        let delta = low_u64((r * widen_u64(y2)) >> 65);
        s0.wrapping_add(delta)
    } else {
        let neg_r = (widen_u64(s0_sq - a1) << 32).wrapping_sub(widen_u64(a0 >> 32));
        let delta = low_u64((neg_r * widen_u64(y2)) >> 65);
        s0.wrapping_sub(delta)
    };
    // Exact remainder using a single u128 multiply and ±(2s ± 1) adjustments.
    let a = (widen_u64(a1) << 64) | widen_u64(a0);
    let sq = widen_u64(s) * widen_u64(s);
    if sq > a {
        let mut diff = sq - a;
        loop {
            let step = (widen_u64(s) << 1) - 1;
            s -= 1;
            if diff <= step {
                let rem = step - diff;
                return (s, low_u64(rem), high_u64(rem) != 0);
            }
            diff -= step;
        }
    }
    let mut rem = a - sq;
    loop {
        let step = (widen_u64(s) << 1) + 1;
        if rem < step {
            return (s, low_u64(rem), high_u64(rem) != 0);
        }
        rem -= step;
        s += 1;
    }
}

/// Specialized 256-bit Zimmermann `SqrtRem` (`k == 2`) for normalized
/// `(a3, a2, a1, a0)` with `a3 >= 2^62`.
///
/// Returns `((s_lo, s_hi), (r_lo, r_hi, r_top))`. When `top_level == true`,
/// remainder computation is skipped whenever `u >= 2^64` or after an underflow.
const fn sqrtrem4(
    a3: u64,
    a2: u64,
    a1: u64,
    a0: u64,
    top_level: bool,
) -> ([u64; 2], [u64; 2], u64) {
    let (s_hi, r_lo_p, r_hi_p) = sqrtrem2(a3, a2);
    let two_s_lo = s_hi << 1;
    if r_hi_p && r_lo_p == two_s_lo {
        if top_level {
            return ([u64::MAX, s_hi], [0, 0], 0);
        }
        let (u0, c0) = adc(a1, two_s_lo, false);
        let u1 = (s_hi >> 63).wrapping_add(bool_u64(c0));
        // q = 2^64 - 1 => q^2 = (2^64 - 2) * 2^64 + 1.
        let (r0, b0) = sbb(a0, 1, false);
        let (r1, b1) = sbb(u0, u64::MAX - 1, b0);
        let r2 = u1.wrapping_sub(bool_u64(b1));
        return ([u64::MAX, s_hi], [r0, r1], r2);
    }
    let n1 = (r_lo_p >> 1) | if r_hi_p { 1u64 << 63 } else { 0 };
    let n0 = (a1 >> 1) | ((r_lo_p & 1) << 63);
    let inv = reciprocal_2by1(s_hi);
    let (q, u_half) = div_rem_2by1(n1, n0, s_hi, inv);
    let u_lo = (u_half << 1) | (a1 & 1);
    let u_top = u_half >> 63;
    if top_level && u_top != 0 {
        return ([q, s_hi], [0, 0], 0);
    }
    let (q2_lo, q2_hi) = widening_mul(q, q);
    let (r0, b0) = sbb(a0, q2_lo, false);
    let (r1, b1) = sbb(u_lo, q2_hi, b0);
    let (_, underflow) = sbb(u_top, 0, b1);
    if underflow {
        let (sq, bs) = sbb(q, 1, false);
        let sh = s_hi.wrapping_sub(bool_u64(bs));
        if top_level {
            return ([sq, sh], [0, 0], 0);
        }
        // Add 2 * s_new + 1 to signed remainder (r2 = -1, r1, r0).
        let ts0 = (sq << 1) | 1;
        let ts1 = (sh << 1) | (sq >> 63);
        let ts2 = sh >> 63;
        let (nr0, c0) = adc(r0, ts0, false);
        let (nr1, c1) = adc(r1, ts1, c0);
        let nr2 = ts2.wrapping_add(bool_u64(c1)).wrapping_sub(1);
        return ([sq, sh], [nr0, nr1], nr2);
    }
    ([q, s_hi], [r0, r1], u_top.wrapping_sub(bool_u64(b1)))
}

/// Core Zimmermann Karatsuba `SqrtRem` step given already-extracted slices
/// `a_top` (`2 * l` limbs), `a1` (`h` limbs), and `a0` (`h` limbs, or
/// `virtual_zero_lo == true` meaning `[0, a0_src[0..h - 1]]`).
///
/// Writes `s[0..k]` (`k = l + h`) and (unless `top_level == true`) `r[0..k]`
/// and returns `r_top` in `{0, 1}`.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
const fn sqrt_rem_step(
    a_top: &[u64],
    a1: &[u64],
    a0: &[u64],
    virtual_zero_lo: bool,
    k_len: usize,
    root: &mut [u64],
    rem: &mut [u64],
    work: &mut [u64],
    scratch: &mut [u64],
    top_level: bool,
) -> u64 {
    let half = k_len / 2;
    let hi_len = k_len - half;
    // Step 1: Recurse on a_top (2 * hi_len limbs) into root[half..k_len] and rem[half..k_len].
    let r_top_p = sqrt_rem_rec(
        a_top,
        subslice_mut(root, half, k_len),
        subslice_mut(rem, half, k_len),
        work,
        scratch,
    );
    // Step 2: Check saturation r' == 2 * s' (equivalently (r' >> 1) == s').
    let s_hi = subslice(root, half, k_len);
    let r_hi_slice = subslice(rem, half, k_len);
    let mut is_sat = r_top_p == 1;
    if is_sat {
        let mut idx = 0;
        while idx < hi_len {
            let two_s = (s_hi[idx] << 1) | if idx > 0 { s_hi[idx - 1] >> 63 } else { 0 };
            if r_hi_slice[idx] != two_s {
                is_sat = false;
                break;
            }
            idx += 1;
        }
    }
    let u_top: u64 = if is_sat {
        let (q_dst, s_hi_ro) = root.split_at_mut(half);
        let mut idx = 0;
        while idx < half {
            q_dst[idx] = u64::MAX;
            idx += 1;
        }
        if top_level {
            // u = a1 + 2 * s' >= B^hi_len >= B^half > q^2 / B^half, so root is exact.
            return 0;
        }
        // u = a1[0..half] + 2 * s'[0..hi_len] -> rem[half..k_len] + u_top (in {0, 1, 2}).
        let r_dst = subslice_mut(rem, half, k_len);
        let mut shift_bit = 0u64;
        let mut carry = false;
        let mut idx = 0;
        while idx < hi_len {
            let a1_w = if idx < half { a1[idx] } else { 0 };
            let doubled = (s_hi_ro[idx] << 1) | shift_bit;
            shift_bit = s_hi_ro[idx] >> 63;
            let (sum, nc) = adc(a1_w, doubled, carry);
            r_dst[idx] = sum;
            carry = nc;
            idx += 1;
        }
        shift_bit.wrapping_add(bool_u64(carry))
    } else {
        // Form n_half = (r_top_p, rem[half..k_len], a1[0..half]) >> 1 into work[0..k_len].
        let n_half = work.split_at_mut(k_len).0;
        let mut idx = 0;
        while idx < half {
            let next_w = if idx + 1 < half {
                a1[idx + 1]
            } else {
                r_hi_slice[0]
            };
            n_half[idx] = (a1[idx] >> 1) | (next_w << 63);
            idx += 1;
        }
        let mut idx = 0;
        while idx < hi_len {
            let next_w = if idx + 1 < hi_len {
                r_hi_slice[idx + 1]
            } else {
                r_top_p
            };
            n_half[half + idx] = (r_hi_slice[idx] >> 1) | (next_w << 63);
            idx += 1;
        }
        // Divide n_half[0..k_len] by already-normalized s_hi[0..hi_len] (hi_len >= 2).
        let (q_dst, s_hi_ro) = root.split_at_mut(half);
        let r_dst = subslice_mut(rem, half, k_len);
        let mut u_hi = 0u64;
        if hi_len == 2 {
            let d0 = s_hi_ro[0];
            let d1 = s_hi_ro[1];
            let inv = reciprocal_3by2(d1, d0);
            let mut r1 = n_half[k_len - 1];
            let mut r0 = n_half[k_len - 2];
            let mut pos = half;
            while pos > 0 {
                pos -= 1;
                let (qi, nr1, nr0) = div_rem_3by2(r1, r0, n_half[pos], d1, d0, inv);
                q_dst[pos] = qi;
                r1 = nr1;
                r0 = nr0;
            }
            let top_bit = r1 >> 63;
            r_dst[0] = (r0 << 1) | (a1[0] & 1);
            r_dst[1] = (r1 << 1) | (r0 >> 63);
            top_bit
        } else {
            let inv = reciprocal_3by2(s_hi_ro[hi_len - 1], s_hi_ro[hi_len - 2]);
            if hi_len < BZ_THRESHOLD || half < BZ_THRESHOLD {
                div_rem_sbpi1_norm(n_half, &mut u_hi, k_len, s_hi_ro, hi_len, inv, q_dst);
            } else {
                let (prod, sub_scratch) = scratch.split_at_mut(hi_len);
                div_rem_dcpi1_norm(
                    n_half,
                    &mut u_hi,
                    k_len,
                    s_hi_ro,
                    hi_len,
                    inv,
                    q_dst,
                    prod,
                    sub_scratch,
                );
            }
            let mut shift_bit = a1[0] & 1;
            let mut idx = 0;
            while idx < hi_len {
                let limb = n_half[idx];
                r_dst[idx] = (limb << 1) | shift_bit;
                shift_bit = limb >> 63;
                idx += 1;
            }
            shift_bit
        }
    };
    // Step 3: Top-level q^2 skip when u >= B^half (implies u * B^half + a0 > q^2).
    if top_level && (u_top != 0 || (hi_len > half && rem[k_len - 1] != 0)) {
        return 0;
    }
    // Step 4: Copy a0 into rem[0..half], compute q^2 into work[0..2*half], and subtract.
    if virtual_zero_lo {
        rem[0] = 0;
        let mut idx = 1;
        while idx < half {
            rem[idx] = a0[idx - 1];
            idx += 1;
        }
    } else {
        let mut idx = 0;
        while idx < half {
            rem[idx] = a0[idx];
            idx += 1;
        }
    }
    let q_sq = work.split_at_mut(2 * half).0;
    karatsuba_square_into(root.split_at(half).0, q_sq, scratch);
    let mut borrow = false;
    let mut idx = 0;
    while idx < 2 * half {
        let (diff, br) = sbb(rem[idx], q_sq[idx], borrow);
        rem[idx] = diff;
        borrow = br;
        idx += 1;
    }
    if 2 * half < k_len && borrow {
        let (diff, br) = rem[2 * half].overflowing_sub(1);
        rem[2 * half] = diff;
        borrow = br;
    }
    let b_u64 = bool_u64(borrow);
    if b_u64 > u_top {
        // Exactly one adjustment needed (proven: q^2 < B^(2*half) <= B^k_len <= 2*s - 1).
        dec_slice(root.split_at_mut(k_len).0);
        if top_level {
            return 0;
        }
        // Add 2 * s_new + 1 to signed remainder (r_top = -1, rem[0..k_len]).
        let mut shift_bit = 1u64;
        let mut carry = false;
        let mut idx = 0;
        while idx < k_len {
            let doubled = (root[idx] << 1) | shift_bit;
            shift_bit = root[idx] >> 63;
            let (sum, nc) = adc(rem[idx], doubled, carry);
            rem[idx] = sum;
            carry = nc;
            idx += 1;
        }
        return shift_bit.wrapping_add(bool_u64(carry)).wrapping_sub(1);
    }
    u_top - b_u64
}

/// Recursive Zimmermann Karatsuba `SqrtRem` for normalized `num[0..2k]`
/// (`num[2k - 1] >= 2^62`).
const fn sqrt_rem_rec(
    num: &[u64],
    root: &mut [u64],
    rem: &mut [u64],
    work: &mut [u64],
    scratch: &mut [u64],
) -> u64 {
    let k_len = root.len();
    if k_len == 1 {
        let (sv, rl, rh) = sqrtrem2(num[1], num[0]);
        root[0] = sv;
        rem[0] = rl;
        return bool_u64(rh);
    }
    if k_len == 2 {
        let (sv, rv, r_top) = sqrtrem4(num[3], num[2], num[1], num[0], false);
        root[0] = sv[0];
        root[1] = sv[1];
        rem[0] = rv[0];
        rem[1] = rv[1];
        return r_top;
    }
    let half = k_len / 2;
    let a0 = num.split_at(half).0;
    let a1 = subslice(num, half, 2 * half);
    let a_top = num.split_at(2 * half).1;
    sqrt_rem_step(a_top, a1, a0, false, k_len, root, rem, work, scratch, false)
}

/// Integer square root `floor(sqrt(value))` via division-free `sqrtrem2`,
/// specialized 256-bit `sqrtrem4`, and general Zimmermann Karatsuba `SqrtRem`.
#[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
pub(crate) const fn isqrt_limbs<const L: usize>(value: [u64; L]) -> [u64; L] {
    let active = active_limbs(&value);
    if active == 0 {
        return [0u64; L];
    }
    if active == 1 {
        let lz = value[0].leading_zeros() & !1;
        let s_top = lz / 2;
        let (s, _, _) = sqrtrem2(value[0] << lz, 0);
        let mut out = [0u64; L];
        out[0] = s >> (s_top + 32);
        return out;
    }
    if active == 2 {
        let lz = value[1].leading_zeros() & !1;
        let s_top = lz / 2;
        let (a1, a0) = if lz == 0 {
            (value[1], value[0])
        } else {
            ((value[1] << lz) | (value[0] >> (64 - lz)), value[0] << lz)
        };
        let (s, _, _) = sqrtrem2(a1, a0);
        let mut out = [0u64; L];
        out[0] = s >> s_top;
        return out;
    }
    let lz = value[active - 1].leading_zeros() & !1;
    let s_top = lz / 2;
    let shifted = shl_limbs(value, lz);
    let mut s_arr = [0u64; L];
    let mut r_arr = [0u64; L];
    let mut work = [0u64; L];
    let mut scratch = [0u64; L];
    if active % 2 == 1 {
        // Odd active width: virtual zero limb 0 yields total shift 2 * (s_top + 32).
        let k = active.div_ceil(2);
        if k == 2 {
            let (sv, _, _) = sqrtrem4(shifted[2], shifted[1], shifted[0], 0, true);
            s_arr[0] = sv[0];
            s_arr[1] = sv[1];
        } else {
            let h = k / 2;
            let a_top = subslice(&shifted, 2 * h - 1, active);
            let a1 = subslice(&shifted, h - 1, 2 * h - 1);
            let a0 = shifted.split_at(h - 1).0;
            let _ = sqrt_rem_step(
                a_top,
                a1,
                a0,
                true,
                k,
                s_arr.split_at_mut(k).0,
                r_arr.split_at_mut(k).0,
                &mut work,
                &mut scratch,
                true,
            );
        }
        shr_limbs(s_arr, s_top + 32)
    } else {
        let k = active / 2;
        if k == 2 {
            let (sv, _, _) = sqrtrem4(shifted[3], shifted[2], shifted[1], shifted[0], true);
            s_arr[0] = sv[0];
            s_arr[1] = sv[1];
        } else {
            let h = k / 2;
            let a_top = subslice(&shifted, 2 * h, active);
            let a1 = subslice(&shifted, h, 2 * h);
            let a0 = shifted.split_at(h).0;
            let _ = sqrt_rem_step(
                a_top,
                a1,
                a0,
                false,
                k,
                s_arr.split_at_mut(k).0,
                r_arr.split_at_mut(k).0,
                &mut work,
                &mut scratch,
                true,
            );
        }
        shr_limbs(s_arr, s_top)
    }
}

/// Fast `u64` Stein binary GCD.
#[inline]
const fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    if a == 0 {
        return b;
    }
    if b == 0 {
        return a;
    }
    let shift = (a | b).trailing_zeros();
    a >>= a.trailing_zeros();
    loop {
        b >>= b.trailing_zeros();
        if a > b {
            core::mem::swap(&mut a, &mut b);
        }
        b -= a;
        if b == 0 {
            return a << shift;
        }
    }
}

/// Computes `cx * x - cy * y` over `len` limbs, where `cx, cy < 2^63` and the
/// exact result is guaranteed non-negative and fits in `len` limbs.
#[inline]
#[allow(
    clippy::as_conversions,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]
const fn linear_comb_sub<const L: usize>(
    x: &[u64; L],
    cx: u64,
    y: &[u64; L],
    cy: u64,
    len: usize,
) -> [u64; L] {
    let mut out = [0u64; L];
    let mut carry: i128 = 0;
    let pos_coeff = widen_u64(cx);
    let neg_coeff = widen_u64(cy);
    let mut idx = 0;
    while idx < len {
        // Because cx, cy < 2^63, each product <= (2^63 - 1)*(2^64 - 1) < 2^127 - 2^64,
        // and carry stays within [-(2^63 - 1), +(2^63 - 1)] by induction, so `term`
        // never overflows `i128`.
        let px = (pos_coeff * widen_u64(x[idx])) as i128;
        let py = (neg_coeff * widen_u64(y[idx])) as i128;
        let term = px - py + carry;
        out[idx] = low_u64(term as u128);
        carry = term >> 64;
        idx += 1;
    }
    out
}

/// Greatest common divisor via Lehmer's algorithm (63-bit co-factor matrix
/// inner loop) handing off to two-limb binary Stein GCD at `<= 128` bits.
#[allow(clippy::too_many_lines)]
pub(crate) const fn gcd_lehmer_limbs<const L: usize>(mut a: [u64; L], mut b: [u64; L]) -> [u64; L] {
    if L == 2 {
        return gcd_binary_limbs(a, b);
    }
    if matches!(cmp_limbs(&a, &b), Ordering::Less) {
        core::mem::swap(&mut a, &mut b);
    }

    loop {
        let a_len = active_limbs(&a);
        let b_len = active_limbs(&b);
        if b_len == 0 {
            return a;
        }
        if a_len <= 2 {
            let pair = gcd_binary_limbs([a[0], a[1]], [b[0], b[1]]);
            let mut out = [0u64; L];
            out[0] = pair[0];
            out[1] = pair[1];
            return out;
        }

        // Extract top 63 bits of `a` (in [2^62, 2^63)) and aligned bits of `b`.
        let lz = a[a_len - 1].leading_zeros();
        let (mut a_hat, mut b_hat) = if lz == 0 {
            (a[a_len - 1] >> 1, b[a_len - 1] >> 1)
        } else if lz == 1 {
            (a[a_len - 1], b[a_len - 1])
        } else {
            let lsh = lz - 1;
            let rsh = 64 - lsh;
            (
                (a[a_len - 1] << lsh) | (a[a_len - 2] >> rsh),
                (b[a_len - 1] << lsh) | (b[a_len - 2] >> rsh),
            )
        };

        let mut u0: u64 = 1;
        let mut u1: u64 = 0;
        let mut v0: u64 = 0;
        let mut v1: u64 = 1;
        let mut even = true;

        loop {
            let quot = if even {
                if b_hat <= v0 || a_hat < u1 {
                    break;
                }
                let q1 = (a_hat - u1) / (b_hat + v1);
                let q2 = (a_hat + u0) / (b_hat - v0);
                if q1 != q2 || q1 == 0 {
                    break;
                }
                q1
            } else {
                if b_hat <= v1 || a_hat < u0 {
                    break;
                }
                let q1 = (a_hat - u0) / (b_hat + v0);
                let q2 = (a_hat + u1) / (b_hat - v1);
                if q1 != q2 || q1 == 0 {
                    break;
                }
                q1
            };
            let rem = a_hat - quot * b_hat;
            a_hat = b_hat;
            b_hat = rem;
            let next_v0 = u0 + quot * v0;
            let next_v1 = u1 + quot * v1;
            u0 = v0;
            u1 = v1;
            v0 = next_v0;
            v1 = next_v1;
            even = !even;
        }

        if u1 == 0 {
            let Some((_, rem)) = div_rem_limbs(a, b) else {
                unreachable!();
            };
            a = b;
            b = rem;
        } else if even {
            let next_a = linear_comb_sub(&a, u0, &b, u1, a_len);
            let next_b = linear_comb_sub(&b, v1, &a, v0, a_len);
            a = next_a;
            b = next_b;
        } else {
            let next_a = linear_comb_sub(&b, u1, &a, u0, a_len);
            let next_b = linear_comb_sub(&a, v0, &b, v1, a_len);
            a = next_a;
            b = next_b;
        }
    }
}

/// Binary GCD (Stein's algorithm) over `L`-limb unsigned integers.
pub(crate) const fn gcd_binary_limbs<const L: usize>(mut a: [u64; L], mut b: [u64; L]) -> [u64; L] {
    let a_len = active_limbs(&a);
    if a_len == 0 {
        return b;
    }
    let b_len = active_limbs(&b);
    if b_len == 0 {
        return a;
    }
    if a_len == 1 && b_len == 1 {
        let mut out = [0u64; L];
        out[0] = gcd_u64(a[0], b[0]);
        return out;
    }

    let tz_a = trailing_zeros_limbs(&a);
    let tz_b = trailing_zeros_limbs(&b);
    let shift = if tz_a < tz_b { tz_a } else { tz_b };
    a = shr_limbs(a, tz_a);
    b = shr_limbs(b, tz_b);

    loop {
        if active_limbs(&a) <= 1 && active_limbs(&b) <= 1 {
            let mut out = [0u64; L];
            out[0] = gcd_u64(a[0], b[0]);
            return shl_limbs(out, shift);
        }
        if matches!(cmp_limbs(&a, &b), Ordering::Greater) {
            core::mem::swap(&mut a, &mut b);
        }
        let (diff, _) = sub_with_borrow(b, a, false);
        b = diff;
        if active_limbs(&b) == 0 {
            return shl_limbs(a, shift);
        }
        b = shr_limbs(b, trailing_zeros_limbs(&b));
    }
}

/// Euclidean division-based GCD over `L`-limb unsigned integers.
///
/// Exposed under `internals` for comparative benchmarking against binary GCD.
#[cfg(feature = "internals")]
pub(crate) const fn gcd_euclid_limbs<const L: usize>(mut a: [u64; L], mut b: [u64; L]) -> [u64; L] {
    while active_limbs(&b) != 0 {
        if active_limbs(&a) <= 1 && active_limbs(&b) <= 1 {
            let mut out = [0u64; L];
            out[0] = gcd_u64(a[0], b[0]);
            return out;
        }
        let Some((_, r)) = div_rem_limbs(a, b) else {
            unreachable!();
        };
        a = b;
        b = r;
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqrtrem2_and_sqrtrem4_exhaustive_edges() {
        let check2 = |a1: u64, a0: u64| {
            let (s, rl, rh) = sqrtrem2(a1, a0);
            let a = (widen_u64(a1) << 64) | widen_u64(a0);
            let r = widen_u64(rl) | (if rh { 1u128 << 64 } else { 0 });
            let sq = widen_u64(s) * widen_u64(s);
            assert_eq!(sq + r, a, "a=({a1:#x},{a0:#x})");
            assert!(r <= (widen_u64(s) << 1), "r > 2*s for a=({a1:#x},{a0:#x})");
            assert_eq!(s, low_u64(a.isqrt()));
        };
        for (a1, a0) in [
            (1u64 << 62, 0),
            (1u64 << 62, 1),
            (1u64 << 62, u64::MAX),
            ((1u64 << 63) - 1, u64::MAX),
            (1u64 << 63, 0),
            (u64::MAX, 0),
            (u64::MAX, u64::MAX - 1),
            (u64::MAX, u64::MAX),
        ] {
            check2(a1, a0);
        }
        // Sweep all 256 LUT buckets (start, mid, end).
        for i in 0u64..256 {
            let (base, span) = if i < 128 {
                ((128 + i) << 55, 1u64 << 55)
            } else {
                (i << 56, 1u64 << 56)
            };
            check2(base, 0);
            check2(base + (span / 2), u64::MAX / 2);
            check2(base + (span - 1), u64::MAX);
        }
        // Test exact s^2 - 1, s^2, s^2 + 2s across normalized range.
        for s in [
            1u64 << 63,
            (1u64 << 63) + 1,
            0xb504_f333_f9de_6484,
            0xc000_0000_0000_0000,
            u64::MAX - 1,
            u64::MAX,
        ] {
            let sq = widen_u64(s) * widen_u64(s);
            if s > (1u64 << 63) {
                let m = sq - 1;
                check2(high_u64(m), low_u64(m));
            }
            check2(high_u64(sq), low_u64(sq));
            let p = sq + (widen_u64(s) << 1);
            check2(high_u64(p), low_u64(p));
        }
        let mut state = 0xdead_beef_cafe_babeu64;
        let mut next = || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            state
        };
        for _ in 0..4096 {
            let a1 = next() | (1u64 << 62);
            check2(a1, next());
        }
        // Specialized sqrtrem4 edges: saturation (r' == 2*s'), u_top != 0, and s^2 - 1 underflow.
        let (sv, rv, rt) = sqrtrem4(u64::MAX, u64::MAX, u64::MAX, u64::MAX, false);
        assert_eq!(sv, [u64::MAX, u64::MAX]);
        assert_eq!(rv, [u64::MAX - 1, u64::MAX]);
        assert_eq!(rt, 1);
        let (sv_top, _, _) = sqrtrem4(u64::MAX, u64::MAX, u64::MAX, u64::MAX, true);
        assert_eq!(sv_top, [u64::MAX, u64::MAX]);
        // Force underflow in sqrtrem4: s = (1<<63, MAX) -> s^2 - 1 has q = MAX, u = 0, a0 = MAX - 1.
        let a_uf = [
            0u64,
            u64::MAX - 1,
            u64::MAX,
            (1u64 << 62) + (1u64 << 63) - 1,
        ];
        // Compute (s_hi, q)^2 - 1 directly for s_hi = 1<<63, q = MAX.
        let s_cand = [u64::MAX, 1u64 << 63];
        let mut sq4 = [0u64; 4];
        crate::limb::schoolbook_mul_into(&s_cand, &s_cand, &mut sq4);
        let _ = sub_slices(&mut sq4, &[1, 0, 0, 0]);
        let (sv_uf, rv_uf, rtop_uf) = sqrtrem4(sq4[3], sq4[2], sq4[1], sq4[0], false);
        assert_eq!(sv_uf, [u64::MAX - 1, 1u64 << 63]);
        assert_eq!((rv_uf, rtop_uf), ([u64::MAX - 3, 1], 1));
        let (sv_uf_t, _, _) = sqrtrem4(sq4[3], sq4[2], sq4[1], sq4[0], true);
        assert_eq!(sv_uf_t, [u64::MAX - 1, 1u64 << 63]);
        let _ = a_uf;
        // Also cover active == 1 and active == 2 paths in isqrt_limbs.
        assert_eq!(isqrt_limbs([0u64, 0, 0, 0]), [0, 0, 0, 0]);
        assert_eq!(isqrt_limbs([1u64, 0, 0, 0]), [1, 0, 0, 0]);
        assert_eq!(
            isqrt_limbs([u64::MAX, 0, 0, 0]),
            [u64::from(u32::MAX), 0, 0, 0]
        );
        assert_eq!(isqrt_limbs([0u64, 1, 0, 0]), [0x1_0000_0000, 0, 0, 0]);
        assert_eq!(isqrt_limbs([u64::MAX, 1, 0, 0]), [6_074_000_999, 0, 0, 0]);
    }

    #[test]
    fn bz_3n_by_2n_and_odd_2n_by_n_adversarial() {
        // 1. BZ 3n/2n exact 2-step add-back: m = 16, b1 = B^15 * 2^63, b2 = MAX, a1 = b1 - 1, a2 = 0, a3 = 0.
        let mut b = [0u64; 32];
        for w in &mut b[..16] {
            *w = u64::MAX;
        }
        b[31] = 1u64 << 63;
        let mut a = [0u64; 48];
        a[47] = (1u64 << 63) - 1;
        let mut q = [0u64; 16];
        let mut scratch = [0u64; 64];
        let b_inv = reciprocal_3by2(b[31], b[30]);
        let a_orig = a;
        div_3n_by_2n(&mut a, &b, &mut q, b_inv, &mut scratch);
        let mut prod = [0u64; 48];
        schoolbook_mul_into(&q, &b, &mut prod);
        let mut rem_ext = [0u64; 48];
        rem_ext[..32].copy_from_slice(&a[..32]);
        assert!(!add_slices(&mut prod, &rem_ext));
        assert_eq!(prod, a_orig);
        assert_eq!(cmp_slices(&a[..32], &b), Ordering::Less);

        // 2. BZ 3n/2n a1 == b1 clamp.
        let mut a_clamp = [0u64; 48];
        a_clamp[47] = 1u64 << 63;
        let a_clamp_orig = a_clamp;
        div_3n_by_2n(&mut a_clamp, &b, &mut q, b_inv, &mut scratch);
        let mut prod_c = [0u64; 48];
        schoolbook_mul_into(&q, &b, &mut prod_c);
        let mut rem_c = [0u64; 48];
        rem_c[..32].copy_from_slice(&a_clamp[..32]);
        assert!(!add_slices(&mut prod_c, &rem_c));
        assert_eq!(prod_c, a_clamp_orig);
        assert_eq!(cmp_slices(&a_clamp[..32], &b), Ordering::Less);

        // 3. BZ div_2n_by_n odd n = 17 clamp branch (a[17..33] == b[1..17]).
        let mut b17 = [0u64; 17];
        b17[0] = u64::MAX;
        b17[16] = 1u64 << 63;
        let mut a34 = [0u64; 34];
        a34[33] = (1u64 << 63) - 1;
        a34[32] = u64::MAX;
        a34[17] = 0;
        let b17_inv = reciprocal_3by2(b17[16], b17[15]);
        let mut q17 = [0u64; 17];
        let a34_orig = a34;
        div_2n_by_n(&mut a34, &b17, &mut q17, b17_inv, &mut scratch);
        let mut p34 = [0u64; 34];
        schoolbook_mul_into(&q17, &b17, &mut p34);
        let mut r34 = [0u64; 34];
        r34[..17].copy_from_slice(&a34[..17]);
        assert!(!add_slices(&mut p34, &r34));
        assert_eq!(p34, a34_orig);
        assert_eq!(cmp_slices(&a34[..17], &b17), Ordering::Less);
        // Also trigger odd n = 17 with q_top = 0 and a[17..33] == b[1..17].
        let mut a34_b = [0u64; 34];
        a34_b[32] = 1u64 << 63;
        let a34_b_orig = a34_b;
        div_2n_by_n(&mut a34_b, &b17, &mut q17, b17_inv, &mut scratch);
        let mut p34_b = [0u64; 34];
        schoolbook_mul_into(&q17, &b17, &mut p34_b);
        let mut r34_b = [0u64; 34];
        r34_b[..17].copy_from_slice(&a34_b[..17]);
        assert!(!add_slices(&mut p34_b, &r34_b));
        assert_eq!(p34_b, a34_b_orig);
        assert_eq!(cmp_slices(&a34_b[..17], &b17), Ordering::Less);
    }

    #[test]
    fn dcpi1_and_sbpi1_edge_paths() {
        let mut scratch = [0u64; 64];
        // 4. div_rem_dcpi1_norm with q_len == 17 < d_len == 34 (s == m == 17 -> karatsuba path) and clamp.
        let mut d34 = [0u64; 34];
        d34[33] = 1u64 << 63;
        d34[16] = u64::MAX;
        let mut u50 = [0u64; 50];
        u50[49] = 1u64 << 63;
        let u50_orig = u50;
        let mut q17_d = [0u64; 17];
        let mut prod_d = [0u64; 34];
        let mut u_hi = 0u64;
        let d34_inv = reciprocal_3by2(d34[33], d34[32]);
        div_rem_dcpi1_norm(
            &mut u50,
            &mut u_hi,
            50,
            &d34,
            34,
            d34_inv,
            &mut q17_d,
            &mut prod_d,
            &mut scratch,
        );
        let mut p51 = [0u64; 51];
        schoolbook_mul_into(&q17_d, &d34, &mut p51);
        let mut r51 = [0u64; 51];
        r51[..34].copy_from_slice(&u50[..34]);
        assert!(!add_slices(&mut p51, &r51));
        assert_eq!(&p51[..50], &u50_orig);
        assert_eq!(p51[50], 0);
        assert_eq!(cmp_slices(&u50[..34], &d34), Ordering::Less);

        // 5. Force rare D6 add-back in sbpi1_step AND (u2, u1) == (v1, v0) clamp.
        let mut d3 = [u64::MAX, 0, 1u64 << 63];
        let mut u4 = [0, 0, 0, (1u64 << 63) - 1];
        let inv3 = reciprocal_3by2(d3[2], d3[1]);
        let mut u_hi = 0u64;
        let q_ab = sbpi1_step(&mut u4, &mut u_hi, 0, &d3, 3, inv3);
        assert_eq!(q_ab, u64::MAX - 2);
        // Clamp: (u2, u1) == (v1, v0) = (1<<63, 0).
        let mut u4_cl = [0, 0, 0, 1u64 << 63];
        let q_cl = sbpi1_step(&mut u4_cl, &mut u_hi, 0, &d3, 3, inv3);
        assert_eq!(q_cl, u64::MAX);
        d3[0] = 1;
        let _ = d3;

        // 6. div_rem_dcpi1_norm with n_len > 2 * d_len and exact BZ multiple.
        let mut n64 = [u64::MAX; 64];
        let mut d32 = [0u64; 64];
        d32[0] = 3;
        d32[31] = 1u64 << 62;
        let (q32, r32) = div_rem_limbs(n64, d32).unwrap();
        assert_eq!(cmp_slices(&r32, &d32), Ordering::Less);
        let (lo32, hi32) = crate::limb::widening_mul_limbs(q32, d32);
        assert_eq!(hi32, [0u64; 64]);
        let mut recon32 = lo32;
        assert!(!add_slices(&mut recon32, &r32));
        assert_eq!(recon32, n64);
        #[cfg(feature = "internals")]
        assert_eq!(div_rem_sbpi1_limbs(n64, d32).unwrap(), (q32, r32));
        let mut d16 = [0u64; 64];
        d16[0] = 3;
        d16[15] = 1u64 << 62;
        let (q64, r64) = div_rem_limbs(n64, d16).unwrap();
        assert_eq!(cmp_slices(&r64, &d16), Ordering::Less);
        #[cfg(feature = "internals")]
        assert_eq!(div_rem_sbpi1_limbs(n64, d16).unwrap(), (q64, r64));
        let (lo64, hi64) = crate::limb::widening_mul_limbs(q64, d16);
        assert_eq!(hi64, [0u64; 64]);
        let mut recon = lo64;
        assert!(!add_slices(&mut recon, &r64));
        assert_eq!(recon, n64);
        n64[63] = 1u64 << 63;
        let mut d40 = [0u64; 64];
        d40[0] = 1;
        d40[39] = 1u64 << 60;
        let (q40, r40) = div_rem_limbs(n64, d40).unwrap();
        assert_eq!(cmp_slices(&r40, &d40), Ordering::Less);
        #[cfg(feature = "internals")]
        assert_eq!(div_rem_sbpi1_limbs(n64, d40).unwrap(), (q40, r40));
        let (lo40, hi40) = crate::limb::widening_mul_limbs(q40, d40);
        assert_eq!(hi40, [0u64; 64]);
        let mut recon40 = lo40;
        assert!(!add_slices(&mut recon40, &r40));
        assert_eq!(recon40, n64);
    }

    #[test]
    fn dcpi1_covers_odd_and_top_rem_above_threshold32() {
        let mut scratch = [0u64; 128];
        // Odd div_2n_by_n (len = 33 >= BZ_THRESHOLD = 32): normal path.
        let mut d33 = [0u64; 33];
        d33[32] = 1u64 << 63;
        d33[0] = 3;
        let inv33 = reciprocal_3by2(d33[32], d33[31]);
        let mut u66 = [0u64; 66];
        u66[64] = 1u64 << 62;
        u66[32] = u64::MAX;
        u66[0] = 7;
        let u66_orig = u66;
        let mut q33 = [0u64; 33];
        div_2n_by_n(&mut u66, &d33, &mut q33, inv33, &mut scratch);
        let mut p66 = [0u64; 66];
        schoolbook_mul_into(&q33, &d33, &mut p66);
        let mut r66 = [0u64; 66];
        r66[..33].copy_from_slice(&u66[..33]);
        assert!(!add_slices(&mut p66, &r66));
        assert_eq!(p66, u66_orig);
        assert_eq!(cmp_slices(&u66[..33], &d33), Ordering::Less);

        // Odd div_2n_by_n (len = 33): clamp branch (num[33..65] >= b_hi).
        let mut u66_cl = [u64::MAX; 66];
        u66_cl[65] = (1u64 << 63) - 1;
        let u66_cl_orig = u66_cl;
        let mut q33_cl = [0u64; 33];
        div_2n_by_n(&mut u66_cl, &d33, &mut q33_cl, inv33, &mut scratch);
        let mut p66_cl = [0u64; 66];
        schoolbook_mul_into(&q33_cl, &d33, &mut p66_cl);
        let mut r66_cl = [0u64; 66];
        r66_cl[..33].copy_from_slice(&u66_cl[..33]);
        assert!(!add_slices(&mut p66_cl, &r66_cl));
        assert_eq!(p66_cl, u66_cl_orig);
        assert_eq!(cmp_slices(&u66_cl[..33], &d33), Ordering::Less);

        // div_rem_dcpi1_norm with top_rem = 32 >= BZ_THRESHOLD (d_len = 64, n_len = 95 -> raw_q = 32).
        let mut d64 = [0u64; 64];
        d64[63] = 1u64 << 63;
        d64[31] = u64::MAX;
        d64[0] = 5;
        let inv64 = reciprocal_3by2(d64[63], d64[62]);
        let mut u96 = [0u64; 96];
        u96[94] = 1u64 << 62;
        u96[60] = u64::MAX;
        let u96_orig = u96;
        let mut q32 = [0u64; 32];
        let mut prod64 = [0u64; 64];
        let mut u_hi = 0u64;
        div_rem_dcpi1_norm(
            &mut u96,
            &mut u_hi,
            95,
            &d64,
            64,
            inv64,
            &mut q32,
            &mut prod64,
            &mut scratch,
        );
        assert_eq!(u_hi, 0);
        let mut p96 = [0u64; 96];
        schoolbook_mul_into(&q32, &d64, &mut p96);
        let mut r96 = [0u64; 96];
        r96[..64].copy_from_slice(&u96[..64]);
        assert!(!add_slices(&mut p96, &r96));
        assert_eq!(p96, u96_orig);
        assert_eq!(cmp_slices(&u96[..64], &d64), Ordering::Less);
    }

    #[test]
    fn hensel_narrow_and_isqrt_wide_edges() {
        assert!(div_exact_hensel_narrow::<4, 2>([3, 0, 0, 0], [5, 7, 0, 0]).is_none());
        assert!(div_exact_hensel_narrow::<4, 2>([1, 2, 3, 4], [1, 1, 1, 1]).is_none());
        assert!(div_exact_hensel_narrow::<4, 2>([u64::MAX, 0, 0, 1], [3, 0, 1, 0]).is_none());
        let (d, q, mut n) = ([5u64, 3, 0, 0], [7u64, 11], [0u64; 4]);
        crate::limb::schoolbook_mul_into(&d[..2], &q, &mut n);
        assert_eq!(div_exact_hensel_narrow::<4, 2>(n, d), Some(q));
        let mut val16 = [0u64; 16];
        val16[15] = 0x4000_0000_0000_0000;
        val16[14] = u64::MAX;
        val16[0] = 1;
        let (root16, mut sq) = (isqrt_limbs(val16), [0u64; 32]);
        crate::limb::schoolbook_mul_into(&root16, &root16, &mut sq);
        assert_eq!(sq[16..], [0u64; 16]);
        let mut val16_b = [u64::MAX; 16];
        val16_b[15] = 1;
        let (root16_b, mut sq_b) = (isqrt_limbs(val16_b), [0u64; 32]);
        crate::limb::schoolbook_mul_into(&root16_b, &root16_b, &mut sq_b);
        assert_eq!(sq_b[16..], [0u64; 16]);
        assert_eq!(isqrt_limbs([0u64; 16]), [0u64; 16]);
        assert_eq!(shr_limbs_active([1, 2, 3, 4], 2, 128), [0, 0, 0, 0]);
        assert_eq!(shr_limbs_active([1, 2, 3, 4], 2, 64), [2, 0, 0, 0]);
    }
}
