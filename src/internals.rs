//! Visibility-only facade of internal algorithm variants for benchmarking and
//! verification.
//!
//! Items in this module carry no `SemVer` stability guarantee and may change or
//! disappear in any release.

use crate::Uint;
use crate::div::{
    div_exact_hensel_narrow, div_exact_knuth_narrow, gcd_binary_limbs, gcd_euclid_limbs,
};

/// Binary GCD (Stein's algorithm).
#[must_use]
pub const fn gcd_binary<const L: usize>(a: Uint<L>, b: Uint<L>) -> Uint<L> {
    Uint::from_limbs(gcd_binary_limbs(a.to_limbs(), b.to_limbs()))
}

/// Division-based Euclidean GCD.
#[must_use]
pub const fn gcd_euclid<const L: usize>(a: Uint<L>, b: Uint<L>) -> Uint<L> {
    Uint::from_limbs(gcd_euclid_limbs(a.to_limbs(), b.to_limbs()))
}

/// Verified narrowing exact division via 2-adic / Hensel lifting.
#[must_use]
pub const fn div_exact_hensel<const L: usize, const N: usize>(
    a: Uint<L>,
    b: Uint<L>,
) -> Option<Uint<N>> {
    match div_exact_hensel_narrow::<L, N>(a.to_limbs(), b.to_limbs()) {
        Some(q) => Some(Uint::from_limbs(q)),
        None => None,
    }
}

/// Verified narrowing exact division via full Knuth `div_rem`.
#[must_use]
pub const fn div_exact_knuth<const L: usize, const N: usize>(
    a: Uint<L>,
    b: Uint<L>,
) -> Option<Uint<N>> {
    match div_exact_knuth_narrow::<L, N>(a.to_limbs(), b.to_limbs()) {
        Some(q) => Some(Uint::from_limbs(q)),
        None => None,
    }
}
