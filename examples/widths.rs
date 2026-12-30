//! Compares the crate's active backend with a copy of its software algorithm, per width.
use pdep::{Mask, ParallelBits};
use std::hint::black_box;
use std::time::Instant;

macro_rules! soft {
    ($m:ident, $T:ty, $steps:literal) => {
        mod $m {
            #[derive(Clone, Copy)]
            pub struct Table { pub mask: $T, pub moves: [$T; $steps] }
            #[inline(always)]
            pub fn prep(mask: $T) -> Table {
                let mut moves = [0; $steps]; let mut m = mask; let mut mk = !m << 1; let mut i = 0;
                while i < $steps {
                    let mut mp = mk; let mut s = 1; while s < <$T>::BITS { mp ^= mp << s; s <<= 1; }
                    let mv = mp & m; moves[i] = mv; m = (m ^ mv) | (mv >> (1 << i)); mk &= !mp; i += 1;
                }
                Table { mask, moves }
            }
            #[inline(always)]
            pub fn pext(t: &Table, x: $T) -> $T { let mut x = x & t.mask; let mut i = 0; while i < $steps { let mv = x & t.moves[i]; x = (x ^ mv) | (mv >> (1 << i)); i += 1; } x }
            #[inline(always)]
            pub fn pdep(t: &Table, x: $T) -> $T { let mut x = x; let mut i = $steps; while i > 0 { i -= 1; let mv = t.moves[i]; x = (x & !mv) | ((x << (1 << i)) & mv); } x & t.mask }
        }
    };
}
soft!(s8, u8, 3); soft!(s16, u16, 4); soft!(s32, u32, 5); soft!(s64, u64, 6);

const N: usize = 4096;
const REPS: usize = 2000;

/// ns per call when calls are independent, then when each feeds the next.
fn time<T: Copy + Into<u64>>(xs: &[T], mut f: impl FnMut(usize, T) -> T) -> (f64, f64) {
    let mut acc = 0u64;
    let t = Instant::now();
    for _ in 0..REPS { for i in 0..N { acc ^= f(i, black_box(xs[i])).into(); } }
    let through = t.elapsed().as_nanos() as f64 / (REPS * N) as f64;
    let t = Instant::now();
    // Each call's input is the previous call's output. The values degenerate,
    // but none of the implementations compared takes time that depends on them.
    let mut x = black_box(xs[0]);
    for _ in 0..REPS { for i in 0..N { x = f(i, x); } }
    let chained = t.elapsed().as_nanos() as f64 / (REPS * N) as f64;
    black_box((acc, x.into()));
    (through, chained)
}

macro_rules! bench {
    ($T:ty, $m:ident, $rng:ident) => {{
        let xs: Vec<$T> = (0..N).map(|_| $rng() as $T).collect();
        let ms: Vec<$T> = (0..N).map(|_| $rng() as $T).collect();
        let one = ms[3];
        let (mask, table) = (Mask::<$T>::from(one), $m::prep(one));
        let tables: Vec<$m::Table> = ms.iter().map(|&m| $m::prep(m)).collect();
        let masks: Vec<Mask<$T>> = ms.iter().map(|&m| Mask::from(m)).collect();
        let rows: [(&str, (f64, f64)); 8] = [
            ("crate  pext, one mask", time(&xs, |_, x| mask.extract(x))),
            ("soft   pext, one mask", time(&xs, |_, x| $m::pext(&table, x))),
            ("crate  pdep, one mask", time(&xs, |_, x| mask.deposit(x))),
            ("soft   pdep, one mask", time(&xs, |_, x| $m::pdep(&table, x))),
            ("crate  pext, prepared mask per call", time(&xs, |i, x| masks[i].extract(x))),
            ("soft   pext, prepared mask per call", time(&xs, |i, x| $m::pext(&tables[i], x))),
            ("crate  pext, raw mask per call", time(&xs, |i, x| x.pext(ms[i]))),
            ("soft   pext, raw mask per call", time(&xs, |i, x| $m::pext(&$m::prep(ms[i]), x))),
        ];
        println!("{} (ns per call: independent / chained)", stringify!($T));
        for (name, (a, b)) in rows { println!("  {name:<38} {a:6.2} / {b:6.2}"); }
    }};
}

fn main() {
    let mut s = 0x9E3779B97F4A7C15u64;
    let mut rng = || { s ^= s << 13; s ^= s >> 7; s ^= s << 17; s };
    bench!(u8, s8, rng); bench!(u16, s16, rng); bench!(u32, s32, rng); bench!(u64, s64, rng);
}
