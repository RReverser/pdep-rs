# pdep

Parallel bit deposit and extract (PDEP and PEXT) for every Rust target, as a
single instruction wherever the CPU has a fast one.

## What they do

Both take a value and a mask, and the mask marks some bit positions.

**Extract** (`pext`) picks the bits of the value at the marked positions and
packs them together at the bottom, keeping their order. The bits at unmarked
positions are dropped.

```mermaid
block-beta
  columns 9
  lv["value"] v7["a"] v6["b"] v5["c"] v4["d"] v3["e"] v2["f"] v1["g"] v0["h"]
  lm["mask"] m7["0"] m6["1"] m5["1"] m4["0"] m3["1"] m2["0"] m1["0"] m0["1"]
  space:9
  op["pext"] space:8
  space:9
  lr["result"] r7["0"] r6["0"] r5["0"] r4["0"] r3["b"] r2["c"] r1["e"] r0["h"]
  m6 --> r3
  m5 --> r2
  m3 --> r1
  m0 --> r0
  classDef label fill:none,stroke:none
  classDef op fill:none,stroke:none,font-weight:bold
  class op op
  classDef picked fill:#1f6feb,stroke:#1f6feb,color:#fff
  class lv,lm,lr label
  class v6,v5,v3,v0,m6,m5,m3,m0,r3,r2,r1,r0 picked
```

**Deposit** (`pdep`) is the way back: it takes bits from the bottom of the
value, as many as there are marked positions, and spreads them out to those
positions, keeping their order. The unmarked positions get zeros, and the
rest of the value is dropped.

```mermaid
block-beta
  columns 9
  lv["value"] v7["a"] v6["b"] v5["c"] v4["d"] v3["e"] v2["f"] v1["g"] v0["h"]
  space:9
  op["pdep"] space:8
  space:9
  lr["result"] r7["0"] r6["e"] r5["f"] r4["0"] r3["g"] r2["0"] r1["0"] r0["h"]
  lm["mask"] m7["0"] m6["1"] m5["1"] m4["0"] m3["1"] m2["0"] m1["0"] m0["1"]
  v3 --> r6
  v2 --> r5
  v1 --> r3
  v0 --> r0
  classDef label fill:none,stroke:none
  classDef op fill:none,stroke:none,font-weight:bold
  class op op
  classDef picked fill:#1f6feb,stroke:#1f6feb,color:#fff
  class lv,lm,lr label
  class v3,v2,v1,v0,m6,m5,m3,m0,r6,r5,r3,r0 picked
```

With a mask of one contiguous run, these are the familiar "shift and mask"
for reading and writing a
[bit field](https://en.wikipedia.org/wiki/Bit_field). The point is that the
marked positions can be anywhere, and the cost stays the same. Some things
that makes cheap:

- reading or writing a field that is split into several pieces, or several
  fields at once;
- interleaving the bits of coordinates into a
  [Morton code](https://en.wikipedia.org/wiki/Z-order_curve), and separating
  them again;
- turning the squares a chess piece can be blocked on into a dense table
  index ([PEXT bitboards](https://www.chessprogramming.org/BMI2#PEXTBitboards));
- finding the n-th set bit of a word: deposit `1 << n` into the word, and
  count the trailing zeros of the result.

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

`ParallelBits` adds `pdep` and `pext` to `u8`, `u16`, `u32`, `u64`, `u128`
and `usize`. `Mask<T>` is a mask prepared for repeated use, with `deposit` and
`extract`: make one with `Mask::new` in a constant and with `Mask::from` at
run time. A constant mask also has `deposit_const` and `extract_const`, for
computing tables at compile time. The crate is `no_std` and has no
dependencies.

## Backends

| Target | Used when | Instructions | Tested |
| --- | --- | --- | --- |
| x86, x86-64 | the CPU has fast BMI2, checked at run time | [`PDEP`, `PEXT`][intel] | on hardware; the check under QEMU as Zen 1, Zen 3, Haswell and Nehalem |
| AArch64 | built with `sve2-bitperm` | [`BDEP`][arm-bdep], [`BEXT`][arm-bext] | on hardware |
| PowerPC64 | built with `--cfg pdep_power10` | [`PDEPD`, `PEXTD`][power] | under QEMU |
| s390x | built with `miscellaneous-extensions-4` (z17) | [`BDEPG`, `BEXTG`][z] | assembled only, never run |
| anything else | always | shifts and masks | x86, AArch64, PowerPC64, s390x and RISC-V; builds for WebAssembly |

[intel]: https://cdrdv2-public.intel.com/671110/325383-sdm-vol-2abcd.pdf "Intel 64 and IA-32 Architectures Software Developer's Manual, volume 2"
[arm-bdep]: https://developer.arm.com/documentation/ddi0602/2021-06/SVE-Instructions/BDEP--Scatter-lower-bits-into-positions-selected-by-bitmask-
[arm-bext]: https://developer.arm.com/documentation/ddi0602/2021-06/SVE-Instructions/BEXT--Gather-lower-bits-from-positions-selected-by-bitmask-
[power]: https://openpowerfoundation.org/specifications/isa/ "Power ISA 3.1"
[z]: https://www.ibm.com/docs/en/module_1678991624569/pdf/SA22-7832-14.pdf "z/Architecture Principles of Operation"

### x86

AMD processors before Zen 3 (Excavator, Zen, Zen+, Zen 2, and Hygon's
derivatives) have
[BMI2](https://en.wikipedia.org/wiki/X86_Bit_manipulation_instruction_set#BMI2)
but implement `PDEP` and `PEXT` in slow
[microcode](https://en.wikipedia.org/wiki/Microcode)
([measurements](https://uops.info/table.html)), so having the feature is not
a reason to use it. The crate therefore looks at
the CPU the first time it is used, and takes the software backend if BMI2 is
missing or the CPU is one of those. This works the same whether or not the
build enables `bmi2`, so an ordinary build gets the instructions too, as a
call.

Afterwards each operation reads one byte, compares it and takes a
well-predicted branch. The byte is a relaxed atomic, which on x86 is a plain
load with no locking.

The check disappears completely, leaving the bare instruction, in builds that
cannot run on the slow processors anyway: those that enable `bmi2` together
with `vaes`, `vpclmulqdq` or `avx512f`, none of which AMD had before Zen 3.
`-C target-cpu=native` on Zen 3 or later, or on Intel from Ice Lake, is such
a build, and so is `-C target-cpu=x86-64-v4`.

### Other architectures

Elsewhere the backend is picked at compile time from the target features the
crate is built with, the way the `wide` crate picks its SIMD backend. To
enable one, tell rustc what the CPU can do, for example in
`.cargo/config.toml`:

```toml
[build]
rustflags = ["-C", "target-cpu=native"]
```

- **AArch64**: name the feature with `-C target-feature=+sve2-bitperm`.
  `target-cpu=native` may leave it out even on a CPU that has it, as it does
  on the
  [Neoverse V3](https://www.arm.com/products/silicon-ip-cpu/neoverse/neoverse-v3)
  of GitHub's Arm runners with Rust 1.101. The instructions are vector ones, so the values also move to vector registers
  and back.
- **Power10** has to be requested with `--cfg pdep_power10` in `RUSTFLAGS`,
  next to `-C target-cpu=pwr10`, because stable Rust does not expose PowerPC
  target features to conditional compilation. On nightly, the
  `power10-vector` feature selects it too. This backend also needs a compiler
  with stable inline assembly for PowerPC: Rust 1.101 has it, while 1.85,
  the minimum for the rest of the crate, does not.
- **z17** code has not been executed: no emulator available to this crate's
  tests implements the facility yet. The instructions pack bits at the most
  significant end, so the crate adds the same shifts GCC emits for
  `__builtin_bitcompressg` and `__builtin_bitexpandg`, and the generated
  code matches GCC's. Run the tests on real hardware before relying on it.

A function with its own `#[target_feature]` attribute does not change the
choice: it gets whatever the crate was compiled with.

## Prepared masks

Where the build is certain to use the instructions (everything in the table
above except x86 with the run-time check), `Mask<T>` is the mask and nothing
else, and `MASK.extract(x)` is the same single instruction as `x.pext(mask)`.

Everywhere else it is what makes the software backend usable. That backend
uses the compress and expand networks from
[*Hacker's Delight*](https://en.wikipedia.org/wiki/Hacker%27s_Delight), where nearly
all the work depends on the mask alone, and `Mask` does that part once:

- `Mask::extract` and `Mask::deposit` are a fixed sequence of about 30
  simple instructions for 64 bits, with no branches and no dependence on the
  data. If the mask is a constant, the compiler folds the table into the code
  and drops the steps that mask doesn't need.
- `x.pext(mask)` and `x.pdep(mask)` have to redo the preparation on every
  call. They use a [carry-less multiplication](https://en.wikipedia.org/wiki/Carry-less_product) for it where the target has one
  (`pclmulqdq` on x86-64, `aes` on AArch64, `zbc` or `zbkc` on RISC-V), but
  they remain an order of magnitude slower than a prepared mask.

Such a `Mask<T>` stores the table next to the mask, so it is 7 times the
size of `T` for 64 and 128 bits, and less for narrower types. On x86,
`Mask::from` leaves the table empty when the CPU is going to use the
instructions.

For a rough idea, on one 2.3 GHz Xeon, 64-bit operations in a loop took:

| | ns |
| --- | --- |
| BMI2, no check | 0.3 |
| BMI2 behind the run-time check | 0.4 to 0.5 |
| software, prepared mask | 1.3 |
| software, new mask on every call | 10 to 15 |
| a bit-by-bit loop | 10 to 25 |

## Naming

The operations go by many names: `pdep` and `pext` on x86 and PowerPC, `bdep`
and `bext` on Arm and IBM Z, expand and compress in *Hacker's Delight*,
scatter and gather elsewhere. The standard library has them on nightly as
[`deposit_bits`](https://doc.rust-lang.org/nightly/std/primitive.u64.html#method.deposit_bits)
and
[`extract_bits`](https://doc.rust-lang.org/nightly/std/primitive.u64.html#method.extract_bits).
This crate uses the x86 names, the ones most existing material is written with, for the integer methods, and plain
`deposit` and `extract` on `Mask`.

## License

MIT
