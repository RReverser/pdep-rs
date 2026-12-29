# pdep

Parallel bit deposit and extract (PDEP and PEXT) for every Rust target, as a
single instruction wherever the CPU has one.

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
`extract`. Building one is `const`, and so are its `deposit_const` and
`extract_const`, for computing tables at compile time. The crate is `no_std`
and has no dependencies.

## Backends

The implementation is picked at compile time from the target features the
crate is built with, the way the `wide` crate picks its SIMD backend. There is
no run-time detection.

| Target | Needs | Instructions | Tested |
| --- | --- | --- | --- |
| x86, x86-64 | `bmi2` | `PDEP`, `PEXT` | on hardware |
| AArch64 | `sve2-bitperm` | `BDEP`, `BEXT` | under QEMU |
| PowerPC64 | `--cfg pdep_power10` | `PDEPD`, `PEXTD` | under QEMU |
| s390x | `miscellaneous-extensions-4` (z17) | `BDEPG`, `BEXTG` | assembled only, never run |
| anything else | nothing | shifts and masks | x86, AArch64, PowerPC64, s390x and RISC-V; builds for WebAssembly |

To enable a backend, tell rustc what the CPU can do, for example in
`.cargo/config.toml`:

```toml
[build]
rustflags = ["-C", "target-cpu=native"]
# or, to name the feature: ["-C", "target-feature=+bmi2"]
```

`pdep::Backend::ACTIVE` says which one a build ended up with.

With a hardware backend, `Mask<T>` is the mask and nothing else, and both
`x.pext(mask)` and `MASK.extract(x)` compile to the one instruction. On
AArch64 that is a vector instruction, so the values also move to vector
registers and back.

### Things to know

- **AMD before Zen 3** (Excavator, Zen, Zen+, Zen 2) has BMI2 but implements
  `PDEP` and `PEXT` in slow microcode. `target-cpu=native` on those CPUs
  selects them anyway, and they can be slower there than the software
  backend with a prepared mask. To avoid that, add
  `-C target-feature=-bmi2`.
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
- The backend is fixed for the whole build. A function with its own
  `#[target_feature(enable = "bmi2")]` still gets whatever the crate was
  compiled with.

## Without hardware support

The software backend uses the compress and expand networks from
*Hacker's Delight*. Nearly all of their work depends on the mask alone, and
`Mask` does that part once:

- `Mask::extract` and `Mask::deposit` are a fixed sequence of about 30
  simple instructions for 64 bits, with no branches and no dependence on the
  data. If the mask is a constant, the compiler folds the table into the code
  and drops the steps that mask doesn't need.
- `x.pext(mask)` and `x.pdep(mask)` have to redo the preparation on every
  call. They use a carry-less multiplication for it where the target has one
  (`pclmulqdq` on x86-64, `aes` on AArch64, `zbc` or `zbkc` on RISC-V), but
  they remain an order of magnitude slower than a prepared mask.

For a rough idea, on one 2.3 GHz Xeon, 64-bit operations in a loop took about
0.3 ns each with BMI2, 1.3 ns with a prepared mask in software, and 10 to 15
ns with a new mask on every call in software. A bit-by-bit loop over the
same masks took 10 to 25 ns.

A software `Mask<T>` stores the table next to the mask, so it is 7 times the
size of `T` for 64 bits and 128 bits, and less for narrower types.

## Naming

The operations go by many names: `pdep` and `pext` on x86 and PowerPC, `bdep`
and `bext` on Arm and IBM Z, expand and compress in *Hacker's Delight*,
scatter and gather elsewhere. The standard library has them on nightly as
`deposit_bits` and `extract_bits`. This crate uses the x86 names, the ones
most existing material is written with, for the integer methods, and plain
`deposit` and `extract` on `Mask`.

## License

MIT
