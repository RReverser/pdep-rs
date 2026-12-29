//! x86 where BMI2 has to be decided at run time: either the build does not
//! require it, or the build may run on the AMD processors that have it only
//! as slow microcode (everything before Zen 3). There a prepared mask is the
//! software table, so that it is useful either way.

use core::sync::atomic::{AtomicU8, Ordering};

#[path = "bmi2_raw.rs"]
mod raw;

const UNKNOWN: u8 = 0;
const SOFTWARE: u8 = 1;
const FAST: u8 = 2;

/// Whether to use the instructions on this CPU, once known.
///
/// A relaxed load is an ordinary read of the byte; the atomic type only
/// makes it sound to race with the store in [`detect`], which always stores
/// the same value.
static CHOICE: AtomicU8 = AtomicU8::new(UNKNOWN);

#[inline(always)]
fn choice() -> u8 {
    CHOICE.load(Ordering::Relaxed)
}

/// Whether this CPU has BMI2 and executes it natively.
#[inline]
fn fast() -> bool {
    match choice() {
        FAST => true,
        UNKNOWN => detect(),
        _ => false,
    }
}

#[cold]
#[inline(never)]
fn detect() -> bool {
    let fast = fast_bmi2();
    CHOICE.store(if fast { FAST } else { SOFTWARE }, Ordering::Relaxed);
    fast
}

/// CPUID is not available inside an SGX enclave, so trust the build.
#[cfg(target_env = "sgx")]
fn fast_bmi2() -> bool {
    cfg!(target_feature = "bmi2")
}

#[cfg(not(target_env = "sgx"))]
fn fast_bmi2() -> bool {
    #[cfg(target_arch = "x86")]
    use core::arch::x86::{__cpuid, __cpuid_count};
    #[cfg(target_arch = "x86_64")]
    use core::arch::x86_64::{__cpuid, __cpuid_count};

    // SAFETY: every CPU Rust's x86 targets support has CPUID. (Newer
    // compilers know that and don't need the `unsafe`.)
    #[allow(unused_unsafe)]
    let (vendor, version, extended) = unsafe {
        let vendor = __cpuid(0);
        if vendor.eax < 7 {
            return false;
        }
        (vendor, __cpuid(1).eax, __cpuid_count(7, 0).ebx)
    };

    if extended & 1 << 8 == 0 {
        return false;
    }

    // "AuthenticAMD" and "HygonGenuine"; Hygon's processors derive from the
    // first Zen.
    let amd = [0x6874_7541, 0x6974_6E65, 0x444D_4163];
    let hygon = [0x6F67_7948, 0x6E65_476E, 0x656E_6975];
    let vendor = [vendor.ebx, vendor.edx, vendor.ecx];
    let mut family = version >> 8 & 0xF;
    if family == 0xF {
        family += version >> 20 & 0xFF;
    }
    // Zen 3 is family 19h.
    !((vendor == amd || vendor == hygon) && family < 0x19)
}

pub(crate) fn backend() -> crate::Backend {
    if fast() {
        crate::Backend::Bmi2
    } else {
        crate::Backend::Software
    }
}

macro_rules! width {
    ($w:ident, $T:ty, $Via:ty, $pdep:ident, $pext:ident) => {
        pub(crate) mod $w {
            use super::{FAST, UNKNOWN, choice, detect, fast, raw};
            use crate::soft::$w as soft;

            pub type P = soft::Table;

            #[inline]
            pub const fn prep(mask: $T) -> P {
                soft::prep(mask)
            }

            /// A CPU with fast BMI2 never looks at the table, and that
            /// can't change while the program runs.
            #[inline]
            pub fn prep_runtime(mask: $T) -> P {
                if fast() {
                    soft::unprepared(mask)
                } else {
                    soft::prep_fast(mask)
                }
            }

            #[inline(always)]
            pub const fn mask(p: &P) -> $T {
                p.mask
            }

            // The table may be the empty one from `prep_runtime`.

            #[inline]
            pub const fn soft_pdep(p: &P, x: $T) -> $T {
                soft::pdep(&soft::prep(p.mask), x)
            }

            #[inline]
            pub const fn soft_pext(p: &P, x: $T) -> $T {
                soft::pext(&soft::prep(p.mask), x)
            }

            // Each operation inlines only what is worth having in every
            // caller: the check, the instruction (a call to it, if the build
            // doesn't have BMI2) and, for a prepared mask, the table. The
            // rest is a call.

            #[inline(always)]
            pub fn pdep(p: &P, x: $T) -> $T {
                match choice() {
                    // SAFETY: `detect` found BMI2.
                    FAST => unsafe { raw::$pdep(x as $Via, p.mask as $Via) as $T },
                    UNKNOWN => undecided_pdep(p, x),
                    _ => soft::pdep(p, x),
                }
            }

            #[inline(always)]
            pub fn pext(p: &P, x: $T) -> $T {
                match choice() {
                    // SAFETY: `detect` found BMI2.
                    FAST => unsafe { raw::$pext(x as $Via, p.mask as $Via) as $T },
                    UNKNOWN => undecided_pext(p, x),
                    _ => soft::pext(p, x),
                }
            }

            #[cold]
            #[inline(never)]
            fn undecided_pdep(p: &P, x: $T) -> $T {
                detect();
                pdep(p, x)
            }

            #[cold]
            #[inline(never)]
            fn undecided_pext(p: &P, x: $T) -> $T {
                detect();
                pext(p, x)
            }

            #[inline(always)]
            pub fn pdep_once(x: $T, mask: $T) -> $T {
                if choice() == FAST {
                    // SAFETY: `detect` found BMI2.
                    unsafe { raw::$pdep(x as $Via, mask as $Via) as $T }
                } else {
                    other_pdep_once(x, mask)
                }
            }

            #[inline(always)]
            pub fn pext_once(x: $T, mask: $T) -> $T {
                if choice() == FAST {
                    // SAFETY: `detect` found BMI2.
                    unsafe { raw::$pext(x as $Via, mask as $Via) as $T }
                } else {
                    other_pext_once(x, mask)
                }
            }

            /// The CPU is not known to have fast BMI2: either that is yet to
            /// be found out, or it doesn't.
            #[inline(never)]
            fn other_pdep_once(x: $T, mask: $T) -> $T {
                if fast() {
                    // SAFETY: `fast` found BMI2.
                    unsafe { raw::$pdep(x as $Via, mask as $Via) as $T }
                } else {
                    soft::pdep(&soft::prep_fast(mask), x)
                }
            }

            /// See [`other_pdep_once`].
            #[inline(never)]
            fn other_pext_once(x: $T, mask: $T) -> $T {
                if fast() {
                    // SAFETY: `fast` found BMI2.
                    unsafe { raw::$pext(x as $Via, mask as $Via) as $T }
                } else {
                    soft::pext(&soft::prep_fast(mask), x)
                }
            }
        }
    };
}

width!(w8, u8, u32, pdep32, pext32);
width!(w16, u16, u32, pdep32, pext32);
width!(w32, u32, u32, pdep32, pext32);
width!(w64, u64, u64, pdep64, pext64);
