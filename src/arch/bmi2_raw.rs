//! x86 BMI2: `PDEP` and `PEXT` on general purpose registers.
//!
//! Everything here is `unsafe` only in that it needs BMI2.

// The intrinsics are safe to call from here on newer compilers.
#![allow(unused_unsafe)]

#[cfg(target_arch = "x86")]
use core::arch::x86::{_pdep_u32, _pext_u32};
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64::{_pdep_u32, _pdep_u64, _pext_u32, _pext_u64};

#[inline]
#[target_feature(enable = "bmi2")]
pub unsafe fn pdep32(x: u32, mask: u32) -> u32 {
    unsafe { _pdep_u32(x, mask) }
}

#[inline]
#[target_feature(enable = "bmi2")]
pub unsafe fn pext32(x: u32, mask: u32) -> u32 {
    unsafe { _pext_u32(x, mask) }
}

#[cfg(target_arch = "x86_64")]
#[inline]
#[target_feature(enable = "bmi2")]
pub unsafe fn pdep64(x: u64, mask: u64) -> u64 {
    unsafe { _pdep_u64(x, mask) }
}

#[cfg(target_arch = "x86_64")]
#[inline]
#[target_feature(enable = "bmi2")]
pub unsafe fn pext64(x: u64, mask: u64) -> u64 {
    unsafe { _pext_u64(x, mask) }
}

// 32-bit x86 has no 64-bit form, so do one half of the mask at a time.

#[cfg(target_arch = "x86")]
#[inline]
#[target_feature(enable = "bmi2")]
pub unsafe fn pdep64(x: u64, mask: u64) -> u64 {
    let (mask_lo, mask_hi) = (mask as u32, (mask >> 32) as u32);
    // The low half of the mask can use up all 32 low bits of `x`, or more
    // than that if it is full, so shift as `u64`.
    let x_hi = (x >> mask_lo.count_ones()) as u32;
    unsafe { u64::from(_pdep_u32(x as u32, mask_lo)) | u64::from(_pdep_u32(x_hi, mask_hi)) << 32 }
}

#[cfg(target_arch = "x86")]
#[inline]
#[target_feature(enable = "bmi2")]
pub unsafe fn pext64(x: u64, mask: u64) -> u64 {
    let (mask_lo, mask_hi) = (mask as u32, (mask >> 32) as u32);
    let lo = unsafe { _pext_u32(x as u32, mask_lo) };
    let hi = unsafe { _pext_u32((x >> 32) as u32, mask_hi) };
    u64::from(lo) | u64::from(hi) << mask_lo.count_ones()
}
