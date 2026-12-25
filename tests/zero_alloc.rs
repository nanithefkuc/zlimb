//! Zero-allocation proof under a counting global allocator.
//!
//! Verifies that arithmetic, division, `isqrt`, `gcd`, and canonical decimal /
//! hexadecimal `Display` formatting perform zero heap allocations across widths
//! including `L = 32, 33, 64` (exercising Karatsuba, Burnikel–Ziegler,
//! Zimmermann `SqrtRem`, and the recursive decimal-chunk formatter).

use core::alloc::{GlobalAlloc, Layout};
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicUsize, Ordering};
use std::alloc::System;

use zlimb::{Sint, Uint};

struct CountingAlloc;

static ALLOC_CALLS: AtomicUsize = AtomicUsize::new(0);
static ALLOC_BYTES: AtomicUsize = AtomicUsize::new(0);

#[allow(unsafe_code)]
// SINCE: `System` is Rust's standard thread-safe global allocator and this
// wrapper delegates `alloc` and `dealloc` directly to `System` with identical
// arguments while updating lock-free relaxed atomics.
// THUS: `CountingAlloc` upholds every `GlobalAlloc` layout, alignment, and
// aliasing contract without introducing undefined behavior.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOC_CALLS.fetch_add(1, Ordering::Relaxed);
        ALLOC_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        // SINCE: Caller upholds `GlobalAlloc::alloc` precondition (nonzero size).
        // THUS: Forwarding to `System::alloc` is sound.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SINCE: Caller passes a pointer and layout previously returned by `alloc`.
        // THUS: Forwarding to `System::dealloc` is sound.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

/// Fixed stack buffer implementing `core::fmt::Write` with zero allocation.
struct StackBuf<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StackBuf<N> {
    const fn new() -> Self {
        Self {
            buf: [0u8; N],
            len: 0,
        }
    }

    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap()
    }
}

impl<const N: usize> Write for StackBuf<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let bytes = s.as_bytes();
        if self.len + bytes.len() > N {
            return Err(fmt::Error);
        }
        self.buf[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len();
        Ok(())
    }
}

fn assert_zero_alloc(f: impl FnOnce()) {
    let calls_before = ALLOC_CALLS.load(Ordering::SeqCst);
    let bytes_before = ALLOC_BYTES.load(Ordering::SeqCst);
    f();
    let calls_after = ALLOC_CALLS.load(Ordering::SeqCst);
    let bytes_after = ALLOC_BYTES.load(Ordering::SeqCst);
    assert_eq!(
        calls_after - calls_before,
        0,
        "unexpected heap allocation(s): {} calls, {} bytes",
        calls_after - calls_before,
        bytes_after - bytes_before,
    );
}

#[test]
fn arithmetic_and_display_do_not_allocate() {
    let mut stack = StackBuf::<1024>::new();
    let a = Uint::<4>::from_limbs([0x1111, 0x2222, 0x3333, 0x4444]);
    let b = Uint::<4>::from_limbs([0x5555, 0x6666, 0x0001, 0]);
    let sa = Sint::<4>::from_i128(-123_456_789_012_345_678_901_234_567_890);
    let sb = Sint::<4>::from_i64(999_999_937);
    let wide = Uint::<33>::MAX;
    let swide = Sint::<33>::MIN;

    let a32 = Uint::<32>::from_limbs([0x9e37_79b9_7f4a_7c15; 32]);
    let b32 = Uint::<32>::from_limbs({
        let mut l = [0u64; 32];
        l[0] = 7;
        l[15] = 1u64 << 62;
        l
    });
    let a33 = Uint::<33>::MAX;
    let b33 = Uint::<33>::ONE.shl(1025).bitor(Uint::<33>::from_u64(19));
    let a64 = Uint::<64>::from_limbs([0xfeed_face_cafe_babe; 64]);
    let b64 = Uint::<64>::from_limbs({
        let mut l = [0u64; 64];
        l[0] = 13;
        l[31] = 1u64 << 61;
        l
    });
    let sa64 = Sint::<64>::MIN;
    let sdiv64 = Sint::<64>::from_i128(-999_999_937_000_000_001);

    assert_zero_alloc(|| {
        let _ = a.checked_add(b);
        let _ = a.checked_sub(b);
        let _ = a.widening_mul_to::<8>(b);
        let _ = a.checked_div_rem(b);
        let _ = a.checked_div_exact(b);
        let _ = a.isqrt();
        let _ = a.gcd(b);

        let _ = sa.checked_div_rem_floor(sb);
        let _ = sa.widening_mul::<8>(sb);
        let _ = sa.widening_mul_i64(-77);
        let _ = sa.unsigned_gcd(sb);

        let _ = a32.widening_mul(b32);
        let _ = a32.widening_square();
        let _ = a32.checked_div_rem(b32);
        let _ = a32.isqrt();
        let _ = a33.widening_mul(b33);
        let _ = a33.widening_square();
        let _ = a33.checked_div_rem(b33);
        let _ = a33.isqrt();
        let _ = a64.widening_mul(b64);
        let _ = a64.widening_square();
        let _ = a64.checked_div_rem(b64);
        let _ = a64.checked_div_exact(b64);
        let _ = a64.isqrt();
        let _ = sa64.checked_div_rem_trunc(sdiv64);

        stack.len = 0;
        write!(&mut stack, "{a}").unwrap();
        assert_ne!(stack.as_str(), "");

        stack.len = 0;
        write!(&mut stack, "{a:#x}").unwrap();
        assert!(stack.as_str().starts_with("0x"));

        stack.len = 0;
        write!(&mut stack, "{wide}").unwrap();
        assert!(stack.len > 630);

        stack.len = 0;
        write!(&mut stack, "{swide}").unwrap();
        assert!(stack.as_str().starts_with('-'));
    });
}
