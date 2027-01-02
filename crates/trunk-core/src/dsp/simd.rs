//! x86-64: a few hot loops also have a copy compiled for AVX2 and FMA, used
//! when the CPU has both, as rustfft already does for its FFTs. The copy is
//! the same code with those instructions allowed, so the compiler can use
//! wider vectors. It's meant to compute the same results, bit for bit, since
//! Rust never fuses a multiply and an add on its own; the `same_on_both_paths`
//! tests check that for the code they cover. Other targets, and x86 CPUs
//! without AVX2, run the portable code; `TRUNK_PRO_SIMD=portable` chooses it
//! on any CPU. Which loops: where
//! `perf/gate.py` showed a `-C target-cpu=x86-64-v3` build saving the most
//! instructions.
//!
//! A copy is a function with `#[target_feature(enable = "avx2,fma")]` that
//! calls the portable body, marked `#[inline(always)]` so it's compiled again
//! inside it; calling the copy is `unsafe` only because the CPU must have
//! those instructions:
//!
//! ```text
//! pub fn work(&mut self, x: &[f32]) {
//!     #[cfg(target_arch = "x86_64")]
//!     if simd::avx2() {
//!         // SAFETY: the CPU has AVX2 and FMA.
//!         return unsafe { self.work_avx2(x) };
//!     }
//!     self.work_portable(x)
//! }
//!
//! #[cfg(target_arch = "x86_64")]
//! #[target_feature(enable = "avx2,fma")]
//! fn work_avx2(&mut self, x: &[f32]) {
//!     self.work_portable(x)
//! }
//!
//! #[inline(always)]
//! fn work_portable(&mut self, x: &[f32]) { … }
//! ```
//!
//! The multi-symbol detector (`msd.rs`) is the exception: one macro makes its
//! two copies, since forcing its helpers inline made its portable code slower.
//!
//! FFTs are the one step that doesn't compute the same on every CPU. rustfft
//! has its own code for NEON, SSE4.1 and AVX, each a different arrangement of
//! the same sums, so each rounds differently, which on a weak signal is now
//! and then a bit read the other way. Every FFT
//! is planned here ([`fft_forward`], [`fft_inverse`]), so one choice covers
//! them all: rustfft's fastest for this CPU, or with `TRUNK_PRO_FFT=plain` its
//! plain code, which is the same arithmetic everywhere and much slower (a
//! replay takes 60 to 180 % more instructions). The corpus runs on the plain
//! code (`tool corpus run`), so its expected output is the same on every
//! computer.

use std::sync::Arc;

use rustfft::{Fft, FftNum, FftPlanner, FftPlannerScalar};

use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

/// 0: not looked yet, 1: portable, 2: AVX2 + FMA. Set once, by the first look.
#[cfg(target_arch = "x86_64")]
static PATH: AtomicU8 = AtomicU8::new(0);

/// 0: not looked yet, 1: rustfft's fastest code for this CPU, 2: its plain code.
static FFT: AtomicU8 = AtomicU8::new(0);

/// The environment variable that chooses the FFTs' code: `plain`, or anything else for the CPU's fastest.
pub const FFT_ENV: &str = "TRUNK_PRO_FFT";

// A test's choice of path for its own thread only (see `both`), and of FFT code (see `plain_ffts`).
#[cfg(test)]
thread_local! {
    static TEST_PATH: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    static TEST_FFT: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Whether FFTs are planned on rustfft's plain code, the same arithmetic on
/// every computer: `TRUNK_PRO_FFT=plain`, or [`use_plain_fft`]. Looked up once.
pub fn plain_fft() -> bool {
    #[cfg(test)]
    if let Some(p) = TEST_FFT.with(|c| c.get()) {
        return p;
    }
    match FFT.load(Relaxed) {
        1 => false,
        2 => true,
        _ => {
            let plain = std::env::var_os(FFT_ENV).is_some_and(|v| v == "plain");
            FFT.store(if plain { 2 } else { 1 }, Relaxed);
            plain
        }
    }
}

/// Plan every FFT from here on with the plain code, unless the environment
/// chose already: for a run whose results are compared across computers, before
/// it decodes anything (an FFT planned earlier stays as it is).
pub fn use_plain_fft() {
    if std::env::var_os(FFT_ENV).is_none() {
        FFT.store(2, Relaxed);
    }
}

/// An `n`-point forward FFT, on the code [`plain_fft`] chooses.
pub fn fft_forward<T: FftNum>(n: usize) -> Arc<dyn Fft<T>> {
    if plain_fft() { FftPlannerScalar::new().plan_fft_forward(n) } else { FftPlanner::new().plan_fft_forward(n) }
}

/// An `n`-point inverse FFT, on the code [`plain_fft`] chooses.
pub fn fft_inverse<T: FftNum>(n: usize) -> Arc<dyn Fft<T>> {
    if plain_fft() { FftPlannerScalar::new().plan_fft_inverse(n) } else { FftPlanner::new().plan_fft_inverse(n) }
}

/// Whether to take the AVX2 + FMA copies: the CPU has both and
/// `TRUNK_PRO_SIMD=portable` isn't set. Looked up once, at the first call;
/// after that one load and compare, inlined at every call.
#[inline(always)]
pub fn avx2() -> bool {
    #[cfg(test)]
    if let Some(p) = TEST_PATH.with(|c| c.get()) {
        return p;
    }
    #[cfg(target_arch = "x86_64")]
    return match PATH.load(Relaxed) {
        1 => false,
        2 => true,
        _ => detect(),
    };
    #[cfg(not(target_arch = "x86_64"))]
    return false;
}

/// The path [`avx2`] takes and why, for the log at startup: "AVX2 + FMA", or
/// "portable (…)" with the reason, then ", plain FFTs" when [`plain_fft`].
/// (Makes the first look if none was made yet.)
pub fn describe() -> String {
    format!("{}{}", describe_path(), if plain_fft() { ", plain FFTs" } else { "" })
}

fn describe_path() -> &'static str {
    #[cfg(target_arch = "x86_64")]
    return if avx2() {
        "AVX2 + FMA"
    } else if std::env::var_os("TRUNK_PRO_SIMD").is_some_and(|v| v == "portable") {
        "portable (TRUNK_PRO_SIMD=portable)"
    } else {
        "portable (this CPU has no AVX2 or no FMA)"
    };
    #[cfg(not(target_arch = "x86_64"))]
    return "portable (not x86-64)";
}

/// The first look: the CPU's features and the environment.
#[cfg(target_arch = "x86_64")]
#[cold]
#[inline(never)]
fn detect() -> bool {
    let forced = std::env::var_os("TRUNK_PRO_SIMD").is_some_and(|v| v == "portable");
    let yes = !forced && std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma");
    PATH.store(if yes { 2 } else { 1 }, Relaxed);
    yes
}

/// Both paths' results for `f`, portable first, chosen for this thread only
/// (other tests keep running on the process's path). `None` when the AVX2 path
/// isn't available here (no AVX2, not x86, or `TRUNK_PRO_SIMD=portable`) —
/// unless `TRUNK_PRO_SIMD_REQUIRE=avx2` is set, when that's a failure, so a run
/// meant to compare both paths can't pass by skipping.
#[cfg(test)]
pub(crate) fn both<T>(mut f: impl FnMut() -> T) -> Option<(T, T)> {
    let set = |v: Option<bool>| TEST_PATH.with(|c| c.set(v));
    set(None);
    let accelerated = avx2();
    set(Some(false));
    let p = f();
    let r = if accelerated {
        set(Some(true));
        Some((p, f()))
    } else {
        None
    };
    set(None);
    if r.is_none() && std::env::var_os("TRUNK_PRO_SIMD_REQUIRE").is_some_and(|v| v == "avx2") {
        panic!("TRUNK_PRO_SIMD_REQUIRE=avx2, but the AVX2 path isn't available here");
    }
    r
}

/// `f` with this thread's FFTs planned on the plain code.
#[cfg(test)]
pub(crate) fn plain_ffts<T>(f: impl FnOnce() -> T) -> T {
    TEST_FFT.with(|c| c.set(Some(true)));
    let r = f();
    TEST_FFT.with(|c| c.set(None));
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use num_complex::Complex32;

    fn noise(n: usize) -> Vec<Complex32> {
        let mut s = 0x9e37_79b9_7f4a_7c15u64;
        let mut r = move || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 40) as f32 / (1u64 << 24) as f32 - 0.5
        };
        (0..n).map(|_| Complex32::new(r(), r())).collect()
    }

    /// The plain choice is rustfft's scalar code, bit for bit, at the sizes the
    /// channelizer and the vocoders use: what makes a decode the same on every CPU.
    #[test]
    fn a_plain_fft_is_the_scalar_one() {
        for n in [96, 256, 1024, 1536] {
            let x = noise(n);
            let bits = |z: &[Complex32]| z.iter().map(|c| (c.re.to_bits(), c.im.to_bits())).collect::<Vec<_>>();
            let (mut f, mut i) = (x.clone(), x.clone());
            plain_ffts(|| fft_forward(n)).process(&mut f);
            plain_ffts(|| fft_inverse(n)).process(&mut i);
            let (mut sf, mut si) = (x.clone(), x.clone());
            FftPlannerScalar::<f32>::new().plan_fft_forward(n).process(&mut sf);
            FftPlannerScalar::<f32>::new().plan_fft_inverse(n).process(&mut si);
            assert_eq!(bits(&f), bits(&sf), "forward, {n} points");
            assert_eq!(bits(&i), bits(&si), "inverse, {n} points");
        }
    }

    /// Every FFT is planned here, so one choice covers them all: a planner of
    /// its own anywhere else would take the CPU's code whatever was chosen.
    #[test]
    fn no_fft_is_planned_elsewhere() {
        fn scan(dir: &std::path::Path, found: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let path = e.unwrap().path();
                if path.is_dir() {
                    scan(&path, found);
                } else if path.extension().is_some_and(|x| x == "rs") && !path.ends_with("dsp/simd.rs") && std::fs::read_to_string(&path).unwrap().contains("FftPlanner") {
                    found.push(path.display().to_string());
                }
            }
        }
        let mut found = Vec::new();
        scan(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);
        assert!(found.is_empty(), "plan these with dsp::simd::fft_forward / fft_inverse: {found:?}");
    }
}
