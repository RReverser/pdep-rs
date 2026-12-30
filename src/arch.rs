//! No hardware support on this target: everything goes through the software
//! implementation, and a prepared mask is its precomputed table.

macro_rules! width {
    ($w:ident, $T:ty) => {
        pub(crate) mod $w {
            use crate::soft::$w as soft;

            pub type P = soft::Table;

            #[inline(always)]
            pub const fn from_table(table: &soft::Table) -> P {
                *table
            }
        }

        impl crate::sealed::SealedWord for $T {
            type Prepared = $w::P;

            #[inline]
            fn prepare(mask: Self) -> $w::P {
                crate::soft::$w::prep_fast(mask)
            }

            #[inline(always)]
            fn mask_of(table: &$w::P) -> Self {
                table.mask
            }

            #[inline]
            fn deposit_prepared(table: &$w::P, x: Self) -> Self {
                crate::soft::$w::pdep(table, x)
            }

            #[inline]
            fn extract_prepared(table: &$w::P, x: Self) -> Self {
                crate::soft::$w::pext(table, x)
            }
        }
    };
}

width!(w8, u8);
width!(w16, u16);
width!(w32, u32);
width!(w64, u64);
