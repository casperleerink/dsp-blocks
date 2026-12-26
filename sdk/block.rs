//! What a block written in Rust is made with. `block!` declares it, and gives `Params`, with one
//! row of values per setting, and `INPUTS`.

use std::arch::wasm32::*;
use std::cell::UnsafeCell;
use std::f32::consts::PI;

/// Every call of `process` makes this many samples.
pub const FRAMES: usize = 128;
pub type Frames = [f32; FRAMES];
/// Left and right.
pub type Stereo = [Frames; 2];

/// One of the notes a block with `voices` hears at the same time.
#[repr(C)]
pub struct Voice {
    /// 1 while the note is held.
    pub gate: Frames,
    pub freq: Frames,
    pub velocity: Frames,
}

#[doc(hidden)]
#[repr(C)]
pub struct Memory<const INPUTS: usize, Params> {
    pub inputs: [Stereo; INPUTS],
    pub output: Stereo,
    pub params: Params,
}

/// A block runs on one thread, so nothing else reaches its state.
#[doc(hidden)]
pub struct Global<T>(pub UnsafeCell<T>);
unsafe impl<T> Sync for Global<T> {}

#[macro_export]
macro_rules! block {
    (
        $block:ident,
        about: $about:literal,
        inputs: $inputs:literal,
        $(voices: $voices:literal,)?
        $(latency_ms: $latency:literal,)?
        params: { $($name:ident: $default:literal in $min:literal..=$max:literal, $unit:ident, $doc:literal;)* }
        $(starts: { $($start:ident: $settings:literal, $sound:literal;)* })?
    ) => {
        pub const INPUTS: usize = $inputs;

        #[repr(C)]
        pub struct Params {
            $(#[doc = $doc] pub $name: $crate::Frames,)*
            $(pub voices: [$crate::Voice; $voices],)?
        }

        static MEMORY: $crate::Global<$crate::Memory<INPUTS, Params>> =
            $crate::Global(::std::cell::UnsafeCell::new($crate::Memory {
                inputs: [[[0.0; $crate::FRAMES]; 2]; INPUTS],
                output: [[0.0; $crate::FRAMES]; 2],
                params: Params {
                    $($name: [$default; $crate::FRAMES],)*
                    $(voices: [const {
                        $crate::Voice {
                            gate: [0.0; $crate::FRAMES],
                            freq: [440.0; $crate::FRAMES],
                            velocity: [0.0; $crate::FRAMES],
                        }
                    }; $voices],)?
                },
            }));
        static BLOCK: $crate::Global<Option<$block>> =
            $crate::Global(::std::cell::UnsafeCell::new(None));

        #[unsafe(no_mangle)]
        pub extern "C" fn describe() -> *const u8 {
            concat!(
                "about ", $about, "\ninputs ", $inputs, "\n",
                $("voices ", $voices, "\n",)?
                $("latency_ms ", $latency, "\n",)?
                $("param ", stringify!($name), " ", $default, " ", $min, " ", $max, " ",
                    stringify!($unit), " ", $doc, "\n",)*
                $($("start ", stringify!($start), " ", $settings, " ", $sound, "\n",)*)?
                "\0"
            ).as_ptr()
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn prepare(rate: f32) -> *mut f32 {
            unsafe { *BLOCK.0.get() = Some(<$block>::new(rate)) };
            MEMORY.0.get().cast()
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn process() {
            let (block, memory) = unsafe { (&mut *BLOCK.0.get(), &mut *MEMORY.0.get()) };
            if let Some(block) = block {
                block.process(&memory.inputs, &mut memory.output, &memory.params);
            }
        }
    };
}

/// The gain of a level in dB.
pub fn gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// How much of the way a one-pole goes each sample to do most of a change in `seconds`.
pub fn glide(seconds: f32, rate: f32) -> f32 {
    1.0 - (-1.0 / (seconds * rate).max(1e-3)).exp()
}

/// The same as `glide`, as the cutoff of a gentle lowpass.
pub fn glide_hz(hz: f32, rate: f32) -> f32 {
    1.0 - (-2.0 * PI * hz / rate).exp()
}

pub fn mix(a: f32, b: f32, amount: f32) -> f32 {
    a + (b - a) * amount
}

/// The sine of a phase in turns, without a branch so many go at once.
pub fn sine(turns: f32) -> f32 {
    let phase = turns + 0.25;
    let x = std::f32::consts::TAU * (0.25 - (phase - phase.floor() - 0.5).abs());
    let square = x * x;
    x * (1.0
        - square
            * (1.0 / 6.0 - square * (1.0 / 120.0 - square * (1.0 / 5040.0 - square / 362_880.0))))
}

/// White noise from -1 to 1, the same on every run.
pub struct Noise(u32);

impl Noise {
    pub fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9) | 1)
    }

    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as i32 as f32 / i32::MAX as f32
    }
}

/// A delay line, read between samples with a cubic so a moving time stays clean.
pub struct Delay {
    samples: Vec<f32>,
    at: usize,
}

impl Delay {
    pub fn new(seconds: f32, rate: f32) -> Self {
        let length = ((seconds * rate) as usize + 8).next_power_of_two();
        Self { samples: vec![0.0; length], at: 0 }
    }

    pub fn write(&mut self, x: f32) {
        self.at = (self.at + 1) & (self.samples.len() - 1);
        self.samples[self.at] = x;
    }

    /// What was written `samples` writes ago, 1 being the last. At least 1.
    pub fn read(&self, samples: f32) -> f32 {
        let samples = samples.clamp(1.0, (self.samples.len() - 4) as f32);
        // The curve goes through one sample after, so just after the last it is the same as before.
        let whole = (samples as usize).max(2);
        let t = samples - whole as f32;
        let mask = self.samples.len() - 1;
        let ago = |n: usize| self.samples[(self.at + 1 + self.samples.len() - n) & mask];
        let (a, b, c, d) = (ago(whole - 1), ago(whole), ago(whole + 1), ago(whole + 2));
        let (p, m, n) = (t + 1.0, t - 1.0, t - 2.0);
        a * (-t * m * n / 6.0)
            + b * (p * m * n / 2.0)
            + c * (-p * t * n / 2.0)
            + d * (p * t * m / 6.0)
    }
}

/// A filter that stays stable while its cutoff moves every sample.
#[derive(Clone, Copy, Default)]
pub struct Filter {
    a: f32,
    b: f32,
}

pub struct Filtered<T = f32> {
    pub low: T,
    pub band: T,
    pub high: T,
}

/// What a `Filter` or a `Ladder` needs of its cutoff and resonance. One serves several.
#[derive(Clone, Copy)]
pub struct Tuning {
    pub g: f32,
    k: f32,
    a: f32,
    pub resonance: f32,
}

impl Tuning {
    /// `resonance` is 0 for none to 1 for just before it rings by itself.
    pub fn new(hz: f32, resonance: f32, rate: f32) -> Self {
        let g = (PI * (hz / rate).clamp(1e-5, 0.49)).tan();
        let resonance = resonance.clamp(0.0, 0.985);
        let k = std::f32::consts::SQRT_2 * (1.0 - resonance);
        Self { g, k, a: 1.0 / (1.0 + g * (g + k)), resonance }
    }
}

impl Filter {
    pub fn next(&mut self, x: f32, tuning: &Tuning) -> Filtered {
        let Tuning { g, k, a, .. } = *tuning;
        let high = (x - (g + k) * self.a - self.b) * a;
        let band = g * high + self.a;
        let low = g * band + self.b;
        self.a = 2.0 * band - self.a;
        self.b = 2.0 * low - self.b;
        Filtered { low, band, high }
    }
}

/// The filter of the old synths, twice as steep as a `Filter`: four stages of transistors in a
/// row, and the last one back into the first. A sound over about 0.3 bends in each of them, which
/// is its warmth. From a resonance of 0.95 it sings by itself. Run it `Oversampled`.
#[derive(Clone, Copy, Default)]
pub struct Ladder(Ladders<1>);

impl Ladder {
    pub fn next(&mut self, x: f32, tuning: &Tuning) -> Filtered {
        let Filtered { low: [low], band: [band], high: [high] } =
            self.0.next([x], [tuning.g], [tuning.resonance]);
        Filtered { low, band, high }
    }
}

/// Ladders side by side, for the notes of an instrument: four cost little more than one, as
/// each waits for itself. `g` and `resonance` are those of a `Tuning`, and can glide.
#[derive(Clone, Copy)]
pub struct Ladders<const N: usize> {
    memory: [[f32; N]; 4],
    /// What went into the first stage, and what came out of each.
    now: [[f32; N]; 5],
}

impl<const N: usize> Default for Ladders<N> {
    fn default() -> Self {
        Self { memory: [[0.0; N]; 4], now: [[0.0; N]; 5] }
    }
}

impl<const N: usize> Ladders<N> {
    pub fn clear(&mut self, ladder: usize) {
        self.memory.iter_mut().chain(&mut self.now).for_each(|stage| stage[ladder] = 0.0);
    }

    pub fn next(&mut self, x: [f32; N], g: [f32; N], resonance: [f32; N]) -> Filtered<[f32; N]> {
        // No two transistors are the same, so it leans to one side: that gives the even overtones.
        const LEAN: f32 = 0.05;
        let each = |value: &dyn Fn(usize) -> f32| -> [f32; N] { std::array::from_fn(value) };
        let back = each(&|i| 4.3 * resonance[i]);
        // It loses its lows as it peaks. This gives half of that back.
        let x = each(&|i| x[i] * (1.0 + back[i]).sqrt() + LEAN);
        // What a stage passes depends on where it ends up, so this starts from the last sample.
        for _ in 0..2 {
            let passes = self.now.map(|now| now.map(passes));
            let stage: [[f32; N]; 4] =
                std::array::from_fn(|n| each(&|i| 1.0 / (1.0 + g[i] * passes[n + 1][i])));
            let (mut rest, mut through) = ([0.0; N], [1.0; N]);
            for n in 0..4 {
                for i in 0..N {
                    rest[i] = stage[n][i] * (self.memory[n][i] + g[i] * passes[n][i] * rest[i]);
                    through[i] *= stage[n][i] * g[i] * passes[n][i];
                }
            }
            self.now[0] = each(&|i| {
                x[i] - back[i] * (rest[i] + through[i] * x[i]) / (1.0 + back[i] * through[i])
            });
            for n in 0..4 {
                for i in 0..N {
                    self.now[n + 1][i] =
                        stage[n][i] * (self.memory[n][i] + g[i] * passes[n][i] * self.now[n][i]);
                }
            }
        }
        for n in 0..4 {
            for i in 0..N {
                self.memory[n][i] = 2.0 * self.now[n + 1][i] - self.memory[n][i];
            }
        }
        let [x, a, b, c, d] = self.now.map(|now| now.map(bend));
        Filtered {
            low: each(&|i| self.now[4][i] - LEAN / (1.0 + back[i])),
            band: each(&|i| 3.0 * (b[i] - 2.0 * c[i] + d[i])),
            high: each(&|i| x[i] - 4.0 * a[i] + 6.0 * b[i] - 4.0 * c[i] + d[i]),
        }
    }
}

/// How a circuit gives way as it is pushed: close to `tanh`.
pub fn bend(x: f32) -> f32 {
    x * passes(x)
}

/// `tanh(x) / x`: the share of a voltage that a pair of transistors passes.
fn passes(x: f32) -> f32 {
    let a = x * x;
    let near = ((a + 105.0) * a + 945.0) / ((15.0 * a + 420.0) * a + 945.0);
    // `min` is a call, which keeps the samples from going four at a time.
    let far = 1.0 / (x.abs() + 1e-9);
    if near < far { near } else { far }
}

/// Runs what bends a sound at four times the rate, so the overtones it adds do not fold back
/// into hearing as grit.
pub struct Oversampled {
    rise: [[f32; Self::LATE + 1]; Self::TIMES],
    fall: [f32; Self::TAPS],
    slow: [f32; 2 * (Self::LATE + 1)],
    slow_at: usize,
    fast: [f32; 2 * Self::TAPS],
    fast_at: usize,
}

impl Oversampled {
    /// How many samples later the sound comes out.
    pub const LATE: usize = 32;
    /// How many times `bend` runs for each sample, so the rate it works at.
    pub const TIMES: usize = 4;
    const TAPS: usize = Self::LATE * Self::TIMES + 1;

    pub fn next(&mut self, x: f32, mut bend: impl FnMut(f32) -> f32) -> f32 {
        const SLOW: usize = Oversampled::LATE + 1;
        self.slow_at = (self.slow_at + SLOW - 1) % SLOW;
        self.slow[self.slow_at] = x;
        self.slow[self.slow_at + SLOW] = x;
        let mut out = 0.0;
        for (part, rise) in self.rise.iter().enumerate() {
            let x = dot(rise, &self.slow[self.slow_at..]);
            self.fast_at = (self.fast_at + Self::TAPS - 1) % Self::TAPS;
            let bent = bend(x);
            self.fast[self.fast_at] = bent;
            self.fast[self.fast_at + Self::TAPS] = bent;
            if part == 0 {
                out = dot(&self.fall, &self.fast[self.fast_at..]);
            }
        }
        out
    }
}

impl Default for Oversampled {
    fn default() -> Self {
        // A lowpass just under hearing: a sinc in a Kaiser window.
        let bessel = |x: f32| {
            let mut term = 1.0;
            1.0 + (1..24)
                .map(|n| {
                    term *= (0.5 * x / n as f32).powi(2);
                    term
                })
                .sum::<f32>()
        };
        let middle = (Self::TAPS / 2) as f32;
        let mut fall: [f32; Self::TAPS] = std::array::from_fn(|i| {
            let x = (i as f32 - middle) * PI * 0.98 / Self::TIMES as f32;
            let sinc = if x == 0.0 { 1.0 } else { x.sin() / x };
            let along = (i as f32 - middle) / (middle + 1.0);
            sinc * bessel(7.5 * (1.0 - along * along).sqrt())
        });
        let sum: f32 = fall.iter().sum();
        fall.iter_mut().for_each(|tap| *tap /= sum);
        Self {
            rise: std::array::from_fn(|part| {
                std::array::from_fn(|i| {
                    Self::TIMES as f32 * fall.get(i * Self::TIMES + part).unwrap_or(&0.0)
                })
            }),
            fall,
            slow: [0.0; 2 * (Self::LATE + 1)],
            slow_at: 0,
            fast: [0.0; 2 * Self::TAPS],
            fast_at: 0,
        }
    }
}

/// The Fourier transform of a real sound. A spectrum is `size / 2 + 1` real parts, then as many
/// imaginary parts.
pub struct Fft {
    half: usize,
    /// The cosine and sine of each part of a turn.
    turns: [Vec<f32>; 2],
    now: [Vec<f32>; 2],
    next: [Vec<f32>; 2],
}

impl Fft {
    pub fn new(size: usize) -> Self {
        let turn = |i| std::f64::consts::TAU * i as f64 / size as f64;
        let half = size / 2;
        Self {
            half,
            turns: [f64::cos, f64::sin].map(|f| (0..size).map(|i| f(turn(i)) as f32).collect()),
            now: [vec![0.0; half], vec![0.0; half]],
            next: [vec![0.0; half], vec![0.0; half]],
        }
    }

    /// The spectrum of two halves of a sound, one after the other.
    pub fn forward(&mut self, sound: [&[f32]; 2], spectrum: &mut [f32]) {
        let half = self.half;
        let [re, im] = &mut self.now;
        let pairs = sound.iter().flat_map(|sound| sound.as_chunks::<2>().0);
        for ((re, im), pair) in re.iter_mut().zip(im).zip(pairs) {
            (*re, *im) = (pair[0], pair[1]);
        }
        self.run();
        let (out_re, out_im) = spectrum.split_at_mut(half + 1);
        let [re, im] = &self.now;
        (out_re[0], out_im[0]) = (re[0] + im[0], 0.0);
        (out_re[half], out_im[half]) = (re[0] - im[0], 0.0);
        let here = re[1..].iter().zip(&im[1..]);
        let there = re[1..].iter().rev().zip(im[1..].iter().rev());
        let turns = self.turns[0][1..].iter().zip(&self.turns[1][1..]);
        let out = out_re[1..half].iter_mut().zip(&mut out_im[1..half]);
        for ((((re, im), a), b), (cos, sin)) in out.zip(here).zip(there).zip(turns) {
            let (even, odd) = ([a.0 + b.0, a.1 - b.1], [a.1 + b.1, b.0 - a.0]);
            *re = 0.5 * (even[0] + cos * odd[0] + sin * odd[1]);
            *im = 0.5 * (even[1] + cos * odd[1] - sin * odd[0]);
        }
    }

    /// The sound of a spectrum, or as much of the end of it as fits in `sound`.
    pub fn inverse(&mut self, spectrum: &[f32], sound: &mut [f32]) {
        let half = self.half;
        let (re, im) = spectrum.split_at(half + 1);
        let scale = 0.5 / half as f32;
        let here = re.iter().zip(im);
        let there = re.iter().rev().zip(im.iter().rev());
        let turns = self.turns[0].iter().zip(&self.turns[1]);
        let [now_re, now_im] = &mut self.now;
        let now = now_re.iter_mut().zip(now_im);
        for ((((re, im), a), b), (cos, sin)) in now.zip(here).zip(there).zip(turns) {
            let (even, odd) = ([a.0 + b.0, a.1 - b.1], [a.0 - b.0, a.1 + b.1]);
            *re = (even[0] - cos * odd[1] - sin * odd[0]) * scale;
            // The other way around, so that the same transform goes back.
            *im = -(even[1] + cos * odd[0] - sin * odd[1]) * scale;
        }
        self.run();
        let start = half - sound.len() / 2;
        let now = self.now[0][start..].iter().zip(&self.now[1][start..]);
        for (pair, (re, im)) in sound.as_chunks_mut::<2>().0.iter_mut().zip(now) {
            *pair = [*re, -im];
        }
    }

    /// Transforms `now`, by Stockham: four parts into one at a time, and four numbers at once.
    fn run(&mut self) {
        let quarter = self.half / 4;
        let mut width = 1;
        while width <= quarter {
            let [now_re, now_im] = &self.now;
            let [next_re, next_im] = &mut self.next;
            // The numbers next to each other share a turn, but for the first time.
            let apart = usize::from(width == 1);
            for from in (0..quarter).step_by(width.max(4)) {
                let turns = [1, 2, 3].map(|by| {
                    let at = [0, 1, 2, 3].map(|lane| 2 * by * (from + apart * lane));
                    self.turns.each_ref().map(|turns| at.map(|at| turns[at]))
                });
                let turns = turns.map(|turn| turn.map(|[a, b, c, d]| f32x4(a, b, c, d)));
                for i in (from..from + width.max(4)).step_by(4) {
                    let part = |part: usize| {
                        let at = part * quarter + i;
                        (load(&now_re[at..]), load(&now_im[at..]))
                    };
                    let (a, b, c, d) = (part(0), part(1), part(2), part(3));
                    let (ac, across) = (add(a, c), sub(a, c));
                    let (bd, (re, im)) = (add(b, d), sub(b, d));
                    // A quarter of a turn back.
                    let down = (im, f32x4_neg(re));
                    let made = [
                        add(ac, bd),
                        turned(add(across, down), turns[0]),
                        turned(sub(ac, bd), turns[1]),
                        turned(sub(across, down), turns[2]),
                    ];
                    let (mut re, mut im) = (made.map(|part| part.0), made.map(|part| part.1));
                    let (to, step) = if width == 1 {
                        (re, im) = (across_lanes(re), across_lanes(im));
                        (4 * i, 4)
                    } else {
                        (3 * from + i, width)
                    };
                    for part in 0..4 {
                        store(&mut next_re[to + part * step..], re[part]);
                        store(&mut next_im[to + part * step..], im[part]);
                    }
                }
            }
            std::mem::swap(&mut self.now, &mut self.next);
            width *= 4;
        }
        if width < self.half {
            for now in &mut self.now {
                let (a, b) = now.split_at_mut(width);
                a.iter_mut().zip(b).for_each(|(a, b)| (*a, *b) = (*a + *b, *a - *b));
            }
        }
    }
}

/// Four numbers: their real and their imaginary parts.
type Four = (v128, v128);

#[inline(always)]
fn add(a: Four, b: Four) -> Four {
    (f32x4_add(a.0, b.0), f32x4_add(a.1, b.1))
}

#[inline(always)]
fn sub(a: Four, b: Four) -> Four {
    (f32x4_sub(a.0, b.0), f32x4_sub(a.1, b.1))
}

/// Back by a turn.
#[inline(always)]
fn turned((re, im): Four, [cos, sin]: [v128; 2]) -> Four {
    (
        f32x4_add(f32x4_mul(re, cos), f32x4_mul(im, sin)),
        f32x4_sub(f32x4_mul(im, cos), f32x4_mul(re, sin)),
    )
}

#[inline(always)]
fn load(from: &[f32]) -> v128 {
    let [a, b, c, d] = *from.first_chunk().unwrap();
    f32x4(a, b, c, d)
}

#[inline(always)]
fn store(to: &mut [f32], x: v128) {
    *to.first_chunk_mut().unwrap() = [
        f32x4_extract_lane::<0>(x),
        f32x4_extract_lane::<1>(x),
        f32x4_extract_lane::<2>(x),
        f32x4_extract_lane::<3>(x),
    ];
}

/// The first of each four, then the second of each, and so on.
#[inline(always)]
fn across_lanes([a, b, c, d]: [v128; 4]) -> [v128; 4] {
    let (ab, cd) = (i32x4_shuffle::<0, 4, 1, 5>(a, b), i32x4_shuffle::<0, 4, 1, 5>(c, d));
    let (ab2, cd2) = (i32x4_shuffle::<2, 6, 3, 7>(a, b), i32x4_shuffle::<2, 6, 3, 7>(c, d));
    [
        i64x2_shuffle::<0, 2>(ab, cd),
        i64x2_shuffle::<1, 3>(ab, cd),
        i64x2_shuffle::<0, 2>(ab2, cd2),
        i64x2_shuffle::<1, 3>(ab2, cd2),
    ]
}

/// Adds the product of two spectra, each the real parts and the imaginary parts.
pub fn multiply_add([re, im]: [&mut [f32]; 2], a: [&[f32]; 2], b: [&[f32]; 2], sign: f32) {
    let (a, b) = (a[0].iter().zip(a[1]), b[0].iter().zip(b[1]));
    for (((re, im), (a_re, a_im)), (b_re, b_im)) in re.iter_mut().zip(im).zip(a).zip(b) {
        *re += sign * (a_re * b_re - a_im * b_im);
        *im += sign * (a_re * b_im + a_im * b_re);
    }
}

/// The sum of the products, four at a time.
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let (fours, rest) = a.as_chunks::<4>();
    let mut sums = [0.0; 4];
    for (a, b) in fours.iter().zip(b.as_chunks::<4>().0) {
        for i in 0..4 {
            sums[i] += a[i] * b[i];
        }
    }
    let end = 4 * fours.len();
    sums.iter().sum::<f32>() + rest.iter().zip(&b[end..]).map(|(a, b)| a * b).sum::<f32>()
}
