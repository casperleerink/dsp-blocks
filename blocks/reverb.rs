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
/// Far below hearing. Numbers that fade closer to 0 than this are slow.
const SILENCE: f32 = 1e-20;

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
            let mut near = [[0.0; FRAMES]; 4];
            let mut part = [0.0; FRAMES];
            for i in 0..FRAMES {
                let samples = mix(from, to, PART[i]);
                let whole = samples as usize;
                part[i] = samples - whole as f32;
                let start = self.at + i + line.len() - whole;
                for (ago, near) in near.iter_mut().enumerate() {
                    near[i] = line[(start + 1 - ago) & mask];
                }
            }
            let [a, b, c, d] = near;
            for i in 0..FRAMES {
                let slope = (c[i] - a[i]) * 0.5;
                let bend = a[i] - 2.5 * b[i] + 2.0 * c[i] - 0.5 * d[i];
                let twist = 1.5 * (b[i] - c[i]) + 0.5 * (d[i] - a[i]);
                out[path][i] = ((twist * part[i] + bend) * part[i] + slope) * part[i] + b[i];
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
            for (a, b) in a.iter_mut().zip(b) {
                for i in 0..FRAMES {
                    (a[i], b[i]) = (a[i] + b[i], a[i] - b[i]);
                }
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
#[derive(Clone, Copy, PartialEq)]
struct Space {
    unit: f32,
    /// The unit of the part where sound goes round. One that is short for how long it rings has
    /// too few tones of its own, and sounds like metal.
    round: f32,
    /// The dB that the lows and the middle lose in a second.
    low: f32,
    mid: f32,
    damp: f32,
}

impl Space {
    fn new(params: &Params) -> Self {
        let &Params { size, decay, bass, damp, .. } = params;
        let (unit, mid) = (unit(size[0]), 60.0 / decay[0]);
        let round = unit.max(0.012 * decay[0]).min(LONGEST_UNIT);
        Self { unit, round, low: mid / bass[0], mid, damp: damp[0] }
    }

    fn toward(self, to: Self, amount: f32) -> Self {
        Self {
            unit: mix(self.unit, to.unit, amount),
            round: mix(self.round, to.round, amount),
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
    gains: Option<(Space, Gains)>,
}

#[derive(Clone, Copy)]
struct Gains {
    mid: Each,
    /// What the lows have more than the middle.
    low: Each,
    /// How far a one-pole goes, which takes the highs.
    open: Each,
}

impl Gains {
    /// What is left of each path after some `seconds`.
    fn new(seconds: &Each, space: &Space, rate: f32) -> Self {
        // What the highs lose per second grows with the square of the frequency. The air alone
        // takes 10 dB at 4 kHz.
        let highs = space.mid / space.damp.powi(2) + 10.0 / 4000f32.powi(2);
        let mid = seconds.map(|seconds| gain(-space.mid * seconds));
        Self {
            mid,
            low: std::array::from_fn(|path| gain(-space.low * seconds[path]) - mid[path]),
            open: seconds.map(|seconds| {
                // Matched where 3 dB is lost, as a one-pole bends the other way beyond that.
                let hz = (3.0 / (highs * seconds)).sqrt().min(rate * 0.4);
                let turn = 2.0 - 2.0 * (std::f32::consts::TAU * hz / rate).cos();
                let k = (gain(2.0 * highs * hz * hz * seconds) - 1.0) / turn;
                2.0 / (1.0 + (1.0 + 4.0 * k).sqrt())
            }),
        }
    }
}

impl Walls {
    /// `seconds` is how long each path has travelled. Gives the energy of the middle that is left.
    fn next(&mut self, x: &mut Paths, seconds: Each, space: &Space, rate: f32) -> f32 {
        let bass = glide_hz(400.0, rate);
        let next = match self.gains {
            Some((same, gains)) if same == *space => gains,
            _ => Gains::new(&seconds, space, rate),
        };
        let (_, now) = self.gains.replace((*space, next)).unwrap_or((*space, next));
        // All paths at once per sample, which is several times faster than path by path.
        let mut out = [[0.0; PATHS]; FRAMES];
        for (i, out) in out.iter_mut().enumerate() {
            let into: Each = std::array::from_fn(|path| x[path][i] + SILENCE);
            let part = PART[i];
            for path in 0..PATHS {
                self.low[path] += (into[path] - self.low[path]) * bass;
                let left = into[path] * mix(now.mid[path], next.mid[path], part)
                    + self.low[path] * mix(now.low[path], next.low[path], part);
                let open = mix(now.open[path], next.open[path], part);
                self.dull[path] += (left - self.dull[path]) * open;
            }
            *out = self.dull;
        }
        for path in 0..PATHS {
            for i in 0..FRAMES {
                x[path][i] = out[i][path];
            }
        }
        next.mid.iter().map(|mid| mid * mid).sum::<f32>() / PATHS as f32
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
        let ear = signs(51);
        Self {
            rate,
            before: [Delay::new(0.5, rate), Delay::new(0.5, rate)],
            rumble: Default::default(),
            rough: [
                Delays::new(41, 0.0..0.03, rate),
                Delays::new(42, 0.0..0.08, rate),
                Delays::new(43, 0.0..0.2, rate),
            ],
            first: Delays::new(44, 0.12..0.85, rate),
            first_loss: Walls::default(),
            round: Delays::new(45, 0.6..1.6, rate),
            round_loss: Walls::default(),
            round_rough: Delays::new(46, 0.0..0.3, rate),
            drift: Drift {
                noise: Noise::new(7),
                from: [0.0; PATHS],
                to: [0.0; PATHS],
                part: [0.0; PATHS],
            },
            times: None,
            space: None,
            level: None,
            signs: signs(48),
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
                self.before[side].write(inputs[0][side][i] + SILENCE);
                let into = self.before[side].read(params.predelay[i] * rate + 2.0);
                let into = self.rumble[side].next(into, &rumble).high;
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
            self.round.times[path] * space.round * rate * (1.0 + 0.004 * drift[path])
        });
        let mut round = self.round.read_moving(&self.times.unwrap_or(times), &times);
        self.times = Some(times);
        let rough = self.round_rough.times.iter().sum::<f32>() / PATHS as f32;
        let seconds = self.round.times.map(|time| (time + rough) * space.round);
        let left = self.round_loss.next(&mut round, seconds, &space, rate);

        let mut back = round;
        cross(&mut back, PATHS);
        self.round_rough.write(&back);
        back = self.round_rough.read(space.round * rate);
        flip(&mut back, &self.signs);
        for (x, first) in back.as_flattened_mut().iter_mut().zip(first.as_flattened()) {
            *x += first;
        }
        cross(&mut back, PATHS);
        self.round.write(&back);

        // As much energy as came in, however long it rings.
        let level = 1.0 / (0.55 + 2.0 * left / (1.0 - left)).sqrt();
        let was = self.level.replace(level).unwrap_or(level);
        for side in 0..2 {
            let mut wet = [0.0; FRAMES];
            for path in 0..PATHS {
                let near = if path * 2 / PATHS == side { 0.7 } else { 0.35 };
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
