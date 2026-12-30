#![no_std]
#![doc = include_str!("../README.md")]

// How the crate is put together:
//
// - `soft` is the software implementation. All of it is `const`.
// - `arch` is the backend for the target. A backend has the instructions
//   for `u32` and `u64`, and `Prepared`, which is what a `Mask` stores.
// - `SealedWord` gives each integer type its part of both: its module of
//   `soft`, and its instruction of `arch`. `Prepared` is written with it,
//   once for all integer types.
// - `Mask` is the backend's `Prepared`. `SoftwareMask` is `soft` only.

/// Defines `Prepared` in a backend whose instructions the build requires:
/// the mask itself. `$hardware` is an expression that makes the backend's
/// `Hardware`.
#[allow(unused_macros)]
macro_rules! always_hardware {
    ($hardware:expr) => {
        /// What a `Mask` stores: the mask itself.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub struct Prepared<T: crate::sealed::SealedWord>(T);

        impl<T: crate::sealed::SealedWord> Prepared<T> {
            /// Prepares `mask` at run time. This does no work.
            #[inline(always)]
            pub fn new(mask: T) -> Self {
                Self(mask)
            }

            /// Prepares `mask` at compile time. The table is not needed.
            #[inline(always)]
            pub const fn from_table(mask: T, _table: T::Table) -> Self {
                Self(mask)
            }

            /// Returns the mask itself.
            #[inline(always)]
            pub fn mask(&self) -> T {
                self.0
            }

            /// Deposit with the instruction.
            #[inline(always)]
            pub fn deposit(&self, x: T) -> T {
                T::hard_deposit($hardware, x, self.0)
            }

            /// Extract with the instruction.
            #[inline(always)]
            pub fn extract(&self, x: T) -> T {
                T::hard_extract($hardware, x, self.0)
            }

            /// [`nth_one`](crate::nth_one) with the instruction.
            #[inline(always)]
            pub fn nth_one(x: T, n: u32) -> u32 {
                T::hard_nth_one($hardware, x, n)
            }
        }
    };
}

/// Defines what a backend has apart from `pdep64` and `pext64`, where the
/// build requires the instructions and the instructions are 64-bit only.
#[allow(unused_macros)]
macro_rules! required_by_build {
    () => {
        /// Proof that this CPU has the instructions. The build requires
        /// them, so anything may make one.
        #[derive(Clone, Copy, Debug)]
        pub struct Hardware;

        always_hardware!(Hardware);

        /// Deposit, as the crate expects it of a backend.
        #[inline(always)]
        pub fn pdep32(hardware: Hardware, x: u32, mask: u32) -> u32 {
            pdep64(hardware, x.into(), mask.into()) as u32
        }

        /// Extract, as the crate expects it of a backend.
        #[inline(always)]
        pub fn pext32(hardware: Hardware, x: u32, mask: u32) -> u32 {
            pext64(hardware, x.into(), mask.into()) as u32
        }
    };
}

/// Writes instructions out with `asm!`, for instructions of the target
/// feature `$feature` that only read and write registers and leave the
/// flags alone. `$operands` are the arguments of `asm!`, with a comma after
/// the last one.
///
/// A build that requires the feature tells the compiler that the
/// instructions are `pure`. The compiler may then drop them, or run them
/// once for the same inputs.
///
/// Any other build runs them behind a check of the CPU. `pure` would let
/// the compiler run them where the code does not, which may be before the
/// check.
#[cfg(any(
    target_arch = "x86",
    target_arch = "x86_64",
    all(target_arch = "aarch64", any(target_feature = "aes", feature = "std"))
))]
macro_rules! asm_of_feature {
    ($feature:literal, $($operands:tt)*) => {{
        #[cfg(target_feature = $feature)]
        core::arch::asm!($($operands)* options(pure, nomem, nostack, preserves_flags));
        #[cfg(not(target_feature = $feature))]
        core::arch::asm!($($operands)* options(nomem, nostack, preserves_flags));
    }};
}

/// The backend for the target.
///
/// Every backend has the same items:
///
/// | Item          | Meaning                                              |
/// |---------------|------------------------------------------------------|
/// | `Hardware`    | Proof that this CPU has fast instructions. A type without data. |
/// | `pdep32`, `pext32`, `pdep64`, `pext64` | The instructions. Each takes a `Hardware`, so only code that has the proof can call one. |
/// | `Prepared<T>` | What a [`Mask`] stores, with the methods of `Mask`.  |
///
/// `Prepared<T>` has `new` for run time, `from_table` for compile time,
/// `mask`, `deposit` and `extract`. It also has `nth_one`, which takes no
/// `Prepared`: it is there because `Prepared` is what knows whether to use
/// the instruction. There are three kinds of `Prepared<T>`:
///
/// | Backend                             | `Prepared<T>` holds             |
/// |-------------------------------------|---------------------------------|
/// | No instructions (`arch.rs`)         | The software table.             |
/// | Instructions required by the build (`always_hardware!`) | The mask. |
/// | x86 that has to ask the CPU (`arch/x86.rs`) | Either one, by what the CPU has. |
#[cfg_attr(any(target_arch = "x86", target_arch = "x86_64"), path = "arch/x86.rs")]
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

#[cfg(feature = "std")]
extern crate std;

use core::hint::select_unpredictable;

/// Deposit and extract for an 8-bit or a 16-bit value with the 32-bit
/// instruction. x86 has its own, which can take the value without widening
/// it.
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use arch::{pdep8, pdep16, pext8, pext16};

/// Defines deposit and extract for a value narrower than the 32-bit
/// instruction that they use.
#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
macro_rules! narrow_instructions {
    ($($name:ident: $X:ty, $instruction:ident;)*) => {$(
        #[inline(always)]
        // As in `pdep128`.
        #[allow(unreachable_code)]
        fn $name(hardware: arch::Hardware, x: $X, mask: u32) -> u32 {
            arch::$instruction(hardware, x.into(), mask)
        }
    )*};
}

#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
narrow_instructions! {
    pdep8: u8, pdep32;
    pext8: u8, pext32;
    pdep16: u16, pdep32;
    pext16: u16, pext32;
}

/// Returns the number of set bits of `x`, on a CPU with the instructions.
/// x86 has its own, because a build may not require the instruction for
/// it.
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use arch::count_ones64;

/// Returns the number of set bits of `x`, on a CPU with the instructions.
#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
#[inline(always)]
// As in `pdep128`.
#[allow(unreachable_code)]
fn count_ones64(_: arch::Hardware, x: u64) -> u32 {
    x.count_ones()
}

/// Deposit for `u128`, with the 64-bit instruction on each half of the
/// mask.
///
/// The low half of the mask takes as many of the low bits of `x` as it has
/// set bits. The high half takes the bits after those.
#[inline(always)]
// The backend without instructions has no value of `Hardware`, so there the
// compiler sees that this never runs.
#[allow(unreachable_code)]
fn pdep128(hardware: arch::Hardware, x: u128, mask: u128) -> u128 {
    let (mask_lo, mask_hi) = (mask as u64, (mask >> 64) as u64);
    let x_hi = soft::w128::high_half(x, count_ones64(hardware, mask_lo));
    let lo = arch::pdep64(hardware, x as u64, mask_lo);
    let hi = arch::pdep64(hardware, x_hi, mask_hi);
    lo as u128 | (hi as u128) << 64
}

/// Extract for `u128`, with the 64-bit instruction on each half of the
/// mask.
///
/// The bits from the high half go after the bits from the low half, of
/// which there are as many as the low half of the mask has set bits.
#[inline(always)]
// As in `pdep128`.
#[allow(unreachable_code)]
fn pext128(hardware: arch::Hardware, x: u128, mask: u128) -> u128 {
    let (mask_lo, mask_hi) = (mask as u64, (mask >> 64) as u64);
    let lo = arch::pext64(hardware, x as u64, mask_lo);
    let hi = arch::pext64(hardware, (x >> 64) as u64, mask_hi);
    soft::w128::join(lo, hi, count_ones64(hardware, mask_lo))
}

/// Defines `$name`: the position of the `n`th set bit of an `$T`, with the
/// instruction `$pdep`. A `0` without such a bit gives the width of `$T`.
macro_rules! nth_one_by_deposit {
    ($name:ident, $T:ty, $pdep:path) => {
        #[inline(always)]
        // As in `pdep128`.
        #[allow(unreachable_code)]
        fn $name(hardware: arch::Hardware, x: $T, n: u32) -> u32 {
            // Bit `n` alone, or nothing if `$T` has no such bit.
            let bit: $T = if n < <$T>::BITS { 1 << n } else { 0 };
            // With `x` as the mask, bit `n` lands on the `n`th set bit of
            // `x`. If `x` has no such bit, the result is zero, whose
            // trailing zeros number the width of `$T`.
            $pdep(hardware, bit, x).trailing_zeros()
        }
    };
}

/// Defines `$name`: the position of the `n`th set bit of an `$T`, with
/// `$nth_one` on the half of `x` that holds the bit. The count of the low
/// half says which half that is.
macro_rules! nth_one_by_halves {
    ($name:ident, $T:ty, $Half:ty, $nth_one:path, $count_ones:path) => {
        #[inline(always)]
        // As in `pdep128`.
        #[allow(unreachable_code)]
        fn $name(hardware: arch::Hardware, x: $T, n: u32) -> u32 {
            let lo = x as $Half;
            let in_lo = $count_ones(hardware, lo);
            // Which half it is depends on the data, and a branch on it
            // would often be predicted wrong.
            let is_lo = n < in_lo;
            let half = select_unpredictable(is_lo, lo, (x >> <$Half>::BITS) as $Half);
            let n = select_unpredictable(is_lo, n, n.wrapping_sub(in_lo));
            // The width of a half for "no such bit" in the high half
            // becomes the width of `$T`.
            select_unpredictable(is_lo, 0, <$Half>::BITS) + $nth_one(hardware, half, n)
        }
    };
}

nth_one_by_deposit!(nth_one32, u32, arch::pdep32);
// 32-bit x86 has no 64-bit instruction.
#[cfg(not(target_arch = "x86"))]
nth_one_by_deposit!(nth_one64, u64, arch::pdep64);
#[cfg(target_arch = "x86")]
nth_one_by_halves!(nth_one64, u64, u32, nth_one32, arch::count_ones32);
nth_one_by_halves!(nth_one128, u128, u64, nth_one64, count_ones64);

/// What [`Word`] is made of. Other crates cannot name these items, so they
/// can neither implement `Word` nor use what is in here.
mod sealed {
    use crate::arch::Hardware;
    use core::fmt;
    use core::hash::Hash;

    /// The traits of a plain value: what masks, values and tables all have.
    pub trait Value: Copy + Eq + Hash + fmt::Debug {}

    impl<T: Copy + Eq + Hash + fmt::Debug> Value for T {}

    /// An integer type's part of the software implementation and of the
    /// backend.
    pub trait SealedWord: Value {
        /// The `Table` of the module of [`soft`](crate::soft) for this
        /// type's width.
        type Table: Value;

        /// Makes the table for `mask`, at run time.
        fn table(mask: Self) -> Self::Table;

        /// Returns the mask that `table` was made from.
        fn table_mask(table: &Self::Table) -> Self;

        /// Deposit in software.
        fn soft_deposit(table: &Self::Table, x: Self) -> Self;

        /// Extract in software.
        fn soft_extract(table: &Self::Table, x: Self) -> Self;

        /// Deposit with the instruction.
        fn hard_deposit(hardware: Hardware, x: Self, mask: Self) -> Self;

        /// Extract with the instruction.
        fn hard_extract(hardware: Hardware, x: Self, mask: Self) -> Self;

        /// [`nth_one`](crate::nth_one) in software.
        fn soft_nth_one(x: Self, n: u32) -> u32;

        /// [`nth_one`](crate::nth_one) with the instruction.
        fn hard_nth_one(hardware: Hardware, x: Self, n: u32) -> u32;
    }
}

use sealed::{SealedWord, Value};

/// Implements [`SealedWord`] for each `$T` with:
///
/// - `$width`, the module of [`soft`] for the type's width;
/// - `$Via`, the integer that the instructions `$pdep` and `$pext` take
///   as the mask and give as the result. The types narrower than that are
///   widened with zeros. The value is cast to what the instruction takes
///   it as;
/// - `$nth_one`, the function that finds the `n`th set bit of a `$Via`
///   with the instruction.
macro_rules! impl_words {
    ($($(#[$cfg:meta])? $T:ident: $width:ident, $Via:ident, $pdep:path, $pext:path, $nth_one:path;)*) => {$(
        $(#[$cfg])?
        // `usize` is cast to the integer of its width. For the other types
        // the casts do nothing.
        #[allow(clippy::unnecessary_cast)]
        // The backend without instructions has no value of `Hardware`, so
        // there the compiler sees that the `hard_` methods never run.
        #[allow(unreachable_code)]
        impl SealedWord for $T {
            type Table = soft::$width::Table;

            #[inline(always)]
            fn table(mask: Self) -> Self::Table {
                soft::$width::prep_fast(mask as soft::$width::Int)
            }

            #[inline(always)]
            fn table_mask(table: &Self::Table) -> Self {
                soft::$width::mask(table) as $T
            }

            #[inline(always)]
            fn soft_deposit(table: &Self::Table, x: Self) -> Self {
                soft::$width::pdep(table, x as soft::$width::Int) as $T
            }

            #[inline(always)]
            fn soft_extract(table: &Self::Table, x: Self) -> Self {
                soft::$width::pext(table, x as soft::$width::Int) as $T
            }

            #[inline(always)]
            fn hard_deposit(hardware: arch::Hardware, x: Self, mask: Self) -> Self {
                $pdep(hardware, x as _, mask as $Via) as $T
            }

            #[inline(always)]
            fn hard_extract(hardware: arch::Hardware, x: Self, mask: Self) -> Self {
                $pext(hardware, x as _, mask as $Via) as $T
            }

            #[inline(always)]
            fn soft_nth_one(x: Self, n: u32) -> u32 {
                soft::$width::nth_one(x as soft::$width::Int, n)
            }

            #[inline(always)]
            fn hard_nth_one(hardware: arch::Hardware, x: Self, n: u32) -> u32 {
                // "No such bit" is the width of `$Via` there.
                $nth_one(hardware, x as $Via, n).min(Self::BITS)
            }
        }
    )*};
}

impl_words! {
    u8: w8, u32, pdep8, pext8, nth_one32;
    u16: w16, u32, pdep16, pext16, nth_one32;
    u32: w32, u32, arch::pdep32, arch::pext32, nth_one32;
    u64: w64, u64, arch::pdep64, arch::pext64, nth_one64;
    u128: w128, u128, pdep128, pext128, nth_one128;
    #[cfg(target_pointer_width = "16")]
    usize: w16, u32, arch::pdep32, arch::pext32, nth_one32;
    #[cfg(target_pointer_width = "32")]
    usize: w32, u32, arch::pdep32, arch::pext32, nth_one32;
    #[cfg(target_pointer_width = "64")]
    usize: w64, u64, arch::pdep64, arch::pext64, nth_one64;
}

/// Returns `a` as the type that it already is, under another name.
///
/// `const` code cannot call trait methods, so a `const fn` that takes any
/// [`Word`] cannot reach the word's module of [`soft`] through
/// [`SealedWord`]. `by_width!` finds the module by the size of the word
/// instead. This function then goes between the word and the module's
/// `Int`, and between the module's `Table` and the word's
/// [`Table`](SealedWord::Table). Nothing else uses it.
const fn same<A: Value, B: Value>(a: A) -> B {
    assert!(size_of::<A>() == size_of::<B>());
    // SAFETY: `Word` is sealed. Its implementations of one size are either
    // one type, or `usize` and the integer of its width. The module of
    // `soft` for that size has that integer as `Int`, and both types have
    // its `Table`. So this copies between two integers of one size, or to
    // the same type.
    unsafe { core::mem::transmute_copy(&a) }
}

/// Evaluates `$body` with `$width` naming the module of [`soft`] for the
/// width of `$T`. Use [`same`] in `$body` to go between `$T` and the types
/// of that module.
macro_rules! by_width {
    ($T:ty, |$width:ident| $body:expr) => {
        by_width!(@match $T, $width, $body, 1: w8, 2: w16, 4: w32, 8: w64, 16: w128)
    };
    (@match $T:ty, $width:ident, $body:expr, $($size:literal: $module:ident),*) => {
        match size_of::<$T>() {
            $($size => {
                use crate::soft::$module as $width;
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

/// Returns the position of the `n`th set bit of `x`. Both `n` and the
/// position count from zero at the lowest bit. If `x` has `n` or fewer set
/// bits, returns the width of `T` in bits.
///
/// ```
/// use pdep::nth_one;
///
/// assert_eq!(nth_one(0b1011_0100_u8, 0), 2);
/// assert_eq!(nth_one(0b1011_0100_u8, 3), 7);
/// // There are only four set bits.
/// assert_eq!(nth_one(0b1011_0100_u8, 4), 8);
/// ```
///
/// `nth_one(x, 0)` is `x.trailing_zeros()`.
///
/// With a fast instruction, this deposits bit `n` with `x` as the mask.
/// Without one, it does not use a [`Mask`], because a `Mask` would prepare
/// much more than one bit needs. It uses a shorter method made for this
/// question. So call this function for every new `x`: there is nothing to
/// prepare and nothing to keep.
#[inline]
#[must_use]
pub fn nth_one<T: Word>(x: T, n: u32) -> u32 {
    arch::Prepared::<T>::nth_one(x, n)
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
/// with [`Mask::new_const`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Mask<T: Word>(arch::Prepared<T>);

impl<T: Word> Mask<T> {
    /// Prepares `mask` for use, as far as the CPU this runs on needs it.
    #[inline]
    #[must_use]
    pub fn new(mask: T) -> Self {
        Self(arch::Prepared::new(mask))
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
        self.0.mask()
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
        self.0.deposit(x)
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
        self.0.extract(x)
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
    /// Wraps `mask`. This does no work.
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

    /// Makes the table for this mask.
    #[inline]
    const fn table(&self) -> T::Table {
        by_width!(T, |width| same(width::prep(same(self.0))))
    }

    /// Same as [`Mask::deposit`].
    #[inline]
    #[must_use]
    pub const fn deposit(&self, x: T) -> T {
        by_width!(T, |width| same(width::pdep(&same(self.table()), same(x))))
    }

    /// Same as [`Mask::extract`].
    #[inline]
    #[must_use]
    pub const fn extract(&self, x: T) -> T {
        by_width!(T, |width| same(width::pext(&same(self.table()), same(x))))
    }

    /// Prepares this mask for use at run time on any CPU.
    #[inline]
    #[must_use]
    pub const fn to_mask(&self) -> Mask<T> {
        Mask(arch::Prepared::from_table(self.0, self.table()))
    }
}
