#![no_std]
#![doc = include_str!("../README.md")]

/// Implements `SealedWord` in a backend, for `u8`, `u16`, `u32`, `u64` and
/// `usize`.
///
/// `impl_words!()` is for a hardware backend that has `pdep32`, `pext32`,
/// `pdep64` and `pext64`. There a prepared mask is just the mask.
///
/// `impl_words!(impl_word)` is for the other backends. It calls the
/// backend's `impl_word!` for each integer except `usize`, with the name of
/// the integer's module, the integer, and the integer and functions that a
/// hardware backend does it through. `usize` becomes the integer that it is
/// as wide as.
macro_rules! impl_words {
    () => {
        impl_words!(impl_words);
    };
    ($w:ident, $T:ty, $Via:ty, $pdep:ident, $pext:ident) => {
        pub(crate) mod $w {
            #[inline(always)]
            pub const fn from_table(table: &crate::soft::$w::Table) -> $T {
                table.mask
            }
        }

        impl crate::sealed::SealedWord for $T {
            type Prepared = $T;

            #[inline(always)]
            fn prepare(mask: Self) -> Self {
                mask
            }

            #[inline(always)]
            fn mask_of(mask: &Self) -> Self {
                *mask
            }

            #[inline(always)]
            fn deposit_prepared(mask: &Self, x: Self) -> Self {
                $pdep(x as $Via, *mask as $Via) as $T
            }

            #[inline(always)]
            fn extract_prepared(mask: &Self, x: Self) -> Self {
                $pext(x as $Via, *mask as $Via) as $T
            }
        }
    };
    ($backend:ident) => {
        impl_words!($backend:
            w8 u8 u32 pdep32 pext32,
            w16 u16 "16" u32 pdep32 pext32,
            w32 u32 "32" u32 pdep32 pext32,
            w64 u64 "64" u64 pdep64 pext64
        );
    };
    ($backend:ident: $($w:ident $T:ident $($pointer:literal)? $Via:ident $pdep:ident $pext:ident),*) => {$(
        $backend!($w, $T, $Via, $pdep, $pext);

        $(#[cfg(target_pointer_width = $pointer)]
        impl crate::sealed::SealedWord for usize {
            type Prepared = <$T as crate::sealed::SealedWord>::Prepared;

            #[inline(always)]
            fn prepare(mask: Self) -> Self::Prepared {
                <$T as crate::sealed::SealedWord>::prepare(mask as $T)
            }

            #[inline(always)]
            fn mask_of(prepared: &Self::Prepared) -> Self {
                <$T as crate::sealed::SealedWord>::mask_of(prepared) as usize
            }

            #[inline(always)]
            fn deposit_prepared(prepared: &Self::Prepared, x: Self) -> Self {
                <$T as crate::sealed::SealedWord>::deposit_prepared(prepared, x as $T) as usize
            }

            #[inline(always)]
            fn extract_prepared(prepared: &Self::Prepared, x: Self) -> Self {
                <$T as crate::sealed::SealedWord>::extract_prepared(prepared, x as $T) as usize
            }
        })?
    )*};
}

/// Defines `pdep32` and `pext32` in a hardware backend whose instructions
/// are 64-bit only.
#[allow(unused_macros)]
macro_rules! narrow_through_64 {
    () => {
        #[inline(always)]
        fn pdep32(x: u32, mask: u32) -> u32 {
            pdep64(x.into(), mask.into()) as u32
        }

        #[inline(always)]
        fn pext32(x: u32, mask: u32) -> u32 {
            pext64(x.into(), mask.into()) as u32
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

/// `u128` with what the backends provide for the other widths, done one half
/// of the mask at a time. The only connection between the halves is that the
/// low half of the mask accounts for as many of the low bits of the compact
/// value as it has set bits.
mod w128 {
    use crate::arch::w64;
    use crate::sealed::SealedWord;

    const fn split(x: u128) -> [u64; 2] {
        [x as u64, (x >> 64) as u64]
    }

    const fn join(lo: u64, hi: u64) -> u128 {
        lo as u128 | (hi as u128) << 64
    }

    #[inline]
    pub const fn from_table([lo, hi]: &soft::Table) -> <u128 as SealedWord>::Prepared {
        [w64::from_table(lo), w64::from_table(hi)]
    }

    impl SealedWord for u128 {
        type Prepared = [<u64 as SealedWord>::Prepared; 2];

        #[inline]
        fn prepare(mask: Self) -> Self::Prepared {
            split(mask).map(u64::prepare)
        }

        #[inline(always)]
        fn mask_of([lo, hi]: &Self::Prepared) -> Self {
            join(u64::mask_of(lo), u64::mask_of(hi))
        }

        #[inline]
        fn deposit_prepared([lo, hi]: &Self::Prepared, x: Self) -> Self {
            let x_hi = (x >> u64::mask_of(lo).count_ones()) as u64;
            join(
                u64::deposit_prepared(lo, x as u64),
                u64::deposit_prepared(hi, x_hi),
            )
        }

        #[inline]
        fn extract_prepared([lo, hi]: &Self::Prepared, x: Self) -> Self {
            let [x_lo, x_hi] = split(x);
            let (lo_bits, hi_bits) = (
                u64::extract_prepared(lo, x_lo),
                u64::extract_prepared(hi, x_hi),
            );
            lo_bits as u128 | (hi_bits as u128) << u64::mask_of(lo).count_ones()
        }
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

/// What [`Word`] is made of. Other crates cannot name these items, so they
/// can neither implement `Word` nor use what is in here.
mod sealed {
    use core::fmt;
    use core::hash::Hash;

    /// What masks and values have in common with what a `Mask` stores.
    pub trait Value: Copy + Eq + Hash + fmt::Debug {}

    impl<T: Copy + Eq + Hash + fmt::Debug> Value for T {}

    pub trait SealedWord: Value {
        /// What a `Mask` of this type stores.
        type Prepared: Value;

        fn prepare(mask: Self) -> Self::Prepared;

        fn mask_of(prepared: &Self::Prepared) -> Self;

        fn deposit_prepared(prepared: &Self::Prepared, x: Self) -> Self;

        fn extract_prepared(prepared: &Self::Prepared, x: Self) -> Self;
    }
}

use sealed::{SealedWord, Value};

/// Returns `a` as the type that it already is, under another name.
///
/// `const` code cannot call trait methods, so a `const fn` that takes any
/// [`Word`] has no other way to get to the integer that the word is. Only
/// [`by_width`] uses this, to go between a word and the integer of its
/// size, and between what masks of those two store.
const fn same<A: Value, B: Value>(a: A) -> B {
    assert!(size_of::<A>() == size_of::<B>());
    // SAFETY: `Word` is sealed, and its implementations of one size are
    // either one type or `usize` and the integer of its width, which share
    // their `Prepared`. So this is a copy between two integers of one size,
    // or to the same type.
    unsafe { core::mem::transmute_copy(&a) }
}

/// Evaluates `$body` with `$w` and `$soft` naming the backend's module and
/// the software implementation's module for the integer that `$T` is as
/// wide as.
macro_rules! by_width {
    ($T:ty, |$w:ident, $soft:ident| $body:expr) => {
        by_width!(@match $T, $w, $soft, $body,
            1: arch::w8, soft::w8;
            2: arch::w16, soft::w16;
            4: arch::w32, soft::w32;
            8: arch::w64, soft::w64;
            16: w128, w128::soft;
        )
    };
    (@match $T:ty, $w:ident, $soft:ident, $body:expr, $($size:literal: $wide:path, $software:path;)*) => {
        match size_of::<$T>() {
            $($size => {
                #[allow(unused_imports)]
                use crate::{$wide as $w, $software as $soft};
                $body
            })*
            _ => unreachable!(),
        }
    };
}

/// The integers that can be masks and values: `u8`, `u16`, `u32`, `u64`,
/// `u128` and `usize`.
pub trait Word: sealed::SealedWord {}

impl<T: SealedWord> Word for T {}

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
/// with [`Mask::new_const`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Mask<T: Word>(T::Prepared);

impl<T: Word> Mask<T> {
    /// Prepares `mask` for use, as far as the CPU this runs on needs it.
    #[inline]
    #[must_use]
    pub fn new(mask: T) -> Self {
        Self(T::prepare(mask))
    }

    /// Prepares `mask` at compile time, for use at run time on any CPU.
    /// Short for `SoftwareMask::new(mask).to_mask()`.
    ///
    /// ```
    /// use pdep::Mask;
    ///
    /// const EVEN_BITS: Mask<u64> = Mask::new_const(0x5555_5555_5555_5555);
    /// assert_eq!(EVEN_BITS.deposit(0b11), 0b101);
    /// ```
    #[inline]
    #[must_use]
    pub const fn new_const(mask: T) -> Self {
        SoftwareMask::new(mask).to_mask()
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

/// A mask whose `deposit` and `extract` are always the software
/// implementation, which makes them `const fn`.
///
/// Use it to compute results at compile time, and to prepare a [`Mask`] at
/// compile time with `to_mask`. At run time, use a [`Mask`]: it uses the
/// hardware instructions where the CPU has them.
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

    /// Same as [`Mask::deposit`].
    #[inline]
    #[must_use]
    pub const fn deposit(&self, x: T) -> T {
        by_width!(T, |w, soft| same(soft::pdep(
            &soft::prep(same(self.0)),
            same(x)
        )))
    }

    /// Same as [`Mask::extract`].
    #[inline]
    #[must_use]
    pub const fn extract(&self, x: T) -> T {
        by_width!(T, |w, soft| same(soft::pext(
            &soft::prep(same(self.0)),
            same(x)
        )))
    }

    /// Prepares this mask for use at run time on any CPU.
    #[inline]
    #[must_use]
    pub const fn to_mask(&self) -> Mask<T> {
        by_width!(T, |w, soft| Mask(same(w::from_table(&soft::prep(same(
            self.0
        ))))))
    }
}
