#![no_std]
#![doc = include_str!("../README.md")]

use core::fmt;
use core::hash::{Hash, Hasher};
use core::mem::transmute_copy;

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
            pub const fn prep(mask: $T) -> P {
                mask
            }

            #[inline(always)]
            pub fn prep_runtime(mask: $T) -> P {
                mask
            }

            #[inline(always)]
            pub const fn mask(p: &P) -> $T {
                *p
            }

            #[inline]
            pub const fn soft_pdep(p: &P, x: $T) -> $T {
                soft::pdep(&soft::prep(*p), x)
            }

            #[inline]
            pub const fn soft_pext(p: &P, x: $T) -> $T {
                soft::pext(&soft::prep(*p), x)
            }

            #[inline(always)]
            pub fn pdep(p: &P, x: $T) -> $T {
                pdep_once(x, *p)
            }

            #[inline(always)]
            pub fn pext(p: &P, x: $T) -> $T {
                pext_once(x, *p)
            }

            #[inline(always)]
            pub fn pdep_once(x: $T, mask: $T) -> $T {
                super::$pdep(x as $Via, mask as $Via) as $T
            }

            #[inline(always)]
            pub fn pext_once(x: $T, mask: $T) -> $T {
                super::$pext(x as $Via, mask as $Via) as $T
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

    /// Deposits with `$pdep`, whose mask argument `$mask_bits` turns into
    /// the mask bits.
    macro_rules! pdep {
        ($pdep:expr, $mask_bits:expr, $x:expr, $mask_lo:expr, $mask_hi:expr) => {{
            let lo = $pdep($mask_lo, $x as u64);
            let x_hi = ($x >> $mask_bits($mask_lo).count_ones()) as u64;
            join(lo, $pdep($mask_hi, x_hi))
        }};
    }

    /// Extracts with `$pext`, whose mask argument `$mask_bits` turns into
    /// the mask bits.
    macro_rules! pext {
        ($pext:expr, $mask_bits:expr, $x:expr, $mask_lo:expr, $mask_hi:expr) => {{
            let [x_lo, x_hi] = split($x);
            let lo = $pext($mask_lo, x_lo) as u128;
            let hi = $pext($mask_hi, x_hi) as u128;
            lo | hi << $mask_bits($mask_lo).count_ones()
        }};
    }

    #[inline]
    pub const fn prep(mask: u128) -> P {
        let [lo, hi] = split(mask);
        [w64::prep(lo), w64::prep(hi)]
    }

    #[inline]
    pub fn prep_runtime(mask: u128) -> P {
        let [lo, hi] = split(mask);
        [w64::prep_runtime(lo), w64::prep_runtime(hi)]
    }

    #[inline(always)]
    pub const fn mask([lo, hi]: &P) -> u128 {
        join(w64::mask(lo), w64::mask(hi))
    }

    #[inline]
    pub const fn soft_pdep([mask_lo, mask_hi]: &P, x: u128) -> u128 {
        pdep!(w64::soft_pdep, w64::mask, x, mask_lo, mask_hi)
    }

    #[inline]
    pub const fn soft_pext([mask_lo, mask_hi]: &P, x: u128) -> u128 {
        pext!(w64::soft_pext, w64::mask, x, mask_lo, mask_hi)
    }

    #[inline]
    pub fn pdep([mask_lo, mask_hi]: &P, x: u128) -> u128 {
        pdep!(w64::pdep, w64::mask, x, mask_lo, mask_hi)
    }

    #[inline]
    pub fn pext([mask_lo, mask_hi]: &P, x: u128) -> u128 {
        pext!(w64::pext, w64::mask, x, mask_lo, mask_hi)
    }

    #[inline]
    pub fn pdep_once(x: u128, mask: u128) -> u128 {
        let [mask_lo, mask_hi] = split(mask);
        let swapped = |mask, x| w64::pdep_once(x, mask);
        pdep!(swapped, |mask| mask, x, mask_lo, mask_hi)
    }

    #[inline]
    pub fn pext_once(x: u128, mask: u128) -> u128 {
        let [mask_lo, mask_hi] = split(mask);
        let swapped = |mask, x| w64::pext_once(x, mask);
        pext!(swapped, |mask| mask, x, mask_lo, mask_hi)
    }
}

mod sealed {
    pub trait Sealed {}
}

/// Parallel bit deposit and extract on unsigned integers.
///
/// Implemented for `u8`, `u16`, `u32`, `u64`, `u128` and `usize`.
///
/// Use these methods when the mask changes from call to call. When the same
/// mask is applied to many values, prepare it once as a [`Mask`]: that costs
/// nothing where the hardware does the work, and is several times faster
/// where it does not.
pub trait ParallelBits: Copy + Eq + Hash + fmt::Debug + sealed::Sealed {
    /// Scatters the low bits of `self` to the positions of the set bits of
    /// `mask`, lowest first. The other bits of the result are zero.
    ///
    /// ```
    /// use pdep::ParallelBits;
    ///
    /// assert_eq!(0b0000_0101_u8.pdep(0b0111_0000), 0b0101_0000);
    /// assert_eq!(0b1111_1011_u8.pdep(0b1010_1010), 0b1000_1010);
    /// ```
    #[must_use]
    fn pdep(self, mask: Self) -> Self;

    /// Gathers the bits of `self` at the positions of the set bits of `mask`
    /// into the low bits of the result, lowest first. The other bits of the
    /// result are zero.
    ///
    /// ```
    /// use pdep::ParallelBits;
    ///
    /// assert_eq!(0b0101_1111_u8.pext(0b0111_0000), 0b0000_0101);
    /// assert_eq!(0b1000_1010_u8.pext(0b1010_1010), 0b0000_1011);
    /// ```
    #[must_use]
    fn pext(self, mask: Self) -> Self;

    /// What a [`Mask`] of this type stores.
    ///
    /// `Mask` relies on this being the `P` of the width module for
    /// `size_of::<Self>()`, which only this crate can promise: hence the
    /// sealing.
    #[doc(hidden)]
    type Prepared: Copy;

    #[doc(hidden)]
    fn prepare(mask: Self) -> Self::Prepared;

    #[doc(hidden)]
    fn pdep_prepared(prepared: &Self::Prepared, x: Self) -> Self;

    #[doc(hidden)]
    fn pext_prepared(prepared: &Self::Prepared, x: Self) -> Self;
}

macro_rules! word {
    ($T:ty, $Word:ty, $w:ident) => {
        impl sealed::Sealed for $T {}

        impl ParallelBits for $T {
            #[inline]
            fn pdep(self, mask: Self) -> Self {
                $w::pdep_once(self as $Word, mask as $Word) as $T
            }

            #[inline]
            fn pext(self, mask: Self) -> Self {
                $w::pext_once(self as $Word, mask as $Word) as $T
            }

            type Prepared = $w::P;

            #[inline]
            fn prepare(mask: Self) -> Self::Prepared {
                $w::prep_runtime(mask as $Word)
            }

            #[inline]
            fn pdep_prepared(prepared: &Self::Prepared, x: Self) -> Self {
                $w::pdep(prepared, x as $Word) as $T
            }

            #[inline]
            fn pext_prepared(prepared: &Self::Prepared, x: Self) -> Self {
                $w::pext(prepared, x as $Word) as $T
            }
        }
    };
}

word!(u8, u8, w8);
word!(u16, u16, w16);
word!(u32, u32, w32);
word!(u64, u64, w64);
word!(u128, u128, w128);
#[cfg(target_pointer_width = "16")]
word!(usize, u16, w16);
#[cfg(target_pointer_width = "32")]
word!(usize, u32, w32);
#[cfg(target_pointer_width = "64")]
word!(usize, u64, w64);

/// Scatters the low bits of `x` to the positions of the set bits of `mask`.
///
/// Same as [`ParallelBits::pdep`].
#[inline]
#[must_use]
pub fn pdep<T: ParallelBits>(x: T, mask: T) -> T {
    x.pdep(mask)
}

/// Gathers the bits of `x` at the positions of the set bits of `mask` into
/// the low bits of the result.
///
/// Same as [`ParallelBits::pext`].
#[inline]
#[must_use]
pub fn pext<T: ParallelBits>(x: T, mask: T) -> T {
    x.pext(mask)
}

/// A mask prepared for repeated use.
///
/// Where the build is certain to have fast instructions, this is a plain
/// wrapper around the mask and using it compiles to the same single
/// instruction as [`ParallelBits`]. Elsewhere it also holds what the software
/// implementation derives from the mask, which is nearly all of its work;
/// applying it to a value is then a short branch-free sequence of shifts. Its
/// size therefore depends on the target, up to 7 times that of `T`.
///
/// For a mask that is only known at run time, use `Mask::from(mask)`, which
/// prepares faster than [`Mask::new`] and only as much as the CPU it runs on
/// needs.
///
/// [`Mask::new`] is `const`, so a mask that is known at compile time costs
/// nothing to prepare at run time on any target:
///
/// ```
/// use pdep::Mask;
///
/// // The red, green and blue fields of an RGB565 pixel.
/// const RED: Mask<u16> = Mask::new(0b11111_000000_00000);
/// const GREEN: Mask<u16> = Mask::new(0b00000_111111_00000);
/// const BLUE: Mask<u16> = Mask::new(0b00000_000000_11111);
///
/// let pixel = RED.deposit(31) | GREEN.deposit(20) | BLUE.deposit(7);
/// assert_eq!(pixel, 0b11111_010100_00111);
/// assert_eq!(GREEN.extract(pixel), 20);
/// ```
#[derive(Clone, Copy)]
pub struct Mask<T: ParallelBits>(T::Prepared);

/// Reinterprets a value as another type that is really the same type.
///
/// Traits can't have `const` methods yet, so this is how the `const` methods
/// of [`Mask`] get from `T` to the concrete integer and back.
///
/// # Safety
///
/// `A` and `B` must be the same type, or at least have all the same values.
const unsafe fn same<A: Copy, B: Copy>(a: A) -> B {
    debug_assert!(size_of::<A>() == size_of::<B>());
    // SAFETY: guaranteed by the caller.
    unsafe { transmute_copy(&a) }
}

/// Evaluates `$body` with `$w` naming the width module of `$T`.
///
/// # Safety
///
/// As [`ParallelBits`] is sealed, `$T` is an unsigned integer and
/// `$T::Prepared` the `P` of the width module for its size, so within
/// `$body` it is sound to convert with [`same`] between `$T` and the integer
/// of that module, and between `$T::Prepared` and its `P`.
macro_rules! by_width {
    ($T:ty, |$w:ident| $body:expr) => {
        match size_of::<$T>() {
            1 => {
                use w8 as $w;
                $body
            }
            2 => {
                use w16 as $w;
                $body
            }
            4 => {
                use w32 as $w;
                $body
            }
            8 => {
                use w64 as $w;
                $body
            }
            16 => {
                use w128 as $w;
                $body
            }
            _ => unreachable!(),
        }
    };
}

impl<T: ParallelBits> Mask<T> {
    /// Prepares `mask` for repeated use, in a `const` context.
    ///
    /// At run time, prefer `Mask::from(mask)`.
    #[inline]
    #[must_use]
    pub const fn new(mask: T) -> Self {
        // SAFETY: see `by_width`.
        unsafe { by_width!(T, |w| Self(same(w::prep(same(mask))))) }
    }

    /// Returns the mask itself.
    #[inline]
    #[must_use]
    pub const fn get(&self) -> T {
        // SAFETY: see `by_width`.
        unsafe { by_width!(T, |w| same(w::mask(&same(self.0)))) }
    }

    /// Scatters the low bits of `x` to the positions of the set bits of this
    /// mask, lowest first. See [`ParallelBits::pdep`].
    #[inline]
    #[must_use]
    pub fn deposit(&self, x: T) -> T {
        T::pdep_prepared(&self.0, x)
    }

    /// Gathers the bits of `x` at the positions of the set bits of this mask
    /// into the low bits of the result, lowest first. See
    /// [`ParallelBits::pext`].
    #[inline]
    #[must_use]
    pub fn extract(&self, x: T) -> T {
        T::pext_prepared(&self.0, x)
    }

    /// Same as [`deposit`](Self::deposit), but usable in `const` contexts.
    ///
    /// The hardware instructions are not, so at run time this is always the
    /// software implementation: prefer [`deposit`](Self::deposit) there.
    ///
    /// ```
    /// use pdep::Mask;
    ///
    /// const EVEN_BITS: Mask<u32> = Mask::new(0x5555_5555);
    /// const SPREAD: u32 = EVEN_BITS.deposit_const(0b1011);
    /// assert_eq!(SPREAD, 0b1000101);
    /// ```
    #[inline]
    #[must_use]
    pub const fn deposit_const(&self, x: T) -> T {
        // SAFETY: see `by_width`.
        unsafe { by_width!(T, |w| same(w::soft_pdep(&same(self.0), same(x)))) }
    }

    /// Same as [`extract`](Self::extract), but usable in `const` contexts.
    ///
    /// The hardware instructions are not, so at run time this is always the
    /// software implementation: prefer [`extract`](Self::extract) there.
    ///
    /// ```
    /// use pdep::Mask;
    ///
    /// const EVEN_BITS: Mask<u32> = Mask::new(0x5555_5555);
    /// const PACKED: u32 = EVEN_BITS.extract_const(0b1000101);
    /// assert_eq!(PACKED, 0b1011);
    /// ```
    #[inline]
    #[must_use]
    pub const fn extract_const(&self, x: T) -> T {
        // SAFETY: see `by_width`.
        unsafe { by_width!(T, |w| same(w::soft_pext(&same(self.0), same(x)))) }
    }
}

/// Prepares a mask for repeated use, at run time.
impl<T: ParallelBits> From<T> for Mask<T> {
    #[inline]
    fn from(mask: T) -> Self {
        Self(T::prepare(mask))
    }
}

impl<T: ParallelBits> fmt::Debug for Mask<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Mask").field(&self.get()).finish()
    }
}

impl<T: ParallelBits> PartialEq for Mask<T> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.get() == other.get()
    }
}

impl<T: ParallelBits> Eq for Mask<T> {}

impl<T: ParallelBits> Hash for Mask<T> {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.get().hash(state);
    }
}

/// What does the work.
///
/// Outside x86 the choice is made at compile time from the enabled target
/// features, as in `-C target-cpu=native`. On x86 it is made when the program
/// runs, unless the build can only run on CPUs with fast BMI2.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Backend {
    /// `PDEP` and `PEXT` of x86 BMI2.
    Bmi2,
    /// `BDEP` and `BEXT` of the AArch64 SVE2 bit permutation extension.
    Sve2,
    /// `PDEPD` and `PEXTD` of PowerPC ISA 3.1.
    Power10,
    /// `BDEPG` and `BEXTG` of IBM z17.
    Z17,
    /// No hardware support: shifts and masks.
    Software,
}

impl Backend {
    /// The backend in use.
    ///
    /// On x86 this can depend on the CPU the program is running on.
    #[must_use]
    pub fn active() -> Self {
        arch::backend()
    }

    /// Whether this backend is a hardware instruction.
    #[must_use]
    pub const fn is_hardware(self) -> bool {
        !matches!(self, Self::Software)
    }
}
