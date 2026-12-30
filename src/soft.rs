//! The software implementation: the "sheep and goats" compress and expand
//! networks from Hacker's Delight (2nd ed., sections 7-4 and 7-5).
//!
//! Almost all of the work depends on the mask alone. [`prep`](w64::prep)
//! does that work once and keeps the result in a [`Table`](w64::Table).
//! Applying a table to a value is a short branch-free chain of shifts.
//!
//! There is one module per width: [`w8`], [`w16`], [`w32`], [`w64`] and
//! [`w128`]. All of them have the same items:
//!
//! | Item        | Meaning                                              |
//! |-------------|------------------------------------------------------|
//! | `Int`       | The integer of this width.                           |
//! | `Table`     | A mask with the work on it done.                     |
//! | `prep`      | Makes a `Table` from a mask. `const`.                |
//! | `prep_fast` | The same at run time, with any instruction allowed.  |
//! | `mask`      | Returns the mask that a `Table` was made from.       |
//! | `pdep`      | Deposit with a `Table`. `const`.                     |
//! | `pext`      | Extract with a `Table`. `const`.                     |

/// Returns `x ^ (x << 1) ^ (x << 2) ^ ...`, with one carry-less
/// multiplication by all ones.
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

/// Returns `x ^ (x << 1) ^ (x << 2) ^ ...`, with one carry-less
/// multiplication by all ones.
#[cfg(all(target_arch = "aarch64", target_feature = "aes"))]
#[inline(always)]
#[allow(dead_code)]
fn clmul_prefix_xor(x: u64) -> u64 {
    // SAFETY: `aes` (which provides PMULL) is enabled for the whole crate.
    unsafe { core::arch::aarch64::vmull_p64(x, u64::MAX) as u64 }
}

/// Returns `x ^ (x << 1) ^ (x << 2) ^ ...`, with one carry-less
/// multiplication by all ones.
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

/// Defines the module `$w` for the integer `$T` of `2^$steps` bits.
///
/// `$clmul` is the `cfg` condition under which `prep_fast` uses
/// `clmul_prefix_xor`.
macro_rules! width {
    // Builds the table for `$mask`, with `$prefix_xor` computing
    // `x ^ (x << 1) ^ (x << 2) ^ ...` of `$x`.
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
        /// The software implementation for one width. The
        /// [module above](super) lists the items.
        pub mod $w {
            /// The integer of this width.
            pub type Int = $T;

            /// A mask with the work on it done.
            #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
            pub struct Table {
                mask: $T,
                /// `moves[i]` has the bits of the mask that move right by
                /// `2^i` when compressing.
                moves: [$T; $steps],
            }

            /// Makes the table for `mask`.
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

            /// Like [`prep`], but not `const`, and so free to use a
            /// carry-less multiplication.
            #[cfg($clmul)]
            #[inline(always)]
            pub fn prep_fast(mask: $T) -> Table {
                width!(@prep $T, $steps, mask, |x| super::clmul_prefix_xor(x as u64) as $T)
            }

            /// Like [`prep`], but not `const`. This build has nothing
            /// faster to use, so it is the same.
            #[cfg(not($clmul))]
            #[inline(always)]
            pub fn prep_fast(mask: $T) -> Table {
                prep(mask)
            }

            /// Returns the mask that `table` was made from.
            #[inline(always)]
            pub const fn mask(table: &Table) -> $T {
                table.mask
            }

            /// Moves the bits of `x` under the mask to the low bits.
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

            /// Moves the low bits of `x` to the set bits of the mask. It
            /// is `pext` with the steps undone in reverse order.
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

/// [`width`] for a width that is worth a carry-less multiplication.
macro_rules! wide {
    ($w:ident, $T:ty, $steps:literal) => {
        width!(
            $w,
            $T,
            $steps,
            // Where `clmul_prefix_xor` exists.
            any(
                all(target_arch = "x86_64", target_feature = "pclmulqdq"),
                all(target_arch = "aarch64", target_feature = "aes"),
                all(
                    target_arch = "riscv64",
                    any(target_feature = "zbc", target_feature = "zbkc")
                ),
            )
        );
    };
}

wide!(w32, u32, 5);
wide!(w64, u64, 6);

/// The software implementation for `u128`: [`w64`] on each half of the
/// mask. The [module above](self) lists the items.
///
/// The halves are connected in one way only. The low half of the mask takes
/// as many of the low bits of the compact value as it has set bits. The
/// high half takes the bits after those.
pub mod w128 {
    use super::w64;

    /// The integer of this width.
    pub type Int = u128;

    /// A mask with the work on it done.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct Table {
        lo: w64::Table,
        hi: w64::Table,
    }

    /// Makes the table for `mask`.
    #[inline]
    pub const fn prep(mask: u128) -> Table {
        Table {
            lo: w64::prep(mask as u64),
            hi: w64::prep((mask >> 64) as u64),
        }
    }

    /// Like [`prep`], but not `const`, and so free to use a carry-less
    /// multiplication where the build has one.
    #[inline(always)]
    pub fn prep_fast(mask: u128) -> Table {
        Table {
            lo: w64::prep_fast(mask as u64),
            hi: w64::prep_fast((mask >> 64) as u64),
        }
    }

    /// Returns the mask that `table` was made from.
    #[inline(always)]
    pub const fn mask(table: &Table) -> u128 {
        w64::mask(&table.lo) as u128 | (w64::mask(&table.hi) as u128) << 64
    }

    /// Moves the bits of `x` under the mask to the low bits.
    #[inline]
    pub const fn pext(table: &Table, x: u128) -> u128 {
        let lo = w64::pext(&table.lo, x as u64);
        let hi = w64::pext(&table.hi, (x >> 64) as u64);
        lo as u128 | (hi as u128) << w64::mask(&table.lo).count_ones()
    }

    /// Moves the low bits of `x` to the set bits of the mask.
    #[inline]
    pub const fn pdep(table: &Table, x: u128) -> u128 {
        let x_hi = (x >> w64::mask(&table.lo).count_ones()) as u64;
        let lo = w64::pdep(&table.lo, x as u64);
        let hi = w64::pdep(&table.hi, x_hi);
        lo as u128 | (hi as u128) << 64
    }
}
