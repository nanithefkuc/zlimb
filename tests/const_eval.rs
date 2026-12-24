//! Compile-time const-evaluation smoke checks (including MSRV 1.89).
//!
//! Deliberately carries NO `#[allow(long_running_const_eval)]`: every `const`
//! operation below — including multi-limb division, narrowing exact division,
//! `isqrt`, and `gcd` up to 1024 bits (`L = 16`) — must evaluate within the
//! default const-eval budget on rustc 1.89+.

use zlimb::{Sint, Uint};

const U2_A: Uint<2> = Uint::from_u128(0xffff_ffff_ffff_ffff_1234_5678_9abc_def0);
const U2_B: Uint<2> = Uint::from_u128(0x0000_0001_0000_0000_fedc_ba98_7654_3211);
const U2_DIV_REM: (Uint<2>, Uint<2>) = match U2_A.checked_div_rem(U2_B) {
    Some(pair) => pair,
    None => panic!("div_rem failed"),
};
const U2_ISQRT: Uint<2> = U2_A.isqrt();
const U2_GCD: Uint<2> = U2_A.gcd(U2_B);

// 256-bit (L = 4) unsigned + signed transient pattern (e.g., 128x128 -> 256 -> exact div -> 128).
const S2_X: Sint<2> = Sint::from_i128(170_141_183_460_469_231_731_687_303_715_884_105_727);
const S2_Y: Sint<2> = Sint::from_i128(-1_000_000_000_000_000_003);
const S4_PROD: Sint<4> = S2_X.widening_mul(S2_Y);
const S2_BACK: Sint<2> = match S4_PROD.checked_div_exact_narrow::<2>(S2_Y.widen()) {
    Some(q) => q,
    None => panic!("narrowing div_exact failed"),
};
const S4_FLOOR: (Sint<4>, Sint<4>) = match S4_PROD.checked_div_rem_floor(Sint::from_i64(97)) {
    Some(pair) => pair,
    None => panic!("floor div failed"),
};
const S4_MUL_I64: (Uint<4>, i64) = S4_PROD.widening_mul_i64(-99);
const S4_MIN_MUL_I64: (Uint<4>, i64) = Sint::<4>::MIN.widening_mul_i64(-99);

// Odd width L = 5 (320-bit).
const U5_A: Uint<5> = Uint::from_limbs([1, 2, 3, 4, 5]);
const U5_B: Uint<5> = Uint::from_limbs([7, 0, 1, 0, 0]);
const U5_DIV_REM: (Uint<5>, Uint<5>) = match U5_A.checked_div_rem(U5_B) {
    Some(pair) => pair,
    None => panic!("L=5 div_rem failed"),
};

// 1024-bit (L = 16) const-eval division, exact division, isqrt, and gcd.
const U16_BIG: Uint<16> = Uint::ONE.shl(1020).wrapping_sub(Uint::from_u64(1));
const U16_DIV: Uint<16> = Uint::ONE.shl(510).wrapping_add(Uint::from_u64(1));
const U16_EXACT: Uint<16> = match U16_BIG.checked_div_exact(U16_DIV) {
    Some(q) => q,
    None => panic!("(2^1020 - 1) / (2^510 + 1) must be exact"),
};
const U16_ROOT: Uint<16> = U16_BIG.isqrt();
const U16_SQ: (Uint<16>, Uint<16>) = U16_DIV.widening_square();
const U16_GCD: Uint<16> = U16_BIG.gcd(U16_DIV);
const U16_F64: f64 = U16_BIG.to_f64_lossy();

#[test]
fn const_eval_results_hold() {
    assert_eq!(
        U2_DIV_REM
            .0
            .checked_mul(U2_B)
            .unwrap()
            .checked_add(U2_DIV_REM.1),
        Some(U2_A)
    );
    assert!(U2_DIV_REM.1 < U2_B);
    assert_eq!(U2_ISQRT.try_to_u128(), Some(18_446_744_073_709_551_615));
    assert!(U2_GCD >= Uint::<2>::ONE);

    assert_eq!(S2_BACK, S2_X);
    assert_eq!(
        S4_FLOOR
            .0
            .checked_mul(Sint::from_i64(97))
            .unwrap()
            .checked_add(S4_FLOOR.1),
        Some(S4_PROD)
    );
    assert!(S4_FLOOR.1 >= Sint::ZERO && S4_FLOOR.1 < Sint::from_i64(97));
    assert_eq!(S4_MUL_I64.1, 0);
    assert_eq!(S4_MUL_I64.0.try_into_signed(), S4_PROD.checked_mul_i64(-99));
    // (-2^255) * (-99) = 99 * 2^255 = 49 * 2^256 + 2^255
    assert_eq!(S4_MIN_MUL_I64.1, 49);
    assert_eq!(S4_MIN_MUL_I64.0, Uint::<4>::ONE.shl(255));

    assert_eq!(
        U5_DIV_REM
            .0
            .checked_mul(U5_B)
            .unwrap()
            .checked_add(U5_DIV_REM.1),
        Some(U5_A)
    );

    // (2^1020 - 1) / (2^510 + 1) == 2^510 - 1
    let expected_q = Uint::<16>::ONE.shl(510).wrapping_sub(Uint::ONE);
    assert_eq!(U16_EXACT, expected_q);
    assert_eq!(U16_ROOT, expected_q);
    assert_eq!(U16_SQ, U16_DIV.widening_mul(U16_DIV));
    assert_eq!(U16_GCD, U16_DIV);
    assert!(U16_F64.is_finite());
}
