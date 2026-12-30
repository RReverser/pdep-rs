//! IBM z17 (miscellaneous-instruction-extensions facility 4): `BDEPG` and
//! `BEXTG`.
//!
//! Unlike everyone else's, these work from the most significant end: `BEXTG`
//! packs the selected bits to the left, and `BDEPG` takes the bits to deposit
//! from the left. Shifting by `64 - popcount(mask)` converts between the two
//! conventions; this is also what GCC emits for `__builtin_bitcompressg` and
//! `__builtin_bitexpandg`.

use core::arch::asm;

pub(crate) fn backend() -> &'static str {
    "z17"
}

/// `64 - popcount(mask)`, modulo 64: an empty mask needs no shift because the
/// result is zero regardless.
#[inline(always)]
fn unused_bits(mask: u64) -> u32 {
    mask.count_ones().wrapping_neg() % u64::BITS
}

// The instructions sit in functions that enable the facility themselves, so
// that they still assemble when inlined into a crate built without it, as
// doctests are.

#[inline]
#[target_feature(enable = "miscellaneous-extensions-4")]
unsafe fn bdepg(x: u64, mask: u64) -> u64 {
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

#[inline]
#[target_feature(enable = "miscellaneous-extensions-4")]
unsafe fn bextg(x: u64, mask: u64) -> u64 {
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

#[inline(always)]
fn pdep64(x: u64, mask: u64) -> u64 {
    // SAFETY: the facility is enabled for the whole crate.
    unsafe { bdepg(x << unused_bits(mask), mask) }
}

#[inline(always)]
fn pext64(x: u64, mask: u64) -> u64 {
    // SAFETY: the facility is enabled for the whole crate.
    unsafe { bextg(x, mask) >> unused_bits(mask) }
}

#[inline(always)]
fn pdep32(x: u32, mask: u32) -> u32 {
    pdep64(x.into(), mask.into()) as u32
}

#[inline(always)]
fn pext32(x: u32, mask: u32) -> u32 {
    pext64(x.into(), mask.into()) as u32
}

hardware_api!();
