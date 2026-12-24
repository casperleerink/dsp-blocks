use block::*;

block! {
    Reverb,
    about: "A real space around a sound, from a small room to an endless hall. Give all parts of a piece the same one, and the far ones more mix.",
    inputs: 1,
    params: {
        size: 35.0 in 2.0..=200.0, m, "How long the space is: 3 a bathroom, 6 a living room, 15 a studio, 35 a concert hall, 100 a cathedral";
        decay: 2.0 in 0.1..=60.0, s, "How long it rings: 0.4 in a living room, 1 in a studio, 2 in a concert hall, 7 in a cathedral";
        bass: 1.25 in 0.3..=3.0, ratio, "How much longer the lows ring: 1.25 in a warm hall, 0.8 in a tight room";
        damp: 5000.0 in 200.0..=20000.0, Hz, "The highs here ring half as long: 2500 between curtains, 5000 between wood, 9000 between stone";
        predelay: 0.0 in 0.0..=0.5, s, "Before it starts, on top of the distance to its walls, which keeps the dry sound clear";
        mix: 0.25 in 0.0..=1.0, ratio, "From only the dry sound to only the space";
    }
}

/// The paths sound takes at the same time. The first half starts from the left, the other from
/// the right.
const PATHS: usize = 16;
/// How far each sample is into its block, for what glides.
const PART: Frames = {
    let mut part = [0.0; FRAMES];
    let mut i = 0;
    while i < FRAMES {
        part[i] = (i + 1) as f32 / FRAMES as f32;
        i += 1;
    }
    part
};
/// One value per path.
type Each = [f32; PATHS];
/// What all paths carry.
type Paths = [Frames; PATHS];

/// Seconds in the smallest unit of time of a space, for its `size`: sound in a larger space takes
/// longer to meet a wall.
fn unit(size: f32) -> f32 {
    0.005 * size.powf(0.75)
}
const LONGEST_UNIT: f32 = 0.27;

/// One delay per path.
struct Delays {
    lines: [Vec<f32>; PATHS],
    at: usize,
    /// In units.
    times: Each,
    now: Option<[usize; PATHS]>,
}

impl Delays {
    /// `times` is a range in units, which the paths fill without a pattern.
    fn new(seed: u32, times: std::ops::Range<f32>, rate: f32) -> Self {
        let mut noise = Noise::new(seed);
        let room = (times.end * 1.01 * LONGEST_UNIT * rate) as usize + 2 * FRAMES;
        Self {
            lines: std::array::from_fn(|_| vec![0.0; room.next_power_of_two()]),
            at: 0,
            times: std::array::from_fn(|path| {
                let place = (path * 7 + seed as usize) % PATHS;
                let place = (place as f32 + 0.5 + 0.45 * noise.next()) / PATHS as f32;
                mix(times.start, times.end, place)
            }),
            now: None,
        }
    }

    fn write(&mut self, x: &Paths) {
        for (line, x) in self.lines.iter_mut().zip(x) {
            line[self.at..self.at + FRAMES].copy_from_slice(x);
        }
        self.at = (self.at + FRAMES) & (self.lines[0].len() - 1);
    }

    /// What was written last, each path by its own time later. A time that changes fades over.
    fn read(&mut self, unit: f32) -> Paths {
        let copy = |line: &[f32], samples: usize| {
            let start = (self.at + line.len() - FRAMES - samples) & (line.len() - 1);
            let first = FRAMES.min(line.len() - start);
            let mut out = [0.0; FRAMES];
            out[..first].copy_from_slice(&line[start..start + first]);
            out[first..].copy_from_slice(&line[..FRAMES - first]);
            out
        };
        let next = self.times.map(|time| (time * unit) as usize);
        let now = self.now.replace(next).unwrap_or(next);
        std::array::from_fn(|path| {
            let mut out = copy(&self.lines[path], next[path]);
            if next[path] != now[path] {
                let old = copy(&self.lines[path], now[path]);
                for i in 0..FRAMES {
                    out[i] = mix(old[i], out[i], PART[i]);
                }
            }
            out
        })
    }

    /// What comes out before this moment is written, at times that glide. A cubic between samples
    /// keeps that clean.
    fn read_moving(&self, from: &Each, to: &Each) -> Paths {
        let mut out = [[0.0; FRAMES]; PATHS];
        for path in 0..PATHS {
            let line = &self.lines[path];
            let mask = line.len() - 1;
            let [from, to] = [from[path], to[path]].map(|t| t.max(FRAMES as f32 + 2.0));
            let step = (to - from) / FRAMES as f32;
            for i in 0..FRAMES {
                let samples = from + step * i as f32;
                let whole = samples as usize;
                let t = samples - whole as f32;
                let start = self.at + i + line.len() - whole;
                let [a, b, c, d] =
                    [start + 1, start, start - 1, start - 2].map(|at| line[at & mask]);
                let slope = (c - a) * 0.5;
                let bend = a - 2.5 * b + 2.0 * c - 0.5 * d;
                let twist = 1.5 * (b - c) + 0.5 * (d - a);
                out[path][i] = ((twist * t + bend) * t + slope) * t + b;
            }
        }
        out
    }
}

/// Sends every path into every other of its `group`, and keeps the energy: a Hadamard matrix.
fn cross(x: &mut Paths, group: usize) {
    let mut half = group / 2;
    while half > 0 {
        for start in (0..PATHS).step_by(half * 2) {
            let (a, b) = x[start..start + half * 2].split_at_mut(half);
            for (a, b) in a.as_flattened_mut().iter_mut().zip(b.as_flattened_mut()) {
                (*a, *b) = (*a + *b, *a - *b);
            }
        }
        half /= 2;
    }
    let keep = 1.0 / (group as f32).sqrt();
    x.as_flattened_mut().iter_mut().for_each(|x| *x *= keep);
}

/// Turns some paths upside down, so that crossing twice is not the same as not crossing.
fn flip(x: &mut Paths, signs: &Each) {
    for (x, sign) in x.iter_mut().zip(signs) {
        x.iter_mut().for_each(|x| *x *= sign);
    }
}

fn signs(seed: u32) -> Each {
    let mut noise = Noise::new(seed);
    std::array::from_fn(|_| noise.next().signum())
}

/// The settings that say what space it is.
#[derive(Clone, Copy)]
struct Space {
    unit: f32,
    /// The dB that the lows and the middle lose in a second.
    low: f32,
    mid: f32,
    damp: f32,
}

impl Space {
    fn new(params: &Params) -> Self {
        let &Params { size, decay, bass, damp, .. } = params;
        let mid = 60.0 / decay[0];
        Self { unit: unit(size[0]), low: mid / bass[0], mid, damp: damp[0] }
    }

    fn toward(self, to: Self, amount: f32) -> Self {
        Self {
            unit: mix(self.unit, to.unit, amount),
            low: mix(self.low, to.low, amount),
            mid: mix(self.mid, to.mid, amount),
            damp: mix(self.damp, to.damp, amount),
        }
    }
}

/// What the walls and the air take from each path on its way.
#[derive(Default)]
struct Walls {
    low: Each,
    dull: Each,
    gains: Option<[Gains; PATHS]>,
}

#[derive(Clone, Copy)]
struct Gains {
    mid: f32,
    /// What the lows have more than the middle.
    low: f32,
    /// How far a one-pole goes, which takes the highs.
    open: f32,
}

impl Gains {
    /// What is left after some `seconds`.
    fn new(seconds: f32, space: &Space, rate: f32) -> Self {
        let damp = space.damp.min(rate * 0.4);
        // The air alone takes 10 dB per second at 4 kHz, and more with the square of the frequency.
        let highs = space.mid + 10.0 * (damp / 4000.0).powi(2);
        let turn = 2.0 - 2.0 * (std::f32::consts::TAU * damp / rate).cos();
        let k = (gain(2.0 * highs * seconds) - 1.0) / turn;
        let mid = gain(-space.mid * seconds);
        Self {
            mid,
            low: gain(-space.low * seconds) - mid,
            open: 2.0 / (1.0 + (1.0 + 4.0 * k).sqrt()),
        }
    }
}

impl Walls {
    /// `seconds` is how long each path has travelled. Gives the energy of the middle that is left.
    fn next(&mut self, x: &mut Paths, seconds: Each, space: &Space, rate: f32) -> f32 {
        let bass = glide_hz(400.0, rate);
        let next = seconds.map(|seconds| Gains::new(seconds, space, rate));
        let now = self.gains.replace(next).unwrap_or(next);
        for (path, x) in x.iter_mut().enumerate() {
            let (from, to) = (now[path], next[path]);
            let (mut low, mut dull) = (self.low[path], self.dull[path]);
            for (x, part) in x.iter_mut().zip(PART) {
                low += (*x - low) * bass;
                let left = *x * mix(from.mid, to.mid, part) + low * mix(from.low, to.low, part);
                dull += (left - dull) * mix(from.open, to.open, part);
                *x = dull;
            }
            (self.low[path], self.dull[path]) = (low, dull);
        }
        next.iter().map(|gains| gains.mid * gains.mid).sum::<f32>() / PATHS as f32
    }
}

/// A slow drift per path from one random place to the next, as air is never still.
struct Drift {
    noise: Noise,
    from: Each,
    to: Each,
    part: Each,
}

impl Drift {
    fn next(&mut self, seconds: f32) -> Each {
        std::array::from_fn(|path| {
            self.part[path] += seconds / mix(0.6, 1.6, path as f32 / PATHS as f32);
            if self.part[path] >= 1.0 {
                self.part[path] -= 1.0;
                self.from[path] = self.to[path];
                self.to[path] = self.noise.next();
            }
            let part = self.part[path];
            mix(self.from[path], self.to[path], part * part * (3.0 - 2.0 * part))
        })
    }
}

struct Reverb {
    rate: f32,
    before: [Delay; 2],
    rumble: [Filter; 2],
    /// Walls are not flat: each reflection is many close together.
    rough: [Delays; 3],
    /// The first walls.
    first: Delays,
    first_loss: Walls,
    /// The space itself, where sound goes round.
    round: Delays,
    round_loss: Walls,
    round_rough: Delays,
    drift: Drift,
    times: Option<Each>,
    space: Option<Space>,
    level: Option<f32>,
    signs: Each,
    ears: [Each; 2],
}

impl Reverb {
    fn new(rate: f32) -> Self {
        let ear = signs(11);
        Self {
            rate,
            before: [Delay::new(0.5, rate), Delay::new(0.5, rate)],
            rumble: Default::default(),
            rough: [
                Delays::new(1, 0.0..0.03, rate),
                Delays::new(2, 0.0..0.08, rate),
                Delays::new(3, 0.0..0.2, rate),
            ],
            first: Delays::new(4, 0.12..0.85, rate),
            first_loss: Walls::default(),
            round: Delays::new(5, 0.6..1.6, rate),
            round_loss: Walls::default(),
            round_rough: Delays::new(6, 0.0..0.3, rate),
            drift: Drift {
                noise: Noise::new(7),
                from: [0.0; PATHS],
                to: [0.0; PATHS],
                part: [0.0; PATHS],
            },
            times: None,
            space: None,
            level: None,
            signs: signs(8),
            // Half of the paths differ, so the two ears have nothing in common.
            ears: [ear, std::array::from_fn(|i| if i % 2 == 0 { ear[i] } else { -ear[i] })],
        }
    }

    fn process(&mut self, inputs: &[Stereo; INPUTS], output: &mut Stereo, params: &Params) {
        let rate = self.rate;
        let target = Space::new(params);
        let space = self.space.unwrap_or(target);
        let space = space.toward(target, glide(0.2, rate / FRAMES as f32));
        self.space = Some(space);
        let unit = space.unit;
        let samples = unit * rate;

        let rumble = Tuning::new(20.0, 0.0, rate);
        let mut x = [[0.0; FRAMES]; PATHS];
        for side in 0..2 {
            for i in 0..FRAMES {
                self.before[side].write(inputs[0][side][i]);
                let into = self.before[side].read(params.predelay[i] * rate + 2.0);
                let into = self.rumble[side].next(into, &rumble).high + 1e-20;
                for path in 0..PATHS / 2 {
                    x[side * PATHS / 2 + path][i] = into * (2.0 / PATHS as f32).sqrt();
                }
            }
        }
        for rough in &mut self.rough {
            rough.write(&x);
            x = rough.read(samples);
            flip(&mut x, &self.signs);
            cross(&mut x, PATHS / 2);
        }
        self.first.write(&x);
        let mut first = self.first.read(samples);
        self.first_loss.next(&mut first, self.first.times.map(|time| time * unit), &space, rate);

        let drift = self.drift.next(FRAMES as f32 / rate);
        let times = std::array::from_fn(|path| {
            self.round.times[path] * samples * (1.0 + 0.004 * drift[path])
        });
        let mut round = self.round.read_moving(&self.times.unwrap_or(times), &times);
        self.times = Some(times);
        let rough = self.round_rough.times.iter().sum::<f32>() / PATHS as f32;
        let seconds = self.round.times.map(|time| (time + rough) * unit);
        let left = self.round_loss.next(&mut round, seconds, &space, rate);

        let mut back = round;
        cross(&mut back, PATHS);
        self.round_rough.write(&back);
        back = self.round_rough.read(samples);
        flip(&mut back, &self.signs);
        for (x, first) in back.as_flattened_mut().iter_mut().zip(first.as_flattened()) {
            *x += first;
        }
        cross(&mut back, PATHS);
        self.round.write(&back);

        // As much energy as came in, however long it rings.
        let level = 1.0 / (0.5 + left / (1.0 - left)).sqrt();
        let was = self.level.replace(level).unwrap_or(level);
        for side in 0..2 {
            let mut wet = [0.0; FRAMES];
            for path in 0..PATHS {
                let near = if path * 2 / PATHS == side { 0.75 } else { 0.35 };
                let early = near * (1.25 - 0.6 * self.first.times[path]);
                let ear = self.ears[side][path];
                for i in 0..FRAMES {
                    wet[i] += (first[path][i] * early + round[path][i]) * ear;
                }
            }
            for i in 0..FRAMES {
                let wet = wet[i] * mix(was, level, PART[i]);
                output[side][i] = mix(inputs[0][side][i], wet, params.mix[i]);
            }
        }
    }
}
