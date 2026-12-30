//! x86 BMI2: `PDEP` and `PEXT` on general purpose registers.
//!
//! These functions enable BMI2 for themselves, so calling one is safe from
//! code that has BMI2 and `unsafe` from code that does not.

#[cfg(target_arch = "x86")]
use core::arch::x86::{_pdep_u32, _pext_u32};
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64::{_pdep_u32, _pdep_u64, _pext_u32, _pext_u64};

#[inline]
#[target_feature(enable = "bmi2")]
pub fn pdep32(x: u32, mask: u32) -> u32 {
    _pdep_u32(x, mask)
}

#[inline]
#[target_feature(enable = "bmi2")]
pub fn pext32(x: u32, mask: u32) -> u32 {
    _pext_u32(x, mask)
}

#[cfg(target_arch = "x86_64")]
#[inline]
#[target_feature(enable = "bmi2")]
pub fn pdep64(x: u64, mask: u64) -> u64 {
    _pdep_u64(x, mask)
}

#[cfg(target_arch = "x86_64")]
#[inline]
#[target_feature(enable = "bmi2")]
pub fn pext64(x: u64, mask: u64) -> u64 {
    _pext_u64(x, mask)
}

// 32-bit x86 has no 64-bit form, so do one half of the mask at a time.

#[cfg(target_arch = "x86")]
#[inline]
#[target_feature(enable = "bmi2")]
pub fn pdep64(x: u64, mask: u64) -> u64 {
    let (mask_lo, mask_hi) = (mask as u32, (mask >> 32) as u32);
    // The low half of the mask can use up all 32 low bits of `x`, or more
    // than that if it is full, so shift as `u64`.
    let x_hi = (x >> mask_lo.count_ones()) as u32;
    u64::from(_pdep_u32(x as u32, mask_lo)) | u64::from(_pdep_u32(x_hi, mask_hi)) << 32
}

#[cfg(target_arch = "x86")]
#[inline]
#[target_feature(enable = "bmi2")]
pub fn pext64(x: u64, mask: u64) -> u64 {
    let (mask_lo, mask_hi) = (mask as u32, (mask >> 32) as u32);
    let lo = _pext_u32(x as u32, mask_lo);
    let hi = _pext_u32((x >> 32) as u32, mask_hi);
    u64::from(lo) | u64::from(hi) << mask_lo.count_ones()
}
