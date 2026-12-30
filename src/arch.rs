//! No hardware support on this target: everything goes through the software
//! implementation, and a prepared mask is its precomputed table.

macro_rules! width {
    ($w:ident, $T:ty) => {
        pub(crate) mod $w {
            use crate::soft::$w as soft;

            pub type P = soft::Table;

            #[inline]
            pub fn prep(mask: $T) -> P {
                soft::prep_fast(mask)
            }

            #[inline(always)]
            pub const fn from_table(table: &soft::Table) -> P {
                *table
            }

            #[inline(always)]
            pub const fn mask(p: &P) -> $T {
                p.mask
            }

            #[inline]
            pub fn pdep(p: &P, x: $T) -> $T {
                soft::pdep(p, x)
            }

            #[inline]
            pub fn pext(p: &P, x: $T) -> $T {
                soft::pext(p, x)
            }
        }
    };
}

width!(w8, u8);
width!(w16, u16);
width!(w32, u32);
width!(w64, u64);
