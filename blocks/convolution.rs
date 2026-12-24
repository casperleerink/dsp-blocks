use block::*;

block! {
    Convolution,
    about: "Puts the first sound in a real place or inside an object, which the second sound is the impulse response of.",
    inputs: 2,
    params: {
        mix: 0.3 in 0.0..=1.0, ratio, "From only the dry sound to only the place";
        predelay: 0.0 in 0.0..=0.5, s, "Before the place answers, which keeps the dry sound clear";
        movement: 0.3 in 0.0..=1.0, ratio, "How much the air moves: 0 is exact but still, like a photograph, 1 is always changing";
    }
}

/// The start of the response is convolved per `FRAMES`, so that nothing is late, and the rest per
/// `STEP`, which costs far less.
const STEP: usize = 2048;
const EARLY: usize = 2 * STEP;
const PHASES: usize = STEP / FRAMES;
/// The most seconds of a response that are heard.
const LONGEST: f32 = 20.0;
/// Below this a part of a sound is nothing.
const SILENT: f32 = 1e-9;

/// Which of the signals goes through which of the filters into which of the outputs.
type Route = (usize, usize, usize, f32);

/// The middle and the difference of the sound, each through a response for both ears.
const EARS: [Route; 4] = [(0, 0, 0, 1.0), (1, 1, 0, 1.0), (0, 2, 1, 1.0), (1, 3, 1, 1.0)];

/// The late response comes in four parts: left still, left moving, right still, right moving. The
/// difference hears it with the ears swapped, so a sound from one side fills the whole place.
const PARTS: [Route; 8] = [
    (0, 0, 0, 1.0),
    (1, 2, 0, 1.0),
    (0, 1, 1, 1.0),
    (1, 3, 1, 1.0),
    (0, 2, 2, 1.0),
    (1, 0, 2, -1.0),
    (0, 3, 3, 1.0),
    (1, 1, 3, -1.0),
];

struct Convolution {
    rate: f32,
    /// How many samples of the response have come in.
    heard: usize,
    before: [Delay; 2],
    early: Short<2, 4, 2>,
    /// The start of the sound with the late response, both of which are still coming in then.
    meanwhile: Short<4, 2, 4>,
    late: Long,
    share: Share,
    moving: [Delay; 2],
    drift: [f32; 2],
    time: f32,
}

impl Convolution {
    fn new(rate: f32) -> Self {
        Self {
            rate,
            heard: 0,
            before: [Delay::new(0.5, rate), Delay::new(0.5, rate)],
            early: Short::new(),
            meanwhile: Short::new(),
            late: Long::new((LONGEST * rate) as usize / STEP),
            share: Share::new(rate),
            moving: [Delay::new(0.01, rate), Delay::new(0.01, rate)],
            drift: [0.0; 2],
            time: 0.0,
        }
    }

    fn process(&mut self, inputs: &[Stereo; INPUTS], output: &mut Stereo, params: &Params) {
        let [dry, response] = inputs;
        let mut sound = [[0.0; FRAMES]; 2];
        for i in 0..FRAMES {
            let predelay = params.predelay[i] * self.rate + 1.0;
            self.before[0].write((dry[0][i] + dry[1][i]) * 0.5);
            self.before[1].write((dry[0][i] - dry[1][i]) * 0.5);
            sound[0][i] = self.before[0].read(predelay);
            sound[1][i] = self.before[1].read(predelay);
        }

        let mut parts = [[0.0; FRAMES]; 4];
        if self.heard < EARLY {
            self.early.filter(&self.ears(response));
            self.meanwhile.filter(&sound);
        } else if self.heard < (LONGEST * self.rate) as usize {
            for i in 0..FRAMES {
                let share = self.share.next();
                for side in 0..2 {
                    parts[side * 2][i] = response[side][i] * (1.0 - share);
                    parts[side * 2 + 1][i] = response[side][i] * share;
                }
            }
        }
        let mut wet = [[0.0; FRAMES]; 2];
        let mut tail = [[0.0; FRAMES]; 4];
        self.early.process(&sound, &EARS, &mut wet);
        // Here the response is the signal and the sound the filter.
        let swapped = PARTS.map(|(sound, part, out, sign)| (part, sound, out, sign));
        self.meanwhile.process(&parts, &swapped, &mut tail);
        let late = if self.heard < EARLY { [[0.0; FRAMES]; 2] } else { sound };
        self.late.process(&late, &parts, &mut tail);
        self.heard = self.heard.saturating_add(FRAMES);

        self.time += FRAMES as f32 / self.rate;
        for side in 0..2 {
            // At most two cents out of tune, and only in the parts that move.
            let slow = [[0.11, 0.37], [0.13, 0.29]][side]
                .map(|hz| (std::f32::consts::TAU * (hz * self.time + 0.3 * side as f32)).sin());
            let target =
                params.movement[0] * 0.0006 * self.rate * (1.0 + 0.5 * (slow[0] + slow[1]));
            let (from, step) = (self.drift[side], (target - self.drift[side]) / FRAMES as f32);
            for i in 0..FRAMES {
                self.moving[side].write(tail[side * 2 + 1][i]);
                let moving = self.moving[side].read(1.0 + from + step * (i + 1) as f32);
                let wet = wet[side][i] + tail[side * 2][i] + moving;
                output[side][i] = mix(dry[side][i], wet, params.mix[i]);
            }
            self.drift[side] = target;
        }
    }

    /// The start of the response for the middle and the difference of the sound, for both ears.
    /// There a sound from one side stays on that side, as its first echoes do.
    fn ears(&self, response: &Stereo) -> [Frames; 4] {
        let mut ears = [[0.0; FRAMES]; 4];
        for i in 0..FRAMES {
            let seconds = (self.heard + i) as f32 / self.rate;
            let turn = ((seconds - 0.02) / 0.06).clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
            let (left, right) = (response[0][i], response[1][i]);
            ears[0][i] = left;
            ears[1][i] = left * turn.cos() + right * turn.sin();
            ears[2][i] = right;
            ears[3][i] = -right * turn.cos() - left * turn.sin();
        }
        ears
    }
}

/// How much of the late response moves. It goes up and down at uneven times, so that two parts of
/// the same echo drift apart and no rhythm is heard.
struct Share {
    noise: Noise,
    rate: f32,
    phase: f32,
    step: f32,
}

impl Share {
    fn new(rate: f32) -> Self {
        Self { noise: Noise::new(7), rate, phase: 0.0, step: 0.0 }
    }

    fn next(&mut self) -> f32 {
        if self.step == 0.0 || self.phase >= 1.0 {
            self.phase = self.phase.fract();
            let half = 0.1 + 0.05 * self.noise.next();
            self.step = 0.5 / (half * self.rate);
        }
        let share = 0.5 - 0.5 * (std::f32::consts::TAU * self.phase).cos();
        self.phase += self.step;
        share
    }
}

fn silent(samples: &[f32]) -> bool {
    samples.iter().all(|x| x.abs() < SILENT)
}

/// Adds the product of two spectra, each the real parts and the imaginary parts.
fn multiply_add([re, im]: [&mut [f32]; 2], a: [&[f32]; 2], b: [&[f32]; 2], sign: f32) {
    let (a, b) = (a[0].iter().zip(a[1]), b[0].iter().zip(b[1]));
    for (((re, im), (a_re, a_im)), (b_re, b_im)) in re.iter_mut().zip(im).zip(a).zip(b) {
        *re += sign * (a_re * b_re - a_im * b_im);
        *im += sign * (a_re * b_im + a_im * b_re);
    }
}

/// Filters of up to `EARLY` samples that come in `FRAMES` at a time, with no delay.
struct Short<const SIGNALS: usize, const FILTERS: usize, const OUTS: usize> {
    fft: Fft,
    filters: [Vec<Vec<f32>>; FILTERS],
    signals: [Vec<Vec<f32>>; SIGNALS],
    last: [Frames; SIGNALS],
    at: usize,
    /// How long all signals have been silent, after which there is nothing to do.
    rest: usize,
}

const SHORTS: usize = EARLY / FRAMES;

impl<const SIGNALS: usize, const FILTERS: usize, const OUTS: usize> Short<SIGNALS, FILTERS, OUTS> {
    fn new() -> Self {
        let empty = || vec![vec![0.0; FRAMES * 2 + 2]; SHORTS];
        Self {
            fft: Fft::new(FRAMES * 2),
            filters: std::array::from_fn(|_| Vec::with_capacity(SHORTS)),
            signals: std::array::from_fn(|_| empty()),
            last: [[0.0; FRAMES]; SIGNALS],
            at: 0,
            rest: SHORTS + 2,
        }
    }

    fn filter(&mut self, next: &[Frames; FILTERS]) {
        for (filter, next) in self.filters.iter_mut().zip(next) {
            let mut spectrum = vec![0.0; FRAMES * 2 + 2];
            self.fft.forward([next, &[0.0; FRAMES]], &mut spectrum);
            filter.push(spectrum);
        }
    }

    fn process(
        &mut self,
        signals: &[Frames; SIGNALS],
        routes: &[Route],
        outs: &mut [Frames; OUTS],
    ) {
        self.at = (self.at + 1) % SHORTS;
        self.rest = if signals.iter().all(|signal| silent(signal)) { self.rest + 1 } else { 0 };
        if self.rest > SHORTS + 1 {
            return;
        }
        for (index, signal) in signals.iter().enumerate() {
            let spectrum = &mut self.signals[index][self.at];
            self.fft.forward([&self.last[index], signal], spectrum);
            self.last[index] = *signal;
        }
        for (index, out) in outs.iter_mut().enumerate() {
            let mut sum = [0.0; FRAMES * 2 + 2];
            let (re, im) = sum.split_at_mut(FRAMES + 1);
            for &(signal, filter, _, sign) in routes.iter().filter(|route| route.2 == index) {
                for (ago, filter) in self.filters[filter].iter().enumerate() {
                    let at = (self.at + SHORTS - ago) % SHORTS;
                    let signal = self.signals[signal][at].split_at(FRAMES + 1);
                    let filter = filter.split_at(FRAMES + 1);
                    multiply_add([re, im], signal.into(), filter.into(), sign);
                }
            }
            self.fft.inverse(&sum, out);
        }
    }
}

const BINS: usize = STEP * 2 + 2;
/// A response that is as loud as the sound itself has bins of around 1.
const INAUDIBLE: f32 = 1e-6;

/// The response after `EARLY`. What it makes in one step is heard in the next, so the work is
/// spread over the whole step.
struct Long {
    fft: Fft,
    phase: usize,
    /// Two steps of each signal, of which the second is coming in.
    signals: [Vec<f32>; 2],
    parts: [Vec<f32>; 4],
    /// The spectra of the past steps of the signals, `None` when silent, of which `now` is the last.
    past: Vec<[Option<Vec<f32>>; 2]>,
    now: usize,
    /// The spectra of the response, from `EARLY` on.
    response: Vec<Option<Step>>,
    longest: usize,
    sums: [Vec<f32>; 4],
    made: [Vec<f32>; 4],
    heard: [Vec<f32>; 4],
}

/// One step of the late response: its spectra up to the highest that can be heard. The highs of
/// most places die long before the lows.
struct Step {
    bins: usize,
    parts: [Vec<f32>; 4],
}

impl Step {
    /// Adds this part of the response to the past sound, for all four outputs at once.
    fn add(&self, past: &[Option<Vec<f32>>; 2], sums: &mut [Vec<f32>; 4]) {
        for &(signal, filter, out, sign) in &PARTS {
            if let Some(signal) = &past[signal] {
                let (sum_re, sum_im) = sums[out].split_at_mut(BINS / 2);
                let (re, im) = signal.split_at(BINS / 2);
                let (part_re, part_im) = self.parts[filter].split_at(self.bins);
                multiply_add(
                    [&mut sum_re[..self.bins], &mut sum_im[..self.bins]],
                    [&re[..self.bins], &im[..self.bins]],
                    [part_re, part_im],
                    sign,
                );
            }
        }
    }
}

/// In which of the phases of a step the spectra are multiplied.
const MULTIPLY: std::ops::Range<usize> = 1..12;

impl Long {
    fn new(longest: usize) -> Self {
        let step = || std::array::from_fn(|_| vec![0.0; STEP]);
        Self {
            fft: Fft::new(STEP * 2),
            phase: 0,
            signals: std::array::from_fn(|_| vec![0.0; STEP * 2]),
            parts: step(),
            past: (0..longest).map(|_| [None, None]).collect(),
            now: 0,
            response: Vec::with_capacity(longest),
            longest,
            sums: std::array::from_fn(|_| vec![0.0; BINS]),
            made: step(),
            heard: step(),
        }
    }

    fn process(&mut self, signals: &Stereo, parts: &[Frames; 4], outs: &mut [Frames; 4]) {
        self.work();
        let from = self.phase * FRAMES;
        for (own, signal) in self.signals.iter_mut().zip(signals) {
            own[STEP + from..][..FRAMES].copy_from_slice(signal);
        }
        for (own, part) in self.parts.iter_mut().zip(parts) {
            own[from..][..FRAMES].copy_from_slice(part);
        }
        for (out, heard) in outs.iter_mut().zip(&self.heard) {
            out.iter_mut().zip(&heard[from..]).for_each(|(out, x)| *out += x);
        }
        self.phase += 1;
        if self.phase == PHASES {
            self.phase = 0;
            std::mem::swap(&mut self.made, &mut self.heard);
        }
    }

    /// The part of the response that just came in, if it can be heard.
    fn step(&mut self) -> Option<Step> {
        let mut parts: [Vec<f32>; 4] = std::array::from_fn(|_| vec![0.0; BINS]);
        for (spectrum, part) in parts.iter_mut().zip(&self.parts) {
            self.fft.forward([part, &[0.0; STEP]], spectrum);
        }
        let loud = |bin: usize| {
            parts.iter().any(|x| x[bin].abs().max(x[bin + BINS / 2].abs()) > INAUDIBLE)
        };
        let bins = (0..BINS / 2).rev().find(|&bin| loud(bin))? + 1;
        let parts = parts.map(|x| [&x[..bins], &x[BINS / 2..][..bins]].concat());
        Some(Step { bins, parts })
    }

    /// One phase of the work on the step that came in before this one.
    fn work(&mut self) {
        match self.phase {
            0 => {
                self.now = (self.now + 1) % self.longest;
                for (signal, past) in self.signals.iter_mut().zip(&mut self.past[self.now]) {
                    if silent(signal) {
                        *past = None;
                    } else {
                        let spectrum = past.get_or_insert_with(|| vec![0.0; BINS]);
                        self.fft.forward([&signal[..STEP], &signal[STEP..]], spectrum);
                    }
                    signal.copy_within(STEP.., 0);
                }
                if self.response.len() < self.longest {
                    let step = self.step();
                    self.response.push(step);
                }
                self.sums.iter_mut().for_each(|sum| sum.fill(0.0));
            }
            phase if MULTIPLY.contains(&phase) => {
                // Before that is what came in up to `EARLY`, and the nothing before the first step.
                let all = self.response.get(EARLY / STEP + 1..).unwrap_or_default();
                for (ago, part) in all.iter().enumerate() {
                    if ago % MULTIPLY.len() != phase - MULTIPLY.start {
                        continue;
                    }
                    let past = &self.past[(self.now + self.longest - ago) % self.longest];
                    if let Some(part) = part {
                        part.add(past, &mut self.sums);
                    }
                }
            }
            12..16 => {
                let out = self.phase - 12;
                self.fft.inverse(&self.sums[out], &mut self.made[out]);
            }
            _ => {}
        }
    }
}

/// The transform of real sounds of `size` samples.
struct Fft {
    half: usize,
    /// The cosine and sine of each part of a turn.
    turns: Vec<(f32, f32)>,
    now: [Vec<f32>; 2],
    next: [Vec<f32>; 2],
}

impl Fft {
    fn new(size: usize) -> Self {
        let turn = |i| std::f64::consts::TAU * i as f64 / size as f64;
        let half = size / 2;
        Self {
            half,
            turns: (0..=half).map(|i| (turn(i).cos() as f32, turn(i).sin() as f32)).collect(),
            now: [vec![0.0; half], vec![0.0; half]],
            next: [vec![0.0; half], vec![0.0; half]],
        }
    }

    /// The spectrum of two halves of a sound, one after the other.
    fn forward(&mut self, sound: [&[f32]; 2], spectrum: &mut [f32]) {
        let half = self.half;
        for (part, sound) in sound.iter().enumerate() {
            for (i, pair) in sound.as_chunks::<2>().0.iter().enumerate() {
                self.now[0][part * half / 2 + i] = pair[0];
                self.now[1][part * half / 2 + i] = pair[1];
            }
        }
        self.run();
        let (re, im) = spectrum.split_at_mut(half + 1);
        for k in 0..=half {
            let (a, b) = (k % half, (half - k) % half);
            let even = [self.now[0][a] + self.now[0][b], self.now[1][a] - self.now[1][b]];
            let odd = [self.now[1][a] + self.now[1][b], self.now[0][b] - self.now[0][a]];
            let (cos, sin) = self.turns[k];
            re[k] = 0.5 * (even[0] + cos * odd[0] + sin * odd[1]);
            im[k] = 0.5 * (even[1] + cos * odd[1] - sin * odd[0]);
        }
    }

    /// The second half of the sound of a spectrum.
    fn inverse(&mut self, spectrum: &[f32], sound: &mut [f32]) {
        let half = self.half;
        let (re, im) = spectrum.split_at(half + 1);
        let scale = 0.5 / half as f32;
        for k in 0..half {
            let other = half - k;
            let even = [re[k] + re[other], im[k] - im[other]];
            let odd = [re[k] - re[other], im[k] + im[other]];
            let (cos, sin) = self.turns[k];
            let turned = [cos * odd[0] - sin * odd[1], cos * odd[1] + sin * odd[0]];
            self.now[0][k] = (even[0] - turned[1]) * scale;
            // The other way around, so that the same transform goes back.
            self.now[1][k] = -(even[1] + turned[0]) * scale;
        }
        self.run();
        for (i, pair) in sound.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            *pair = [self.now[0][half / 2 + i], -self.now[1][half / 2 + i]];
        }
    }

    /// Transforms `now`, by Stockham.
    fn run(&mut self) {
        let (mut groups, mut width) = (self.half / 2, 1);
        while groups > 0 {
            let [re, im] = &self.now;
            let [next_re, next_im] = &mut self.next;
            let (re, im) = (re.split_at(self.half / 2), im.split_at(self.half / 2));
            for group in 0..groups {
                let (cos, sin) = self.turns[group * width * 2];
                let from = group * width..(group + 1) * width;
                let to = group * width * 2..(group + 1) * width * 2;
                let (sum_re, turn_re) = next_re[to.clone()].split_at_mut(width);
                let (sum_im, turn_im) = next_im[to].split_at_mut(width);
                let (a_re, b_re) = (&re.0[from.clone()], &re.1[from.clone()]);
                let (a_im, b_im) = (&im.0[from.clone()], &im.1[from]);
                for i in 0..width {
                    let (apart_re, apart_im) = (a_re[i] - b_re[i], a_im[i] - b_im[i]);
                    sum_re[i] = a_re[i] + b_re[i];
                    sum_im[i] = a_im[i] + b_im[i];
                    turn_re[i] = apart_re * cos + apart_im * sin;
                    turn_im[i] = apart_im * cos - apart_re * sin;
                }
            }
            std::mem::swap(&mut self.now, &mut self.next);
            groups /= 2;
            width *= 2;
        }
    }
}
