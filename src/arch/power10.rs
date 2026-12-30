//! PowerPC ISA 3.1 (Power10): `PDEPD` and `PEXTD` on general purpose
//! registers.

use core::arch::asm;

/// Deposit, as the crate expects it of a backend.
#[inline(always)]
pub fn pdep64(_: Hardware, x: u64, mask: u64) -> u64 {
    let result: u64;
    // SAFETY: the user promised a Power10 target; the instruction only reads
    // and writes the registers named here.
    unsafe {
        asm!(
            "pdepd {result}, {x}, {mask}",
            result = lateout(reg) result,
            x = in(reg) x,
            mask = in(reg) mask,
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
            "pextd {result}, {x}, {mask}",
            result = lateout(reg) result,
            x = in(reg) x,
            mask = in(reg) mask,
            options(pure, nomem, nostack, preserves_flags),
        );
    }
    result
}

required_by_build!();
