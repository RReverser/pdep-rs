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
//! | `nth_one`   | The position of the `n`th set bit, without a `Table`. |
//!
//! `nth_one` is a different algorithm: a broadword select (S. Vigna,
//! "Broadword Implementation of Rank/Select Queries", 2008). Deposit can
//! find the bit too, but it would build a whole `Table` to place one bit.

/// Returns the number of set bits of each byte of `x`, in that byte.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn byte_popcounts(x: u64) -> u64 {
    use core::arch::aarch64::*;
    // SAFETY: every AArch64 target of Rust has NEON.
    unsafe { vget_lane_u64::<0>(vreinterpret_u64_u8(vcnt_u8(vcreate_u8(x)))) }
}

/// Returns the number of set bits of each byte of `x`, in that byte.
#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
#[inline(always)]
fn byte_popcounts(x: u64) -> u64 {
    use core::arch::wasm32::*;
    u64x2_extract_lane::<0>(i8x16_popcnt(u64x2_splat(x)))
}

/// Returns the number of set bits of each byte of `x`, in that byte.
///
/// These are the first steps of the parallel popcount (Hacker's Delight,
/// section 5-1): count the bits of each pair, add the pairs into nibbles,
/// and add the nibbles into bytes.
#[cfg(not(any(
    target_arch = "aarch64",
    all(target_arch = "wasm32", target_feature = "simd128")
)))]
#[inline(always)]
fn byte_popcounts(x: u64) -> u64 {
    let pairs = x - ((x >> 1) & 0x5555_5555_5555_5555);
    let nibbles = (pairs & 0x3333_3333_3333_3333) + ((pairs >> 2) & 0x3333_3333_3333_3333);
    (nibbles + (nibbles >> 4)) & 0x0F0F_0F0F_0F0F_0F0F
}

/// For each byte value and each `n` below 8, the position of the byte's
/// `n`th set bit, counting from zero.
const NTH_ONE_OF_BYTE: [[u8; 8]; 256] = {
    let mut table = [[0; 8]; 256];
    let mut byte = 0;
    while byte < 256 {
        let mut n = 0;
        let mut bit = 0;
        while bit < 8 {
            if byte >> bit & 1 == 1 {
                table[byte][n] = bit;
                n += 1;
            }
            bit += 1;
        }
        byte += 1;
    }
    table
};

/// Returns the position of the `n`th set bit of `x`, counting from zero, or
/// 64 if `x` has `n` or fewer set bits.
///
/// It finds the byte that holds the bit by comparing `n` with the count of
/// set bits up to each byte, all eight at once in one register. A table
/// then gives the position within that byte.
#[inline]
pub fn nth_one_u64(x: u64, n: u32) -> u32 {
    /// One in every byte.
    const ONES: u64 = u64::from_ne_bytes([1; 8]);
    /// The top bit of every byte.
    const TOPS: u64 = ONES << 7;

    // Byte `i` of this holds the number of set bits of bytes `0..=i`.
    let sums = byte_popcounts(x).wrapping_mul(ONES);
    let n = u64::from(n);
    // The last byte has the number of all set bits.
    if n >= sums >> 56 {
        return u64::BITS;
    }
    // The top bit of byte `i` is set where that byte's sum is at most `n`:
    // the bytes that end before the bit.
    let before = (((n * ONES) | TOPS) - sums) & TOPS;
    // Eight times how many such bytes there are: where the bit's byte
    // starts.
    let start = ((before >> 7).wrapping_mul(ONES) >> 53) & !7;
    // How many set bits of that byte come before the bit: fewer than 8,
    // since the byte holds the bit. The mask says so to the compiler, which
    // then needs no check of the index.
    let n_in_byte = (n - ((sums << 8) >> start & 0xFF)) & 7;
    let byte = (x >> start & 0xFF) as usize;
    start as u32 + u32::from(NTH_ONE_OF_BYTE[byte][n_in_byte as usize])
}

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

            /// Returns the position of the `n`th set bit of `x`, counting
            /// from zero, or the width if `x` has `n` or fewer set bits.
            #[inline(always)]
            pub fn nth_one(x: $T, n: u32) -> u32 {
                // 64 for "no such bit" becomes the width.
                super::nth_one_u64(x as u64, n).min(<$T>::BITS)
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

    /// Returns the position of the `n`th set bit of `x`, counting from
    /// zero, or 128 if `x` has `n` or fewer set bits.
    #[inline]
    pub fn nth_one(x: u128, n: u32) -> u32 {
        let (lo, hi) = (x as u64, (x >> 64) as u64);
        let in_lo = lo.count_ones();
        if n < in_lo {
            w64::nth_one(lo, n)
        } else {
            // 64 for "no such bit" in the high half becomes 128.
            64 + w64::nth_one(hi, n - in_lo)
        }
    }
}
