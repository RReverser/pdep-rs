//! No hardware support on this target: everything goes through the software
//! implementation, and a prepared mask is its precomputed table.

pub(crate) fn backend() -> crate::Backend {
    crate::Backend::Software
}

macro_rules! width {
    ($w:ident, $T:ty) => {
        pub(crate) mod $w {
            use crate::soft::$w as soft;

            pub type P = soft::Table;

            #[inline]
            pub const fn prep(mask: $T) -> P {
                soft::prep(mask)
            }

            #[inline]
            pub fn prep_runtime(mask: $T) -> P {
                soft::prep_fast(mask)
            }

            #[inline(always)]
            pub const fn mask(p: &P) -> $T {
                p.mask
            }

            #[inline]
            pub const fn soft_pdep(p: &P, x: $T) -> $T {
                soft::pdep(p, x)
            }

            #[inline]
            pub const fn soft_pext(p: &P, x: $T) -> $T {
                soft::pext(p, x)
            }

            #[inline]
            pub fn pdep(p: &P, x: $T) -> $T {
                soft::pdep(p, x)
            }

            #[inline]
            pub fn pext(p: &P, x: $T) -> $T {
                soft::pext(p, x)
            }

            #[inline]
            pub fn pdep_once(x: $T, mask: $T) -> $T {
                soft::pdep(&soft::prep_fast(mask), x)
            }

            #[inline]
            pub fn pext_once(x: $T, mask: $T) -> $T {
                soft::pext(&soft::prep_fast(mask), x)
            }
        }
    };
}

width!(w8, u8);
width!(w16, u16);
width!(w32, u32);
width!(w64, u64);
