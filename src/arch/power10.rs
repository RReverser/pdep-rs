//! PowerPC ISA 3.1 (Power10): `PDEPD` and `PEXTD` on general purpose
//! registers.

use core::arch::asm;

pub(crate) fn backend() -> crate::Backend {
    crate::Backend::Power10
}

#[inline(always)]
fn pdep64(x: u64, mask: u64) -> u64 {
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

#[inline(always)]
fn pext64(x: u64, mask: u64) -> u64 {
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

#[inline(always)]
fn pdep32(x: u32, mask: u32) -> u32 {
    pdep64(x.into(), mask.into()) as u32
}

#[inline(always)]
fn pext32(x: u32, mask: u32) -> u32 {
    pext64(x.into(), mask.into()) as u32
}

hardware_api!();
