# pdep

This crate provides parallel bit deposit and extract (PDEP and PEXT) on every
Rust target. The crate uses the CPU's own PDEP and PEXT instructions on CPUs
where those instructions are fast, and plain shifts and masks on all other
CPUs.

## What they do

Both operations take a value and a mask. The 1 bits of the mask mark some bit
positions.

**Extract** (`pext`) moves the value's bits at the marked positions to the
low end of the result. The moved bits keep their order. The other bits of
the value are dropped.

![pext: the bits of abcdefgh at the positions set in the mask 01101001 (b, c, e and h) move down to the low end of the result, 0000bceh.](https://raw.githubusercontent.com/RReverser/pdep-rs/main/docs/pext.svg)

**Deposit** (`pdep`) is the opposite of extract. Deposit moves the low bits
of the value to the marked positions. The moved bits keep their order. The
other bits of the result are zero.

![pdep: the low four bits of abcdefgh (e, f, g and h) move up to the positions set in the mask 01101001, giving 0ef0g00h.](https://raw.githubusercontent.com/RReverser/pdep-rs/main/docs/pdep.svg)

A shift and an AND can do the same job, but only if the marked bits are all
next to each other. Extract is `(value & mask) >> n` in that case, and
deposit is `(value << n) & mask`, where `n` is the position of the lowest
marked bit. Most code reads and writes a
[bit field](https://en.wikipedia.org/wiki/Bit_field) this way. `pext` and
`pdep` also work if the marked bits have gaps between them, and `pext` and
`pdep` take the same time for every mask.

Some uses of `pext` and `pdep`:

- Read or write a field that is split into several parts.
- Read or write several fields in one step.
- Mix the bits of two coordinates into a
  [Morton code](https://en.wikipedia.org/wiki/Z-order_curve), or split a
  Morton code into the two coordinates.
- Turn the squares that can block a chess piece into a small table index
  ([PEXT bitboards](https://www.chessprogramming.org/BMI2#PEXTBitboards)).
- Find the n-th 1 bit of a word. Deposit `1 << n` with the word as the mask,
  then count the trailing zeros of the result.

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

- `ParallelBits` adds the `pdep` and `pext` methods to `u8`, `u16`, `u32`,
  `u64`, `u128` and `usize`.
- `Mask<T>` is a mask that is prepared once and used many times. The methods
  of `Mask<T>` are `deposit` and `extract`. Use `Mask::new` to make a mask in
  a constant. Use `Mask::from` to make a mask at run time.
- `deposit_const` and `extract_const` are `const fn` versions of `deposit`
  and `extract`. Use `deposit_const` and `extract_const` to compute tables at
  compile time.

The crate is `no_std` and has no dependencies.

## Backends

| Target | Used when | Instructions | Tested |
| --- | --- | --- | --- |
| x86, x86-64 | the CPU has fast BMI2 (checked at run time) | [`PDEP`, `PEXT`][intel] | on real CPUs; the check also in QEMU as Zen 1, Zen 3, Haswell and Nehalem |
| AArch64 | built with `sve2-bitperm` | [`BDEP`][arm-bdep], [`BEXT`][arm-bext] | on a real CPU |
| PowerPC64 | built with `--cfg pdep_power10` | [`PDEPD`, `PEXTD`][power] | in QEMU |
| s390x | built with `miscellaneous-extensions-4` (z17) | [`BDEPG`, `BEXTG`][z] | compiled only, never run |
| anything else | always | shifts and masks | x86, AArch64, PowerPC64, s390x and RISC-V; WebAssembly is compiled only |

[intel]: https://cdrdv2-public.intel.com/671110/325383-sdm-vol-2abcd.pdf "Intel 64 and IA-32 Architectures Software Developer's Manual, volume 2"
[arm-bdep]: https://developer.arm.com/documentation/ddi0602/2021-06/SVE-Instructions/BDEP--Scatter-lower-bits-into-positions-selected-by-bitmask-
[arm-bext]: https://developer.arm.com/documentation/ddi0602/2021-06/SVE-Instructions/BEXT--Gather-lower-bits-from-positions-selected-by-bitmask-
[power]: https://openpowerfoundation.org/specifications/isa/ "Power ISA 3.1"
[z]: https://www.ibm.com/docs/en/module_1678991624569/pdf/SA22-7832-14.pdf "z/Architecture Principles of Operation"

### x86

`PDEP` and `PEXT` are part of
[BMI2](https://en.wikipedia.org/wiki/X86_Bit_manipulation_instruction_set#BMI2).
Some CPUs have BMI2 but run `PDEP` and `PEXT` very slowly, in
[microcode](https://en.wikipedia.org/wiki/Microcode)
([measurements](https://uops.info/table.html)). The slow CPUs are the AMD
CPUs before Zen 3 (Excavator, Zen, Zen+ and Zen 2) and the Hygon CPUs based
on those AMD CPUs.

The crate checks the CPU on the first call. The crate uses `PDEP` and `PEXT`
only if the CPU has BMI2 and is not one of the slow CPUs. The crate uses the
software backend on every other CPU. The check does not need a build with
`bmi2`: a normal build also uses `PDEP` and `PEXT` on a fast CPU.

The crate stores the result of the check in one byte. Each later operation
reads that byte and takes a branch that the CPU predicts well. The byte is an
atomic with relaxed ordering, and x86 reads such an atomic with a normal load
and no lock.

Some builds can never run on the slow CPUs. A build is one of these if the
build enables `bmi2` and also `vaes`, `vpclmulqdq` or `avx512f`, because AMD
did not have `vaes`, `vpclmulqdq` or `avx512f` before Zen 3. The crate does
no check in such a build and uses only the instruction. Two examples of such
a build are `-C target-cpu=x86-64-v4`, and `-C target-cpu=native` on Zen 3 or
later or on Intel from Ice Lake.

### Other architectures

The crate chooses the backend at compile time on all other architectures.
The choice depends on the target features that the crate is built with. The
`wide` crate chooses its SIMD backend the same way. Tell rustc what the CPU
has to get the instructions, for example in `.cargo/config.toml`:

```toml
[build]
rustflags = ["-C", "target-cpu=native"]
```

- **AArch64**: pass `-C target-feature=+sve2-bitperm`. `target-cpu=native`
  is not always enough, even on a CPU that has `sve2-bitperm`. For example,
  Rust 1.101 does not turn `sve2-bitperm` on for the
  [Neoverse V3](https://www.arm.com/products/silicon-ip-cpu/neoverse/neoverse-v3)
  in GitHub's Arm runners. `BDEP` and `BEXT` are vector instructions, so each
  call also moves the values to vector registers and back.
- **Power10**: pass `--cfg pdep_power10` in `RUSTFLAGS`, together with
  `-C target-cpu=pwr10`. The crate needs `--cfg pdep_power10` because stable
  Rust does not let a crate see PowerPC target features. The `power10-vector`
  target feature also selects this backend on nightly Rust. This backend
  needs inline assembly for PowerPC. Rust 1.101 has inline assembly for
  PowerPC and Rust 1.85 does not. The rest of the crate works with Rust 1.85.
- **z17**: the z17 backend has never been run, because no emulator that the
  tests can use has `BDEPG` and `BEXTG` yet. `BDEPG` and `BEXTG` put the bits
  at the high end, not the low end, so the crate adds a shift. GCC adds the
  same shift for `__builtin_bitcompressg` and `__builtin_bitexpandg`, and the
  crate's machine code matches GCC's machine code. Run the tests on a real
  z17 before you depend on this backend.

A `#[target_feature]` attribute on your own function does not change the
backend. The backend depends only on how the `pdep` crate is compiled.

## Prepared masks

`Mask<T>` holds only the mask on the backends that always use the
instructions. These backends are all rows of the table except the last row
and except x86 with the run-time check. `MASK.extract(x)` and `x.pext(mask)`
are the same single instruction on these backends.

`Mask<T>` is what makes the software backend fast. The software backend uses
the compress and expand methods from
[*Hacker's Delight*](https://en.wikipedia.org/wiki/Hacker%27s_Delight). Most
of the work in these methods depends only on the mask. `Mask` does that work
once and stores the result in a small table.

- `Mask::extract` and `Mask::deposit` use the stored table. Each call runs a
  fixed list of about 30 simple instructions for 64 bits. The list has no
  branches, and the time does not depend on the data. The compiler builds the
  table into the code if the mask is a constant, and removes the steps that
  the constant mask does not need.
- `x.pext(mask)` and `x.pdep(mask)` must build the table on every call. The
  crate builds the table with a
  [carry-less multiplication](https://en.wikipedia.org/wiki/Carry-less_product)
  if the target has one (`pclmulqdq` on x86-64, `aes` on AArch64, `zbc` or
  `zbkc` on RISC-V). `x.pext(mask)` and `x.pdep(mask)` are still several
  times slower than a prepared mask.

A `Mask<T>` with a table is 7 times the size of `T` for 64 and 128 bits, and
smaller for narrower types. On x86, `Mask::from` leaves the table empty if
the CPU is going to use `PDEP` and `PEXT`.

The table below gives a rough idea of the difference. The table shows the
time of a 64-bit `pext` on one x86-64 server CPU, as a multiple of the time
of the BMI2 instruction behind the run-time check.

| | time |
| --- | --- |
| BMI2 instruction | 1× |
| software, prepared mask | 4× to 6× |
| software, new mask on every call | about 30× |

## Naming

The two operations have many names:

- `pdep` and `pext` on x86 and PowerPC;
- `bdep` and `bext` on Arm and IBM Z;
- expand and compress in *Hacker's Delight*;
- scatter and gather in other places;
- [`deposit_bits`](https://doc.rust-lang.org/nightly/std/primitive.u64.html#method.deposit_bits)
  and
  [`extract_bits`](https://doc.rust-lang.org/nightly/std/primitive.u64.html#method.extract_bits)
  in the nightly Rust standard library.

This crate uses the x86 names `pdep` and `pext` for the integer methods,
because most existing text uses the x86 names. The methods of `Mask` are
named `deposit` and `extract`.

## License

MIT
