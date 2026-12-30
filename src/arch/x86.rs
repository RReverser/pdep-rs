//! The backend for x86 and x86-64: BMI2 `PDEP` and `PEXT`.
//!
//! Not every CPU with BMI2 is fast at it. AMD processors before Zen 3 have
//! the instructions only as microcode, which is slower than the software
//! implementation. So the instructions are used only on a CPU that has BMI2
//! and is not one of those.
//!
//! Some builds can only run on such a CPU. There a mask is just the mask.
//! In every other build, the `detect` module asks the CPU.

/// Proof that this CPU has BMI2 and executes it natively.
///
/// Only two places make one: the build that requires such a CPU, and
/// the `detect` module after it has asked the CPU.
#[derive(Clone, Copy, Debug)]
pub struct Hardware(());

/// Proof that this CPU has PCLMULQDQ, the carry-less multiplication, and
/// is fast at it. The software implementation makes its tables faster with
/// it.
///
/// The first CPUs with PCLMULQDQ run it as many micro-operations, which is
/// slower than the shifts that it replaces. Every CPU with AVX2 is fast at
/// it, and so are the small Intel cores with the SHA extensions and no
/// AVX2. So one of the two is the test, although nothing here uses them.
/// AMD's family 16h (Jaguar and Puma) has neither and is fast too, which
/// only the run-time check can tell.
///
/// Only [`Clmul::get`] makes one.
#[derive(Clone, Copy, Debug)]
pub struct Clmul(());

impl Clmul {
    /// Returns the proof. This build requires a CPU that is fast at
    /// PCLMULQDQ.
    #[cfg(all(
        target_feature = "pclmulqdq",
        any(target_feature = "avx2", target_feature = "sha")
    ))]
    #[inline(always)]
    pub fn get() -> Option<Self> {
        Some(Self(()))
    }

    /// Returns the proof if this CPU is fast at PCLMULQDQ. The first call
    /// asks the CPU. Every later call reads and compares one byte.
    #[cfg(not(all(
        target_feature = "pclmulqdq",
        any(target_feature = "avx2", target_feature = "sha")
    )))]
    #[inline(always)]
    pub fn get() -> Option<Self> {
        use core::sync::atomic::{AtomicU8, Ordering};

        /// [`CPU`] before [`detect`] has run.
        const UNKNOWN: u8 = 0;
        /// [`CPU`] on a CPU that is fast at PCLMULQDQ.
        const PRESENT: u8 = 1;
        /// [`CPU`] on any other CPU.
        const ABSENT: u8 = 2;

        /// What [`detect`] found, once it has run.
        ///
        /// A relaxed load is an ordinary read of the byte. The atomic type
        /// only makes it sound to race with the store in [`detect`], which
        /// always stores the same value.
        static CPU: AtomicU8 = AtomicU8::new(UNKNOWN);

        /// Asks the CPU and remembers the answer in [`CPU`].
        #[cold]
        #[inline(never)]
        fn detect() -> Option<Clmul> {
            #[cfg(target_arch = "x86")]
            use core::arch::x86::{__cpuid, __cpuid_count};
            #[cfg(target_arch = "x86_64")]
            use core::arch::x86_64::{__cpuid, __cpuid_count};

            // CPUID is not available inside an SGX enclave, so trust the
            // build, which does not require the features.
            let present = !cfg!(target_env = "sgx") && {
                let vendor = __cpuid(0);
                let version = __cpuid(1);
                // "AuthenticAMD", with the base family 0xF and the extended
                // family 7.
                let family_16h = [vendor.ebx, vendor.edx, vendor.ecx]
                    == [0x6874_7541, 0x6974_6E65, 0x444D_4163]
                    && version.eax & 0x0FF0_0F00 == 0x0070_0F00;
                // Bit 1 of leaf 1 is PCLMULQDQ, and bits 5 and 29 of leaf 7
                // are AVX2 and SHA.
                version.ecx & 1 << 1 != 0
                    && (family_16h
                        || vendor.eax >= 7 && __cpuid_count(7, 0).ebx & (1 << 5 | 1 << 29) != 0)
            };
            CPU.store(if present { PRESENT } else { ABSENT }, Ordering::Relaxed);
            present.then_some(Clmul(()))
        }

        match CPU.load(Ordering::Relaxed) {
            PRESENT => Some(Self(())),
            ABSENT => None,
            _ => detect(),
        }
    }
}

/// The instructions, in functions that enable BMI2 for themselves. Calling
/// one is safe from code that has BMI2 and `unsafe` from code that does
/// not.
///
/// This is for a build that requires BMI2. There, the compiler puts the
/// instruction where the call is, and works out a call with known values.
#[cfg(target_feature = "bmi2")]
mod bmi2 {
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
}

/// Defines the instructions that have a register of their width, each as
/// the function `$intrinsic` of [`bmi2`], for a build that requires BMI2.
#[cfg(target_feature = "bmi2")]
macro_rules! instructions {
    ($($name:ident: $X:ty, $T:ty, $intrinsic:ident, $instruction:literal, $register:literal;)*) => {$(
        #[inline(always)]
        pub fn $name(_: Hardware, x: $X, mask: $T) -> $T {
            // SAFETY: this build requires BMI2.
            unsafe { bmi2::$intrinsic(x.into(), mask) }
        }
    )*};
}

/// Defines the instructions that have a register of their width, each
/// written out.
///
/// This is for two cases:
///
/// - A build that does not require BMI2. There, the compiler cannot put an
///   intrinsic where the call is: it has to call a function that enables
///   BMI2. An instruction that is written out has no such limit.
/// - A value narrower than the register, in every build. An intrinsic
///   takes the value widened with zeros, which costs an instruction.
///
/// The value is an `$X`, in a register of the width of `$T` as it is.
/// If `$X` is narrower, the rest of the register can hold anything: both
/// instructions read no bit of the value above the highest bit of the
/// mask.
macro_rules! written_out {
    ($($name:ident: $X:ty, $T:ty, $intrinsic:ident, $instruction:literal, $register:literal;)*) => {$(
        #[inline(always)]
        pub fn $name(_: Hardware, x: $X, mask: $T) -> $T {
            // The mask has no bit above the width of the value.
            debug_assert!(mask <= <$T>::from(<$X>::MAX));
            let result: $T;
            // SAFETY: a `Hardware` exists only on a CPU found to have
            // BMI2; the instruction only reads and writes the registers.
            unsafe {
                core::arch::asm!(
                    concat!(
                        $instruction,
                        " {result", $register, "}, {x", $register, "}, {mask", $register, "}"
                    ),
                    result = lateout(reg) result,
                    x = in(reg) x,
                    mask = in(reg) mask,
                    // Not `pure`: that would let the compiler run the
                    // instruction where the code does not, which may be
                    // before the check of the CPU.
                    options(nomem, nostack, preserves_flags),
                );
            }
            result
        }
    )*};
}

/// Without BMI2 in the build, every instruction is written out.
#[cfg(not(target_feature = "bmi2"))]
macro_rules! instructions {
    ($($entries:tt)*) => {
        written_out! { $($entries)* }
    };
}

/// Defines the instructions for an 8-bit value, each written out.
///
/// The compiler puts no 8-bit value in a register that it picks for a
/// 32-bit instruction, so the value is in AL, and the instruction reads
/// EAX. The rest of EAX can hold anything, as in `written_out!`.
macro_rules! byte_instructions {
    ($($name:ident: $instruction:literal;)*) => {$(
        #[inline(always)]
        pub fn $name(_: Hardware, x: u8, mask: u32) -> u32 {
            // The mask has no bit above the width of the value.
            debug_assert!(mask <= u32::from(u8::MAX));
            let result: u32;
            // SAFETY: a `Hardware` exists only on a CPU found to have
            // BMI2; the instruction only reads and writes the registers.
            unsafe {
                core::arch::asm!(
                    concat!($instruction, " {result:e}, eax, {mask:e}"),
                    result = lateout(reg) result,
                    in("al") x,
                    mask = in(reg) mask,
                    // Not `pure`, as in `written_out!`.
                    options(nomem, nostack, preserves_flags),
                );
            }
            result
        }
    )*};
}

byte_instructions! {
    pdep8: "pdep";
    pext8: "pext";
}

written_out! {
    pdep16: u16, u32, pdep32, "pdep", ":e";
    pext16: u16, u32, pext32, "pext", ":e";
}

instructions! {
    pdep32: u32, u32, pdep32, "pdep", ":e";
    pext32: u32, u32, pext32, "pext", ":e";
}

#[cfg(target_arch = "x86_64")]
instructions! {
    pdep64: u64, u64, pdep64, "pdep", "";
    pext64: u64, u64, pext64, "pext", "";
}

/// 32-bit x86 has no 64-bit form, so this does one half of the mask at a
/// time.
#[cfg(target_arch = "x86")]
#[inline(always)]
pub fn pdep64(hardware: Hardware, x: u64, mask: u64) -> u64 {
    let (mask_lo, mask_hi) = (mask as u32, (mask >> 32) as u32);
    let x_hi = crate::soft::w64::high_half(x, count_ones32(hardware, mask_lo));
    u64::from(pdep32(hardware, x as u32, mask_lo))
        | u64::from(pdep32(hardware, x_hi, mask_hi)) << 32
}

/// 32-bit x86 has no 64-bit form, so this does one half of the mask at a
/// time.
#[cfg(target_arch = "x86")]
#[inline(always)]
pub fn pext64(hardware: Hardware, x: u64, mask: u64) -> u64 {
    let (mask_lo, mask_hi) = (mask as u32, (mask >> 32) as u32);
    let lo = pext32(hardware, x as u32, mask_lo);
    let hi = pext32(hardware, (x >> 32) as u32, mask_hi);
    crate::soft::w64::join(lo, hi, count_ones32(hardware, mask_lo))
}

/// Defines the counts of set bits for a build that requires POPCNT, or
/// that has a `Hardware` without asking the CPU: the compiler's own.
#[cfg(any(
    target_feature = "popcnt",
    all(
        target_feature = "bmi2",
        any(
            target_feature = "vaes",
            target_feature = "vpclmulqdq",
            target_feature = "avx512f"
        )
    )
))]
macro_rules! counts {
    ($($name:ident: $T:ty, $register:literal;)*) => {$(
        /// Returns the number of set bits of `x`.
        #[inline(always)]
        pub fn $name(_: Hardware, x: $T) -> u32 {
            x.count_ones()
        }
    )*};
}

/// Defines the counts of set bits with POPCNT written out.
///
/// This is for a build that does not require POPCNT. There, the compiler
/// counts with a dozen instructions, on every call that puts two halves
/// together.
#[cfg(not(any(
    target_feature = "popcnt",
    all(
        target_feature = "bmi2",
        any(
            target_feature = "vaes",
            target_feature = "vpclmulqdq",
            target_feature = "avx512f"
        )
    )
)))]
macro_rules! counts {
    ($($name:ident: $T:ty, $register:literal;)*) => {$(
        /// Returns the number of set bits of `x`.
        #[inline(always)]
        pub fn $name(_: Hardware, x: $T) -> u32 {
            let count: $T;
            // SAFETY: a `Hardware` exists here only on a CPU found to
            // have POPCNT; the instruction only reads and writes the
            // registers and the flags.
            unsafe {
                core::arch::asm!(
                    // Many Intel CPUs make POPCNT wait for the old value
                    // of the register that it writes. A register that was
                    // just cleared is ready at once.
                    "xor {count:e}, {count:e}",
                    concat!("popcnt {count", $register, "}, {x", $register, "}"),
                    count = out(reg) count,
                    x = in(reg) x,
                    // Not `pure`, as for PDEP and PEXT.
                    options(nomem, nostack),
                );
            }
            count as u32
        }
    )*};
}

// Only 32-bit x86 puts halves of 32 bits together.
#[cfg(target_arch = "x86")]
counts! {
    count_ones32: u32, ":e";
}

#[cfg(target_arch = "x86_64")]
counts! {
    count_ones64: u64, "";
}

/// Returns the number of set bits of `x`. 32-bit x86 counts one half at a
/// time.
#[cfg(target_arch = "x86")]
#[inline(always)]
pub fn count_ones64(hardware: Hardware, x: u64) -> u32 {
    count_ones32(hardware, x as u32) + count_ones32(hardware, (x >> 32) as u32)
}

// AMD has VAES, VPCLMULQDQ and AVX-512 only since Zen 3 or later, which is
// also when its BMI2 stopped being microcode. A build that requires BMI2
// and one of them therefore can't run where BMI2 is slow.
#[cfg(all(
    target_feature = "bmi2",
    any(
        target_feature = "vaes",
        target_feature = "vpclmulqdq",
        target_feature = "avx512f"
    )
))]
always_hardware!(Hardware(()));

#[cfg(not(all(
    target_feature = "bmi2",
    any(
        target_feature = "vaes",
        target_feature = "vpclmulqdq",
        target_feature = "avx512f"
    )
)))]
pub use detect::Prepared;

/// For a build that may run on a CPU without fast BMI2: the check of the
/// CPU, and a [`Prepared`] that depends on the check.
#[cfg(not(all(
    target_feature = "bmi2",
    any(
        target_feature = "vaes",
        target_feature = "vpclmulqdq",
        target_feature = "avx512f"
    )
)))]
mod detect {
    use super::Hardware;
    use crate::sealed::SealedWord;
    use core::hash::{Hash, Hasher};
    use core::sync::atomic::{AtomicU8, Ordering};

    /// [`CPU`] before [`detect`] has run.
    const UNKNOWN: u8 = 0;
    /// [`CPU`] on a CPU with fast BMI2.
    const FAST: u8 = 1;
    /// [`CPU`] on any other CPU.
    const SLOW: u8 = 2;

    /// What [`detect`] found, once it has run.
    ///
    /// A relaxed load is an ordinary read of the byte. The atomic type only
    /// makes it sound to race with the store in [`detect`], which always
    /// stores the same value.
    static CPU: AtomicU8 = AtomicU8::new(UNKNOWN);

    /// Returns the proof that this CPU has fast BMI2, if it has. The first
    /// call asks the CPU. Every later call reads and compares one byte.
    #[inline(always)]
    fn hardware() -> Option<Hardware> {
        match CPU.load(Ordering::Relaxed) {
            FAST => Some(Hardware(())),
            SLOW => None,
            _ => detect(),
        }
    }

    /// Asks the CPU and remembers the answer in [`CPU`].
    #[cold]
    #[inline(never)]
    fn detect() -> Option<Hardware> {
        let fast = has_fast_bmi2();
        CPU.store(if fast { FAST } else { SLOW }, Ordering::Relaxed);
        fast.then_some(Hardware(()))
    }

    /// CPUID is not available inside an SGX enclave, so trust the build.
    #[cfg(target_env = "sgx")]
    fn has_fast_bmi2() -> bool {
        cfg!(all(target_feature = "bmi2", target_feature = "popcnt"))
    }

    /// Asks CPUID whether the CPU has BMI2 and POPCNT, and whether it is
    /// one of those that have BMI2 as microcode. Every CPU with BMI2 has
    /// POPCNT; the check is what lets a `Hardware` stand for both.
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
        let features = __cpuid(1);
        let version = features.eax;
        let extended = __cpuid_count(7, 0).ebx;

        // Bit 8 of leaf 7 is BMI2, and bit 23 of leaf 1 is POPCNT.
        if extended & 1 << 8 == 0 || features.ecx & 1 << 23 == 0 {
            return false;
        }

        // "AuthenticAMD" and "HygonGenuine"; Hygon's processors derive from
        // the first Zen.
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

    /// What a `Mask` stores.
    #[derive(Clone, Copy, Debug)]
    pub enum Prepared<T: SealedWord> {
        /// The mask, made at run time on a CPU with fast BMI2.
        Hardware(Hardware, T),
        /// The table of the software implementation, made at run time on a
        /// CPU without fast BMI2.
        Software(T::Table),
        /// The table of the software implementation, made at compile time.
        /// It does not say what the CPU has.
        Constant(T::Table),
    }

    // Everything is inlined, so that a mask made and used in one place
    // needs no memory, and the compiler can see which variant it is. The
    // only call is the one that asks the CPU, which happens once.

    impl<T: SealedWord> Prepared<T> {
        /// Prepares `mask` at run time, as far as this CPU needs it.
        #[inline(always)]
        pub fn new(mask: T) -> Self {
            match hardware() {
                Some(hardware) => Self::Hardware(hardware, mask),
                None => Self::Software(T::table(mask)),
            }
        }

        /// Prepares `mask` at compile time, given its table. The CPU is
        /// not known then, so this keeps the table.
        #[inline(always)]
        pub const fn from_table(_mask: T, table: T::Table) -> Self {
            Self::Constant(table)
        }

        /// Returns the mask itself.
        #[inline(always)]
        pub fn mask(&self) -> T {
            match self {
                Self::Hardware(_, mask) => *mask,
                Self::Software(table) | Self::Constant(table) => T::table_mask(table),
            }
        }

        /// Deposit, with the instruction if this CPU has it.
        #[inline(always)]
        pub fn deposit(&self, x: T) -> T {
            match self {
                Self::Hardware(hardware, mask) => T::hard_deposit(*hardware, x, *mask),
                Self::Software(table) => T::soft_deposit(table, x),
                Self::Constant(table) => match hardware() {
                    Some(hardware) => T::hard_deposit(hardware, x, T::table_mask(table)),
                    None => T::soft_deposit(table, x),
                },
            }
        }

        /// Extract, with the instruction if this CPU has it.
        #[inline(always)]
        pub fn extract(&self, x: T) -> T {
            match self {
                Self::Hardware(hardware, mask) => T::hard_extract(*hardware, x, *mask),
                Self::Software(table) => T::soft_extract(table, x),
                Self::Constant(table) => match hardware() {
                    Some(hardware) => T::hard_extract(hardware, x, T::table_mask(table)),
                    None => T::soft_extract(table, x),
                },
            }
        }

        /// [`nth_one`](crate::nth_one), with the instruction if this CPU
        /// has it. The choice is the one that [`new`](Self::new) makes, but
        /// the software side needs no table.
        #[inline(always)]
        pub fn nth_one(x: T, n: u32) -> u32 {
            match hardware() {
                Some(hardware) => T::hard_nth_one(hardware, x, n),
                None => T::soft_nth_one(x, n),
            }
        }
    }

    // Not derived: a mask made at compile time and a mask made at run time
    // are different variants, and must still be equal if their bits are.

    impl<T: SealedWord> PartialEq for Prepared<T> {
        #[inline]
        fn eq(&self, other: &Self) -> bool {
            self.mask() == other.mask()
        }
    }

    impl<T: SealedWord> Eq for Prepared<T> {}

    impl<T: SealedWord> Hash for Prepared<T> {
        #[inline]
        fn hash<H: Hasher>(&self, state: &mut H) {
            self.mask().hash(state);
        }
    }
}
