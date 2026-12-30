//! No hardware support on this target: everything goes through the software
//! implementation, and a prepared mask is its precomputed table.

macro_rules! impl_word {
    // The rest is for hardware backends.
    ($w:ident, $T:ty, $($hardware:tt)*) => {
        pub(crate) mod $w {
            use crate::soft::$w::Table;

            #[inline(always)]
            pub const fn from_table(table: &Table) -> Table {
                *table
            }
        }

        impl crate::sealed::SealedWord for $T {
            type Prepared = crate::soft::$w::Table;

            #[inline]
            fn prepare(mask: Self) -> Self::Prepared {
                crate::soft::$w::prep_fast(mask)
            }

            #[inline(always)]
            fn mask_of(table: &Self::Prepared) -> Self {
                table.mask
            }

            #[inline]
            fn deposit_prepared(table: &Self::Prepared, x: Self) -> Self {
                crate::soft::$w::pdep(table, x)
            }

            #[inline]
            fn extract_prepared(table: &Self::Prepared, x: Self) -> Self {
                crate::soft::$w::pext(table, x)
            }
        }
    };
}

impl_words!(impl_word);
