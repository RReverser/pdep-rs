//! Checks every entry point against a bit-by-bit reference implementation.

use pdep::{Backend, Mask, ParallelBits};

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
                let prepared = Mask::<$T>::new(mask);

                assert_eq!(x.pdep(mask), deposited, "{x:#x}.pdep({mask:#x})");
                assert_eq!(x.pext(mask), extracted, "{x:#x}.pext({mask:#x})");
                assert_eq!(pdep::pdep(x, mask), deposited);
                assert_eq!(pdep::pext(x, mask), extracted);
                assert_eq!(
                    prepared.deposit(x),
                    deposited,
                    "deposit({x:#x}) into {mask:#x}"
                );
                assert_eq!(
                    prepared.extract(x),
                    extracted,
                    "extract({x:#x}) from {mask:#x}"
                );
                assert_eq!(
                    prepared.deposit_const(x),
                    deposited,
                    "deposit_const({x:#x}) into {mask:#x}"
                );
                assert_eq!(
                    prepared.extract_const(x),
                    extracted,
                    "extract_const({x:#x}) from {mask:#x}"
                );
                assert_eq!(Mask::from(mask).deposit(x), deposited);
                assert_eq!(Mask::from(mask).extract(x), extracted);
                assert_eq!(Mask::from(mask).deposit_const(x), deposited);
                assert_eq!(Mask::from(mask).extract_const(x), extracted);
                assert_eq!(prepared.get(), mask);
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
                    let (x, mask) = (rng.wide() as $T, rng.mask() as $T);
                    assert_eq!(x.pext(mask).pdep(mask), x & mask);
                    let low = if mask == $T::MAX {
                        $T::MAX
                    } else {
                        (1 << mask.count_ones()) - 1
                    };
                    assert_eq!(x.pdep(mask).pext(mask), x & low);
                }
            }

            #[test]
            fn in_const_context() {
                const MASK: Mask<$T> = Mask::<$T>::new($T::MAX / 5 * 3);
                const VALUE: $T = $T::MAX / 7;
                const DEPOSITED: $T = MASK.deposit_const(VALUE);
                const EXTRACTED: $T = MASK.extract_const(VALUE);
                assert_eq!(DEPOSITED, reference_pdep(VALUE, MASK.get()));
                assert_eq!(EXTRACTED, reference_pext(VALUE, MASK.get()));
                assert_eq!(MASK.deposit(VALUE), DEPOSITED);
                assert_eq!(MASK.extract(VALUE), EXTRACTED);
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
        let prepared = Mask::<u8>::new(mask);
        for x in 0..=u8::MAX {
            // Compare with the wider types, which take other code paths.
            assert_eq!(u32::from(x.pdep(mask)), u32::from(x).pdep(mask.into()));
            assert_eq!(u64::from(x.pext(mask)), u64::from(x).pext(mask.into()));
            assert_eq!(prepared.deposit(x), x.pdep(mask));
            assert_eq!(prepared.extract(x), x.pext(mask));
        }
    }
}

#[test]
fn mask_is_a_value() {
    use std::collections::HashSet;

    let mask = Mask::<u32>::new(0xF0F0);
    assert_eq!(mask, Mask::from(0xF0F0));
    assert_ne!(mask, Mask::from(0x0F0F));
    assert_eq!(format!("{mask:?}"), "Mask(61680)");
    assert_eq!(format!("{mask:x?}"), "Mask(f0f0)");
    assert!(HashSet::from([mask]).contains(&Mask::from(0xF0F0)));
}

/// With hardware support a prepared mask must cost nothing. (On x86 that
/// depends on more than this test can see.)
#[test]
fn mask_size() {
    let x86 = cfg!(any(target_arch = "x86", target_arch = "x86_64"));
    if Backend::active().is_hardware() && !x86 {
        assert_eq!(size_of::<Mask<u8>>(), size_of::<u8>());
        assert_eq!(size_of::<Mask<u64>>(), size_of::<u64>());
        assert_eq!(size_of::<Mask<u128>>(), size_of::<u128>());
        assert_eq!(size_of::<Mask<usize>>(), size_of::<usize>());
    }
}

/// Lets a test run assert that it got the backend it meant to test.
#[test]
fn expected_backend() {
    // Shown by `cargo test -- --nocapture`.
    println!("backend: {:?}", Backend::active());
    if let Ok(expected) = std::env::var("PDEP_EXPECT_BACKEND") {
        assert_eq!(format!("{:?}", Backend::active()), expected);
    }
}
