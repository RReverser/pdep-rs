//! The backend for targets without hardware support: every mask uses the
//! software implementation.

use crate::sealed::SealedWord;
use core::convert::Infallible;

/// This backend has no instructions, so there is no proof that they exist.
pub type Hardware = Infallible;

/// Defines the instructions that the crate expects of a backend. Nothing
/// can call them here, because nothing can make a [`Hardware`].
macro_rules! no_instructions {
    ($($name:ident: $T:ty;)*) => {$(
        pub fn $name(hardware: Hardware, _x: $T, _mask: $T) -> $T {
            match hardware {}
        }
    )*};
}

no_instructions! {
    pdep32: u32;
    pext32: u32;
    pdep64: u64;
    pext64: u64;
}

/// What a `Mask` stores: the table of the software implementation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Prepared<T: SealedWord>(T::Table);

impl<T: SealedWord> Prepared<T> {
    /// Prepares `mask` at run time.
    #[inline(always)]
    pub fn new(mask: T) -> Self {
        Self(T::table(mask))
    }

    /// Prepares `mask` at compile time, given its table.
    #[inline(always)]
    pub const fn from_table(_mask: T, table: T::Table) -> Self {
        Self(table)
    }

    /// Returns the mask itself.
    #[inline(always)]
    pub fn mask(&self) -> T {
        T::table_mask(&self.0)
    }

    /// Deposit in software.
    #[inline(always)]
    pub fn deposit(&self, x: T) -> T {
        T::soft_deposit(&self.0, x)
    }

    /// Extract in software.
    #[inline(always)]
    pub fn extract(&self, x: T) -> T {
        T::soft_extract(&self.0, x)
    }

    /// [`nth_one`](crate::nth_one) in software. It needs no table.
    #[inline(always)]
    pub fn nth_one(x: T, n: u32) -> u32 {
        T::soft_nth_one(x, n)
    }
}
