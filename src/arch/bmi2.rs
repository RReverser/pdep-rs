//! x86 BMI2 on a build that can only run on CPUs where it is fast, so there
//! is nothing to decide at run time.

#[path = "bmi2_raw.rs"]
mod raw;

pub(crate) fn backend() -> crate::Backend {
    crate::Backend::Bmi2
}

macro_rules! always {
    ($($name:ident: $T:ty;)*) => {$(
        #[inline(always)]
        fn $name(x: $T, mask: $T) -> $T {
            // SAFETY: `bmi2` is enabled for the whole crate.
            unsafe { raw::$name(x, mask) }
        }
    )*};
}

always! {
    pdep32: u32;
    pext32: u32;
    pdep64: u64;
    pext64: u64;
}

hardware_api!();
