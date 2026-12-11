//! Multi-limb division, verified exact division, integer square root, and GCD.
//!
//! All routines are `const fn`, `#![no_std]`, zero-allocation, and portable to
//! Rust 1.89.

use core::cmp::Ordering;

use crate::limb::{
    active_limbs, adc, cmp_limbs, div_rem_word, high_u64, inv_mod_2_64, low_u64, mac,
    sub_with_borrow, widen_u64,
};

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

#[inline]
const fn get_u<const L: usize>(u_lo: &[u64; L], u_hi: u64, idx: usize) -> u64 {
    if idx < L { u_lo[idx] } else { u_hi }
}

#[inline]
const fn set_u<const L: usize>(u_lo: &mut [u64; L], u_hi: &mut u64, idx: usize, val: u64) {
    if idx < L {
        u_lo[idx] = val;
    } else {
        *u_hi = val;
    }
}

/// Single-pass unsigned quotient and remainder using Knuth's Algorithm D.
///
/// Returns `None` iff `divisor == 0`.
#[allow(clippy::too_many_lines)]
pub(crate) const fn div_rem_knuth<const L: usize>(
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

    // D1: Normalize so the top bit of norm_d[d_len - 1] is 1.
    let shift = divisor[d_len - 1].leading_zeros();
    let mut norm_d = [0u64; L];
    let mut u_lo = [0u64; L];
    let mut u_hi = 0u64;

    if shift == 0 {
        norm_d = divisor;
        u_lo = dividend;
    } else {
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
    }

    let v1 = norm_d[d_len - 1];
    let v0 = norm_d[d_len - 2];
    let v1_wide = widen_u64(v1);
    let v0_wide = widen_u64(v0);

    let mut quot = [0u64; L];
    let mut j = n_len - d_len + 1;
    while j > 0 {
        j -= 1;
        let u2 = get_u(&u_lo, u_hi, j + d_len);
        let u1 = get_u(&u_lo, u_hi, j + d_len - 1);
        let u0 = get_u(&u_lo, u_hi, j + d_len - 2);

        // D3: Estimate trial quotient qhat and remainder rhat.
        let (mut qhat, mut rhat) = if u2 >= v1 {
            (widen_u64(u64::MAX), widen_u64(u1) + v1_wide)
        } else {
            let num = (widen_u64(u2) << 64) | widen_u64(u1);
            (num / v1_wide, num % v1_wide)
        };

        // Refine qhat (at most two decrements by Knuth TAOCP Vol. 2 §4.3.1).
        while rhat < (1u128 << 64) && qhat * v0_wide > ((rhat << 64) | widen_u64(u0)) {
            qhat -= 1;
            rhat += v1_wide;
        }

        // D4: Multiply and subtract u[j..=j+d_len] -= qhat * norm_d[0..d_len].
        // Since j <= n_len - d_len <= L - d_len, j + idx < L holds for all idx < d_len.
        let mut qhat_u64 = low_u64(qhat);
        let mut borrow: u128 = 0;
        let mut idx = 0;
        while idx < d_len {
            let prod = widen_u64(qhat_u64) * widen_u64(norm_d[idx]) + borrow;
            let prod_lo = low_u64(prod);
            let prod_hi = prod >> 64;
            let (diff, borrowed) = u_lo[j + idx].overflowing_sub(prod_lo);
            u_lo[j + idx] = diff;
            borrow = prod_hi + if borrowed { 1 } else { 0 };
            idx += 1;
        }
        let top = get_u(&u_lo, u_hi, j + d_len);
        let (diff, underflow) = top.overflowing_sub(low_u64(borrow));
        set_u(&mut u_lo, &mut u_hi, j + d_len, diff);

        // D6: Rare add-back step when qhat was 1 too large.
        if underflow {
            qhat_u64 -= 1;
            let mut carry = false;
            let mut add_idx = 0;
            while add_idx < d_len {
                let (sum, next_carry) = adc(u_lo[j + add_idx], norm_d[add_idx], carry);
                u_lo[j + add_idx] = sum;
                carry = next_carry;
                add_idx += 1;
            }
            let top_after = get_u(&u_lo, u_hi, j + d_len);
            set_u(
                &mut u_lo,
                &mut u_hi,
                j + d_len,
                top_after.wrapping_add(if carry { 1 } else { 0 }),
            );
        }

        quot[j] = qhat_u64;
    }

    // D8: Unnormalize remainder.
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

    Some((quot, rem))
}

/// Verified narrowing exact division using 2-adic / Hensel lifting followed by
/// an exact multiply-back check.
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
    let shifted_n = shr_limbs(dividend, tz);
    let shifted_d = shr_limbs(divisor, tz);
    let d_active = active_limbs(&shifted_d);
    let d0_inv = inv_mod_2_64(shifted_d[0]);

    // Hensel-lift N limbs of the unique solution to quot * shifted_d ≡ shifted_n (mod 2^(64*N)).
    let mut rem = [0u64; N];
    let mut init_idx = 0;
    while init_idx < N {
        rem[init_idx] = shifted_n[init_idx];
        init_idx += 1;
    }
    let mut quot = [0u64; N];
    let mut i = 0;
    while i < N {
        let qi = rem[i].wrapping_mul(d0_inv);
        quot[i] = qi;
        if qi != 0 {
            let max_j = if d_active < N - i { d_active } else { N - i };
            let mut borrow: u128 = 0;
            let mut j = 0;
            while j < max_j {
                let prod = widen_u64(qi) * widen_u64(shifted_d[j]) + borrow;
                let prod_lo = low_u64(prod);
                let prod_hi = prod >> 64;
                let (diff, borrowed) = rem[i + j].overflowing_sub(prod_lo);
                rem[i + j] = diff;
                borrow = prod_hi + if borrowed { 1 } else { 0 };
                j += 1;
            }
            let mut idx = i + max_j;
            let mut carry_b = low_u64(borrow);
            while idx < N && carry_b != 0 {
                let (diff, borrowed) = rem[idx].overflowing_sub(carry_b);
                rem[idx] = diff;
                carry_b = if borrowed { 1 } else { 0 };
                idx += 1;
            }
        }
        i += 1;
    }

    // Multiply-back verification: confirm quot * shifted_d == shifted_n in Z with no overflow past L limbs.
    let q_active = active_limbs(&quot);
    let mut prod = [0u64; L];
    let mut pi = 0;
    while pi < q_active {
        let qi = quot[pi];
        if qi != 0 {
            let mut carry = 0u64;
            let mut pj = 0;
            while pj < d_active {
                let idx = pi + pj;
                if idx >= L {
                    if shifted_d[pj] != 0 || carry != 0 {
                        return None;
                    }
                } else {
                    let (sum, next_carry) = mac(prod[idx], qi, shifted_d[pj], carry);
                    prod[idx] = sum;
                    carry = next_carry;
                }
                pj += 1;
            }
            let mut idx = pi + d_active;
            while carry != 0 {
                if idx >= L {
                    return None;
                }
                let (sum, next_carry) = adc(prod[idx], carry, false);
                prod[idx] = sum;
                carry = if next_carry { 1 } else { 0 };
                idx += 1;
            }
        }
        pi += 1;
    }

    let mut ck = 0;
    while ck < L {
        if prod[ck] != shifted_n[ck] {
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
    let Some((q, rem)) = div_rem_knuth(dividend, divisor) else {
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

/// Integer square root `floor(sqrt(value))` via 63-bit top-limb seeded
/// Newton–Heron iteration (with direct `u128::isqrt` fast path for values
/// fitting in 128 bits).
#[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
pub(crate) const fn isqrt_limbs<const L: usize>(value: [u64; L]) -> [u64; L] {
    let active = active_limbs(&value);
    if active == 0 {
        return [0u64; L];
    }
    if active <= 2 {
        let wide = widen_u64(value[0]) | (widen_u64(value[1]) << 64);
        let mut out = [0u64; L];
        out[0] = low_u64(wide.isqrt());
        return out;
    }

    // `active >= 3` implies `bits >= 129`, so `s = (bits - 1) / 2 >= 64` and
    // `half_shift = s - 62 >= 2`. Shifting `value` right by `2 * half_shift`
    // extracts the top 125 or 126 bits into `u128`, giving a ~62-bit accurate
    // upper-bound seed `x0 = (isqrt(top) + 1) << half_shift > sqrt(value)`.
    let bits = (active as u32) * 64 - value[active - 1].leading_zeros();
    let half_shift = (bits - 1) / 2 - 62;
    let rshift_bits = 2 * half_shift;
    let limb_idx = (rshift_bits / 64) as usize;
    let bit_off = rshift_bits % 64;

    let (top_lo, top_hi) = if bit_off == 0 {
        let lo = value[limb_idx];
        let hi = if limb_idx + 1 < L {
            value[limb_idx + 1]
        } else {
            0
        };
        (lo, hi)
    } else {
        let inv = 64 - bit_off;
        let w0 = value[limb_idx];
        let w1 = if limb_idx + 1 < L {
            value[limb_idx + 1]
        } else {
            0
        };
        let w2 = if limb_idx + 2 < L {
            value[limb_idx + 2]
        } else {
            0
        };
        ((w0 >> bit_off) | (w1 << inv), (w1 >> bit_off) | (w2 << inv))
    };

    let top_u128 = widen_u64(top_lo) | (widen_u64(top_hi) << 64);
    let seed_word = low_u64(top_u128.isqrt()) + 1;
    let mut est = [0u64; L];
    est[0] = seed_word;
    est = shl_limbs(est, half_shift);

    loop {
        let Some((quot, _)) = div_rem_knuth(value, est) else {
            unreachable!();
        };
        let mut sum = [0u64; L];
        let mut carry = false;
        let mut idx = 0;
        while idx < L {
            let (word_sum, next_carry) = adc(est[idx], quot[idx], carry);
            sum[idx] = word_sum;
            carry = next_carry;
            idx += 1;
        }
        let mut next = shr_limbs(sum, 1);
        if carry {
            next[L - 1] |= 1u64 << 63;
        }
        if !matches!(cmp_limbs(&next, &est), Ordering::Less) {
            return est;
        }
        est = next;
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
            let Some((_, rem)) = div_rem_knuth(a, b) else {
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
        let Some((_, r)) = div_rem_knuth(a, b) else {
            unreachable!();
        };
        a = b;
        b = r;
    }
    a
}
