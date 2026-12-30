//! IBM z17 (miscellaneous-instruction-extensions facility 4): `BDEPG` and
//! `BEXTG`.
//!
//! Unlike everyone else's, these work from the most significant end: `BEXTG`
//! packs the selected bits to the left, and `BDEPG` takes the bits to deposit
//! from the left. Shifting by `64 - popcount(mask)` converts between the two
//! conventions; this is also what GCC emits for `__builtin_bitcompressg` and
//! `__builtin_bitexpandg`.

use core::arch::asm;

/// `64 - popcount(mask)`, modulo 64: an empty mask needs no shift because the
/// result is zero regardless.
#[inline(always)]
fn unused_bits(mask: u64) -> u32 {
    mask.count_ones().wrapping_neg() % u64::BITS
}

// The instructions sit in functions that enable the facility themselves, so
// that they still assemble when inlined into a crate built without it, as
// doctests are.

/// `BDEPG`: moves the high bits of `x` to the set bits of `mask`.
#[inline]
#[target_feature(enable = "miscellaneous-extensions-4")]
fn bdepg(x: u64, mask: u64) -> u64 {
    let result: u64;
    // SAFETY: the instruction only reads and writes the registers named
    // here.
    unsafe {
        asm!(
            "bdepg {result}, {x}, {mask}",
            result = lateout(reg) result,
            x = in(reg) x,
            mask = in(reg) mask,
            options(pure, nomem, nostack),
        );
    }
    result
}

/// `BEXTG`: moves the bits of `x` under `mask` to the high bits.
#[inline]
#[target_feature(enable = "miscellaneous-extensions-4")]
fn bextg(x: u64, mask: u64) -> u64 {
    let result: u64;
    // SAFETY: as in `bdepg`.
    unsafe {
        asm!(
            "bextg {result}, {x}, {mask}",
            result = lateout(reg) result,
            x = in(reg) x,
            mask = in(reg) mask,
            options(pure, nomem, nostack),
        );
    }
    result
}

/// Deposit, as the crate expects it of a backend.
#[inline(always)]
pub fn pdep64(_: Hardware, x: u64, mask: u64) -> u64 {
    // SAFETY: the facility is enabled for the whole crate.
    unsafe { bdepg(x << unused_bits(mask), mask) }
}

/// Extract, as the crate expects it of a backend.
#[inline(always)]
pub fn pext64(_: Hardware, x: u64, mask: u64) -> u64 {
    // SAFETY: the facility is enabled for the whole crate.
    unsafe { bextg(x, mask) >> unused_bits(mask) }
}

required_by_build!();
