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
//! `nth_one` is a different algorithm. Deposit can find the bit too, but it
//! would build a whole `Table` to place one bit. For 8 and 16 bits,
//! `nth_one` looks the position up in a table of all bytes. For wider
//! integers it is a broadword select (S. Vigna, "Broadword Implementation
//! of Rank/Select Queries", 2008).

/// Returns the number of set bits of each byte of `x`, in that byte.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn byte_popcounts(x: u64) -> u64 {
    use core::arch::aarch64::*;
    // SAFETY: every AArch64 target of Rust has NEON.
    unsafe { vget_lane_u64::<0>(vreinterpret_u64_u8(vcnt_u8(vcreate_u8(x)))) }
}

/// Returns the number of set bits of each byte of `x`, in that byte.
///
/// WebAssembly without SIMD has no instruction for this.
#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
#[inline(always)]
fn byte_popcounts(x: u64) -> u64 {
    use core::arch::wasm32::*;
    u64x2_extract_lane::<0>(i8x16_popcnt(u64x2_splat(x)))
}

/// Defines `$name`, which returns the number of set bits of each byte of an
/// `$T`, in that byte.
///
/// These are the first steps of the parallel popcount (Hacker's Delight,
/// section 5-1): count the bits of each pair, add the pairs into nibbles,
/// and add the nibbles into bytes.
macro_rules! plain_byte_popcounts {
    ($(#[$cfg:meta])? $name:ident, $T:ty) => {
        $(#[$cfg])?
        #[inline(always)]
        fn $name(x: $T) -> $T {
            /// `0101...`: the low bit of every pair.
            const PAIRS: $T = <$T>::MAX / 3;
            /// `0011...`: the low pair of every nibble.
            const NIBBLES: $T = <$T>::MAX / 5;
            /// `00001111...`: the low nibble of every byte.
            const BYTES: $T = <$T>::MAX / 17;

            let pairs = x - ((x >> 1) & PAIRS);
            let nibbles = (pairs & NIBBLES) + ((pairs >> 2) & NIBBLES);
            (nibbles + (nibbles >> 4)) & BYTES
        }
    };
}

plain_byte_popcounts!(
    // Where `nth_one_u64` is a broadword select and no instruction counts.
    #[cfg(all(
        any(
            target_pointer_width = "64",
            target_arch = "x86_64",
            target_arch = "wasm32"
        ),
        not(target_arch = "aarch64"),
        not(all(target_arch = "wasm32", target_feature = "simd128"))
    ))]
    byte_popcounts,
    u64
);
plain_byte_popcounts!(
    #[cfg(not(any(
        target_arch = "aarch64",
        all(target_arch = "wasm32", target_feature = "simd128")
    )))]
    byte_popcounts_u32,
    u32
);

/// Returns the number of set bits of each byte of `x`, in that byte, with
/// the instruction that [`byte_popcounts`] uses.
#[cfg(any(
    target_arch = "aarch64",
    all(target_arch = "wasm32", target_feature = "simd128")
))]
#[inline(always)]
fn byte_popcounts_u32(x: u32) -> u32 {
    byte_popcounts(x.into()) as u32
}

/// For each byte value and each `n` below 8, the position of the byte's
/// `n`th set bit, counting from zero, or 8 if the byte has no such bit.
const NTH_ONE_OF_BYTE: [[u8; 8]; 256] = {
    let mut table = [[8; 8]; 256];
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

// Each `nth_one_*` below returns the position of the `n`th set bit of `x`,
// counting from zero, or the width of `x` if `x` has `n` or fewer set bits.
//
// Each width has the method that models of several CPUs found the shortest
// for it. A byte is one table lookup, and 16 bits are two. From 32 bits on,
// more lookups in a row would cost more than the broadword select.

/// [`nth_one`](w8::nth_one) for a byte: one table lookup.
#[inline(always)]
pub fn nth_one_u8(x: u8, n: u32) -> u32 {
    if n < 8 {
        NTH_ONE_OF_BYTE[x as usize][n as usize].into()
    } else {
        8
    }
}

/// [`nth_one`](w16::nth_one) for 16 bits: the count of the low byte says
/// which byte holds the bit, and a table lookup finds the bit there.
#[inline(always)]
pub fn nth_one_u16(x: u16, n: u32) -> u32 {
    let low = x as u8;
    let in_low = low.count_ones();
    // One expression for both bytes, so that the compiler selects the byte
    // rather than branches: which byte it is depends on the data, and a
    // branch on it would often be predicted wrong.
    let (byte, n, start) = if n < in_low {
        (low, n, 0)
    } else {
        ((x >> 8) as u8, n - in_low, 8)
    };
    // 8 for "no such bit" in the high byte becomes 16.
    start + nth_one_u8(byte, n)
}

/// Defines `$name`, the broadword select for the integer `$T`, with
/// `$byte_popcounts` to count the set bits of each byte.
///
/// It finds the byte that holds the bit by comparing `n` with the count of
/// set bits up to each byte, for all bytes at once in one register. A
/// table then gives the position within that byte.
macro_rules! broadword {
    ($(#[$cfg:meta])? $name:ident, $T:ty, $byte_popcounts:ident) => {
        $(#[$cfg])?
        #[inline]
        pub fn $name(x: $T, n: u32) -> u32 {
            /// One in every byte.
            const ONES: $T = <$T>::MAX / 0xFF;
            /// The top bit of every byte.
            const TOPS: $T = ONES << 7;
            /// The shift that leaves the top byte.
            const TOP: u32 = <$T>::BITS - 8;

            // Byte `i` of this holds the number of set bits of bytes
            // `0..=i`.
            let sums = $byte_popcounts(x).wrapping_mul(ONES);
            // The top byte has the number of all set bits.
            if n >= (sums >> TOP) as u32 {
                return <$T>::BITS;
            }
            let n = <$T>::from(n);
            // The top bit of byte `i` is set where that byte's sum is at
            // most `n`: the bytes that end before the bit.
            let before = (((n * ONES) | TOPS) - sums) & TOPS;
            // Eight times how many such bytes there are: where the bit's
            // byte starts.
            let start = ((before >> 7).wrapping_mul(ONES) >> TOP) << 3;
            // How many set bits of that byte come before the bit: fewer
            // than 8, since the byte holds the bit. The mask says so to the
            // compiler, which then needs no check of the index.
            let n_in_byte = (n - ((sums << 8) >> start & 0xFF)) & 7;
            let byte = (x >> start & 0xFF) as usize;
            start as u32 + u32::from(NTH_ONE_OF_BYTE[byte][n_in_byte as usize])
        }
    };
}

broadword!(nth_one_u32, u32, byte_popcounts_u32);

// Targets with 64-bit registers. The pointer width alone does not say:
// WebAssembly and the 32-bit ABIs of 64-bit CPUs have them too.
broadword!(
    #[cfg(any(
        target_pointer_width = "64",
        target_arch = "x86_64",
        target_arch = "aarch64",
        target_arch = "wasm32"
    ))]
    nth_one_u64,
    u64,
    byte_popcounts
);

/// Returns the `moves` of the table for `mask`: `width!`'s `@moves`,
/// done in vector registers with one carry-less multiplication a step.
///
/// The steps form one long chain, and a carry-less multiplication works in
/// a vector register. Keeping the whole chain there saves a trip to the
/// general registers and back in every step.
///
/// A mask narrower than 64 bits is passed with zeros above it.
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[inline]
#[target_feature(enable = "pclmulqdq")]
fn clmul_moves_in_vectors<const STEPS: usize>(mask: u64) -> [u64; STEPS] {
    #[cfg(target_arch = "x86")]
    use core::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use core::arch::x86_64::*;

    let ones = _mm_set1_epi8(-1);
    // Only the low half of each register is in use.
    let mut m = _mm_set_epi64x(0, mask as i64);
    let mut mk = _mm_set_epi64x(0, (!mask << 1) as i64);
    let mut moves = [0; STEPS];
    let mut i = 0;
    while i < STEPS {
        // The low half of the product by all ones is
        // `mk ^ (mk << 1) ^ (mk << 2) ^ ...`.
        let mp = _mm_clmulepi64_si128(mk, ones, 0);
        let mv = _mm_and_si128(mp, m);
        #[cfg(target_arch = "x86_64")]
        {
            moves[i] = _mm_cvtsi128_si64(mv) as u64;
        }
        // 32-bit x86 has no instruction that reads the 64 bits at once.
        // The caller of a narrow mask drops the high part, and the
        // compiler drops the instructions for it.
        #[cfg(target_arch = "x86")]
        {
            let high = _mm_cvtsi128_si32(_mm_srli_epi64::<32>(mv)) as u32;
            moves[i] = _mm_cvtsi128_si32(mv) as u32 as u64 | (high as u64) << 32;
        }
        let moved = _mm_srl_epi64(mv, _mm_cvtsi32_si128(1 << i));
        m = _mm_or_si128(_mm_xor_si128(m, mv), moved);
        mk = _mm_andnot_si128(mp, mk);
        i += 1;
    }
    moves
}

/// Returns the `moves` of the table for `mask`, made with carry-less
/// multiplications, if this CPU has the instruction.
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[inline(always)]
fn clmul_moves<const STEPS: usize>(mask: u64) -> Option<[u64; STEPS]> {
    use crate::arch::Clmul;

    // SAFETY: a `Clmul` exists only on a CPU with PCLMULQDQ, which is the
    // feature of `clmul_moves_in_vectors`.
    Clmul::get().map(|_: Clmul| unsafe { clmul_moves_in_vectors(mask) })
}

/// The carry-less multiplication of AArch64.
#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
mod pmull {
    use core::arch::{aarch64::*, asm};

    /// Proof that this CPU has PMULL for 64-bit integers, which is part of
    /// the `aes` feature.
    ///
    /// Only [`Pmull::get`] makes one.
    #[derive(Clone, Copy, Debug)]
    pub struct Pmull(());

    impl Pmull {
        /// Returns the proof, if this CPU has the instruction. A build
        /// that does not require `aes` asks the operating system for it,
        /// which takes `std`.
        ///
        /// The condition lists the systems that `std` can ask. On any
        /// other, `std` may not exist, and would always answer no.
        #[inline(always)]
        pub fn get() -> Option<Self> {
            #[cfg(all(
                feature = "std",
                not(target_feature = "aes"),
                any(
                    target_os = "linux",
                    target_os = "android",
                    target_os = "windows",
                    target_os = "freebsd",
                    target_os = "openbsd",
                    target_vendor = "apple"
                )
            ))]
            {
                extern crate std;
                if std::arch::is_aarch64_feature_detected!("aes") {
                    return Some(Self(()));
                }
            }
            cfg!(target_feature = "aes").then_some(Self(()))
        }

        /// Returns `x ^ (x << 1) ^ (x << 2) ^ ...`, with one carry-less
        /// multiplication by all ones.
        ///
        /// The instruction is written out because a function that enables
        /// `aes` for the intrinsic would stay a call in a build that does
        /// not require `aes`.
        #[inline]
        #[target_feature(enable = "neon")]
        pub fn prefix_xor(self, x: uint64x1_t) -> uint64x1_t {
            let product: uint64x1_t;
            // SAFETY: `self` proves that the CPU has the instruction, which
            // only reads and writes the registers.
            unsafe {
                asm_of_feature!(
                    "aes",
                    // This code may be inlined into a crate built without
                    // the feature, as doctests are.
                    ".arch_extension aes",
                    "pmull {product:v}.1q, {x:v}.1d, {ones:v}.1d",
                    product = lateout(vreg) product,
                    x = in(vreg) x,
                    ones = in(vreg) u64::MAX,
                );
            }
            product
        }
    }

    /// Returns `x` as it is, in a vector register.
    ///
    /// The compiler cannot see through this. Otherwise it would find that
    /// `x` is also needed in a general register, and would do the work of
    /// the vector register there, with a trip back in every step.
    #[inline]
    #[target_feature(enable = "neon")]
    pub fn in_vector_register(mut x: uint64x1_t) -> uint64x1_t {
        // SAFETY: there is no instruction here, only a comment for the
        // assembler.
        unsafe {
            asm!(
                "/* {x:v} */",
                x = inout(vreg) x,
                options(pure, nomem, nostack, preserves_flags),
            );
        }
        x
    }
}

/// Returns the `moves` of the table for each of `masks`: `width!`'s
/// `@moves` with one carry-less multiplication a step.
///
/// The steps form two chains. The chain through `mk` has the
/// multiplication, which works in a vector register, and so `mk` stays in
/// one. The chain through `m` is shorter in the general registers.
///
/// Each step is done for every mask before the next step. A core that runs
/// instructions in order then works on one mask while the multiplication
/// for another is under way.
#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
#[inline]
#[target_feature(enable = "neon")]
fn clmul_moves_in_vectors<const STEPS: usize, const MASKS: usize>(
    pmull: pmull::Pmull,
    masks: [u64; MASKS],
) -> [[u64; STEPS]; MASKS] {
    use core::arch::aarch64::*;

    let mut moves = [[0; STEPS]; MASKS];
    let mut m = masks;
    let mut mk = masks.map(|mask| vcreate_u64(!mask << 1));
    let mut i = 0;
    while i < STEPS {
        let mut mp = [vcreate_u64(0); MASKS];
        for k in 0..MASKS {
            mp[k] = pmull.prefix_xor(mk[k]);
            mk[k] = pmull::in_vector_register(vbic_u64(mk[k], mp[k]));
        }
        for k in 0..MASKS {
            let mv = vget_lane_u64::<0>(mp[k]) & m[k];
            moves[k][i] = mv;
            m[k] = (m[k] ^ mv) | (mv >> (1 << i));
        }
        i += 1;
    }
    moves
}

/// Returns the `moves` of the table for each of `masks`, made with
/// carry-less multiplications, if this CPU has the instruction.
///
/// Only for 64 bits. A table for fewer bits takes shorter shifts, and the
/// cores that run instructions in order make it faster with those: their
/// vector instructions are slow.
#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
#[inline(always)]
fn clmul_moves_of_each<const STEPS: usize, const MASKS: usize>(
    masks: [u64; MASKS],
) -> Option<[[u64; STEPS]; MASKS]> {
    if STEPS < 6 {
        return None;
    }
    let pmull = pmull::Pmull::get()?;
    // SAFETY: the build requires NEON, which is the feature of
    // `clmul_moves_in_vectors`.
    Some(unsafe { clmul_moves_in_vectors(pmull, masks) })
}

/// [`clmul_moves_of_each`] for one mask.
#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
#[inline(always)]
fn clmul_moves<const STEPS: usize>(mask: u64) -> Option<[u64; STEPS]> {
    clmul_moves_of_each([mask]).map(|[moves]| moves)
}

/// [`clmul_moves_of_each`] for two masks.
#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
#[inline(always)]
fn clmul_moves_pair<const STEPS: usize>(masks: [u64; 2]) -> Option<[[u64; STEPS]; 2]> {
    clmul_moves_of_each(masks)
}

/// Returns the `moves` of the tables for two masks, each from
/// [`clmul_moves`].
#[cfg(not(all(target_arch = "aarch64", target_feature = "neon")))]
#[inline(always)]
fn clmul_moves_pair<const STEPS: usize>(masks: [u64; 2]) -> Option<[[u64; STEPS]; 2]> {
    Some([clmul_moves(masks[0])?, clmul_moves(masks[1])?])
}

/// Returns `x ^ (x << 1) ^ (x << 2) ^ ...`, with one carry-less
/// multiplication by all ones.
#[cfg(all(
    target_arch = "riscv64",
    any(target_feature = "zbc", target_feature = "zbkc")
))]
#[inline(always)]
fn clmul_prefix_xor(x: u64) -> u64 {
    let product: u64;
    // SAFETY: `clmul` is provided by both Zbc and Zbkc, and this function
    // exists only in a build that requires a CPU with one of them; the
    // instruction only reads and writes the registers.
    unsafe {
        core::arch::asm!(
            // This code may be inlined into a crate built without the
            // extension, as doctests are.
            ".option push",
            ".option arch, +zbc",
            "clmul {product}, {x}, {ones}",
            ".option pop",
            product = lateout(reg) product,
            x = in(reg) x,
            ones = in(reg) u64::MAX,
            options(pure, nomem, nostack, preserves_flags),
        );
    }
    product
}

/// Returns `x` as it is, in a general register.
///
/// The compiler cannot see through this. Two halves do the same steps, and
/// it would otherwise do both at once in vector registers. That takes
/// longer from start to end, because each vector instruction does.
///
/// This is only for a table made at run time. For one made at compile
/// time, it would hide from the compiler which steps the mask does not
/// need.
#[cfg(target_arch = "aarch64")]
#[allow(dead_code)]
#[inline(always)]
fn apart(mut x: u64) -> u64 {
    // SAFETY: there is no instruction here, only a comment for the
    // assembler.
    unsafe {
        core::arch::asm!(
            "/* {x} */",
            x = inout(reg) x,
            options(pure, nomem, nostack, preserves_flags),
        );
    }
    x
}

/// Other targets do not need the barrier.
#[cfg(not(target_arch = "aarch64"))]
#[allow(dead_code)]
#[inline(always)]
fn apart(x: u64) -> u64 {
    x
}

/// Defines the module `$w` for the integer `$T` of `2^$steps` bits.
///
/// - `$Reg` is the integer that the steps are computed in: `$T`, or a wider
///   one where the CPU's registers are wider. Arithmetic on less than a
///   register costs extra instructions that cut the results back to size.
/// - `$Store` is the integer that a table keeps each of its values in:
///   `$T` or a wider one. See [`narrow_store`].
/// - `$nth_one` is the `nth_one_*` function for `$T`.
/// - `$prep` says where `prep` and `prep_fast` get a table: `computed` or
///   `looked_up`.
macro_rules! width {
    // Evaluates to the `moves` of the table for `$mask`, with `$prefix_xor`
    // computing `x ^ (x << 1) ^ (x << 2) ^ ...` of `$x`.
    (@moves $Store:ty, $Reg:ty, $steps:expr, $mask:ident, |$x:ident| $prefix_xor:expr) => {{
        let mut moves = [0; $steps];
        let mut m = $mask as $Reg;
        // Bits that still have to move: those with a 0 in the mask
        // immediately to their right...
        let mut mk = (!$mask << 1) as $Reg;
        let mut i = 0;
        while i < $steps {
            // ...an odd number of times: these move by 2^i in this step.
            // Above the width of `$T` this has bits that mean nothing; `m`
            // and `mk` have none there, and so remove them.
            let mp = {
                let $x = mk;
                $prefix_xor
            };
            let mv = mp & m;
            moves[i] = mv as $Store;
            m = (m ^ mv) | (mv >> (1 << i));
            mk &= !mp;
            i += 1;
        }
        moves
    }};

    // `prep` and `prep_fast` that do the work.
    (@prep computed, $T:ty, $Store:ty, $steps:literal) => {
        /// Makes the table for `mask`.
        #[inline]
        pub const fn prep(mask: $T) -> Table {
            compute(mask)
        }

        /// Like [`prep`], but not `const`, and so free to use a carry-less
        /// multiplication if the CPU has one.
        #[inline(always)]
        pub fn prep_fast(mask: $T) -> Table {
            match super::clmul_moves::<$steps>(mask.into()) {
                Some(moves) => Table {
                    mask: mask as $Store,
                    moves: moves.map(|mv| mv as $Store),
                },
                None => prep(mask),
            }
        }

        /// [`prep_fast`] for two masks at once.
        // Only a width that is a half of another needs this.
        #[allow(dead_code)]
        #[inline(always)]
        pub fn prep_fast_pair(masks: [$T; 2]) -> [Table; 2] {
            let [first, mut second] = match super::clmul_moves_pair::<$steps>(masks.map(u64::from)) {
                Some(moves) => [0, 1].map(|half| Table {
                    mask: masks[half] as $Store,
                    moves: moves[half].map(|mv| mv as $Store),
                }),
                None => masks.map(prep),
            };
            second.moves = second.moves.map(|mv| super::apart(mv.into()) as $Store);
            [first, second]
        }
    };

    // `prep` and `prep_fast` for a width with few enough masks to keep
    // every table.
    (@prep looked_up, $T:ty, $Store:ty, $steps:literal) => {
        /// The table for every mask.
        const TABLES: [Table; 1 << <$T>::BITS] = {
            let mut tables = [compute(0); 1 << <$T>::BITS];
            let mut mask = 0;
            while mask < tables.len() {
                tables[mask] = compute(mask as $T);
                mask += 1;
            }
            tables
        };

        /// Returns the table for `mask`. The tables for all masks are made
        /// at compile time.
        #[inline(always)]
        pub const fn prep(mask: $T) -> Table {
            TABLES[mask as usize]
        }

        /// Like [`prep`], but not `const`. Nothing is faster than the
        /// lookup, so it is the same.
        #[inline(always)]
        pub fn prep_fast(mask: $T) -> Table {
            prep(mask)
        }
    };

    (
        $w:ident,
        $T:ty,
        $Reg:ty,
        $Store:ty,
        $steps:literal,
        $nth_one:ident,
        $prep:ident
    ) => {
        /// The software implementation for one width. The
        /// [module above](super) lists the items.
        pub mod $w {
            /// The integer of this width.
            pub type Int = $T;

            /// A mask with the work on it done.
            #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
            pub struct Table {
                mask: $Store,
                /// `moves[i]` has the bits of the mask that move right by
                /// `2^i` when compressing.
                pub(super) moves: [$Store; $steps],
            }

            /// Makes the table for `mask` with shifts alone.
            #[inline]
            const fn compute(mask: $T) -> Table {
                let moves = width!(@moves $Store, $Reg, $steps, mask, |x| {
                    let mut x = x;
                    let mut shift = 1;
                    while shift < <$T>::BITS {
                        x ^= x << shift;
                        shift <<= 1;
                    }
                    x
                });
                Table {
                    mask: mask as $Store,
                    moves,
                }
            }

            width!(@prep $prep, $T, $Store, $steps);

            /// Returns the mask that `table` was made from.
            #[inline(always)]
            pub const fn mask(table: &Table) -> $T {
                table.mask as $T
            }

            /// Moves the bits of `x` under the mask to the low bits.
            #[inline]
            pub const fn pext(table: &Table, x: $T) -> $T {
                let mut x = x as $Reg & table.mask as $Reg;
                let mut i = 0;
                while i < $steps {
                    x = extract_step!(x, table.moves[i] as $Reg, 1 << i);
                    i += 1;
                }
                x as $T
            }

            /// Moves the low bits of `x` to the set bits of the mask. It
            /// is `pext` with the steps undone in reverse order.
            #[inline]
            pub const fn pdep(table: &Table, x: $T) -> $T {
                let mut x = x as $Reg;
                let mut i = $steps;
                while i > 0 {
                    i -= 1;
                    let mv = table.moves[i] as $Reg;
                    x = (x & !mv) | ((x << (1 << i)) & mv);
                }
                (x & table.mask as $Reg) as $T
            }

            /// Returns the position of the `n`th set bit of `x`, counting
            /// from zero, or the width if `x` has `n` or fewer set bits.
            #[inline(always)]
            pub fn nth_one(x: $T, n: u32) -> u32 {
                super::$nth_one(x, n)
            }
        }
    };
}

/// Returns the `moves` of the table for `mask`: `width!`'s `@moves` with
/// one carry-less multiplication a step. This instruction works in the
/// general registers.
///
/// A mask narrower than 64 bits is passed with zeros above it.
#[cfg(all(
    target_arch = "riscv64",
    any(target_feature = "zbc", target_feature = "zbkc")
))]
#[inline(always)]
fn clmul_moves<const STEPS: usize>(mask: u64) -> Option<[u64; STEPS]> {
    Some(width!(@moves u64, u64, STEPS, mask, |x| clmul_prefix_xor(x)))
}

/// Returns the `moves` of the table for `mask`, made with carry-less
/// multiplications. As on AArch64, `mk` stays in a vector register and the
/// other chain of the steps runs in general registers.
///
/// Every little-endian 64-bit PowerPC is a POWER8 or later, which has
/// `vpmsumd`.
#[cfg(all(target_arch = "powerpc64", target_endian = "little"))]
#[inline(always)]
fn clmul_moves<const STEPS: usize>(mask: u64) -> Option<[u64; STEPS]> {
    let mut moves = [0; STEPS];
    let mut m = mask;
    // In the high half of a vector register, which is where a
    // floating-point register is.
    let mut mk = f64::from_bits(!mask << 1);
    let mut i = 0;
    while i < STEPS {
        let mp: u64;
        // SAFETY: the instructions are in POWER8, which every little-endian
        // 64-bit PowerPC is; they only read and write the registers, and
        // every vector register that is written is an output.
        unsafe {
            core::arch::asm!(
                // `mk` above a zero half, and all ones.
                "xxlxor 33, 33, 33",
                "xxpermdi 32, {mk}, 33, 0",
                "vspltisb 2, -1",
                // The low half of the product by all ones is
                // `mk ^ (mk << 1) ^ (mk << 2) ^ ...`.
                "vpmsumd 3, 0, 2",
                // The low half of the product, moved to the high half.
                "xxpermdi 36, 35, 35, 2",
                "mfvsrd {mp}, 36",
                "xxlandc {mk}, {mk}, 36",
                mk = inout(freg) mk,
                mp = lateout(reg) mp,
                out("v0") _,
                out("v1") _,
                out("v2") _,
                out("v3") _,
                out("v4") _,
                options(pure, nomem, nostack, preserves_flags),
            );
        }
        let mv = mp & m;
        moves[i] = mv;
        m = (m ^ mv) | (mv >> (1 << i));
        i += 1;
    }
    Some(moves)
}

/// Returns the `moves` of the table for `mask`, made with carry-less
/// multiplications. As on AArch64, `mk` stays in a vector register and the
/// other chain of the steps runs in general registers.
#[cfg(all(target_arch = "s390x", target_feature = "vector"))]
#[inline(always)]
fn clmul_moves<const STEPS: usize>(mask: u64) -> Option<[u64; STEPS]> {
    let mut moves = [0; STEPS];
    let mut m = mask;
    // In the high half of a vector register, which is where a
    // floating-point register is.
    let mut mk = f64::from_bits(!mask << 1);
    let mut i = 0;
    while i < STEPS {
        let mp: u64;
        // SAFETY: the instructions are in the vector facility, and this
        // function exists only in a build that requires a CPU with it; they
        // only read and write the registers. The three vector registers
        // are declared by their floating-point halves, which tells the
        // compiler that the whole registers are overwritten.
        unsafe {
            core::arch::asm!(
                // This code may be inlined into a crate built without the
                // facility, as doctests are. Such a crate cannot name a
                // vector register as an operand, so the registers are fixed.
                ".machine push",
                ".machine z13",
                // All ones in the high half and zero in the low half.
                "vgbm %v1, 65280",
                // The low half of the product by all ones is
                // `mk ^ (mk << 1) ^ (mk << 2) ^ ...`.
                "vgfmg %v2, %v0, %v1",
                "vlgvg {mp}, %v2, 1",
                // The low half of the product, moved to the high half.
                "vpdi %v2, %v2, %v2, 4",
                "vnc %v0, %v0, %v2",
                ".machine pop",
                inout("f0") mk,
                out("f1") _,
                out("f2") _,
                mp = lateout(reg) mp,
                options(pure, nomem, nostack, preserves_flags),
            );
        }
        let mv = mp & m;
        moves[i] = mv;
        m = (m ^ mv) | (mv >> (1 << i));
        i += 1;
    }
    Some(moves)
}

/// A build for this target has no carry-less multiplication to use.
#[cfg(not(any(
    target_arch = "x86",
    target_arch = "x86_64",
    all(target_arch = "aarch64", target_feature = "neon"),
    all(
        target_arch = "riscv64",
        any(target_feature = "zbc", target_feature = "zbkc")
    ),
    all(target_arch = "powerpc64", target_endian = "little"),
    all(target_arch = "s390x", target_feature = "vector"),
)))]
#[inline(always)]
fn clmul_moves<const STEPS: usize>(_mask: u64) -> Option<[u64; STEPS]> {
    None
}

/// One step of extract: the bits of `$x` under `$mv` move right by
/// `$shift`, and the others stay.
///
/// Arm has an instruction for "and not". With it, the bits that stay and
/// the bits that move come from `$x` at the same time, and the step is
/// two instructions deep.
#[cfg(any(target_arch = "arm", target_arch = "aarch64"))]
macro_rules! extract_step {
    ($x:expr, $mv:expr, $shift:expr) => {{
        let (x, mv) = ($x, $mv);
        (x & !mv) | ((x & mv) >> $shift)
    }};
}

/// One step of extract: the bits of `$x` under `$mv` move right by
/// `$shift`, and the others stay.
///
/// Without an instruction for "and not", the bits that stay cost one
/// instruction less as `$x` without the bits that move.
#[cfg(not(any(target_arch = "arm", target_arch = "aarch64")))]
macro_rules! extract_step {
    ($x:expr, $mv:expr, $shift:expr) => {{
        let x = $x;
        let moved = x & $mv;
        (x ^ moved) | (moved >> $shift)
    }};
}

/// The integers that the tables for 8 and 16 bits keep each value in.
///
/// Arm computes in 32 bits or more. When a table has narrower values, the
/// compiler adds an instruction to every step that cuts the result back to
/// that width. Values of 32 bits avoid this instruction.
#[cfg(any(target_arch = "arm", target_arch = "aarch64"))]
mod narrow_store {
    pub type U8 = u32;
    pub type U16 = u32;
}

/// The integers that the tables for 8 and 16 bits keep each value in.
///
/// x86 computes in 8 bits as well as it does in 32, but not in 16: there
/// the compiler widens the result of every step with one more
/// instruction. Values of 32 bits avoid this instruction.
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
mod narrow_store {
    pub type U8 = u8;
    pub type U16 = u32;
}

/// The integers that the tables for 8 and 16 bits keep each value in: the
/// integers themselves, which make the smallest tables.
#[cfg(not(any(
    target_arch = "arm",
    target_arch = "aarch64",
    target_arch = "x86",
    target_arch = "x86_64"
)))]
mod narrow_store {
    pub type U8 = u8;
    pub type U16 = u16;
}

// A byte has few enough masks to keep the table of each: 1 KiB in all, or
// 4 KiB with 32-bit values.
width!(
    w8,
    u8,
    u32,
    super::narrow_store::U8,
    3,
    nth_one_u8,
    looked_up
);
width!(
    w16,
    u16,
    u32,
    super::narrow_store::U16,
    4,
    nth_one_u16,
    computed
);
width!(w32, u32, u32, u32, 5, nth_one_u32, computed);
#[cfg(any(
    target_pointer_width = "64",
    target_arch = "x86_64",
    target_arch = "aarch64",
    target_arch = "wasm32"
))]
width!(w64, u64, u64, u64, 6, nth_one_u64, computed);

/// Defines the module `$w` for the integer `$T`, with the module `$half`
/// for the integer `$Half` on each half of the mask. The
/// [module above](self) lists the items.
///
/// This is for an integer wider than a register. Every step of a table for
/// the whole integer would work on two registers. Two tables for the halves
/// do the same number of steps and are much shorter to make.
///
/// The halves are connected in one way only. The low half of the mask takes
/// as many of the low bits of the compact value as it has set bits. The
/// high half takes the bits after those.
macro_rules! halves {
    // One half after the other. A CPU that reorders instructions runs the
    // two at the same time. Writing each step for one half and then for
    // the other changes nothing: the compiler still puts one half after
    // the other.
    (@steps $T:ty, $half:ident, $Half:ty) => {
        /// Moves the bits of `x` under the mask to the low bits.
        // Out of line, a call with a new table stores the table first.
        #[inline(always)]
        pub const fn pext(table: &Table, x: $T) -> $T {
            let lo = $half::pext(&table.lo, x as $Half);
            let hi = $half::pext(&table.hi, (x >> HALF) as $Half);
            join(lo, hi, table.lo_ones)
        }

        /// Moves the low bits of `x` to the set bits of the mask.
        // Out of line, a call with a new table stores the table first.
        #[inline(always)]
        pub const fn pdep(table: &Table, x: $T) -> $T {
            let lo = $half::pdep(&table.lo, x as $Half);
            let hi = $half::pdep(&table.hi, high_half(x, table.lo_ones));
            lo as $T | (hi as $T) << HALF
        }
    };

    ($w:ident, $T:ty, $half:ident, $Half:ty) => {
        /// The software implementation for one width, made of two halves.
        /// The [module above](super) lists the items.
        pub mod $w {
            use super::$half;

            /// The integer of this width.
            pub type Int = $T;

            /// The width of a half.
            const HALF: u32 = <$Half>::BITS;

            /// A mask with the work on it done.
            #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
            pub struct Table {
                lo: $half::Table,
                hi: $half::Table,
                /// The number of set bits of the low half of the mask:
                /// where the bits of the high half start in the compact
                /// value.
                lo_ones: u32,
            }

            /// Puts the tables of the two halves together.
            #[inline(always)]
            const fn table(lo: $half::Table, hi: $half::Table) -> Table {
                Table {
                    lo,
                    hi,
                    lo_ones: $half::mask(&lo).count_ones(),
                }
            }

            /// Returns `lo | hi << count`, for a `count` of at most the
            /// width of a half.
            ///
            /// A shift of the whole integer by any count is several
            /// instructions more than these two shifts of a half.
            #[inline(always)]
            pub const fn join(lo: $Half, hi: $Half, count: u32) -> $T {
                debug_assert!(count <= HALF);
                // A wrapping shift takes the count modulo the width, so
                // each shift needs one count handled apart: the one that
                // would shift by the whole width.
                let low = lo
                    | if count < HALF {
                        hi.wrapping_shl(count)
                    } else {
                        0
                    };
                let high = if count > 0 {
                    hi.wrapping_shr(count.wrapping_neg())
                } else {
                    0
                };
                low as $T | (high as $T) << HALF
            }

            /// Returns the low half of `x >> count`, for a `count` of at
            /// most the width of a half. This undoes [`join`] for the high
            /// half.
            #[inline(always)]
            pub const fn high_half(x: $T, count: u32) -> $Half {
                debug_assert!(count <= HALF);
                let (lo, hi) = (x as $Half, (x >> HALF) as $Half);
                // As in `join`.
                let from_lo = if count < HALF {
                    lo.wrapping_shr(count)
                } else {
                    0
                };
                let from_hi = if count > 0 {
                    hi.wrapping_shl(count.wrapping_neg())
                } else {
                    0
                };
                from_lo | from_hi
            }

            /// Makes the table for `mask`.
            #[inline]
            pub const fn prep(mask: $T) -> Table {
                table(
                    $half::prep(mask as $Half),
                    $half::prep((mask >> HALF) as $Half),
                )
            }

            /// Like [`prep`], but not `const`, and so free to use a
            /// carry-less multiplication where the build has one.
            #[inline(always)]
            pub fn prep_fast(mask: $T) -> Table {
                let [lo, hi] = $half::prep_fast_pair([mask as $Half, (mask >> HALF) as $Half]);
                table(lo, hi)
            }

            /// [`prep_fast`] for two masks at once.
            // Only a width that is a half of another needs this.
            #[allow(dead_code)]
            #[inline(always)]
            pub fn prep_fast_pair(masks: [$T; 2]) -> [Table; 2] {
                masks.map(prep_fast)
            }

            /// Returns the mask that `table` was made from.
            #[inline(always)]
            pub const fn mask(table: &Table) -> $T {
                $half::mask(&table.lo) as $T | ($half::mask(&table.hi) as $T) << HALF
            }

            halves!(@steps $T, $half, $Half);

            /// Returns the position of the `n`th set bit of `x`, counting
            /// from zero, or the width if `x` has `n` or fewer set bits.
            // Not for RISC-V without Zicond, which has no instruction to
            // select with, nor for 32-bit Arm, where the branch is faster
            // even when it is predicted wrong most of the time.
            #[cfg(not(any(
                target_arch = "arm",
                all(
                    any(target_arch = "riscv32", target_arch = "riscv64"),
                    not(target_feature = "zicond")
                )
            )))]
            #[inline]
            pub fn nth_one(x: $T, n: u32) -> u32 {
                use core::hint::select_unpredictable;

                let lo = x as $Half;
                let in_lo = lo.count_ones();
                // Which half it is depends on the data, and a branch on it
                // would often be predicted wrong. For a half that takes two
                // registers, the compiler makes a branch of a plain `if`.
                let is_lo = n < in_lo;
                let half = select_unpredictable(is_lo, lo, (x >> HALF) as $Half);
                let n = select_unpredictable(is_lo, n, n.wrapping_sub(in_lo));
                // The width of a half for "no such bit" in the high half
                // becomes the whole width.
                select_unpredictable(is_lo, 0, HALF) + $half::nth_one(half, n)
            }

            /// Returns the position of the `n`th set bit of `x`, counting
            /// from zero, or the width if `x` has `n` or fewer set bits.
            // RISC-V without Zicond has to branch on which half holds the
            // bit. A branch to the work on one half is shorter than a
            // branch that only picks the half. On 32-bit Arm, the selects
            // take more instructions than a wrong prediction costs.
            #[cfg(any(
                target_arch = "arm",
                all(
                    any(target_arch = "riscv32", target_arch = "riscv64"),
                    not(target_feature = "zicond")
                )
            ))]
            #[inline]
            pub fn nth_one(x: $T, n: u32) -> u32 {
                let lo = x as $Half;
                let in_lo = lo.count_ones();
                if n < in_lo {
                    $half::nth_one(lo, n)
                } else {
                    // The width of a half for "no such bit" in the high
                    // half becomes the whole width.
                    HALF + $half::nth_one((x >> HALF) as $Half, n - in_lo)
                }
            }
        }
    };
}

#[cfg(not(any(
    target_pointer_width = "64",
    target_arch = "x86_64",
    target_arch = "aarch64",
    target_arch = "wasm32"
)))]
halves!(w64, u64, w32, u32);
halves!(w128, u128, w64, u64);
