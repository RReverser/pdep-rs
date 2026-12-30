//! x86 where BMI2 has to be decided at run time: either the build does not
//! require it, or the build may run on the AMD processors that have it only
//! as slow microcode (everything before Zen 3).

use core::sync::atomic::{AtomicU8, Ordering};

#[path = "bmi2_raw.rs"]
mod raw;

/// Proof that this CPU has BMI2 and executes it natively. Only [`cpu`] and
/// [`detect`] make one.
#[derive(Clone, Copy, Debug)]
pub struct Bmi2(());

macro_rules! instructions {
    ($($name:ident: $T:ty;)*) => {
        impl Bmi2 {$(
            #[inline(always)]
            fn $name(self, x: $T, mask: $T) -> $T {
                // SAFETY: a `Bmi2` exists only on a CPU found to have BMI2.
                unsafe { raw::$name(x, mask) }
            }
        )*}
    };
}

instructions! {
    pdep32: u32;
    pext32: u32;
    pdep64: u64;
    pext64: u64;
}

enum Cpu {
    /// Not looked at yet.
    Unknown,
    Fast(Bmi2),
    Slow,
}

const UNKNOWN: u8 = 0;
const FAST: u8 = 1;
const SLOW: u8 = 2;

/// What [`detect`] found, once it has run.
///
/// A relaxed load is an ordinary read of the byte; the atomic type only
/// makes it sound to race with the store in [`detect`], which always stores
/// the same value.
static CPU: AtomicU8 = AtomicU8::new(UNKNOWN);

#[inline(always)]
fn cpu() -> Cpu {
    match CPU.load(Ordering::Relaxed) {
        UNKNOWN => Cpu::Unknown,
        FAST => Cpu::Fast(Bmi2(())),
        _ => Cpu::Slow,
    }
}

/// [`cpu`], looking at the CPU if that hasn't happened yet.
#[inline(always)]
fn bmi2() -> Option<Bmi2> {
    match cpu() {
        Cpu::Unknown => detect(),
        Cpu::Fast(bmi2) => Some(bmi2),
        Cpu::Slow => None,
    }
}

#[cold]
#[inline(never)]
fn detect() -> Option<Bmi2> {
    let fast = has_fast_bmi2();
    CPU.store(if fast { FAST } else { SLOW }, Ordering::Relaxed);
    fast.then_some(Bmi2(()))
}

/// CPUID is not available inside an SGX enclave, so trust the build.
#[cfg(target_env = "sgx")]
fn has_fast_bmi2() -> bool {
    cfg!(target_feature = "bmi2")
}

#[cfg(not(target_env = "sgx"))]
fn has_fast_bmi2() -> bool {
    #[cfg(target_arch = "x86")]
    use core::arch::x86::{__cpuid, __cpuid_count};
    #[cfg(target_arch = "x86_64")]
    use core::arch::x86_64::{__cpuid, __cpuid_count};

    let vendor = __cpuid(0);
    if vendor.eax < 7 {
        return false;
    }
    let version = __cpuid(1).eax;
    let extended = __cpuid_count(7, 0).ebx;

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

macro_rules! width {
    ($w:ident, $T:ty, $Via:ty, $pdep:ident, $pext:ident) => {
        pub(crate) mod $w {
            use super::{Bmi2, bmi2};
            use crate::sealed::SealedWord;
            use crate::soft::$w as soft;

            #[derive(Clone, Copy, Debug)]
            pub enum P {
                /// Made at run time on a CPU that has fast BMI2.
                Hardware(Bmi2, $T),
                /// Made at compile time, or on a CPU without fast BMI2.
                Table(soft::Table),
            }

            // Not derived: a mask made at compile time and one made at run
            // time are different variants on a CPU with fast BMI2, and must
            // still be equal if their bits are.

            impl PartialEq for P {
                #[inline]
                fn eq(&self, other: &Self) -> bool {
                    <$T>::mask_of(self) == <$T>::mask_of(other)
                }
            }

            impl Eq for P {}

            impl core::hash::Hash for P {
                #[inline]
                fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
                    <$T>::mask_of(self).hash(state);
                }
            }

            #[inline(always)]
            pub const fn from_table(table: &soft::Table) -> P {
                P::Table(*table)
            }

            #[inline(always)]
            fn hardware_pdep(bmi2: Bmi2, x: $T, mask: $T) -> $T {
                bmi2.$pdep(x as $Via, mask as $Via) as $T
            }

            #[inline(always)]
            fn hardware_pext(bmi2: Bmi2, x: $T, mask: $T) -> $T {
                bmi2.$pext(x as $Via, mask as $Via) as $T
            }

            // Everything is inlined, so that a mask made and used in one
            // place needs no memory, and the compiler can see which kind it
            // is. The only call is the one that looks at the CPU, which
            // happens once.

            impl SealedWord for $T {
                type Prepared = P;

                #[inline(always)]
                fn prepare(mask: Self) -> P {
                    match bmi2() {
                        Some(bmi2) => P::Hardware(bmi2, mask),
                        None => P::Table(soft::prep_fast(mask)),
                    }
                }

                #[inline(always)]
                fn mask_of(p: &P) -> Self {
                    match p {
                        P::Hardware(_, mask) => *mask,
                        P::Table(table) => table.mask,
                    }
                }

                #[inline(always)]
                fn deposit_prepared(p: &P, x: Self) -> Self {
                    match p {
                        P::Hardware(bmi2, mask) => hardware_pdep(*bmi2, x, *mask),
                        P::Table(table) => match bmi2() {
                            Some(bmi2) => hardware_pdep(bmi2, x, table.mask),
                            None => soft::pdep(table, x),
                        },
                    }
                }

                #[inline(always)]
                fn extract_prepared(p: &P, x: Self) -> Self {
                    match p {
                        P::Hardware(bmi2, mask) => hardware_pext(*bmi2, x, *mask),
                        P::Table(table) => match bmi2() {
                            Some(bmi2) => hardware_pext(bmi2, x, table.mask),
                            None => soft::pext(table, x),
                        },
                    }
                }
            }
        }
    };
}

width!(w8, u8, u32, pdep32, pext32);
width!(w16, u16, u32, pdep32, pext32);
width!(w32, u32, u32, pdep32, pext32);
width!(w64, u64, u64, pdep64, pext64);
