//! Allocation-free canonical decimal and hexadecimal formatting for `Uint<L>`
//! and `Sint<L>`.

use core::fmt::{self, Formatter};

use crate::limb::{active_limbs, div_rem_word};

/// Largest power of ten that fits in `u64`: `10^19`.
const DEC_CHUNK_BASE: u64 = 10_000_000_000_000_000_000;
/// Fixed stack chunk buffer size (handles up to 32 * 19 = 608 decimal digits
/// without recursion, and arbitrary widths via shallow recursion with 256 B per frame).
const CHUNK_BUF_LEN: usize = 32;

/// Formats a nonzero little-endian unsigned limb array in canonical decimal
/// without heap allocation.
fn fmt_nonzero_dec<const L: usize>(val: &mut [u64; L], f: &mut Formatter<'_>) -> fmt::Result {
    let mut chunks = [0u64; CHUNK_BUF_LEN];
    let mut count = 0usize;

    while count < CHUNK_BUF_LEN && active_limbs(val) != 0 {
        let Some((q, r)) = div_rem_word(*val, DEC_CHUNK_BASE) else {
            unreachable!();
        };
        *val = q;
        chunks[count] = r;
        count += 1;
    }

    if active_limbs(val) != 0 {
        fmt_nonzero_dec(val, f)?;
        let mut i = count;
        while i > 0 {
            i -= 1;
            write!(f, "{:019}", chunks[i])?;
        }
    } else {
        let mut i = count - 1;
        write!(f, "{}", chunks[i])?;
        while i > 0 {
            i -= 1;
            write!(f, "{:019}", chunks[i])?;
        }
    }

    Ok(())
}

/// Formats an unsigned little-endian limb array in canonical decimal.
pub(crate) fn fmt_uint_dec<const L: usize>(
    mut val: [u64; L],
    f: &mut Formatter<'_>,
) -> fmt::Result {
    if active_limbs(&val) == 0 {
        return f.write_str("0");
    }
    fmt_nonzero_dec(&mut val, f)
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
