//! Checks every entry point against a bit-by-bit reference implementation.

use pdep::{Mask, SoftwareMask};

/// A xorshift generator: plenty for picking test inputs.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn wide(&mut self) -> u128 {
        u128::from(self.next()) << 64 | u128::from(self.next())
    }

    /// Masks of every density, from nearly empty to nearly full.
    fn mask(&mut self) -> u128 {
        let mut mask = self.wide();
        for _ in 0..self.next() % 4 {
            mask &= self.wide();
        }
        if self.next() % 2 == 0 { mask } else { !mask }
    }
}

macro_rules! tests {
    ($T:ident) => {
        mod $T {
            use super::*;

            fn reference_pdep(x: $T, mask: $T) -> $T {
                let mut result = 0;
                let mut next = 0;
                for bit in 0..$T::BITS {
                    if mask >> bit & 1 != 0 {
                        result |= (x >> next & 1) << bit;
                        next += 1;
                    }
                }
                result
            }

            fn reference_pext(x: $T, mask: $T) -> $T {
                let mut result = 0;
                let mut next = 0;
                for bit in 0..$T::BITS {
                    if mask >> bit & 1 != 0 {
                        result |= (x >> bit & 1) << next;
                        next += 1;
                    }
                }
                result
            }

            fn check(x: $T, mask: $T) {
                let deposited = reference_pdep(x, mask);
                let extracted = reference_pext(x, mask);
                let at_run_time = Mask::new(mask);
                let constant = SoftwareMask::new(mask);
                // Prepared the way a constant is, but used at run time.
                let converted = constant.to_mask();

                for (name, prepared) in [("Mask", at_run_time), ("to_mask", converted)] {
                    assert_eq!(
                        prepared.deposit(x),
                        deposited,
                        "{name}: deposit({x:#x}) into {mask:#x}"
                    );
                    assert_eq!(
                        prepared.extract(x),
                        extracted,
                        "{name}: extract({x:#x}) from {mask:#x}"
                    );
                    assert_eq!(prepared.get(), mask);
                }
                assert_eq!(
                    constant.deposit(x),
                    deposited,
                    "SoftwareMask: deposit({x:#x}) into {mask:#x}"
                );
                assert_eq!(
                    constant.extract(x),
                    extracted,
                    "SoftwareMask: extract({x:#x}) from {mask:#x}"
                );
                assert_eq!(constant.get(), mask);
            }

            #[test]
            fn edge_cases() {
                let mut interesting = vec![
                    0,
                    1,
                    $T::MAX,
                    $T::MAX - 1,
                    1 << ($T::BITS - 1),
                    $T::MAX >> 1,
                ];
                // Around the middle, where the two halves of a composed
                // operation meet.
                let half = $T::BITS / 2;
                interesting.extend([
                    1 << half,
                    1 << (half - 1),
                    $T::MAX << half,
                    $T::MAX >> half,
                    $T::MAX << (half - 1),
                    $T::MAX >> (half - 1),
                ]);
                interesting.extend((0..$T::BITS).map(|bit| 1 << bit));
                interesting.push($T::MAX / 3);
                interesting.push($T::MAX / 3 * 2);
                interesting.push($T::MAX / 5);
                interesting.push($T::MAX / 255);
                for &x in &interesting {
                    for &mask in &interesting {
                        check(x, mask);
                        check(!x, mask);
                    }
                }
            }

            #[test]
            fn random() {
                let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ u64::from($T::BITS));
                for _ in 0..20_000 {
                    check(rng.wide() as $T, rng.mask() as $T);
                }
            }

            #[test]
            fn round_trip() {
                let mut rng = Rng(0xD1B5_4A32_D192_ED03 ^ u64::from($T::BITS));
                for _ in 0..20_000 {
                    let (x, bits) = (rng.wide() as $T, rng.mask() as $T);
                    let mask = Mask::new(bits);
                    assert_eq!(mask.deposit(mask.extract(x)), x & bits);
                    let low = if bits == $T::MAX {
                        $T::MAX
                    } else {
                        (1 << bits.count_ones()) - 1
                    };
                    assert_eq!(mask.extract(mask.deposit(x)), x & low);
                }
            }

            /// `nth_one` agrees with counting set bits one at a time, for every
            /// `n` that has a bit and for several that have none.
            #[test]
            fn nth_one() {
                fn check(x: $T) {
                    let mut positions = (0..$T::BITS).filter(|&bit| x >> bit & 1 != 0);
                    for n in 0..$T::BITS + 2 {
                        assert_eq!(
                            pdep::nth_one(x, n),
                            positions.next().unwrap_or($T::BITS),
                            "nth_one({x:#x}, {n})"
                        );
                    }
                    // Far past any bit, where a shift by `n` would overflow.
                    for n in [32, 63, 64, 65, 127, 128, 129, 255, 256, u32::MAX] {
                        if n >= x.count_ones() {
                            assert_eq!(pdep::nth_one(x, n), $T::BITS, "nth_one({x:#x}, {n})");
                        }
                    }
                    assert_eq!(pdep::nth_one(x, 0), x.trailing_zeros());
                }

                let mut rng = Rng(0xA076_1D64_78BD_642F ^ u64::from($T::BITS));
                for _ in 0..5_000 {
                    check(rng.mask() as $T);
                }
                // Every run of set bits, which covers each single bit, each
                // boundary between bytes and halves, and the full word.
                for start in 0..$T::BITS {
                    for len in 1..=$T::BITS - start {
                        check($T::MAX >> ($T::BITS - len) << start);
                    }
                }
                check(0);
                check($T::MAX / 3);
                check($T::MAX / 255);
            }

            #[test]
            fn in_const_context() {
                const BITS: $T = $T::MAX / 5 * 3;
                const CONSTANT: SoftwareMask<$T> = SoftwareMask::new(BITS);
                const MASK: Mask<$T> = CONSTANT.to_mask();
                const VALUE: $T = $T::MAX / 7;
                const DEPOSITED: $T = CONSTANT.deposit(VALUE);
                const EXTRACTED: $T = CONSTANT.extract(VALUE);
                assert_eq!(CONSTANT.get(), BITS);
                assert_eq!(DEPOSITED, reference_pdep(VALUE, BITS));
                assert_eq!(EXTRACTED, reference_pext(VALUE, BITS));
                assert_eq!(MASK.deposit(VALUE), DEPOSITED);
                assert_eq!(MASK.extract(VALUE), EXTRACTED);

                const SHORTCUT: Mask<$T> = Mask::new_const(BITS);
                assert_eq!(SHORTCUT, MASK);
                assert_eq!(SHORTCUT.deposit(VALUE), DEPOSITED);
                assert_eq!(SHORTCUT.extract(VALUE), EXTRACTED);
            }
        }
    };
}

tests!(u8);
tests!(u16);
tests!(u32);
tests!(u64);
tests!(u128);
tests!(usize);

#[test]
fn every_u8() {
    for mask in 0..=u8::MAX {
        // Compare with the wider types, which take other code paths.
        let narrow = Mask::new(mask);
        let wide = Mask::new(u64::from(mask));
        let constant = SoftwareMask::new(mask);
        for x in 0..=u8::MAX {
            assert_eq!(u64::from(narrow.deposit(x)), wide.deposit(x.into()));
            assert_eq!(u64::from(narrow.extract(x)), wide.extract(x.into()));
            assert_eq!(constant.deposit(x), narrow.deposit(x));
            assert_eq!(constant.extract(x), narrow.extract(x));
        }
    }
}

#[test]
fn mask_is_a_value() {
    use std::collections::HashSet;

    let mask = Mask::new(0xF0F0_u32);
    // However it was prepared.
    let converted = SoftwareMask::new(0xF0F0_u32).to_mask();
    assert_eq!(mask, converted);
    assert_ne!(mask, Mask::new(0x0F0F));
    // What else `Debug` shows depends on the backend.
    assert!(format!("{mask:x?}").contains("f0f0"));
    assert!(format!("{converted:x?}").contains("f0f0"));
    assert!(HashSet::from([mask]).contains(&converted));

    let constant = SoftwareMask::new(0xF0F0_u32);
    assert_eq!(constant, SoftwareMask::new(0xF0F0));
    assert_eq!(format!("{constant:x?}"), "SoftwareMask(f0f0)");
    assert!(HashSet::from([constant]).contains(&SoftwareMask::new(0xF0F0)));
}

/// Whether this is an x86 CPU with BMI2 that isn't microcode, which on AMD
/// and Hygon means Zen 3 (family 19h) or later. The crate also asks for
/// POPCNT, which every such CPU has.
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
fn fast_bmi2() -> bool {
    #[cfg(target_arch = "x86")]
    use std::arch::x86::__cpuid;
    #[cfg(target_arch = "x86_64")]
    use std::arch::x86_64::__cpuid;

    if !std::arch::is_x86_feature_detected!("bmi2")
        || !std::arch::is_x86_feature_detected!("popcnt")
    {
        return false;
    }
    #[allow(unused_unsafe)] // Not needed on newer compilers.
    let (vendor, version) = unsafe { (__cpuid(0), __cpuid(1).eax) };
    let vendor = [vendor.ebx, vendor.edx, vendor.ecx].map(u32::to_le_bytes);
    let slow_vendor =
        [b"AuthenticAMD", b"HygonGenuine"].contains(&&vendor.as_flattened().try_into().unwrap());
    let base_family = version >> 8 & 0xF;
    let extended_family = if base_family == 0xF {
        version >> 20 & 0xFF
    } else {
        0
    };
    !(slow_vendor && base_family + extended_family < 0x19)
}

/// Which backend the crate is supposed to be using here. The crate doesn't
/// say, so this follows the same rules independently.
fn backend() -> &'static str {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    if fast_bmi2() {
        return "bmi2";
    }
    if cfg!(all(
        target_arch = "aarch64",
        target_feature = "sve2-bitperm"
    )) {
        "sve2"
    } else if cfg!(all(
        target_arch = "powerpc64",
        any(pdep_power10, target_feature = "power10-vector")
    )) {
        "power10"
    } else if cfg!(all(
        target_arch = "s390x",
        target_feature = "miscellaneous-extensions-4"
    )) {
        "z17"
    } else {
        "software"
    }
}

/// Where the build decides the backend, a prepared mask must cost nothing.
#[test]
fn mask_size() {
    if ["sve2", "power10", "z17"].contains(&backend()) {
        assert_eq!(size_of::<Mask<u8>>(), size_of::<u8>());
        assert_eq!(size_of::<Mask<u64>>(), size_of::<u64>());
        assert_eq!(size_of::<Mask<u128>>(), size_of::<u128>());
        assert_eq!(size_of::<Mask<usize>>(), size_of::<usize>());
    }
}

/// Reports which backend this run covers (see it with `cargo test --
/// --nocapture`), and lets the run say which one it meant to cover.
#[test]
fn expected_backend() {
    println!("backend: {}", backend());
    if let Ok(expected) = std::env::var("PDEP_EXPECT_BACKEND") {
        assert_eq!(backend(), expected);
    }
}
