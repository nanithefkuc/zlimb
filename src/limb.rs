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

/// Divides a little-endian `L`-limb array by a non-zero `u64`, returning
/// `Some((quotient, remainder))` or `None` when `divisor == 0`.
#[must_use]
pub const fn div_rem_word<const L: usize>(a: [u64; L], divisor: u64) -> Option<([u64; L], u64)> {
    if divisor == 0 {
        return None;
    }
    let d = widen_u64(divisor);
    let mut q = [0u64; L];
    let mut rem: u128 = 0;
    let mut i = L;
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
