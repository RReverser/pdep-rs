# pdep

Parallel bit deposit and extract (PDEP and PEXT) for every Rust target, using
the CPU's instructions on CPUs with fast ones.

## What they do

Both take a value and a mask. The 1 bits of the mask mark bit positions.

**Extract** (`pext`) moves the value's bits at the marked positions to the
low end of the result, in order. Other bits are dropped.

![pext: the bits of abcdefgh at the positions set in the mask 01101001 (b, c, e and h) move down to the low end of the result, 0000bceh.](https://raw.githubusercontent.com/RReverser/pdep-rs/main/docs/pext.svg)

**Deposit** (`pdep`) is the opposite: it moves the low bits of the value to
the marked positions, in order. Other result bits are zero.

![pdep: the low four bits of abcdefgh (e, f, g and h) move up to the positions set in the mask 01101001, giving 0ef0g00h.](https://raw.githubusercontent.com/RReverser/pdep-rs/main/docs/pdep.svg)

Adjacent marked bits don't need `pext` or `pdep`. A shift and an AND do the
same job, as in any [bit field](https://en.wikipedia.org/wiki/Bit_field)
access: `(value & mask) >> n` to extract and `(value << n) & mask` to
deposit.

But a shift cannot close gaps between marked bits. `pext` and `pdep` can, and
they cost the same for any mask.

Uses:

- reading or writing a field split into several parts, or several fields at
  once;
- interleaving coordinate bits into a
  [Morton code](https://en.wikipedia.org/wiki/Z-order_curve) and back;
- chess move tables indexed by blocker squares
  ([PEXT bitboards](https://www.chessprogramming.org/BMI2#PEXTBitboards));
- finding the n-th 1 bit of a word: deposit `1 << n` with the word as the
  mask, then count trailing zeros.

## Usage

```rust
use pdep::{Mask, ParallelBits};

// Extract gathers the bits selected by the mask into the low bits...
assert_eq!(0xABCD_u16.pext(0x0FF0), 0xBC);
// ...and deposit scatters low bits back out to the mask.
assert_eq!(0xBC_u16.pdep(0x0FF0), 0x0BC0);

// A mask that is used more than once is better prepared up front.
const EVEN_BITS: Mask<u64> = Mask::new(0x5555_5555_5555_5555);
const ODD_BITS: Mask<u64> = Mask::new(0xAAAA_AAAA_AAAA_AAAA);

/// Interleaves the bits of `x` and `y` (a Morton code).
fn interleave(x: u32, y: u32) -> u64 {
    EVEN_BITS.deposit(x.into()) | ODD_BITS.deposit(y.into())
}

assert_eq!(interleave(0b0011, 0b0101), 0b0010_0111);
```

- `ParallelBits`: `pdep` and `pext` methods for `u8`, `u16`, `u32`, `u64`,
  `u128` and `usize`.
- `Mask<T>`: a reusable prepared mask with `deposit` and `extract` methods.
  `Mask::new` makes one in a constant, `Mask::from` at run time.
- `deposit_const` and `extract_const`: `const fn` versions for compile-time
  tables.

No dependencies, `no_std`.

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

The crate checks the CPU on first use and takes the instructions only on a
CPU with BMI2 that is not one of the slow ones. Any build gets this check,
with or without `bmi2` enabled.

Later calls cost one byte load and a predictable branch. The byte is a
relaxed atomic: a plain load on x86, no lock.

Builds that enable `bmi2` with `vaes`, `vpclmulqdq` or `avx512f` cannot run
on the slow CPUs, so they skip the check and use the bare instruction.
Examples: `-C target-cpu=x86-64-v4`, or `-C target-cpu=native` on Zen 3+ or
Intel Ice Lake+.

### Other architectures

The backend is fixed at compile time by the crate's target features, as in
the `wide` crate. Enable them in `.cargo/config.toml`, for example:

```toml
[build]
rustflags = ["-C", "target-cpu=native"]
```

- **AArch64**: needs `-C target-feature=+sve2-bitperm`. `target-cpu=native`
  can miss it: Rust 1.101 does on the
  [Neoverse V3](https://www.arm.com/products/silicon-ip-cpu/neoverse/neoverse-v3)
  of GitHub's Arm runners. `BDEP` and `BEXT` are vector instructions, so
  values move to vector registers and back.
- **Power10**: needs `--cfg pdep_power10` in `RUSTFLAGS` next to
  `-C target-cpu=pwr10`, because stable Rust hides PowerPC target features
  from crates. Nightly also accepts the `power10-vector` feature. Requires
  Rust 1.101 for PowerPC inline assembly; the rest of the crate requires
  1.85.
- **z17**: never run, for lack of an emulator with `BDEPG` and `BEXTG`. The
  instructions work from the high end, so the crate adds the shift GCC adds
  for `__builtin_bitcompressg` and `__builtin_bitexpandg`; the machine code
  matches GCC's. Test on a real z17 before use.

`#[target_feature]` on a calling function does not change the backend.

## Prepared masks

On backends that always use the instructions, `Mask<T>` is just the mask, and
`MASK.extract(x)` is the same instruction as `x.pext(mask)`.

On the software backend, `Mask<T>` is the fast path. The software method
(compress and expand from
[*Hacker's Delight*](https://en.wikipedia.org/wiki/Hacker%27s_Delight)) does
most of its work on the mask alone, and `Mask` stores that work as a small
table:

- `Mask::extract` and `Mask::deposit`: about 30 simple instructions for 64
  bits, branch-free and data-independent. A constant mask gets its table
  built into the code, minus the unused steps.
- `x.pext(mask)` and `x.pdep(mask)`: rebuild the table on every call, with a
  [carry-less multiplication](https://en.wikipedia.org/wiki/Carry-less_product)
  where available (`pclmulqdq` on x86-64, `aes` on AArch64, `zbc` or `zbkc`
  on RISC-V). Several times slower than a prepared mask.

A `Mask<T>` with a table is 7 times the size of `T` for 64 and 128 bits, less
for narrower types. On x86, `Mask::from` leaves the table empty on CPUs that
use the instructions.

Rough cost of a 64-bit `pext` on one x86-64 server CPU, relative to the
checked BMI2 instruction:

| | time |
| --- | --- |
| BMI2 instruction | 1× |
| software, prepared mask | 4× to 6× |
| software, new mask on every call | about 30× |

## Naming

| Name | Where |
| --- | --- |
| `pdep`, `pext` | x86, PowerPC |
| `bdep`, `bext` | Arm, IBM Z |
| expand, compress | *Hacker's Delight* |
| scatter, gather | elsewhere |
| [`deposit_bits`](https://doc.rust-lang.org/nightly/std/primitive.u64.html#method.deposit_bits), [`extract_bits`](https://doc.rust-lang.org/nightly/std/primitive.u64.html#method.extract_bits) | nightly Rust standard library |

This crate uses the common x86 names for the integer methods, and `deposit`
and `extract` on `Mask`.

## License

MIT
