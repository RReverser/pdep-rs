//! AArch64 SVE2 bit permutation extension: `BDEP` and `BEXT`.
//!
//! These are vector instructions, and Rust's SVE intrinsics are not stable,
//! so move the operands into the lowest 64-bit lane of two vector registers
//! by hand. The instructions work on each lane separately, so whatever the
//! other lanes hold does not matter.
//!
//! Each `asm!` block enables the extension for itself with
//! `.arch_extension`. A function with `#[target_feature]` would do it too,
//! but such a function is only inlined into code that has the feature, and
//! this code may be inlined into a crate built without it, as doctests are.

use core::arch::asm;

/// Deposit, as the crate expects it of a backend.
#[inline(always)]
pub fn pdep64(_: Hardware, x: u64, mask: u64) -> u64 {
    let result: u64;
    // SAFETY: `sve2-bitperm` is enabled for the whole crate, so the CPU has
    // the instruction. It only touches the two registers named here.
    unsafe {
        asm!(
            ".arch_extension sve2-bitperm",
            "bdep z16.d, z16.d, z17.d",
            inout("v16") x => result,
            in("v17") mask,
            options(pure, nomem, nostack, preserves_flags),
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
            ".arch_extension sve2-bitperm",
            "bext z16.d, z16.d, z17.d",
            inout("v16") x => result,
            in("v17") mask,
            options(pure, nomem, nostack, preserves_flags),
        );
    }
    result
}

required_by_build!();
