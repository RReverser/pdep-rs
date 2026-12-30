//! AArch64 SVE2 bit permutation extension: `BDEP` and `BEXT`.
//!
//! These are vector instructions, and Rust's SVE intrinsics are not stable,
//! so move the operands into the lowest 64-bit lane of two vector registers
//! by hand. The instructions work on each lane separately, so whatever the
//! other lanes hold does not matter.

use core::arch::asm;

// The instructions sit in functions that enable the feature themselves, so
// that they still assemble when inlined into a crate built without it, as
// doctests are.

/// `BDEP` on the low 64 bits of two vector registers.
#[inline]
#[target_feature(enable = "sve2-bitperm")]
fn bdep(x: u64, mask: u64) -> u64 {
    let result: u64;
    // SAFETY: the instruction only touches the two registers named here.
    unsafe {
        asm!(
            "bdep z16.d, z16.d, z17.d",
            inout("v16") x => result,
            in("v17") mask,
            options(pure, nomem, nostack, preserves_flags),
        );
    }
    result
}

/// `BEXT` on the low 64 bits of two vector registers.
#[inline]
#[target_feature(enable = "sve2-bitperm")]
fn bext(x: u64, mask: u64) -> u64 {
    let result: u64;
    // SAFETY: as in `bdep`.
    unsafe {
        asm!(
            "bext z16.d, z16.d, z17.d",
            inout("v16") x => result,
            in("v17") mask,
            options(pure, nomem, nostack, preserves_flags),
        );
    }
    result
}

/// Deposit, as the crate expects it of a backend.
#[inline(always)]
pub fn pdep64(_: Hardware, x: u64, mask: u64) -> u64 {
    // SAFETY: `sve2-bitperm` is enabled for the whole crate.
    unsafe { bdep(x, mask) }
}

/// Extract, as the crate expects it of a backend.
#[inline(always)]
pub fn pext64(_: Hardware, x: u64, mask: u64) -> u64 {
    // SAFETY: `sve2-bitperm` is enabled for the whole crate.
    unsafe { bext(x, mask) }
}

required_by_build!();
