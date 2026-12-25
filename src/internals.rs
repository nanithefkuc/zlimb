//! Visibility-only facade of internal algorithm variants for benchmarking and
//! verification.
//!
//! Items in this module carry no `SemVer` stability guarantee and may change or
//! disappear in any release.

use crate::Uint;
use crate::div::{
    div_exact_hensel_narrow, div_exact_knuth_narrow, div_rem_sbpi1_limbs, gcd_binary_limbs,
    gcd_euclid_limbs,
};
use crate::limb::{widening_mul_limbs, widening_square_limbs};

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

/// Verified narrowing exact division via full tiered `div_rem`.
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

/// Schoolbook widening multiplication returning `(lo, hi)`.
#[must_use]
pub const fn widening_mul_schoolbook<const L: usize>(a: Uint<L>, b: Uint<L>) -> (Uint<L>, Uint<L>) {
    let (lo, hi) = widening_mul_limbs(a.to_limbs(), b.to_limbs());
    (Uint::from_limbs(lo), Uint::from_limbs(hi))
}

/// Schoolbook symmetric widening square returning `(lo, hi)`.
#[must_use]
pub const fn widening_square_schoolbook<const L: usize>(a: Uint<L>) -> (Uint<L>, Uint<L>) {
    let (lo, hi) = widening_square_limbs(a.to_limbs());
    (Uint::from_limbs(lo), Uint::from_limbs(hi))
}

/// Schoolbook preinverted division (bypassing Burnikel–Ziegler).
#[must_use]
pub const fn div_rem_sbpi1<const L: usize>(a: Uint<L>, b: Uint<L>) -> Option<(Uint<L>, Uint<L>)> {
    match div_rem_sbpi1_limbs(a.to_limbs(), b.to_limbs()) {
        Some((q, r)) => Some((Uint::from_limbs(q), Uint::from_limbs(r))),
        None => None,
    }
}
