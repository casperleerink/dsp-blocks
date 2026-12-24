//! What a block written in Rust is made with. `block!` declares it, and gives `Params`, with one
//! row of values per setting, and `INPUTS`.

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

pub struct Filtered {
    pub low: f32,
    pub band: f32,
    pub high: f32,
}

/// What a `Filter` or a `Ladder` needs of its cutoff and resonance. One serves several.
#[derive(Clone, Copy)]
pub struct Tuning {
    g: f32,
    k: f32,
    a: f32,
    resonance: f32,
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
pub struct Ladder {
    memory: [f32; 4],
    /// What went into the first stage, and what came out of each.
    now: [f32; 5],
}

impl Ladder {
    pub fn next(&mut self, x: f32, tuning: &Tuning) -> Filtered {
        // No two transistors are the same, so it leans to one side: that gives the even overtones.
        const LEAN: f32 = 0.05;
        let g = tuning.g;
        let back = 4.3 * tuning.resonance;
        // It loses its lows as it peaks. This gives half of that back.
        let x = x * (1.0 + back).sqrt() + LEAN;
        // What a stage passes depends on where it ends up, so this starts from the last sample.
        for _ in 0..2 {
            let passes = self.now.map(passes);
            let stage: [f32; 4] = std::array::from_fn(|n| 1.0 / (1.0 + g * passes[n + 1]));
            let (mut rest, mut through) = (0.0, 1.0);
            for n in 0..4 {
                rest = stage[n] * (self.memory[n] + g * passes[n] * rest);
                through *= stage[n] * g * passes[n];
            }
            self.now[0] = x - back * (rest + through * x) / (1.0 + back * through);
            for n in 0..4 {
                self.now[n + 1] = stage[n] * (self.memory[n] + g * passes[n] * self.now[n]);
            }
        }
        for (memory, out) in self.memory.iter_mut().zip(&self.now[1..]) {
            *memory = 2.0 * out - *memory;
        }
        let [x, a, b, c, d] = self.now.map(|x| x * passes(x));
        Filtered {
            low: self.now[4] - LEAN / (1.0 + back),
            band: 3.0 * (b - 2.0 * c + d),
            high: x - 4.0 * a + 6.0 * b - 4.0 * c + d,
        }
    }
}

/// `tanh(x) / x`: the share of a voltage that a pair of transistors passes.
fn passes(x: f32) -> f32 {
    let a = x * x;
    let near = ((a + 105.0) * a + 945.0) / ((15.0 * a + 420.0) * a + 945.0);
    near.min(1.0 / (x.abs() + 1e-9))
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
