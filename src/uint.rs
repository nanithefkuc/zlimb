//! Unsigned fixed-width multi-limb integer `Uint<L>`.

use core::cmp::Ordering;
use core::fmt::{self, Debug, Display, Formatter, LowerHex, UpperHex};

use crate::Sint;
use crate::div::{
    div_exact_hensel_narrow, div_rem_limbs, gcd_lehmer_limbs, isqrt_limbs, leading_zeros_limbs,
    shl_limbs, shr_limbs, trailing_zeros_limbs,
};
use crate::fmt::{fmt_uint_dec, fmt_uint_hex};
use crate::limb::{
    KARATSUBA_MUL_THRESHOLD, KARATSUBA_SQ_THRESHOLD, add_with_carry, cmp_limbs, div_rem_word,
    high_u64, karatsuba_mul_limbs, karatsuba_square_limbs, low_u64, mul_word_with_carry,
    sub_with_borrow, widen_u64, widening_mul_limbs, widening_square_limbs,
};

/// Fixed-width unsigned integer stored as `L` little-endian `u64` limbs.
///
/// Valid for every `L >= 2` (up to `u32::MAX / 64` limbs so [`Self::BITS`] fits
/// in `u32`). Invalid limb counts fail to compile via a `const` assertion.
///
/// `Uint<L>` intentionally does not implement `core::ops` arithmetic or bitwise
/// operators; use the named `checked_*`, `wrapping_*`, and widening methods.
///
/// Arithmetic is variable-time and unsuitable for secret or cryptographic data.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Uint<const L: usize>(pub(crate) [u64; L]);

impl<const L: usize> Uint<L> {
    /// Compile-time invariant ensuring `L >= 2` and `L * 64 <= u32::MAX`.
    #[allow(clippy::as_conversions)]
    const VALID_LIMBS: () = {
        assert!(L >= 2, "Uint<L> requires L >= 2 limbs");
        assert!(
            L <= (u32::MAX as usize) / 64,
            "Uint<L> limb count exceeds u32 bit-length addressability"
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

    /// Largest representable value (`2^(64*L) - 1`).
    pub const MAX: Self = {
        let () = Self::VALID_LIMBS;
        Self([u64::MAX; L])
    };

    /// Constructs a `Uint<L>` from little-endian `u64` limbs.
    #[inline]
    #[must_use]
    pub const fn from_limbs(limbs: [u64; L]) -> Self {
        let () = Self::VALID_LIMBS;
        Self(limbs)
    }

    /// Returns the underlying little-endian `u64` limbs.
    #[inline]
    #[must_use]
    pub const fn to_limbs(self) -> [u64; L] {
        self.0
    }

    /// Borrows the underlying little-endian `u64` limbs.
    #[inline]
    #[must_use]
    pub const fn as_limbs(&self) -> &[u64; L] {
        &self.0
    }

    /// Constructs a `Uint<L>` from a `u8`.
    #[inline]
    #[must_use]
    #[allow(clippy::as_conversions)]
    pub const fn from_u8(v: u8) -> Self {
        Self::from_u64(v as u64)
    }

    /// Constructs a `Uint<L>` from a `u16`.
    #[inline]
    #[must_use]
    #[allow(clippy::as_conversions)]
    pub const fn from_u16(v: u16) -> Self {
        Self::from_u64(v as u64)
    }

    /// Constructs a `Uint<L>` from a `u32`.
    #[inline]
    #[must_use]
    #[allow(clippy::as_conversions)]
    pub const fn from_u32(v: u32) -> Self {
        Self::from_u64(v as u64)
    }

    /// Constructs a `Uint<L>` from a `u64`.
    #[inline]
    #[must_use]
    pub const fn from_u64(v: u64) -> Self {
        let () = Self::VALID_LIMBS;
        let mut limbs = [0u64; L];
        limbs[0] = v;
        Self(limbs)
    }

    /// Constructs a `Uint<L>` from a `u128` (lossless for all `L >= 2`).
    #[inline]
    #[must_use]
    pub const fn from_u128(v: u128) -> Self {
        let () = Self::VALID_LIMBS;
        let mut limbs = [0u64; L];
        limbs[0] = low_u64(v);
        limbs[1] = high_u64(v);
        Self(limbs)
    }

    /// Converts to `u64` if the value fits in 64 bits.
    #[inline]
    #[must_use]
    pub const fn try_to_u64(self) -> Option<u64> {
        let mut i = 1;
        while i < L {
            if self.0[i] != 0 {
                return None;
            }
            i += 1;
        }
        Some(self.0[0])
    }

    /// Converts to `u128` if the value fits in 128 bits.
    #[inline]
    #[must_use]
    pub const fn try_to_u128(self) -> Option<u128> {
        let mut i = 2;
        while i < L {
            if self.0[i] != 0 {
                return None;
            }
            i += 1;
        }
        Some(widen_u64(self.0[0]) | (widen_u64(self.0[1]) << 64))
    }

    /// Decodes a `Uint<L>` from an exact-width little-endian byte slice of
    /// length [`Self::BYTES`].
    ///
    /// # Panics
    ///
    /// Panics if `bytes.len() != Self::BYTES`.
    #[must_use]
    pub const fn from_le_bytes(bytes: &[u8]) -> Self {
        let () = Self::VALID_LIMBS;
        assert!(
            bytes.len() == Self::BYTES,
            "Uint::from_le_bytes: byte slice length must equal Self::BYTES"
        );
        let mut limbs = [0u64; L];
        let mut i = 0;
        while i < L {
            let base = i * 8;
            limbs[i] = u64::from_le_bytes([
                bytes[base],
                bytes[base + 1],
                bytes[base + 2],
                bytes[base + 3],
                bytes[base + 4],
                bytes[base + 5],
                bytes[base + 6],
                bytes[base + 7],
            ]);
            i += 1;
        }
        Self(limbs)
    }

    /// Encodes `self` into an exact-width little-endian byte slice of length
    /// [`Self::BYTES`].
    ///
    /// # Panics
    ///
    /// Panics if `dst.len() != Self::BYTES`.
    pub const fn to_le_bytes_into(self, dst: &mut [u8]) {
        assert!(
            dst.len() == Self::BYTES,
            "Uint::to_le_bytes_into: destination slice length must equal Self::BYTES"
        );
        let mut i = 0;
        while i < L {
            let b = self.0[i].to_le_bytes();
            let base = i * 8;
            dst[base] = b[0];
            dst[base + 1] = b[1];
            dst[base + 2] = b[2];
            dst[base + 3] = b[3];
            dst[base + 4] = b[4];
            dst[base + 5] = b[5];
            dst[base + 6] = b[6];
            dst[base + 7] = b[7];
            i += 1;
        }
    }

    /// Decodes an arbitrary-length little-endian byte slice if the represented
    /// value fits in `Self`.
    ///
    /// Short slices are zero-extended (an empty slice decodes to `ZERO`);
    /// slices longer than [`Self::BYTES`] succeed iff all bytes at index
    /// `>= Self::BYTES` are zero.
    #[must_use]
    #[allow(clippy::as_conversions)]
    pub const fn from_le_slice(bytes: &[u8]) -> Option<Self> {
        let () = Self::VALID_LIMBS;
        let mut k = Self::BYTES;
        while k < bytes.len() {
            if bytes[k] != 0 {
                return None;
            }
            k += 1;
        }
        let mut limbs = [0u64; L];
        let len = if bytes.len() < Self::BYTES {
            bytes.len()
        } else {
            Self::BYTES
        };
        let mut i = 0;
        while i < len {
            limbs[i / 8] |= (bytes[i] as u64) << ((i % 8) * 8);
            i += 1;
        }
        Some(Self(limbs))
    }

    /// Zero-extends `self` to a wider (or equal) `Uint<W>`.
    ///
    /// Compile-time `const` assertion requires `W >= L`.
    #[must_use]
    pub const fn widen<const W: usize>(self) -> Uint<W> {
        const {
            assert!(W >= L, "Uint::widen requires W >= L");
        }
        let mut out = [0u64; W];
        let mut i = 0;
        while i < L {
            out[i] = self.0[i];
            i += 1;
        }
        Uint::from_limbs(out)
    }

    /// Narrows `self` to a narrower (or equal) `Uint<N>` if all discarded upper
    /// limbs are zero.
    ///
    /// Compile-time `const` assertion requires `N <= L` and `N >= 2`.
    #[must_use]
    pub const fn try_narrow<const N: usize>(self) -> Option<Uint<N>> {
        const {
            assert!(N <= L, "Uint::try_narrow requires N <= L");
        }
        let mut k = N;
        while k < L {
            if self.0[k] != 0 {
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
        Some(Uint::from_limbs(out))
    }

    /// Joins two `H`-limb halves `(lo, hi)` into a `2H`-limb `Uint<L>`.
    ///
    /// Compile-time `const` assertion requires `L == 2 * H`.
    #[must_use]
    pub const fn from_halves<const H: usize>(lo: Uint<H>, hi: Uint<H>) -> Self {
        let () = Self::VALID_LIMBS;
        const {
            assert!(L == 2 * H, "Uint::from_halves requires L == 2 * H");
        }
        let mut out = [0u64; L];
        let mut i = 0;
        while i < H {
            out[i] = lo.0[i];
            out[i + H] = hi.0[i];
            i += 1;
        }
        Self(out)
    }

    /// Splits a `2H`-limb `Uint<L>` into `(lo, hi)` halves of width `H`.
    ///
    /// Compile-time `const` assertion requires `L == 2 * H`.
    #[must_use]
    pub const fn split_halves<const H: usize>(self) -> (Uint<H>, Uint<H>) {
        const {
            assert!(L == 2 * H, "Uint::split_halves requires L == 2 * H");
        }
        let mut lo = [0u64; H];
        let mut hi = [0u64; H];
        let mut i = 0;
        while i < H {
            lo[i] = self.0[i];
            hi[i] = self.0[i + H];
            i += 1;
        }
        (Uint::from_limbs(lo), Uint::from_limbs(hi))
    }

    /// Converts to [`Sint<L>`] if `self <= Sint::MAX` (sign bit is zero).
    #[inline]
    #[must_use]
    pub const fn try_into_signed(self) -> Option<Sint<L>> {
        if (self.0[L - 1] >> 63) != 0 {
            None
        } else {
            Some(Sint::from_twos_complement_limbs(self.0))
        }
    }

    /// Reinterprets the two's-complement bit pattern of `self` as [`Sint<L>`].
    #[inline]
    #[must_use]
    pub const fn cast_signed(self) -> Sint<L> {
        Sint::from_twos_complement_limbs(self.0)
    }

    /// Converts `self` to `f64` using IEEE-754 round-to-nearest, ties-to-even.
    ///
    /// Values `<= 2^53` convert exactly. Values rounding to `>= 2^1024` return
    /// `f64::INFINITY`.
    #[must_use]
    #[allow(clippy::as_conversions, clippy::cast_precision_loss)]
    pub const fn to_f64_lossy(self) -> f64 {
        let bits = self.bit_len();
        if bits == 0 {
            return 0.0;
        }
        if bits <= 53 {
            return self.0[0] as f64;
        }
        if bits > 1024 {
            return f64::INFINITY;
        }
        let shift = bits - 53;
        let shifted = shr_limbs(self.0, shift);
        let mut mantissa = shifted[0];
        let round_bit = self.bit(shift - 1);
        let sticky = self.has_any_bit_below(shift - 1);
        if round_bit && (sticky || (mantissa & 1) != 0) {
            mantissa += 1;
        }
        let mut exp = (bits - 1) as u64;
        if mantissa == (1u64 << 53) {
            mantissa >>= 1;
            exp += 1;
        }
        if exp >= 1024 {
            return f64::INFINITY;
        }
        let biased_exp = exp + 1023;
        let f64_bits = (biased_exp << 52) | (mantissa & ((1u64 << 52) - 1));
        f64::from_bits(f64_bits)
    }

    /// Returns `true` if any bit strictly below `index` is set.
    #[allow(clippy::as_conversions)]
    const fn has_any_bit_below(self, index: u32) -> bool {
        if index == 0 {
            return false;
        }
        let full_limbs = (index / 64) as usize;
        let rem_bits = index % 64;
        let mut i = 0;
        while i < full_limbs && i < L {
            if self.0[i] != 0 {
                return true;
            }
            i += 1;
        }
        if rem_bits != 0 && full_limbs < L {
            let mask = (1u64 << rem_bits) - 1;
            if (self.0[full_limbs] & mask) != 0 {
                return true;
            }
        }
        false
    }

    /// Returns `true` iff `self == 0`.
    #[inline]
    #[must_use]
    pub const fn is_zero(self) -> bool {
        let mut i = 0;
        while i < L {
            if self.0[i] != 0 {
                return false;
            }
            i += 1;
        }
        true
    }

    /// Returns `true` iff `self == 1`.
    #[inline]
    #[must_use]
    pub const fn is_one(self) -> bool {
        if self.0[0] != 1 {
            return false;
        }
        let mut i = 1;
        while i < L {
            if self.0[i] != 0 {
                return false;
            }
            i += 1;
        }
        true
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

    /// `const` equality comparison.
    #[inline]
    #[must_use]
    pub const fn eq_const(self, rhs: Self) -> bool {
        let mut i = 0;
        while i < L {
            if self.0[i] != rhs.0[i] {
                return false;
            }
            i += 1;
        }
        true
    }

    /// `const` ordering comparison.
    #[inline]
    #[must_use]
    pub const fn cmp_const(self, rhs: Self) -> Ordering {
        cmp_limbs(&self.0, &rhs.0)
    }

    /// Returns the number of leading zero bits (`0..=Self::BITS`).
    #[inline]
    #[must_use]
    pub const fn leading_zeros(self) -> u32 {
        leading_zeros_limbs(&self.0)
    }

    /// Returns the number of trailing zero bits (`0..=Self::BITS`).
    #[inline]
    #[must_use]
    pub const fn trailing_zeros(self) -> u32 {
        trailing_zeros_limbs(&self.0)
    }

    /// Returns the minimum number of bits needed to represent `self` (`0` for
    /// zero, `1..=Self::BITS` otherwise).
    #[inline]
    #[must_use]
    pub const fn bit_len(self) -> u32 {
        Self::BITS - self.leading_zeros()
    }

    /// Returns the number of set bits in `self`.
    #[inline]
    #[must_use]
    pub const fn count_ones(self) -> u32 {
        let mut total = 0u32;
        let mut i = 0;
        while i < L {
            total += self.0[i].count_ones();
            i += 1;
        }
        total
    }

    /// Returns bit `index` (`0` is least significant), or `false` if
    /// `index >= Self::BITS`.
    #[inline]
    #[must_use]
    #[allow(clippy::as_conversions)]
    pub const fn bit(self, index: u32) -> bool {
        if index >= Self::BITS {
            return false;
        }
        let limb = (index / 64) as usize;
        let offset = index % 64;
        ((self.0[limb] >> offset) & 1) != 0
    }

    /// Bitwise AND.
    #[must_use]
    pub const fn bitand(self, rhs: Self) -> Self {
        let mut out = [0u64; L];
        let mut i = 0;
        while i < L {
            out[i] = self.0[i] & rhs.0[i];
            i += 1;
        }
        Self(out)
    }

    /// Bitwise OR.
    #[must_use]
    pub const fn bitor(self, rhs: Self) -> Self {
        let mut out = [0u64; L];
        let mut i = 0;
        while i < L {
            out[i] = self.0[i] | rhs.0[i];
            i += 1;
        }
        Self(out)
    }

    /// Bitwise XOR.
    #[must_use]
    pub const fn bitxor(self, rhs: Self) -> Self {
        let mut out = [0u64; L];
        let mut i = 0;
        while i < L {
            out[i] = self.0[i] ^ rhs.0[i];
            i += 1;
        }
        Self(out)
    }

    /// Bitwise NOT.
    #[must_use]
    pub const fn bitnot(self) -> Self {
        let mut out = [0u64; L];
        let mut i = 0;
        while i < L {
            out[i] = !self.0[i];
            i += 1;
        }
        Self(out)
    }

    /// Logical left shift by `bits`. Shifts `>= Self::BITS` return `ZERO`.
    #[must_use]
    pub const fn shl(self, bits: u32) -> Self {
        Self(shl_limbs(self.0, bits))
    }

    /// Logical right shift by `bits`. Shifts `>= Self::BITS` return `ZERO`.
    #[must_use]
    pub const fn shr(self, bits: u32) -> Self {
        Self(shr_limbs(self.0, bits))
    }

    /// Checked logical left shift. Returns `None` iff `bits >= Self::BITS`.
    #[inline]
    #[must_use]
    pub const fn checked_shl(self, bits: u32) -> Option<Self> {
        if bits >= Self::BITS {
            None
        } else {
            Some(self.shl(bits))
        }
    }

    /// Checked logical right shift. Returns `None` iff `bits >= Self::BITS`.
    #[inline]
    #[must_use]
    pub const fn checked_shr(self, bits: u32) -> Option<Self> {
        if bits >= Self::BITS {
            None
        } else {
            Some(self.shr(bits))
        }
    }

    /// Adds `self + rhs + carry`, returning `(sum, carry_out)`.
    #[inline]
    #[must_use]
    pub const fn carrying_add(self, rhs: Self, carry: bool) -> (Self, bool) {
        let (sum, c) = add_with_carry(self.0, rhs.0, carry);
        (Self(sum), c)
    }

    /// Subtracts `self - rhs - borrow`, returning `(diff, borrow_out)`.
    #[inline]
    #[must_use]
    pub const fn borrowing_sub(self, rhs: Self, borrow: bool) -> (Self, bool) {
        let (diff, b) = sub_with_borrow(self.0, rhs.0, borrow);
        (Self(diff), b)
    }

    /// Adds `self + rhs`, returning `(wrapping_sum, overflowed)`.
    #[inline]
    #[must_use]
    pub const fn overflowing_add(self, rhs: Self) -> (Self, bool) {
        self.carrying_add(rhs, false)
    }

    /// Subtracts `self - rhs`, returning `(wrapping_diff, underflowed)`.
    #[inline]
    #[must_use]
    pub const fn overflowing_sub(self, rhs: Self) -> (Self, bool) {
        self.borrowing_sub(rhs, false)
    }

    /// Checked addition. Returns `None` on overflow.
    #[inline]
    #[must_use]
    pub const fn checked_add(self, rhs: Self) -> Option<Self> {
        let (sum, overflow) = self.overflowing_add(rhs);
        if overflow { None } else { Some(sum) }
    }

    /// Checked subtraction. Returns `None` on underflow.
    #[inline]
    #[must_use]
    pub const fn checked_sub(self, rhs: Self) -> Option<Self> {
        let (diff, underflow) = self.overflowing_sub(rhs);
        if underflow { None } else { Some(diff) }
    }

    /// Wrapping addition modulo `2^(64*L)`.
    #[inline]
    #[must_use]
    pub const fn wrapping_add(self, rhs: Self) -> Self {
        self.overflowing_add(rhs).0
    }

    /// Wrapping subtraction modulo `2^(64*L)`.
    #[inline]
    #[must_use]
    pub const fn wrapping_sub(self, rhs: Self) -> Self {
        self.overflowing_sub(rhs).0
    }

    /// Multiplies `self` by `word` and adds `carry`, returning
    /// `(product_lo, carry_out)`.
    #[inline]
    #[must_use]
    pub const fn mul_word_with_carry(self, word: u64, carry: u64) -> (Self, u64) {
        let (lo, hi) = mul_word_with_carry(self.0, word, carry);
        (Self(lo), hi)
    }

    /// Multiplies `self` by `word`, returning `(product_lo, carry_out)`.
    #[inline]
    #[must_use]
    pub const fn mul_word(self, word: u64) -> (Self, u64) {
        self.mul_word_with_carry(word, 0)
    }

    /// Checked multiplication by a single `u64` word. Returns `None` if the
    /// product exceeds `Self::MAX`.
    #[inline]
    #[must_use]
    pub const fn checked_mul_word(self, word: u64) -> Option<Self> {
        let (lo, carry) = self.mul_word(word);
        if carry != 0 { None } else { Some(lo) }
    }

    /// Exact widening multiplication returning `(lo, hi)` such that
    /// `self * rhs == lo + hi * 2^(64*L)`.
    #[must_use]
    pub const fn widening_mul(self, rhs: Self) -> (Self, Self) {
        let (lo, hi) = if L >= KARATSUBA_MUL_THRESHOLD {
            karatsuba_mul_limbs(self.0, rhs.0)
        } else {
            widening_mul_limbs(self.0, rhs.0)
        };
        (Self(lo), Self(hi))
    }

    /// Exact widening multiplication into a double-width `Uint<W>`.
    ///
    /// Compile-time `const` assertion requires `W == 2 * L`.
    #[must_use]
    pub const fn widening_mul_to<const W: usize>(self, rhs: Self) -> Uint<W> {
        const {
            assert!(W == 2 * L, "Uint::widening_mul_to requires W == 2 * L");
        }
        let (lo, hi) = self.widening_mul(rhs);
        Uint::<W>::from_halves(lo, hi)
    }

    /// Exact widening square returning `(lo, hi)`.
    #[inline]
    #[must_use]
    pub const fn widening_square(self) -> (Self, Self) {
        let (lo, hi) = if L >= KARATSUBA_SQ_THRESHOLD {
            karatsuba_square_limbs(self.0)
        } else {
            widening_square_limbs(self.0)
        };
        (Self(lo), Self(hi))
    }

    /// Checked multiplication. Returns `None` on overflow.
    #[must_use]
    pub const fn checked_mul(self, rhs: Self) -> Option<Self> {
        let (lo, hi) = self.widening_mul(rhs);
        if hi.is_zero() { Some(lo) } else { None }
    }

    /// Wrapping multiplication modulo `2^(64*L)`.
    #[must_use]
    pub const fn wrapping_mul(self, rhs: Self) -> Self {
        let mut lo = [0u64; L];
        let mut i = 0;
        while i < L {
            let ai = self.0[i];
            if ai != 0 {
                let mut carry = 0u64;
                let mut j = 0;
                while i + j < L {
                    let (sum, c) = crate::limb::mac(lo[i + j], ai, rhs.0[j], carry);
                    lo[i + j] = sum;
                    carry = c;
                    j += 1;
                }
            }
            i += 1;
        }
        Self(lo)
    }

    /// Single-pass checked division returning `Some((quotient, remainder))`, or
    /// `None` if `rhs == 0`.
    #[must_use]
    pub const fn checked_div_rem(self, rhs: Self) -> Option<(Self, Self)> {
        match div_rem_limbs(self.0, rhs.0) {
            Some((q, r)) => Some((Self(q), Self(r))),
            None => None,
        }
    }

    /// Checked division returning `None` if `rhs == 0`.
    #[inline]
    #[must_use]
    pub const fn checked_div(self, rhs: Self) -> Option<Self> {
        match self.checked_div_rem(rhs) {
            Some((q, _)) => Some(q),
            None => None,
        }
    }

    /// Checked remainder returning `None` if `rhs == 0`.
    #[inline]
    #[must_use]
    pub const fn checked_rem(self, rhs: Self) -> Option<Self> {
        match self.checked_div_rem(rhs) {
            Some((_, r)) => Some(r),
            None => None,
        }
    }

    /// Single-pass checked division by a `u64` word, returning
    /// `Some((quotient, remainder))` or `None` if `divisor == 0`.
    #[inline]
    #[must_use]
    pub const fn checked_div_rem_word(self, divisor: u64) -> Option<(Self, u64)> {
        match div_rem_word(self.0, divisor) {
            Some((q, r)) => Some((Self(q), r)),
            None => None,
        }
    }

    /// Verified exact division. Returns `Some(q)` iff `rhs != 0` and
    /// `q * rhs == self`; returns `None` if `rhs == 0` or the division leaves a
    /// nonzero remainder.
    #[must_use]
    pub const fn checked_div_exact(self, rhs: Self) -> Option<Self> {
        match div_exact_hensel_narrow::<L, L>(self.0, rhs.0) {
            Some(q) => Some(Self(q)),
            None => None,
        }
    }

    /// Verified narrowing exact division into `Uint<N>`.
    ///
    /// Compile-time `const` assertion requires `N <= L` and `N >= 2`. Returns
    /// `Some(q)` iff `rhs != 0`, `rhs` divides `self` exactly, and the quotient
    /// fits in `Uint<N>`.
    #[must_use]
    pub const fn checked_div_exact_narrow<const N: usize>(self, rhs: Self) -> Option<Uint<N>> {
        match div_exact_hensel_narrow::<L, N>(self.0, rhs.0) {
            Some(q) => Some(Uint::from_limbs(q)),
            None => None,
        }
    }

    /// Returns the integer square root `floor(sqrt(self))`.
    #[must_use]
    pub const fn isqrt(self) -> Self {
        Self(isqrt_limbs(self.0))
    }

    /// Returns the greatest common divisor `gcd(self, rhs)`.
    ///
    /// By convention, `gcd(0, 0) == 0` and `gcd(a, 0) == a`.
    #[must_use]
    pub const fn gcd(self, rhs: Self) -> Self {
        Self(gcd_lehmer_limbs(self.0, rhs.0))
    }
}

impl<const L: usize> Default for Uint<L> {
    #[inline]
    fn default() -> Self {
        Self::ZERO
    }
}

impl<const L: usize> Ord for Uint<L> {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        self.cmp_const(*other)
    }
}

impl<const L: usize> PartialOrd for Uint<L> {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<const L: usize> Display for Uint<L> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        fmt_uint_dec(self.0, f)
    }
}

impl<const L: usize> Debug for Uint<L> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        Display::fmt(self, f)
    }
}

impl<const L: usize> LowerHex for Uint<L> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        fmt_uint_hex(self.0, f, false)
    }
}

impl<const L: usize> UpperHex for Uint<L> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        fmt_uint_hex(self.0, f, true)
    }
}

impl<const L: usize> From<u8> for Uint<L> {
    #[inline]
    fn from(v: u8) -> Self {
        Self::from_u8(v)
    }
}

impl<const L: usize> From<u16> for Uint<L> {
    #[inline]
    fn from(v: u16) -> Self {
        Self::from_u16(v)
    }
}

impl<const L: usize> From<u32> for Uint<L> {
    #[inline]
    fn from(v: u32) -> Self {
        Self::from_u32(v)
    }
}

impl<const L: usize> From<u64> for Uint<L> {
    #[inline]
    fn from(v: u64) -> Self {
        Self::from_u64(v)
    }
}

impl<const L: usize> From<u128> for Uint<L> {
    #[inline]
    fn from(v: u128) -> Self {
        Self::from_u128(v)
    }
}
