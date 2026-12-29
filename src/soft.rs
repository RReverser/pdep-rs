//! Software implementation: the "sheep and goats" compress and expand
//! networks from Hacker's Delight (2nd ed., section 7-4 and 7-5).
//!
//! Almost all of the work depends on the mask alone and is done once by
//! `prep`; applying the resulting table to a value is a short branch-free
//! chain of shifts. Everything here is `const`, so the other backends use it
//! for compile-time evaluation too.

/// `x ^ (x << 1) ^ (x << 2) ^ ...` in a single carry-less multiplication.
#[cfg(all(target_arch = "x86_64", target_feature = "pclmulqdq"))]
#[inline(always)]
#[allow(dead_code)]
fn clmul_prefix_xor(x: u64) -> u64 {
    use core::arch::x86_64::*;
    // SAFETY: `pclmulqdq` (and so SSE2) is enabled for the whole crate.
    unsafe {
        let product = _mm_clmulepi64_si128(_mm_cvtsi64_si128(x as i64), _mm_set1_epi8(-1), 0);
        _mm_cvtsi128_si64(product) as u64
    }
}

/// `x ^ (x << 1) ^ (x << 2) ^ ...` in a single carry-less multiplication.
#[cfg(all(target_arch = "aarch64", target_feature = "aes"))]
#[inline(always)]
#[allow(dead_code)]
fn clmul_prefix_xor(x: u64) -> u64 {
    // SAFETY: `aes` (which provides PMULL) is enabled for the whole crate.
    unsafe { core::arch::aarch64::vmull_p64(x, u64::MAX) as u64 }
}

/// `x ^ (x << 1) ^ (x << 2) ^ ...` in a single carry-less multiplication.
#[cfg(all(
    target_arch = "riscv64",
    any(target_feature = "zbc", target_feature = "zbkc")
))]
#[inline(always)]
#[allow(dead_code)]
fn clmul_prefix_xor(x: u64) -> u64 {
    let product: u64;
    // SAFETY: `clmul` is provided by both Zbc and Zbkc, one of which is
    // enabled for the whole crate; it only reads and writes the registers.
    unsafe {
        core::arch::asm!(
            "clmul {product}, {x}, {ones}",
            product = lateout(reg) product,
            x = in(reg) x,
            ones = in(reg) u64::MAX,
            options(pure, nomem, nostack, preserves_flags),
        );
    }
    product
}

macro_rules! width {
    // Builds the table for `$mask`, with `$prefix_xor` computing
    // `x ^ (x << 1) ^ (x << 2) ^ ...`.
    (@prep $T:ty, $steps:literal, $mask:ident, |$x:ident| $prefix_xor:expr) => {{
        let mut moves = [0; $steps];
        let mut m = $mask;
        // Bits that still have to move: those with a 0 in the mask
        // immediately to their right...
        let mut mk = !m << 1;
        let mut i = 0;
        while i < $steps {
            // ...an odd number of times: these move by 2^i in this step.
            let mp = {
                let $x = mk;
                $prefix_xor
            };
            let mv = mp & m;
            moves[i] = mv;
            m = (m ^ mv) | (mv >> (1 << i));
            mk &= !mp;
            i += 1;
        }
        Table { mask: $mask, moves }
    }};

    ($w:ident, $T:ty, $steps:literal, $clmul:meta) => {
        pub mod $w {
            /// A mask and, for each power of two, which of the mask bits
            /// move right by that far when compressing.
            #[derive(Clone, Copy)]
            pub struct Table {
                pub(crate) mask: $T,
                pub(crate) moves: [$T; $steps],
            }

            #[inline]
            pub const fn prep(mask: $T) -> Table {
                width!(@prep $T, $steps, mask, |x| {
                    let mut x = x;
                    let mut shift = 1;
                    while shift < <$T>::BITS {
                        x ^= x << shift;
                        shift <<= 1;
                    }
                    x
                })
            }

            /// Like [`prep`], but free to use instructions that are not
            /// available in `const` evaluation.
            #[cfg($clmul)]
            #[inline(always)]
            #[allow(dead_code)] // The hardware backends don't need it.
            pub fn prep_fast(mask: $T) -> Table {
                width!(@prep $T, $steps, mask, |x| super::clmul_prefix_xor(x as u64) as $T)
            }

            /// Like [`prep`], but free to use instructions that are not
            /// available in `const` evaluation.
            #[cfg(not($clmul))]
            #[inline(always)]
            #[allow(dead_code)] // The hardware backends don't need it.
            pub fn prep_fast(mask: $T) -> Table {
                prep(mask)
            }

            /// A table that must not be used, for where only the mask
            /// will be.
            #[inline(always)]
            #[allow(dead_code)] // Only x86 needs it.
            pub const fn unprepared(mask: $T) -> Table {
                Table {
                    mask,
                    moves: [0; $steps],
                }
            }

            #[inline]
            pub const fn pext(table: &Table, x: $T) -> $T {
                let mut x = x & table.mask;
                let mut i = 0;
                while i < $steps {
                    let moved = x & table.moves[i];
                    x = (x ^ moved) | (moved >> (1 << i));
                    i += 1;
                }
                x
            }

            #[inline]
            pub const fn pdep(table: &Table, x: $T) -> $T {
                let mut x = x;
                let mut i = $steps;
                while i > 0 {
                    i -= 1;
                    let mv = table.moves[i];
                    x = (x & !mv) | ((x << (1 << i)) & mv);
                }
                x & table.mask
            }
        }
    };
}

// A carry-less multiplication only beats the plain shifts on wider words.
width!(w8, u8, 3, any());
width!(w16, u16, 4, any());
width!(
    w32,
    u32,
    5,
    any(
        all(target_arch = "x86_64", target_feature = "pclmulqdq"),
        all(target_arch = "aarch64", target_feature = "aes"),
        all(
            target_arch = "riscv64",
            any(target_feature = "zbc", target_feature = "zbkc")
        ),
    )
);
width!(
    w64,
    u64,
    6,
    any(
        all(target_arch = "x86_64", target_feature = "pclmulqdq"),
        all(target_arch = "aarch64", target_feature = "aes"),
        all(
            target_arch = "riscv64",
            any(target_feature = "zbc", target_feature = "zbkc")
        ),
    )
);
