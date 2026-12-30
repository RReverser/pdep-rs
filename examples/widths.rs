//! Compares the crate's active backend with a copy of its software algorithm, per width.
//!
//! The two are timed in ABBA order (crate, software, software, crate) in short blocks, many
//! times over, so that drift in the machine's speed lands on both equally. Each round gives one
//! ratio; the report is the median ratio and the range that holds the middle half of them.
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
const REPS: usize = 40;
const ROUNDS: usize = 300;

/// ns per call for one block of calls that don't depend on each other.
#[inline(never)]
fn independent<T: Copy + Into<u64>>(xs: &[T], f: &mut impl FnMut(usize, T) -> T) -> f64 {
    let mut acc = 0u64;
    let t = Instant::now();
    for _ in 0..REPS { for i in 0..N { acc ^= f(i, black_box(xs[i])).into(); } }
    let ns = t.elapsed().as_nanos() as f64 / (REPS * N) as f64;
    black_box(acc);
    ns
}

/// ns per call for one block where each call's input is the previous call's output. The values
/// degenerate, but none of the implementations compared takes time that depends on them.
#[inline(never)]
fn chained<T: Copy + Into<u64>>(xs: &[T], f: &mut impl FnMut(usize, T) -> T) -> f64 {
    let mut x = black_box(xs[0]);
    let t = Instant::now();
    for _ in 0..REPS { for i in 0..N { x = f(i, x); } }
    let ns = t.elapsed().as_nanos() as f64 / (REPS * N) as f64;
    black_box(x.into());
    ns
}

fn quantile(sorted: &[f64], q: f64) -> f64 { sorted[((sorted.len() - 1) as f64 * q).round() as usize] }

/// Median ns of each side, and the quartiles of the per-round software/crate ratio.
fn abba(mut a: impl FnMut() -> f64, mut b: impl FnMut() -> f64) -> String {
    let (mut ta, mut tb, mut ratio) = (vec![], vec![], vec![]);
    for _ in 0..3 { a(); b(); }
    for _ in 0..ROUNDS {
        let (a1, b1, b2, a2) = (a(), b(), b(), a());
        ta.push((a1 + a2) / 2.0); tb.push((b1 + b2) / 2.0); ratio.push((b1 + b2) / (a1 + a2));
    }
    for v in [&mut ta, &mut tb, &mut ratio] { v.sort_by(f64::total_cmp); }
    format!("{:5.2} {:5.2}  x{:4.2} [{:4.2}..{:4.2}]", quantile(&ta, 0.5), quantile(&tb, 0.5), quantile(&ratio, 0.5), quantile(&ratio, 0.25), quantile(&ratio, 0.75))
}

macro_rules! row {
    ($name:literal, $xs:ident, $a:expr, $b:expr) => {{
        let (mut a, mut b) = ($a, $b);
        let ind = abba(|| independent(&$xs, &mut a), || independent(&$xs, &mut b));
        let chn = abba(|| chained(&$xs, &mut a), || chained(&$xs, &mut b));
        println!("  {:<28} {ind}   | {chn}", $name);
    }};
}

macro_rules! bench {
    ($T:ty, $m:ident, $rng:ident) => {{
        let xs: Vec<$T> = (0..N).map(|_| $rng() as $T).collect();
        let ms: Vec<$T> = (0..N).map(|_| $rng() as $T).collect();
        let one = ms[3];
        let (mask, table) = (Mask::<$T>::from(one), $m::prep(one));
        let tables: Vec<$m::Table> = ms.iter().map(|&m| $m::prep(m)).collect();
        let masks: Vec<Mask<$T>> = ms.iter().map(|&m| Mask::from(m)).collect();
        println!("{}", stringify!($T));
        row!("pext, one mask", xs, |_, x| mask.extract(x), |_, x| $m::pext(&table, x));
        row!("pdep, one mask", xs, |_, x| mask.deposit(x), |_, x| $m::pdep(&table, x));
        row!("pext, prepared mask per call", xs, |i: usize, x| masks[i].extract(x), |i: usize, x| $m::pext(&tables[i], x));
        row!("pdep, prepared mask per call", xs, |i: usize, x| masks[i].deposit(x), |i: usize, x| $m::pdep(&tables[i], x));
        row!("pext, raw mask per call", xs, |i: usize, x: $T| x.pext(ms[i]), |i: usize, x| $m::pext(&$m::prep(ms[i]), x));
    }};
}

fn main() {
    let mut s = 0x9E3779B97F4A7C15u64;
    let mut rng = || { s ^= s << 13; s ^= s >> 7; s ^= s << 17; s };
    println!("ns per call, crate then software copy, and software/crate per ABBA round: median [middle half]");
    println!("  {:<28} {:<31}   | {}", "", "independent calls", "each call fed by the previous");
    bench!(u8, s8, rng); bench!(u16, s16, rng); bench!(u32, s32, rng); bench!(u64, s64, rng);
}
