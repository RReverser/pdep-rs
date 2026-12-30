# pdep

Parallel bit deposit and extract (PDEP and PEXT) for every Rust target, using
the CPU's PDEP and PEXT instructions on CPUs where these instructions are
fast.

## What they do

Both take a value and a mask. The 1 bits of the mask mark bit positions.

**Extract** (`pext`) moves the value's bits at the marked positions to the
low end of the result, keeping their order. Unmarked bits are dropped.

![pext: the bits of abcdefgh at the positions set in the mask 01101001 (b, c, e and h) move down to the low end of the result, 0000bceh.](https://raw.githubusercontent.com/RReverser/pdep-rs/main/docs/pext.svg)

**Deposit** (`pdep`) is the opposite: it moves the low bits of the value to
the marked positions, keeping their order. Unmarked result bits are zero.

![pdep: the low four bits of abcdefgh (e, f, g and h) move up to the positions set in the mask 01101001, giving 0ef0g00h.](https://raw.githubusercontent.com/RReverser/pdep-rs/main/docs/pdep.svg)

Adjacent marked bits don't need `pext` or `pdep`. A shift and an AND do the
same job, as in any [bit field](https://en.wikipedia.org/wiki/Bit_field)
access: `(value & mask) >> n` to extract and `(value << n) & mask` to
deposit.

But a shift cannot close gaps between marked bits. `pext` and `pdep` can, and
they cost the same for any mask.

Use cases:

- reading or writing a field split into several parts, or several fields in
  one operation;
- interleaving coordinate bits into a
  [Morton code](https://en.wikipedia.org/wiki/Z-order_curve), and splitting a
  Morton code into coordinates;
- chess move tables indexed by blocker squares
  ([PEXT bitboards](https://www.chessprogramming.org/BMI2#PEXTBitboards));
- finding the n-th 1 bit of a word, which is the "select" of
  [succinct data structures](https://en.wikipedia.org/wiki/Succinct_data_structure):
  deposit `1 << n` with the word as the mask, then count trailing zeros.
  `nth_one` does this.

## Example

```rust
use pdep::{SoftwareMask, Mask};

// A mask made at run time.
let middle = Mask::new(0x0FF0_u16);
assert_eq!(middle.extract(0xABCD), 0xBC);
assert_eq!(middle.deposit(0xBC), 0x0BC0);

// Masks prepared at compile time, used at run time.
const EVEN_BITS: Mask<u64> = Mask::new_const(0x5555_5555_5555_5555);
const ODD_BITS: Mask<u64> = Mask::new_const(0xAAAA_AAAA_AAAA_AAAA);

/// Interleaves the bits of `x` and `y` (a Morton code).
fn interleave(x: u32, y: u32) -> u64 {
    EVEN_BITS.deposit(x.into()) | ODD_BITS.deposit(y.into())
}

assert_eq!(interleave(0b0011, 0b0101), 0b0010_0111);

// A result computed at compile time.
const INTERLEAVED: u64 = SoftwareMask::new(0x5555_5555_5555_5555).deposit(0b0011);
assert_eq!(INTERLEAVED, 0b0101);

// The position of a set bit by its number, counting from zero.
assert_eq!(pdep::nth_one(0b1011_0100_u8, 2), 5);
```

All unsigned integer types work, from `u8` to `u128`, and `usize`.

No dependencies. The crate is `no_std`, except on AArch64 with an operating
system. There, the default `std` Cargo feature makes `Mask::new` faster: see
[Prepared masks](#prepared-masks). A `no_std` program for such a system needs
`default-features = false`.

## Which one to use

On a CPU without fast instructions, most of the work depends on the mask
alone. The right choice does that work as early and as rarely as possible.

- **You know the mask when you write the code**: put `Mask::new_const` in a
  `const`. The work on the mask is done at compile time, and the compiler
  removes the steps that this mask does not need. The CPU's instructions are
  still used where they are fast.
- **You know the mask only at run time**: call `Mask::new` once, and keep the
  `Mask` for as long as the mask stays the same. For example, make the `Mask`
  before a loop, not inside the loop. In software, a new `Mask` for every
  call costs about 2 to 8 times as much as a stored `Mask`: see [Cost](#cost).
- **You need the result itself at compile time**: use `SoftwareMask` in
  `const` code. Avoid `SoftwareMask` at run time: it never uses the CPU's
  instructions, and it repeats the work on the mask in every call.
- **You need the position of the n-th 1 bit**: use `nth_one`, not a `Mask`.
  Both cost the same with the instructions, but `nth_one` is faster in
  software: see [The n-th 1 bit](#the-n-th-1-bit).

## Backends

| Target | Used when | Instructions | Tested |
| --- | --- | --- | --- |
| x86, x86-64 | the CPU has fast BMI2 (run-time check) | [`PDEP`, `PEXT`][intel] | real CPUs; the check also in QEMU as Zen 1, Zen 3, Haswell and Nehalem |
| AArch64 | built with `sve2-bitperm` | [`BDEP`][arm-bdep], [`BEXT`][arm-bext] | real CPU |
| PowerPC64 | built with `--cfg pdep_power10` | [`PDEPD`, `PEXTD`][power] | QEMU |
| s390x | built with `miscellaneous-extensions-4` (z17) | [`BDEPG`, `BEXTG`][z] | compiled only, never run |
| anything else | always | shifts and masks | x86, AArch64, PowerPC64, s390x and RISC-V; WebAssembly compiled only |

[intel]: https://cdrdv2-public.intel.com/671110/325383-sdm-vol-2abcd.pdf "Intel 64 and IA-32 Architectures Software Developer's Manual, volume 2"
[arm-bdep]: https://developer.arm.com/documentation/ddi0602/2021-06/SVE-Instructions/BDEP--Scatter-lower-bits-into-positions-selected-by-bitmask-
[arm-bext]: https://developer.arm.com/documentation/ddi0602/2021-06/SVE-Instructions/BEXT--Gather-lower-bits-from-positions-selected-by-bitmask-
[power]: https://openpowerfoundation.org/specifications/isa/ "Power ISA 3.1"
[z]: https://www.ibm.com/docs/en/module_1678991624569/pdf/SA22-7832-14.pdf "z/Architecture Principles of Operation"

### x86

AMD CPUs before Zen 3 (Excavator, Zen, Zen+, Zen 2) and their Hygon
derivatives have
[BMI2](https://en.wikipedia.org/wiki/X86_Bit_manipulation_instruction_set#BMI2)
but run `PDEP` and `PEXT` in slow
[microcode](https://en.wikipedia.org/wiki/Microcode)
([measurements](https://uops.info/table.html)).

The crate checks the CPU on the first call and uses `PDEP` and `PEXT` only on
a CPU with BMI2 that is not one of these slow CPUs. Every build has this
check, with or without `bmi2` enabled. The check also asks for POPCNT, which
every CPU with BMI2 has.

`Mask::new` and `nth_one` then cost one byte load and a predictable branch
per call. The byte is a relaxed atomic: a plain load on x86, no lock.

A `Mask` from `Mask::new` keeps the answer. `deposit` and `extract` on it
cost a predictable branch and no load of the byte.

A `Mask` made at compile time does not know the CPU. `deposit` and `extract`
on it load the byte on every call.

Builds that enable `bmi2` with `vaes`, `vpclmulqdq` or `avx512f` cannot run
on the slow CPUs, so they skip the check and use the bare instruction.
Examples: `-C target-cpu=x86-64-v4`, or `-C target-cpu=native` on Zen 3+ or
Intel Ice Lake+.

### Other architectures

The backend is fixed at compile time by the crate's target features. Enable
them in `.cargo/config.toml`, for example:

```toml
[build]
rustflags = ["-C", "target-cpu=native"]
```

- **AArch64**: needs `-C target-feature=+sve2-bitperm`. `target-cpu=native`
  does not always enable `sve2-bitperm`: Rust 1.101 leaves it disabled on the
  [Neoverse V3](https://www.arm.com/products/silicon-ip-cpu/neoverse/neoverse-v3)
  of GitHub's Arm runners. `BDEP` and `BEXT` are vector instructions, so
  each call copies the inputs to vector registers and the result to a general
  register.
- **Power10**: needs `--cfg pdep_power10` in `RUSTFLAGS` next to
  `-C target-cpu=pwr10`, because stable Rust hides PowerPC target features
  from crates. Nightly also accepts the `power10-vector` feature. Requires
  Rust 1.101 for PowerPC inline assembly.
- **z17**: never run, because no available emulator has `BDEPG` and `BEXTG`.
  `BDEPG` and `BEXTG` pack bits at the high end of the word, so the crate
  adds the shift GCC adds for `__builtin_bitcompressg` and
  `__builtin_bitexpandg`; the machine code matches GCC's. Run the crate's
  tests on a real z17 before relying on this backend.

`#[target_feature]` on a calling function does not change the backend.

## Prepared masks

On backends that always use the instructions, `Mask<T>` contains only the
mask, and `Mask::new` does nothing.

The software method (compress and expand from
[*Hacker's Delight*](https://en.wikipedia.org/wiki/Hacker%27s_Delight)) does
most of its work on the mask alone. A `Mask` for the software backend stores
that work as a small table:

- `Mask::new` builds the table, which is most of the cost. A
  [carry-less multiplication](https://en.wikipedia.org/wiki/Carry-less_product)
  makes it up to 3 times faster. x86 asks the CPU at run time, and uses
  `pclmulqdq` only on a CPU that is fast at it. Little-endian 64-bit PowerPC
  always has one. RISC-V needs `zbc` or `zbkc`, and IBM Z needs `vector`,
  enabled in the build. For `u8`, `Mask::new` reads the table from a fixed
  set of all 256.

  AArch64 needs `aes`, and uses it for `u64` and `u128` only. Rust 1.101
  enables `aes` in the build on the Apple targets only. On the other
  targets the crate asks the operating system at run time, which needs the
  `std` Cargo feature. A build without `std` needs
  `-C target-feature=+aes`.

  The multiplication halves the cost of `Mask::new` on a model of the
  [Neoverse V2](https://www.arm.com/products/silicon-ip-cpu/neoverse/neoverse-v2).
  On models of small cores that run instructions in order, like the
  [Cortex-A55](https://www.arm.com/products/silicon-ip-cpu/cortex-a/cortex-a55),
  it costs up to a half more than the shifts. A build for such cores only can
  leave out `std`.
- `Mask::extract` and `Mask::deposit` apply the table: about 30 simple
  instructions for 64 bits, branch-free and data-independent.

A `Mask<T>` with a table is 4 to 8 times the size of `T`. On Arm, a
`Mask<u8>` is 16 bytes and a `Mask<u16>` is 20 bytes: a table of 32-bit
values is faster there. On x86 with the run-time check, a `Mask<T>` is up to
one `T` larger, and `Mask::new` builds no table on CPUs that use the
instructions.

## Cost

Cost of 64-bit calls in CPU cycles per call. The numbers come from models of
the CPUs, not from measurements: [uiCA](https://uica.uops.info/) for Intel
Skylake, and [gem5](https://www.gem5.org/) for Arm Neoverse V2 with the
latencies that Arm publishes.

The first number is for calls that don't depend on each other. The second
number is for calls that each take the previous result as their value, or as
their mask in the rows with `Mask::new`.

| | Skylake | Neoverse V2 |
| --- | --- | --- |
| instruction: `extract` | 1.5, 3 | 4, 7 |
| instruction: `nth_one` | 2.5, 7 | 5, 11 |
| software: `extract` with a stored `Mask` | 9, 20 | 9, 12 |
| software: `nth_one` | 15, 32 | 8, 21 |
| software: `Mask::new` and `extract`, carry-less multiplication | 28, 65 | 15, 30 |
| software: `Mask::new` and `extract`, no carry-less multiplication | 74, 104 | 36, 44 |

The Skylake row with a carry-less multiplication is for a build that
requires `pclmulqdq` and `avx2`. With the run-time check, the first number
is 30.

## The n-th 1 bit

With the instructions, `nth_one` deposits bit `n` with `x` as the mask and
counts the trailing zeros.

In software, a deposit would be slow here. `x` is the mask, and it is usually
new on every call, so each call would build a table to place one bit.
`nth_one` uses methods that need no table for `x`:

- 8 and 16 bits: a lookup in a fixed table of all byte values, once per
  byte;
- 32 bits and more: a
  [broadword select](https://vigna.di.unimi.it/ftp/papers/Broadword.pdf).

## Naming

| Name | Where |
| --- | --- |
| `pdep`, `pext` | x86, PowerPC |
| `bdep`, `bext` | Arm, IBM Z |
| expand, compress | *Hacker's Delight* |
| `bit_expand`, `bit_compress` | C++ proposal P3104 |
| [`deposit_bits`](https://doc.rust-lang.org/nightly/std/primitive.u64.html#method.deposit_bits), [`extract_bits`](https://doc.rust-lang.org/nightly/std/primitive.u64.html#method.extract_bits) | nightly Rust standard library ([tracking issue](https://github.com/rust-lang/rust/issues/149069)) |

This crate uses `deposit` and `extract`, as the Rust standard library does.

## License

MIT
