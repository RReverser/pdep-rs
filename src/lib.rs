#![no_std]
#![doc = include_str!("../README.md")]

use core::fmt;
use core::hash::{Hash, Hasher};

/// Defines, in a hardware backend that has `pdep32`, `pext32`, `pdep64` and
/// `pext64`, what `arch.rs` defines for the software one. Here a prepared
/// mask is just the mask.
#[allow(unused_macros)]
macro_rules! hardware_api {
    () => {
        hardware_api!(w8, u8, u32, pdep32, pext32);
        hardware_api!(w16, u16, u32, pdep32, pext32);
        hardware_api!(w32, u32, u32, pdep32, pext32);
        hardware_api!(w64, u64, u64, pdep64, pext64);
    };
    ($w:ident, $T:ty, $Via:ty, $pdep:ident, $pext:ident) => {
        pub(crate) mod $w {
            use crate::soft::$w as soft;

            pub type P = $T;

            #[inline(always)]
            pub fn prep(mask: $T) -> P {
                mask
            }

            #[inline(always)]
            pub const fn from_table(table: &soft::Table) -> P {
                table.mask
            }

            #[inline(always)]
            pub const fn mask(p: &P) -> $T {
                *p
            }

            #[inline(always)]
            pub fn pdep(p: &P, x: $T) -> $T {
                super::$pdep(x as $Via, *p as $Via) as $T
            }

            #[inline(always)]
            pub fn pext(p: &P, x: $T) -> $T {
                super::$pext(x as $Via, *p as $Via) as $T
            }
        }
    };
}

// AMD has VAES, VPCLMULQDQ and AVX-512 only since Zen 3 or later, which is
// also when its BMI2 stopped being microcode. A build that requires one of
// them therefore can't run where BMI2 is slow.
#[cfg_attr(
    all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "bmi2",
        any(
            target_feature = "vaes",
            target_feature = "vpclmulqdq",
            target_feature = "avx512f"
        )
    ),
    path = "arch/bmi2.rs"
)]
#[cfg_attr(
    all(
        any(target_arch = "x86", target_arch = "x86_64"),
        not(all(
            target_feature = "bmi2",
            any(
                target_feature = "vaes",
                target_feature = "vpclmulqdq",
                target_feature = "avx512f"
            )
        ))
    ),
    path = "arch/x86.rs"
)]
#[cfg_attr(
    all(target_arch = "aarch64", target_feature = "sve2-bitperm"),
    path = "arch/sve2.rs"
)]
#[cfg_attr(
    all(
        target_arch = "powerpc64",
        any(pdep_power10, target_feature = "power10-vector")
    ),
    path = "arch/power10.rs"
)]
#[cfg_attr(
    all(target_arch = "s390x", target_feature = "miscellaneous-extensions-4"),
    path = "arch/z17.rs"
)]
mod arch;
mod soft;

use arch::{w8, w16, w32, w64};

/// `u128` with the same interface as the widths the backends provide, done
/// one half of the mask at a time. The only connection between the halves is
/// that the low half of the mask accounts for as many of the low bits of the
/// compact value as it has set bits.
mod w128 {
    use crate::arch::w64;

    pub type P = [w64::P; 2];

    const fn split(x: u128) -> [u64; 2] {
        [x as u64, (x >> 64) as u64]
    }

    const fn join(lo: u64, hi: u64) -> u128 {
        lo as u128 | (hi as u128) << 64
    }

    #[inline]
    pub fn prep(mask: u128) -> P {
        split(mask).map(w64::prep)
    }

    #[inline]
    pub const fn from_table([lo, hi]: &soft::Table) -> P {
        [w64::from_table(lo), w64::from_table(hi)]
    }

    #[inline(always)]
    pub const fn mask([lo, hi]: &P) -> u128 {
        join(w64::mask(lo), w64::mask(hi))
    }

    #[inline]
    pub fn pdep([lo, hi]: &P, x: u128) -> u128 {
        let x_hi = (x >> w64::mask(lo).count_ones()) as u64;
        join(w64::pdep(lo, x as u64), w64::pdep(hi, x_hi))
    }

    #[inline]
    pub fn pext([lo, hi]: &P, x: u128) -> u128 {
        let [x_lo, x_hi] = split(x);
        w64::pext(lo, x_lo) as u128 | (w64::pext(hi, x_hi) as u128) << w64::mask(lo).count_ones()
    }

    /// The same for the software implementation alone.
    pub mod soft {
        use super::{join, split};
        use crate::soft::w64;

        pub type Table = [w64::Table; 2];

        pub const fn prep(mask: u128) -> Table {
            let [lo, hi] = split(mask);
            [w64::prep(lo), w64::prep(hi)]
        }

        pub const fn pdep([lo, hi]: &Table, x: u128) -> u128 {
            let x_hi = (x >> lo.mask.count_ones()) as u64;
            join(w64::pdep(lo, x as u64), w64::pdep(hi, x_hi))
        }

        pub const fn pext([lo, hi]: &Table, x: u128) -> u128 {
            let [x_lo, x_hi] = split(x);
            w64::pext(lo, x_lo) as u128 | (w64::pext(hi, x_hi) as u128) << lo.mask.count_ones()
        }
    }
}

mod sealed {
    pub trait Sealed {}
}

/// The integers that can be masks and values: `u8`, `u16`, `u32`, `u64`,
/// `u128` and `usize`.
pub trait Word: Copy + Eq + Hash + fmt::Debug + sealed::Sealed {
    /// What a [`Mask`] of this type stores.
    #[doc(hidden)]
    type Prepared: Copy;

    #[doc(hidden)]
    fn prepare(mask: Self) -> Self::Prepared;

    #[doc(hidden)]
    fn mask_of(prepared: &Self::Prepared) -> Self;

    #[doc(hidden)]
    fn deposit_prepared(prepared: &Self::Prepared, x: Self) -> Self;

    #[doc(hidden)]
    fn extract_prepared(prepared: &Self::Prepared, x: Self) -> Self;
}

/// A mask for [`deposit`](Self::deposit) and [`extract`](Self::extract) at
/// run time.
///
/// Where the build is certain to have fast instructions, this is a plain
/// wrapper around the mask, and each method is a single instruction.
/// Elsewhere it may also hold what the software implementation derives from
/// the mask, which is nearly all of its work; applying it to a value is then
/// a short branch-free sequence of shifts. Its size therefore depends on the
/// target, up to 8 times that of `T`.
///
/// ```
/// use pdep::Mask;
///
/// let mask = Mask::new(0b0111_0000_u8);
/// assert_eq!(mask.extract(0b0101_1111), 0b0000_0101);
/// assert_eq!(mask.deposit(0b0000_0101), 0b0101_0000);
/// ```
///
/// A mask that is known at compile time can be prepared at compile time too,
/// with `Mask::<T>::new_const`.
#[derive(Clone, Copy)]
pub struct Mask<T: Word>(T::Prepared);

impl<T: Word> Mask<T> {
    /// Prepares `mask` for use, as far as the CPU this runs on needs it.
    #[inline]
    #[must_use]
    pub fn new(mask: T) -> Self {
        Self(T::prepare(mask))
    }

    /// Returns the mask itself.
    #[inline]
    #[must_use]
    pub fn get(&self) -> T {
        T::mask_of(&self.0)
    }

    /// Moves the low bits of `x` to the positions of the set bits of this
    /// mask, lowest first. The other bits of the result are zero.
    ///
    /// ```
    /// use pdep::Mask;
    ///
    /// assert_eq!(Mask::new(0b0111_0000_u8).deposit(0b0000_0101), 0b0101_0000);
    /// assert_eq!(Mask::new(0b1010_1010_u8).deposit(0b1111_1011), 0b1000_1010);
    /// ```
    #[inline]
    #[must_use]
    pub fn deposit(&self, x: T) -> T {
        T::deposit_prepared(&self.0, x)
    }

    /// Moves the bits of `x` at the positions of the set bits of this mask
    /// to the low bits of the result, lowest first. The other bits of the
    /// result are zero.
    ///
    /// ```
    /// use pdep::Mask;
    ///
    /// assert_eq!(Mask::new(0b0111_0000_u8).extract(0b0101_1111), 0b0000_0101);
    /// assert_eq!(Mask::new(0b1010_1010_u8).extract(0b1000_1010), 0b0000_1011);
    /// ```
    #[inline]
    #[must_use]
    pub fn extract(&self, x: T) -> T {
        T::extract_prepared(&self.0, x)
    }
}

impl<T: Word> fmt::Debug for Mask<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Mask").field(&self.get()).finish()
    }
}

impl<T: Word> PartialEq for Mask<T> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.get() == other.get()
    }
}

impl<T: Word> Eq for Mask<T> {}

impl<T: Word> Hash for Mask<T> {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.get().hash(state);
    }
}

/// A mask whose `deposit` and `extract` are always the software
/// implementation, which makes them `const fn`.
///
/// Use it to compute results at compile time, and to prepare a [`Mask`] at
/// compile time with `to_mask`. At run time, use a [`Mask`]: it uses the
/// hardware instructions where the CPU has them.
///
/// The `deposit`, `extract` and `to_mask` methods exist for `u8`, `u16`,
/// `u32`, `u64`, `u128` and `usize`. They are separate methods for each
/// type, so the compiler must know the type before the call: write
/// `SoftwareMask::new(0xF0_u8).to_mask()`, not `SoftwareMask::new(0xF0).to_mask()`.
///
/// ```
/// use pdep::{SoftwareMask, Mask};
///
/// // The green field of an RGB565 pixel.
/// const GREEN: SoftwareMask<u16> = SoftwareMask::new(0b00000_111111_00000);
///
/// // Computed by the compiler.
/// const HALF_GREEN: u16 = GREEN.deposit(32);
/// assert_eq!(HALF_GREEN, 0b00000_100000_00000);
///
/// // Prepared by the compiler, used at run time.
/// const GREEN_MASK: Mask<u16> = GREEN.to_mask();
/// assert_eq!(GREEN_MASK.extract(0b11111_010100_00111), 20);
/// ```
///
/// `deposit` and `extract` of this type also redo the preparation of the
/// mask on every call. That costs nothing at compile time, and most of the
/// call's time at run time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SoftwareMask<T: Word>(T);

impl<T: Word> SoftwareMask<T> {
    #[inline]
    #[must_use]
    pub const fn new(mask: T) -> Self {
        Self(mask)
    }

    /// Returns the mask itself.
    #[inline]
    #[must_use]
    pub const fn get(&self) -> T {
        self.0
    }
}

macro_rules! word {
    ($T:ty, $Word:ty, $w:ident, $soft:path) => {
        impl sealed::Sealed for $T {}

        impl Word for $T {
            type Prepared = $w::P;

            #[inline]
            fn prepare(mask: Self) -> Self::Prepared {
                $w::prep(mask as $Word)
            }

            #[inline]
            fn mask_of(prepared: &Self::Prepared) -> Self {
                $w::mask(prepared) as $T
            }

            #[inline]
            fn deposit_prepared(prepared: &Self::Prepared, x: Self) -> Self {
                $w::pdep(prepared, x as $Word) as $T
            }

            #[inline]
            fn extract_prepared(prepared: &Self::Prepared, x: Self) -> Self {
                $w::pext(prepared, x as $Word) as $T
            }
        }

        impl SoftwareMask<$T> {
            /// Same as [`Mask::deposit`], in a `const` context.
            #[inline]
            #[must_use]
            pub const fn deposit(&self, x: $T) -> $T {
                use $soft as soft;
                soft::pdep(&soft::prep(self.0 as $Word), x as $Word) as $T
            }

            /// Same as [`Mask::extract`], in a `const` context.
            #[inline]
            #[must_use]
            pub const fn extract(&self, x: $T) -> $T {
                use $soft as soft;
                soft::pext(&soft::prep(self.0 as $Word), x as $Word) as $T
            }

            /// Prepares this mask for use at run time on any CPU.
            #[inline]
            #[must_use]
            pub const fn to_mask(&self) -> Mask<$T> {
                use $soft as soft;
                Mask($w::from_table(&soft::prep(self.0 as $Word)))
            }
        }

        impl Mask<$T> {
            /// Prepares a mask at compile time, for use at run time on any
            /// CPU. Short for `SoftwareMask::new(mask).to_mask()`.
            ///
            /// This is a separate function for each type, so the call must
            /// name the type: `Mask::<u64>::new_const(mask)`.
            ///
            /// ```
            /// use pdep::Mask;
            ///
            /// const EVEN_BITS: Mask<u64> = Mask::<u64>::new_const(0x5555_5555_5555_5555);
            /// assert_eq!(EVEN_BITS.deposit(0b11), 0b101);
            /// ```
            #[inline]
            #[must_use]
            pub const fn new_const(mask: $T) -> Self {
                SoftwareMask::new(mask).to_mask()
            }
        }
    };
}

word!(u8, u8, w8, soft::w8);
word!(u16, u16, w16, soft::w16);
word!(u32, u32, w32, soft::w32);
word!(u64, u64, w64, soft::w64);
word!(u128, u128, w128, w128::soft);
#[cfg(target_pointer_width = "16")]
word!(usize, u16, w16, soft::w16);
#[cfg(target_pointer_width = "32")]
word!(usize, u32, w32, soft::w32);
#[cfg(target_pointer_width = "64")]
word!(usize, u64, w64, soft::w64);
