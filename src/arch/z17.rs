//! IBM z17 (miscellaneous-instruction-extensions facility 4): `BDEPG` and
//! `BEXTG`.
//!
//! Unlike everyone else's, these work from the most significant end: `BEXTG`
//! packs the selected bits to the left, and `BDEPG` takes the bits to deposit
//! from the left. Shifting by `64 - popcount(mask)` converts between the two
//! conventions; this is also what GCC emits for `__builtin_bitcompressg` and
//! `__builtin_bitexpandg`.
//!
//! Each `asm!` block selects the z17 instruction set for itself with
//! `.machine`. A function with `#[target_feature]` would do it too, but such
//! a function is only inlined into code that has the feature, and this code
//! may be inlined into a crate built without it, as doctests are.

use core::arch::asm;

/// `64 - popcount(mask)`, modulo 64: an empty mask needs no shift because the
/// result is zero regardless.
#[inline(always)]
fn unused_bits(mask: u64) -> u32 {
    mask.count_ones().wrapping_neg() % u64::BITS
}

/// Deposit, as the crate expects it of a backend.
#[inline(always)]
pub fn pdep64(_: Hardware, x: u64, mask: u64) -> u64 {
    let result: u64;
    // SAFETY: the facility is enabled for the whole crate, so the CPU has
    // the instruction. It only reads and writes the registers named here.
    unsafe {
        asm!(
            ".machine push",
            ".machine z17",
            // Moves the high bits of `x` to the set bits of `mask`.
            "bdepg {result}, {x}, {mask}",
            ".machine pop",
            result = lateout(reg) result,
            x = in(reg) x << unused_bits(mask),
            mask = in(reg) mask,
            options(pure, nomem, nostack),
        );
    }
    result
}

/// Extract, as the crate expects it of a backend.
#[inline(always)]
pub fn pext64(_: Hardware, x: u64, mask: u64) -> u64 {
    let result: u64;
    // SAFETY: as in `pdep64`.
    unsafe {
        asm!(
            ".machine push",
            ".machine z17",
            // Moves the bits of `x` under `mask` to the high bits.
            "bextg {result}, {x}, {mask}",
            ".machine pop",
            result = lateout(reg) result,
            x = in(reg) x,
            mask = in(reg) mask,
            options(pure, nomem, nostack),
        );
    }
    result >> unused_bits(mask)
}

required_by_build!();
