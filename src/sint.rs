//! Two's-complement signed fixed-width multi-limb integer `Sint<L>`.

use core::cmp::Ordering;
use core::fmt::{self, Debug, Display, Formatter};

use crate::Uint;
use crate::div::div_exact_hensel_narrow;
use crate::fmt::fmt_uint_dec;
use crate::limb::{adc, add_with_carry, high_u64, low_u64, sub_with_borrow, widen_u64};

/// Bit-casts a `u64` to `i64` in `const` context.
#[inline]
#[allow(clippy::as_conversions, clippy::cast_possible_wrap)]
const fn u64_to_i64_bits(x: u64) -> i64 {
    x as i64
}

/// Bit-casts an `i64` to `u64` in `const` context.
#[inline]
#[allow(clippy::as_conversions, clippy::cast_sign_loss)]
const fn i64_to_u64_bits(x: i64) -> u64 {
    x as u64
}

/// Bit-casts an `i128` to `u128` in `const` context.
#[inline]
#[allow(clippy::as_conversions, clippy::cast_sign_loss)]
const fn i128_to_u128_bits(x: i128) -> u128 {
    x as u128
}

/// Bit-casts a `u128` to `i128` in `const` context.
#[inline]
#[allow(clippy::as_conversions, clippy::cast_possible_wrap)]
const fn u128_to_i128_bits(x: u128) -> i128 {
    x as i128
}

/// Two's-complement negation of a little-endian `L`-limb array (`(!a) + 1`)
/// in a single fused `adc` pass.
#[inline]
const fn twos_complement_neg<const L: usize>(a: [u64; L]) -> [u64; L] {
    let mut out = [0u64; L];
    let mut carry = true;
    let mut i = 0;
    while i < L {
        let (sum, c) = adc(!a[i], 0, carry);
        out[i] = sum;
        carry = c;
        i += 1;
    }
    out
}

/// Fixed-width two's-complement signed integer stored as `L` little-endian
/// `u64` limbs.
///
/// Valid for every `L >= 2` (up to `u32::MAX / 64` limbs so [`Self::BITS`] fits
/// in `u32`). Invalid limb counts fail to compile via a `const` assertion.
///
/// `Sint<L>` intentionally does not implement `core::ops` arithmetic or bitwise
/// operators, nor wrapping arithmetic. Every fallible operation returns
/// `Option`, with `None` on overflow, negation/abs of [`Self::MIN`], division
/// by zero, `MIN / -1`, or inexact division.
///
/// Arithmetic is variable-time and unsuitable for secret or cryptographic data.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Sint<const L: usize>(pub(crate) [u64; L]);

impl<const L: usize> Sint<L> {
    /// Compile-time invariant ensuring `L >= 2` and `L * 64 <= u32::MAX`.
    #[allow(clippy::as_conversions)]
    const VALID_LIMBS: () = {
        assert!(L >= 2, "Sint<L> requires L >= 2 limbs");
        assert!(
            L <= (u32::MAX as usize) / 64,
            "Sint<L> limb count exceeds u32 bit-length addressability"
        );
    };

    /// Number of `u64` limbs.
    pub const LIMBS: usize = {
        let () = Self::VALID_LIMBS;
        L
    };

    /// Bit width (`64 * L`).
    #[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
    pub const BITS: u32 = {
        let () = Self::VALID_LIMBS;
        (L * 64) as u32
    };

    /// Byte width (`8 * L`).
    pub const BYTES: usize = {
        let () = Self::VALID_LIMBS;
        L * 8
    };

    /// Additive identity (`0`).
    pub const ZERO: Self = {
        let () = Self::VALID_LIMBS;
        Self([0u64; L])
    };

    /// Multiplicative identity (`1`).
    pub const ONE: Self = {
        let () = Self::VALID_LIMBS;
        let mut limbs = [0u64; L];
        limbs[0] = 1;
        Self(limbs)
    };

    /// `-1`.
    pub const NEG_ONE: Self = {
        let () = Self::VALID_LIMBS;
        Self([u64::MAX; L])
    };

    /// Minimum representable value (`-2^(64*L - 1)`).
    pub const MIN: Self = {
        let () = Self::VALID_LIMBS;
        let mut limbs = [0u64; L];
        limbs[L - 1] = 1u64 << 63;
        Self(limbs)
    };

    /// Maximum representable value (`2^(64*L - 1) - 1`).
    pub const MAX: Self = {
        let () = Self::VALID_LIMBS;
        let mut limbs = [u64::MAX; L];
        limbs[L - 1] = u64::MAX >> 1;
        Self(limbs)
    };

    /// Constructs a `Sint<L>` from raw little-endian two's-complement limbs.
    #[inline]
    #[must_use]
    pub const fn from_twos_complement_limbs(limbs: [u64; L]) -> Self {
        let () = Self::VALID_LIMBS;
        Self(limbs)
    }

    /// Returns the raw little-endian two's-complement limbs.
    #[inline]
    #[must_use]
    pub const fn to_twos_complement_limbs(self) -> [u64; L] {
        self.0
    }

    /// Borrows the raw little-endian two's-complement limbs.
    #[inline]
    #[must_use]
    pub const fn as_twos_complement_limbs(&self) -> &[u64; L] {
        &self.0
    }

    /// Constructs a `Sint<L>` from an `i8`.
    #[inline]
    #[must_use]
    #[allow(clippy::as_conversions)]
    pub const fn from_i8(v: i8) -> Self {
        Self::from_i64(v as i64)
    }

    /// Constructs a `Sint<L>` from an `i16`.
    #[inline]
    #[must_use]
    #[allow(clippy::as_conversions)]
    pub const fn from_i16(v: i16) -> Self {
        Self::from_i64(v as i64)
    }

    /// Constructs a `Sint<L>` from an `i32`.
    #[inline]
    #[must_use]
    #[allow(clippy::as_conversions)]
    pub const fn from_i32(v: i32) -> Self {
        Self::from_i64(v as i64)
    }

    /// Constructs a `Sint<L>` from an `i64` (sign-extended).
    #[inline]
    #[must_use]
    pub const fn from_i64(v: i64) -> Self {
        let () = Self::VALID_LIMBS;
        let fill = if v < 0 { u64::MAX } else { 0 };
        let mut limbs = [fill; L];
        limbs[0] = i64_to_u64_bits(v);
        Self(limbs)
    }

    /// Constructs a `Sint<L>` from an `i128` (lossless, sign-extended for all
    /// `L >= 2`).
    #[inline]
    #[must_use]
    pub const fn from_i128(v: i128) -> Self {
        let () = Self::VALID_LIMBS;
        let fill = if v < 0 { u64::MAX } else { 0 };
        let mut limbs = [fill; L];
        let bits = i128_to_u128_bits(v);
        limbs[0] = low_u64(bits);
        limbs[1] = high_u64(bits);
        Self(limbs)
    }

    /// Constructs a `Sint<L>` from a `u8`.
    #[inline]
    #[must_use]
    #[allow(clippy::as_conversions)]
    pub const fn from_u8(v: u8) -> Self {
        Self::from_u64(v as u64)
    }

    /// Constructs a `Sint<L>` from a `u16`.
    #[inline]
    #[must_use]
    #[allow(clippy::as_conversions)]
    pub const fn from_u16(v: u16) -> Self {
        Self::from_u64(v as u64)
    }

    /// Constructs a `Sint<L>` from a `u32`.
    #[inline]
    #[must_use]
    #[allow(clippy::as_conversions)]
    pub const fn from_u32(v: u32) -> Self {
        Self::from_u64(v as u64)
    }

    /// Constructs a `Sint<L>` from a `u64` (lossless for all `L >= 2`).
    #[inline]
    #[must_use]
    pub const fn from_u64(v: u64) -> Self {
        let () = Self::VALID_LIMBS;
        let mut limbs = [0u64; L];
        limbs[0] = v;
        Self(limbs)
    }

    /// Converts from a `u128` if it fits in `Self` (always `Some` for `L >= 3`;
    /// succeeds at `L == 2` iff `v <= i128::MAX as u128`).
    #[inline]
    #[must_use]
    pub const fn try_from_u128(v: u128) -> Option<Self> {
        Uint::<L>::from_u128(v).try_into_signed()
    }

    /// Converts to `i64` if `self` fits in `[i64::MIN, i64::MAX]`.
    #[inline]
    #[must_use]
    pub const fn try_to_i64(self) -> Option<i64> {
        let sign_limb = if (self.0[0] >> 63) != 0 { u64::MAX } else { 0 };
        let mut i = 1;
        while i < L {
            if self.0[i] != sign_limb {
                return None;
            }
            i += 1;
        }
        Some(u64_to_i64_bits(self.0[0]))
    }

    /// Converts to `i128` if `self` fits in `[i128::MIN, i128::MAX]`.
    #[inline]
    #[must_use]
    pub const fn try_to_i128(self) -> Option<i128> {
        let sign_limb = if (self.0[1] >> 63) != 0 { u64::MAX } else { 0 };
        let mut i = 2;
        while i < L {
            if self.0[i] != sign_limb {
                return None;
            }
            i += 1;
        }
        let bits = widen_u64(self.0[0]) | (widen_u64(self.0[1]) << 64);
        Some(u128_to_i128_bits(bits))
    }

    /// Converts to `u64` if `0 <= self <= u64::MAX`.
    #[inline]
    #[must_use]
    pub const fn try_to_u64(self) -> Option<u64> {
        if self.is_negative() {
            return None;
        }
        self.cast_unsigned().try_to_u64()
    }

    /// Converts to `u128` if `0 <= self <= u128::MAX`.
    #[inline]
    #[must_use]
    pub const fn try_to_u128(self) -> Option<u128> {
        if self.is_negative() {
            return None;
        }
        self.cast_unsigned().try_to_u128()
    }

    /// Decodes a `Sint<L>` from an exact-width little-endian two's-complement
    /// byte slice of length [`Self::BYTES`].
    ///
    /// # Panics
    ///
    /// Panics if `bytes.len() != Self::BYTES`.
    #[must_use]
    pub const fn from_le_bytes(bytes: &[u8]) -> Self {
        assert!(
            bytes.len() == Self::BYTES,
            "Sint::from_le_bytes: byte slice length must equal Self::BYTES"
        );
        Self(Uint::<L>::from_le_bytes(bytes).0)
    }

    /// Encodes `self` into an exact-width little-endian two's-complement byte
    /// slice of length [`Self::BYTES`].
    ///
    /// # Panics
    ///
    /// Panics if `dst.len() != Self::BYTES`.
    pub const fn to_le_bytes_into(self, dst: &mut [u8]) {
        assert!(
            dst.len() == Self::BYTES,
            "Sint::to_le_bytes_into: destination slice length must equal Self::BYTES"
        );
        self.cast_unsigned().to_le_bytes_into(dst);
    }

    /// Decodes a non-empty little-endian two's-complement byte slice if the
    /// represented value fits in `Self`.
    ///
    /// Returns `None` if `bytes` is empty or the signed value overflows `Self`.
    #[must_use]
    #[allow(clippy::as_conversions)]
    pub const fn from_le_slice(bytes: &[u8]) -> Option<Self> {
        let () = Self::VALID_LIMBS;
        if bytes.is_empty() {
            return None;
        }
        let is_neg = (bytes[bytes.len() - 1] & 0x80) != 0;
        let sign_byte = if is_neg { 0xFFu8 } else { 0x00u8 };
        if bytes.len() > Self::BYTES {
            if ((bytes[Self::BYTES - 1] & 0x80) != 0) != is_neg {
                return None;
            }
            let mut k = Self::BYTES;
            while k < bytes.len() {
                if bytes[k] != sign_byte {
                    return None;
                }
                k += 1;
            }
            return Some(Self(
                Uint::<L>::from_le_bytes(bytes.split_at(Self::BYTES).0).0,
            ));
        }
        let fill_limb = if is_neg { u64::MAX } else { 0u64 };
        let mut limbs = [fill_limb; L];
        let mut i = 0;
        while i < bytes.len() {
            let limb_idx = i / 8;
            let shift = (i % 8) * 8;
            limbs[limb_idx] &= !(0xFFu64 << shift);
            limbs[limb_idx] |= (bytes[i] as u64) << shift;
            i += 1;
        }
        Some(Self(limbs))
    }

    /// Sign-extends `self` to a wider (or equal) `Sint<W>`.
    ///
    /// Compile-time `const` assertion requires `W >= L`.
    #[must_use]
    pub const fn widen<const W: usize>(self) -> Sint<W> {
        const {
            assert!(W >= L, "Sint::widen requires W >= L");
        }
        let fill = if self.is_negative() { u64::MAX } else { 0 };
        let mut out = [fill; W];
        let mut i = 0;
        while i < L {
            out[i] = self.0[i];
            i += 1;
        }
        Sint::from_twos_complement_limbs(out)
    }

    /// Narrows `self` to a narrower (or equal) `Sint<N>` if the value fits in
    /// `Sint<N>`.
    ///
    /// Compile-time `const` assertion requires `N <= L` and `N >= 2`.
    #[must_use]
    pub const fn try_narrow<const N: usize>(self) -> Option<Sint<N>> {
        const {
            assert!(N <= L, "Sint::try_narrow requires N <= L");
        }
        let sign_limb = if (self.0[N - 1] >> 63) != 0 {
            u64::MAX
        } else {
            0
        };
        let mut k = N;
        while k < L {
            if self.0[k] != sign_limb {
                return None;
            }
            k += 1;
        }
        let mut out = [0u64; N];
        let mut i = 0;
        while i < N {
            out[i] = self.0[i];
            i += 1;
        }
        Some(Sint::from_twos_complement_limbs(out))
    }

    /// Converts from [`Uint<L>`] if `u <= Self::MAX`.
    #[inline]
    #[must_use]
    pub const fn try_from_unsigned(u: Uint<L>) -> Option<Self> {
        u.try_into_signed()
    }

    /// Converts to [`Uint<L>`] if `self >= 0`.
    #[inline]
    #[must_use]
    pub const fn try_into_unsigned(self) -> Option<Uint<L>> {
        if self.is_negative() {
            None
        } else {
            Some(Uint::from_limbs(self.0))
        }
    }

    /// Reinterprets the two's-complement bit pattern of `self` as [`Uint<L>`].
    #[inline]
    #[must_use]
    pub const fn cast_unsigned(self) -> Uint<L> {
        Uint::from_limbs(self.0)
    }

    /// Returns the exact absolute value `|self|` as [`Uint<L>`].
    ///
    /// Never overflows, even for [`Self::MIN`] (returns `2^(64*L - 1)`).
    #[inline]
    #[must_use]
    pub const fn unsigned_abs(self) -> Uint<L> {
        if self.is_negative() {
            Uint::from_limbs(twos_complement_neg(self.0))
        } else {
            Uint::from_limbs(self.0)
        }
    }

    /// Converts `self` to `f64` using IEEE-754 round-to-nearest, ties-to-even.
    ///
    /// Magnitudes `<= 2^53` convert exactly. Magnitudes rounding to `>= 2^1024`
    /// return `f64::INFINITY` or `f64::NEG_INFINITY` according to sign.
    #[must_use]
    pub const fn to_f64_lossy(self) -> f64 {
        let mag = self.unsigned_abs().to_f64_lossy();
        if self.is_negative() {
            f64::from_bits(mag.to_bits() | (1u64 << 63))
        } else {
            mag
        }
    }

    /// Returns `true` iff `self == 0`.
    #[inline]
    #[must_use]
    pub const fn is_zero(self) -> bool {
        self.cast_unsigned().is_zero()
    }

    /// Returns `true` iff `self == 1`.
    #[inline]
    #[must_use]
    pub const fn is_one(self) -> bool {
        self.cast_unsigned().is_one()
    }

    /// Returns `true` iff `self < 0`.
    #[inline]
    #[must_use]
    pub const fn is_negative(self) -> bool {
        (self.0[L - 1] >> 63) != 0
    }

    /// Returns `true` iff `self > 0`.
    #[inline]
    #[must_use]
    pub const fn is_positive(self) -> bool {
        !self.is_negative() && !self.is_zero()
    }

    /// Returns `true` iff `self` is even.
    #[inline]
    #[must_use]
    pub const fn is_even(self) -> bool {
        (self.0[0] & 1) == 0
    }

    /// Returns `true` iff `self` is odd.
    #[inline]
    #[must_use]
    pub const fn is_odd(self) -> bool {
        (self.0[0] & 1) == 1
    }

    /// Returns `-1` if `self < 0`, `0` if `self == 0`, and `1` if `self > 0`.
    #[inline]
    #[must_use]
    pub const fn signum(self) -> i8 {
        if self.is_negative() {
            -1
        } else if self.is_zero() {
            0
        } else {
            1
        }
    }

    /// `const` equality comparison.
    #[inline]
    #[must_use]
    pub const fn eq_const(self, rhs: Self) -> bool {
        self.cast_unsigned().eq_const(rhs.cast_unsigned())
    }

    /// `const` signed ordering comparison.
    #[inline]
    #[must_use]
    pub const fn cmp_const(self, rhs: Self) -> Ordering {
        let a_top = u64_to_i64_bits(self.0[L - 1]);
        let b_top = u64_to_i64_bits(rhs.0[L - 1]);
        if a_top < b_top {
            return Ordering::Less;
        }
        if a_top > b_top {
            return Ordering::Greater;
        }
        let mut i = L - 1;
        while i > 0 {
            i -= 1;
            if self.0[i] < rhs.0[i] {
                return Ordering::Less;
            }
            if self.0[i] > rhs.0[i] {
                return Ordering::Greater;
            }
        }
        Ordering::Equal
    }

    /// Returns the bit length of the magnitude (`self.unsigned_abs().bit_len()`).
    ///
    /// Returns `0` for `0`, `1` for `±1`, `Self::BITS - 1` for [`Self::MAX`],
    /// and `Self::BITS` for [`Self::MIN`].
    #[inline]
    #[must_use]
    pub const fn bit_len(self) -> u32 {
        self.unsigned_abs().bit_len()
    }

    /// Internal helper: constructs a signed value from magnitude and sign,
    /// returning `None` if it exceeds `[Self::MIN, Self::MAX]`.
    const fn from_signed_magnitude(mag: Uint<L>, negative: bool) -> Option<Self> {
        if mag.is_zero() {
            return Some(Self::ZERO);
        }
        if negative {
            if (mag.0[L - 1] >> 63) == 0 {
                return Some(Self(twos_complement_neg(mag.0)));
            }
            if mag.0[L - 1] == (1u64 << 63) {
                let mut i = 0;
                while i < L - 1 {
                    if mag.0[i] != 0 {
                        return None;
                    }
                    i += 1;
                }
                return Some(Self::MIN);
            }
            None
        } else {
            mag.try_into_signed()
        }
    }

    /// Checked addition. Returns `None` on signed overflow.
    #[inline]
    #[must_use]
    pub const fn checked_add(self, rhs: Self) -> Option<Self> {
        let (sum_limbs, _) = add_with_carry(self.0, rhs.0, false);
        let sum = Self(sum_limbs);
        let lhs_neg = self.is_negative();
        let rhs_neg = rhs.is_negative();
        if lhs_neg == rhs_neg && sum.is_negative() != lhs_neg {
            None
        } else {
            Some(sum)
        }
    }

    /// Checked subtraction. Returns `None` on signed overflow.
    #[inline]
    #[must_use]
    pub const fn checked_sub(self, rhs: Self) -> Option<Self> {
        let (diff_limbs, _) = sub_with_borrow(self.0, rhs.0, false);
        let diff = Self(diff_limbs);
        let lhs_neg = self.is_negative();
        let rhs_neg = rhs.is_negative();
        if lhs_neg != rhs_neg && diff.is_negative() != lhs_neg {
            None
        } else {
            Some(diff)
        }
    }

    /// Checked negation. Returns `None` iff `self == Self::MIN`.
    #[inline]
    #[must_use]
    pub const fn checked_neg(self) -> Option<Self> {
        if self.eq_const(Self::MIN) {
            None
        } else {
            Some(Self(twos_complement_neg(self.0)))
        }
    }

    /// Checked absolute value. Returns `None` iff `self == Self::MIN`.
    #[inline]
    #[must_use]
    pub const fn checked_abs(self) -> Option<Self> {
        if self.is_negative() {
            self.checked_neg()
        } else {
            Some(self)
        }
    }

    /// Checked multiplication. Returns `None` on signed overflow.
    #[must_use]
    pub const fn checked_mul(self, rhs: Self) -> Option<Self> {
        let (lo, hi) = self.unsigned_abs().widening_mul(rhs.unsigned_abs());
        if !hi.is_zero() {
            return None;
        }
        Self::from_signed_magnitude(lo, self.is_negative() != rhs.is_negative())
    }

    /// Checked multiplication by an `i64`. Returns `None` on signed overflow.
    #[must_use]
    pub const fn checked_mul_i64(self, rhs: i64) -> Option<Self> {
        let (lo, carry) = self.unsigned_abs().mul_word(rhs.unsigned_abs());
        if carry != 0 {
            return None;
        }
        Self::from_signed_magnitude(lo, self.is_negative() != (rhs < 0))
    }

    /// Exact widening multiplication into a double-width `Sint<W>`.
    ///
    /// Compile-time `const` assertion requires `W == 2 * L`. Never overflows:
    /// `|MIN * MIN| = 2^(128*L - 2) < 2^(128*L - 1) - 1 = Sint::<2*L>::MAX`.
    #[must_use]
    pub const fn widening_mul<const W: usize>(self, rhs: Self) -> Sint<W> {
        const {
            assert!(W == 2 * L, "Sint::widening_mul requires W == 2 * L");
        }
        let mag = self.unsigned_abs().widening_mul_to::<W>(rhs.unsigned_abs());
        if self.is_negative() != rhs.is_negative() && !mag.is_zero() {
            Sint::from_twos_complement_limbs(twos_complement_neg(mag.0))
        } else {
            Sint::from_twos_complement_limbs(mag.0)
        }
    }

    /// Exact widening multiplication by an `i64`, returning `(lo, hi)` in signed
    /// `(64 * L + 64)`-bit two's-complement representation such that
    /// `self * rhs == lo + hi * 2^(64 * L)`.
    ///
    /// Never overflows because `|Sint::MIN * i64::MIN| = 2^(64*L + 62) < 2^(64*L + 63)`.
    /// Pairs compare directly as `(hi_a, lo_a).cmp(&(hi_b, lo_b))`.
    #[must_use]
    pub const fn widening_mul_i64(self, rhs: i64) -> (Uint<L>, i64) {
        let (mag_lo, mag_hi) = self.unsigned_abs().mul_word(rhs.unsigned_abs());
        let neg = self.is_negative() != (rhs < 0);
        if neg && !(mag_lo.is_zero() && mag_hi == 0) {
            let (lo, carry) = add_with_carry(mag_lo.bitnot().0, [0u64; L], true);
            let hi = (!mag_hi).wrapping_add(if carry { 1 } else { 0 });
            (Uint::from_limbs(lo), u64_to_i64_bits(hi))
        } else {
            (mag_lo, u64_to_i64_bits(mag_hi))
        }
    }

    /// Single-pass checked truncating division (rounding quotient toward zero),
    /// returning `Some((quotient, remainder))`.
    ///
    /// Satisfies `quotient * rhs + remainder == self` with `|remainder| < |rhs|`
    /// and `remainder` taking the sign of `self` (or zero). Returns `None` on
    /// division by zero or `Self::MIN / -1`.
    #[must_use]
    pub const fn checked_div_rem_trunc(self, rhs: Self) -> Option<(Self, Self)> {
        let lhs_neg = self.is_negative();
        let rhs_neg = rhs.is_negative();
        let Some((q_mag, r_mag)) = self.unsigned_abs().checked_div_rem(rhs.unsigned_abs()) else {
            return None;
        };
        let Some(q) = Self::from_signed_magnitude(q_mag, lhs_neg != rhs_neg) else {
            return None;
        };
        // Since r_mag < |rhs| <= 2^(64*L - 1), r_mag <= Self::MAX always fits, and
        // twos_complement_neg(0) == 0 so no zero branch is needed.
        let r = if lhs_neg {
            Self(twos_complement_neg(r_mag.0))
        } else {
            Self(r_mag.0)
        };
        Some((q, r))
    }

    /// Checked truncating division (rounding toward zero).
    ///
    /// Returns `None` on division by zero or `Self::MIN / -1`.
    #[inline]
    #[must_use]
    pub const fn checked_div_trunc(self, rhs: Self) -> Option<Self> {
        match self.checked_div_rem_trunc(rhs) {
            Some((q, _)) => Some(q),
            None => None,
        }
    }

    /// Checked truncating remainder (taking the sign of `self`).
    ///
    /// Returns `None` on division by zero or `Self::MIN % -1`.
    #[inline]
    #[must_use]
    pub const fn checked_rem_trunc(self, rhs: Self) -> Option<Self> {
        match self.checked_div_rem_trunc(rhs) {
            Some((_, r)) => Some(r),
            None => None,
        }
    }

    /// Single-pass checked floor division (rounding quotient toward `-infinity`),
    /// returning `Some((quotient, remainder))`.
    ///
    /// Satisfies `quotient * rhs + remainder == self` with `remainder` zero or
    /// sharing the sign of `rhs` (`0 <= remainder < rhs` for positive `rhs`).
    /// Returns `None` on division by zero or `Self::MIN / -1`.
    #[must_use]
    pub const fn checked_div_rem_floor(self, rhs: Self) -> Option<(Self, Self)> {
        let Some((q, r)) = self.checked_div_rem_trunc(rhs) else {
            return None;
        };
        if !r.is_zero() && (r.is_negative() != rhs.is_negative()) {
            let Some(q_adj) = q.checked_sub(Self::ONE) else {
                unreachable!();
            };
            let Some(r_adj) = r.checked_add(rhs) else {
                unreachable!();
            };
            Some((q_adj, r_adj))
        } else {
            Some((q, r))
        }
    }

    /// Checked floor division (rounding toward `-infinity`).
    ///
    /// Returns `None` on division by zero or `Self::MIN / -1`.
    #[inline]
    #[must_use]
    pub const fn checked_div_floor(self, rhs: Self) -> Option<Self> {
        match self.checked_div_rem_floor(rhs) {
            Some((q, _)) => Some(q),
            None => None,
        }
    }

    /// Checked floor remainder (zero or sharing the sign of `rhs`).
    ///
    /// Returns `None` on division by zero or `Self::MIN / -1`.
    #[inline]
    #[must_use]
    pub const fn checked_rem_floor(self, rhs: Self) -> Option<Self> {
        match self.checked_div_rem_floor(rhs) {
            Some((_, r)) => Some(r),
            None => None,
        }
    }

    /// Verified exact division.
    ///
    /// Returns `Some(q)` iff `rhs != 0`, `q * rhs == self`, and `q` fits in
    /// `Self` (returning `None` on division by zero, inexact division, or
    /// `Self::MIN / -1`).
    #[must_use]
    pub const fn checked_div_exact(self, rhs: Self) -> Option<Self> {
        let Some(q_mag) = self.unsigned_abs().checked_div_exact(rhs.unsigned_abs()) else {
            return None;
        };
        Self::from_signed_magnitude(q_mag, self.is_negative() != rhs.is_negative())
    }

    /// Verified narrowing exact division into `Sint<N>`.
    ///
    /// Compile-time `const` assertion requires `N <= L` and `N >= 2`. Returns
    /// `Some(q)` iff `rhs != 0`, `rhs` divides `self` exactly, and the signed
    /// quotient fits in `[Sint::<N>::MIN, Sint::<N>::MAX]`.
    #[must_use]
    pub const fn checked_div_exact_narrow<const N: usize>(self, rhs: Self) -> Option<Sint<N>> {
        let Some(q_limbs) = div_exact_hensel_narrow::<L, N>(
            self.unsigned_abs().to_limbs(),
            rhs.unsigned_abs().to_limbs(),
        ) else {
            return None;
        };
        Sint::<N>::from_signed_magnitude(
            Uint::from_limbs(q_limbs),
            self.is_negative() != rhs.is_negative(),
        )
    }

    /// Checked integer square root `floor(sqrt(self))`.
    ///
    /// Returns `None` iff `self < 0`.
    #[must_use]
    pub const fn checked_isqrt(self) -> Option<Self> {
        if self.is_negative() {
            return None;
        }
        Some(Self(self.cast_unsigned().isqrt().0))
    }

    /// Returns the exact non-negative greatest common divisor
    /// `gcd(|self|, |rhs|)` as [`Uint<L>`].
    ///
    /// Never overflows, even for `unsigned_gcd(Self::MIN, Self::MIN)` or
    /// `unsigned_gcd(Self::MIN, Self::ZERO)`.
    #[inline]
    #[must_use]
    pub const fn unsigned_gcd(self, rhs: Self) -> Uint<L> {
        self.unsigned_abs().gcd(rhs.unsigned_abs())
    }

    /// Checked non-negative greatest common divisor `gcd(|self|, |rhs|)`.
    ///
    /// Returns `None` iff the exact GCD equals `2^(64*L - 1)` (which occurs
    /// only when both inputs are in `{0, Self::MIN}` and at least one is
    /// `Self::MIN`).
    #[inline]
    #[must_use]
    pub const fn checked_gcd(self, rhs: Self) -> Option<Self> {
        self.unsigned_gcd(rhs).try_into_signed()
    }
}

impl<const L: usize> Default for Sint<L> {
    #[inline]
    fn default() -> Self {
        Self::ZERO
    }
}

impl<const L: usize> Ord for Sint<L> {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        self.cmp_const(*other)
    }
}

impl<const L: usize> PartialOrd for Sint<L> {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<const L: usize> Display for Sint<L> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        if self.is_negative() {
            f.write_str("-")?;
            fmt_uint_dec(self.unsigned_abs().0, f)
        } else {
            if f.sign_plus() {
                f.write_str("+")?;
            }
            fmt_uint_dec(self.0, f)
        }
    }
}

impl<const L: usize> Debug for Sint<L> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        Display::fmt(self, f)
    }
}

impl<const L: usize> From<i8> for Sint<L> {
    #[inline]
    fn from(v: i8) -> Self {
        Self::from_i8(v)
    }
}

impl<const L: usize> From<i16> for Sint<L> {
    #[inline]
    fn from(v: i16) -> Self {
        Self::from_i16(v)
    }
}

impl<const L: usize> From<i32> for Sint<L> {
    #[inline]
    fn from(v: i32) -> Self {
        Self::from_i32(v)
    }
}

impl<const L: usize> From<i64> for Sint<L> {
    #[inline]
    fn from(v: i64) -> Self {
        Self::from_i64(v)
    }
}

impl<const L: usize> From<i128> for Sint<L> {
    #[inline]
    fn from(v: i128) -> Self {
        Self::from_i128(v)
    }
}

impl<const L: usize> From<u8> for Sint<L> {
    #[inline]
    fn from(v: u8) -> Self {
        Self::from_u8(v)
    }
}

impl<const L: usize> From<u16> for Sint<L> {
    #[inline]
    fn from(v: u16) -> Self {
        Self::from_u16(v)
    }
}

impl<const L: usize> From<u32> for Sint<L> {
    #[inline]
    fn from(v: u32) -> Self {
        Self::from_u32(v)
    }
}

impl<const L: usize> From<u64> for Sint<L> {
    #[inline]
    fn from(v: u64) -> Self {
        Self::from_u64(v)
    }
}
