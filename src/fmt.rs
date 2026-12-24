//! Allocation-free canonical decimal and hexadecimal formatting for `Uint<L>`
//! and `Sint<L>`.

use core::fmt::{self, Formatter};

use crate::limb::{active_limbs, div_rem_2by1, reciprocal_2by1};

/// Largest power of ten that fits in `u64`: `10^19` (`>= 2^63`, already normalized).
const DEC_CHUNK_BASE: u64 = 10_000_000_000_000_000_000;
/// Precomputed Möller–Granlund 2-by-1 reciprocal of `10^19`.
const DEC_CHUNK_INV: u64 = reciprocal_2by1(DEC_CHUNK_BASE);
/// Fixed stack chunk buffer size (handles up to 32 * 19 = 608 decimal digits
/// without recursion, and arbitrary widths via shallow recursion with 864 B
/// of stack arrays per frame).
const CHUNK_BUF_LEN: usize = 32;
/// Two-digit ASCII lookup table for branchless decimal formatting.
const DEC_DIGITS_2: &[u8; 200] = b"00010203040506070809\
10111213141516171819\
20212223242526272829\
30313233343536373839\
40414243444546474849\
50515253545556575859\
60616263646566676869\
70717273747576777879\
80818283848586878889\
90919293949596979899";

/// Divides `val[0..len]` in place by `DEC_CHUNK_BASE`, returning `(new_len, rem)`.
#[inline]
fn div_rem_dec_base_in_place<const L: usize>(val: &mut [u64; L], len: usize) -> (usize, u64) {
    let mut rem = 0u64;
    let mut i = len;
    while i > 0 {
        i -= 1;
        let cur = val[i];
        if rem == 0 && cur < DEC_CHUNK_BASE {
            val[i] = 0;
            rem = cur;
        } else {
            let (q, r) = div_rem_2by1(rem, cur, DEC_CHUNK_BASE, DEC_CHUNK_INV);
            val[i] = q;
            rem = r;
        }
    }
    let mut new_len = len;
    while new_len > 0 && val[new_len - 1] == 0 {
        new_len -= 1;
    }
    (new_len, rem)
}

/// Writes exactly 19 zero-padded decimal digits of `chunk` (`< 10^19`) into `dst[end - 19..end]`.
#[inline]
#[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
fn write_chunk_19(mut chunk: u64, dst: &mut [u8], mut end: usize) {
    let mut pairs = 0usize;
    while pairs < 9 {
        let two = ((chunk % 100) as usize) * 2;
        chunk /= 100;
        end -= 2;
        dst[end] = DEC_DIGITS_2[two];
        dst[end + 1] = DEC_DIGITS_2[two + 1];
        pairs += 1;
    }
    dst[end - 1] = b'0' + (chunk as u8);
}

/// Writes canonical unpadded decimal digits of nonzero `chunk` into `dst[..end]`, returning start index.
#[inline]
#[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
fn write_chunk_head(mut chunk: u64, dst: &mut [u8], mut end: usize) -> usize {
    while chunk >= 100 {
        let two = ((chunk % 100) as usize) * 2;
        chunk /= 100;
        end -= 2;
        dst[end] = DEC_DIGITS_2[two];
        dst[end + 1] = DEC_DIGITS_2[two + 1];
    }
    if chunk >= 10 {
        let two = (chunk as usize) * 2;
        end -= 2;
        dst[end] = DEC_DIGITS_2[two];
        dst[end + 1] = DEC_DIGITS_2[two + 1];
    } else {
        end -= 1;
        dst[end] = b'0' + (chunk as u8);
    }
    end
}

/// Formats a nonzero little-endian unsigned limb array in canonical decimal
/// without heap allocation.
fn fmt_nonzero_dec<const L: usize>(
    val: &mut [u64; L],
    mut len: usize,
    f: &mut Formatter<'_>,
) -> fmt::Result {
    let mut chunks = [0u64; CHUNK_BUF_LEN];
    let mut count = 0usize;

    while count < CHUNK_BUF_LEN && len != 0 {
        let (new_len, r) = div_rem_dec_base_in_place(val, len);
        len = new_len;
        chunks[count] = r;
        count += 1;
    }

    let mut ascii = [0u8; CHUNK_BUF_LEN * 19];
    let mut pos = ascii.len();
    let start = if len != 0 {
        fmt_nonzero_dec(val, len, f)?;
        for &chunk in chunks.iter().take(count) {
            write_chunk_19(chunk, &mut ascii, pos);
            pos -= 19;
        }
        pos
    } else {
        for &chunk in chunks.iter().take(count - 1) {
            write_chunk_19(chunk, &mut ascii, pos);
            pos -= 19;
        }
        write_chunk_head(chunks[count - 1], &mut ascii, pos)
    };
    let s = core::str::from_utf8(&ascii[start..]).expect("ASCII decimal digits");
    f.write_str(s)
}

/// Formats an unsigned little-endian limb array in canonical decimal.
pub(crate) fn fmt_uint_dec<const L: usize>(
    mut val: [u64; L],
    f: &mut Formatter<'_>,
) -> fmt::Result {
    let len = active_limbs(&val);
    if len == 0 {
        return f.write_str("0");
    }
    fmt_nonzero_dec(&mut val, len, f)
}

/// Formats an unsigned little-endian limb array in hexadecimal (`upper = false`
/// for lowercase, `upper = true` for uppercase).
pub(crate) fn fmt_uint_hex<const L: usize>(
    val: [u64; L],
    f: &mut Formatter<'_>,
    upper: bool,
) -> fmt::Result {
    if f.alternate() {
        f.write_str("0x")?;
    }
    let len = active_limbs(&val);
    if len == 0 {
        return f.write_str("0");
    }
    let mut i = len - 1;
    if upper {
        write!(f, "{:X}", val[i])?;
        while i > 0 {
            i -= 1;
            write!(f, "{:016X}", val[i])?;
        }
    } else {
        write!(f, "{:x}", val[i])?;
        while i > 0 {
            i -= 1;
            write!(f, "{:016x}", val[i])?;
        }
    }
    Ok(())
}
