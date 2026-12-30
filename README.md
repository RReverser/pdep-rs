# pdep

Parallel bit deposit and extract (PDEP and PEXT) for every Rust target. Where
the CPU has a fast instruction for them, the crate uses it.

## What they do

Both take a value and a mask. The 1 bits of the mask mark some bit positions.

**Extract** (`pext`) takes the bits of the value at the marked positions and
moves them to the low end of the result, in the same order. All other bits of
the value are dropped.

![pext: the bits of abcdefgh at the positions set in the mask 01101001 (b, c, e and h) move down to the low end of the result, 0000bceh.](https://raw.githubusercontent.com/RReverser/pdep-rs/main/docs/pext.svg)

**Deposit** (`pdep`) does the opposite. It takes bits from the low end of the
value, one for each marked position, and moves them to the marked positions,
in the same order. All other bits of the result are zero.

![pdep: the low four bits of abcdefgh (e, f, g and h) move up to the positions set in the mask 01101001, giving 0ef0g00h.](https://raw.githubusercontent.com/RReverser/pdep-rs/main/docs/pdep.svg)

When the marked bits are all next to each other, you don't need these
operations. Extract is then `(value & mask) >> n`, and deposit is
`(value << n) & mask`, where `n` is the position of the lowest marked bit.
This is the usual way to read and write a
[bit field](https://en.wikipedia.org/wiki/Bit_field). `pext` and `pdep` do
the same job when the marked bits are in any positions, with gaps between
them, and they take the same time whatever the mask is. Some uses:

- read or write a field that is split into several parts, or several fields
  in one step;
- mix the bits of two coordinates into a
  [Morton code](https://en.wikipedia.org/wiki/Z-order_curve), and split them
  again;
- in chess programs, turn the squares that can block a piece into a small
  table index
  ([PEXT bitboards](https://www.chessprogramming.org/BMI2#PEXTBitboards));
- find the n-th 1 bit of a word: deposit `1 << n` with the word as the mask,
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
- `Mask<T>` is a mask that is prepared once and used many times. Its methods
  are `deposit` and `extract`. Make one with `Mask::new` in a constant, and
  with `Mask::from` at run time.
- `deposit_const` and `extract_const` are the same operations as `const fn`.
  Use them to compute tables at compile time.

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

Some CPUs have
[BMI2](https://en.wikipedia.org/wiki/X86_Bit_manipulation_instruction_set#BMI2)
but run `PDEP` and `PEXT` very slowly, in
[microcode](https://en.wikipedia.org/wiki/Microcode)
([measurements](https://uops.info/table.html)). These are the AMD CPUs before
Zen 3 (Excavator, Zen, Zen+ and Zen 2) and the Hygon CPUs based on them. So
it is not enough to know that the CPU has BMI2.

The crate checks the CPU the first time you call it. It uses the instructions
only if the CPU has BMI2 and is not one of the slow ones. Otherwise it uses
the software backend. You don't have to build with `bmi2` for this: a normal
build uses the instructions too.

After the first call, each operation reads one byte and takes a branch that
the CPU predicts well. The byte is an atomic with relaxed ordering. On x86
that is a normal load with no lock.

Some builds can never run on the slow CPUs: those that enable `bmi2` and also
`vaes`, `vpclmulqdq` or `avx512f`, which AMD did not have before Zen 3. In
these builds there is no check, only the instruction. Examples are
`-C target-cpu=native` on Zen 3 or later, or on Intel from Ice Lake, and
`-C target-cpu=x86-64-v4`.

### Other architectures

On other architectures the backend is chosen at compile time, from the target
features the crate is built with. The `wide` crate chooses its SIMD backend
the same way. To get the instructions, tell rustc what the CPU has, for
example in `.cargo/config.toml`:

```toml
[build]
rustflags = ["-C", "target-cpu=native"]
```

- **AArch64**: pass `-C target-feature=+sve2-bitperm`. `target-cpu=native`
  is not always enough, even on a CPU that has the feature. For example, Rust
  1.101 does not turn it on for the
  [Neoverse V3](https://www.arm.com/products/silicon-ip-cpu/neoverse/neoverse-v3)
  in GitHub's Arm runners. These are vector instructions, so each call also
  moves the values to vector registers and back.
- **Power10**: pass `--cfg pdep_power10` in `RUSTFLAGS`, together with
  `-C target-cpu=pwr10`. The extra flag is needed because stable Rust does
  not let a crate see PowerPC target features. On nightly, the
  `power10-vector` feature also works. This backend needs inline assembly for
  PowerPC, which Rust 1.101 has and Rust 1.85 does not. The rest of the crate
  works with 1.85.
- **z17**: this code has never been run, because no emulator that the tests
  can use has these instructions yet. They put the bits at the high end, not
  the low end, so the crate adds a shift. GCC does the same for
  `__builtin_bitcompressg` and `__builtin_bitexpandg`, and the crate's
  machine code matches GCC's. Run the tests on a real z17 before you depend
  on it.

A `#[target_feature]` attribute on your own function does not change the
backend. The backend depends only on how the crate itself is compiled.

## Prepared masks

On the backends that always use the instructions (all rows of the table
except the last, and except x86 with the run-time check), `Mask<T>` holds
only the mask. `MASK.extract(x)` is the same one instruction as
`x.pext(mask)`.

On the software backend, `Mask<T>` is what makes the operations fast. The
software method comes from
[*Hacker's Delight*](https://en.wikipedia.org/wiki/Hacker%27s_Delight)
(compress and expand). Most of its work depends only on the mask, so `Mask`
does that work once and stores the result in a small table:

- `Mask::extract` and `Mask::deposit` then run a fixed list of about 30
  simple instructions for 64 bits. There are no branches, and the time does
  not depend on the data. If the mask is a constant, the compiler builds the
  table into the code and removes the steps that this mask does not need.
- `x.pext(mask)` and `x.pdep(mask)` must build the table on every call. They
  use a
  [carry-less multiplication](https://en.wikipedia.org/wiki/Carry-less_product)
  for this if the target has one (`pclmulqdq` on x86-64, `aes` on AArch64,
  `zbc` or `zbkc` on RISC-V). They are still several times slower than a
  prepared mask.

With the table, a `Mask<T>` is 7 times the size of `T` for 64 and 128 bits,
and smaller for narrower types. On x86, `Mask::from` leaves the table empty
if the CPU is going to use the instructions.

For a rough idea of the difference, these are times for 64-bit `pext` on one
x86-64 server CPU, compared with the BMI2 instruction behind the run-time
check:

| | time |
| --- | --- |
| BMI2 instruction | 1× |
| software, prepared mask | 4× to 6× |
| software, new mask on every call | about 30× |

## Naming

These operations have many names: `pdep` and `pext` on x86 and PowerPC,
`bdep` and `bext` on Arm and IBM Z, expand and compress in *Hacker's
Delight*, and scatter and gather in other places. The nightly standard
library has them as
[`deposit_bits`](https://doc.rust-lang.org/nightly/std/primitive.u64.html#method.deposit_bits)
and
[`extract_bits`](https://doc.rust-lang.org/nightly/std/primitive.u64.html#method.extract_bits).
This crate uses the x86 names for the integer methods, because most existing
text uses them, and `deposit` and `extract` for the methods of `Mask`.

## License

MIT
