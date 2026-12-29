//! AArch64 SVE2 bit permutation extension: `BDEP` and `BEXT`.
//!
//! These are vector instructions, and Rust's SVE intrinsics are not stable,
//! so move the operands into the lowest 64-bit lane of two vector registers
//! by hand. The instructions work on each lane separately, so whatever the
//! other lanes hold does not matter.

use core::arch::asm;

pub(crate) fn backend() -> crate::Backend {
    crate::Backend::Sve2
}

#[inline(always)]
fn pdep64(x: u64, mask: u64) -> u64 {
    let result: u64;
    // SAFETY: `sve2-bitperm` is enabled for the whole crate, and the
    // instruction only touches the two registers named here.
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

#[inline(always)]
fn pext64(x: u64, mask: u64) -> u64 {
    let result: u64;
    // SAFETY: as in `pdep64`.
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

#[inline(always)]
fn pdep32(x: u32, mask: u32) -> u32 {
    pdep64(x.into(), mask.into()) as u32
}

#[inline(always)]
fn pext32(x: u32, mask: u32) -> u32 {
    pext64(x.into(), mask.into()) as u32
}

hardware_api!();
