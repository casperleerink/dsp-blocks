use std::f32::consts::{PI, TAU};

use block::*;

block! {
    Place,
    about: "Makes the impulse response of a place or a hollow object of any size, for `convolution`.",
    inputs: 0,
    params: {
        gate: 0.0 in 0.0..=1.0, on, "It answers once when this goes up, and hears the other settings only then";
        length: 45.0 in 0.02..=500.0, m, "Inside: 45 x 20 x 18 is a great concert hall, 1.2 x 0.6 x 0.6 an oil drum";
        width: 20.0 in 0.02..=500.0, m, "Inside";
        height: 18.0 in 0.02..=500.0, m, "Inside";
        distance: 15.0 in 0.01..=500.0, m, "From the sound to the listener: far is washed out, near is clear";
        decay: 2.2 in 0.05..=30.0, s, "How long the middle rings, to 60 dB down: a hall 2, a cathedral 8, a living room 0.4";
        bass: 1.2 in 0.2..=3.0, ratio, "How long 125 Hz rings against the middle: 1.2 is a warm hall, 0.6 thin walls";
        treble: 0.7 in 0.05..=1.2, ratio, "How long 4 kHz rings against the middle: metal and glass 1, wood 0.7, curtains 0.3. Far away the air takes more";
        rough: 0.3 in 0.0..=3.0, m, "How deep the walls are carved: 0 bare with hard echoes, 0.3 a decorated hall, 2 a cave";
    }
}

/// The speed of sound, in m/s.
const SPEED: f32 = 343.0;
/// From one ear to the other, in m, as two microphones are placed.
const EARS: f32 = 0.2;
/// How high both stand, in m. The echo of the floor under them gives a sound its body.
const STAND: f32 = 1.5;
/// The octaves from 63 Hz to 16 kHz.
const BANDS: usize = 9;
const LOWEST: f32 = 62.5;
/// How many seconds the air alone lets each octave ring, by ISO 9613 at 20 degrees.
const AIR: [f32; BANDS] = [1e9, 1e9, 1e9, 1e9, 1e9, 19.0, 7.6, 2.3, 0.7];
/// How loud each octave is, in dB. Every place is darker than its sound, its first sound as well as
/// its echoes. The middle of 120 recorded places.
const DARK: [f32; BANDS] = [-2.0, 2.0, 2.0, 0.0, 0.0, -3.5, -4.5, -5.5, -12.0];
/// What each octave counts for how loud music in the place is.
const WEIGHTS: [f32; BANDS] = [0.5, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.5, 0.1];
/// How many echoes are placed one by one. After that they are too close together to tell apart.
const ECHOES: f32 = 12000.0;
/// How many tones a small place rings with, at most.
const TONES: f32 = 2000.0;

struct Place {
    rate: f32,
    on: bool,
    answer: Option<Answer>,
}

impl Place {
    fn new(rate: f32) -> Self {
        Self { rate, on: false, answer: None }
    }

    fn process(&mut self, _: &[Stereo; INPUTS], output: &mut Stereo, params: &Params) {
        for i in 0..FRAMES {
            let on = params.gate[i] > 0.0;
            if on && !self.on {
                self.answer = Some(Answer::new(params, i, self.rate));
            }
            self.on = on;
            let sound = self.answer.as_mut().map_or([0.0; 2], |answer| answer.next(self.rate));
            output[0][i] = sound[0];
            output[1][i] = sound[1];
        }
    }
}

/// An echo or the sound itself, as it arrives.
struct Arrival {
    /// Where it comes from, from the listener, who looks along x with the left ear at +y.
    from: [f32; 3],
    distance: f32,
}

impl Arrival {
    fn new(from: [f32; 3]) -> Self {
        Self { from, distance: from.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-3) }
    }

    /// How far it travels to an ear, and how loud it is there: each looks 55 degrees outwards.
    fn at(&self, ear: usize) -> (f32, f32) {
        let side = [1.0, -1.0][ear];
        let toward = self.from.map(|x| x / self.distance);
        let facing = toward[0] * 0.574 + side * toward[1] * 0.819;
        (self.distance - side * toward[1] * EARS / 2.0, 0.5 + 0.5 * facing)
    }
}

struct Answer {
    /// How many samples ago the sound was made. The answer starts when it arrives.
    age: usize,
    start: usize,
    /// How much stands around in it.
    things: f32,
    end: usize,
    loudness: f32,
    /// The sound itself and what comes back from one wall, which are heard one by one, and the rest.
    first: [Vec<f32>; 2],
    body: [Body; 2],
    echoes: [Vec<f32>; 2],
    /// Where the echoes that were placed end, and how loud those after it are.
    dense: usize,
    level: f32,
    /// How much of the echoes stays whole after each sample. The rest comes from everywhere.
    whole: f32,
    coming: [Vec<f32>; 2],
    noise: Noise,
    splits: [Bank; 2],
    /// How much of each octave is left after each sample, and now.
    fades: [f32; BANDS],
    left: [f32; BANDS],
    cut: Tuning,
    cuts: [[Filter; 2]; 2],
    tones: Tones,
}

impl Answer {
    fn new(params: &Params, i: usize, rate: f32) -> Self {
        let size = [params.length[i], params.width[i], params.height[i]];
        let volume: f32 = size.iter().product();
        let (rough, middle) = (params.rough[i], params.decay[i]);
        let rings: [f32; BANDS] = std::array::from_fn(|band| {
            let octaves = band as f32 - 3.5;
            let ratio = if octaves < 0.0 {
                params.bass[i].powf((-octaves - 0.5).min(2.0) / 2.0)
            } else {
                params.treble[i].powf((octaves - 0.5) / 2.0)
            };
            1.0 / (1.0 / (middle * ratio) + 1.0 / AIR[band])
        });

        // Off the middle, where few tones have a knot, and not along a wall.
        let most = size[0].hypot(size[1]) * 0.7;
        let distance = params.distance[i].min(most);
        let along = (distance / size[0]).min(0.8) * size[0];
        let across = (distance * distance - along * along).max(0.0).sqrt() + distance * 0.02;
        let listener = [
            (size[0] - along) * 0.47,
            (size[1] - across.min(size[1] * 0.8)) * 0.46,
            (size[2] * 0.37).min(STAND),
        ];
        let source = [
            listener[0] + along,
            listener[1] + across.min(size[1] * 0.8),
            (size[2] * 0.41).min(STAND * 1.1),
        ];
        let sound = Arrival::new(std::array::from_fn(|axis| source[axis] - listener[axis]));

        let mut noise = Noise::new(3);
        // How much of an echo is still whole after a wall.
        let straight = 0.3 / (rough + 0.3);
        let walls = 2.0 * (size[0] * size[1] + size[1] * size[2] + size[2] * size[0]);
        let bounces = SPEED / rate * walls / (4.0 * volume);
        let samples = |distance: f32| (distance.max(0.0) / SPEED * rate) as usize;
        // In a long pipe they come from a disc, not from a ball.
        let disc = (ECHOES / PI * volume / size.iter().fold(0.0f32, |a, b| a.max(*b))).sqrt();
        let ball = (ECHOES * 3.0 * volume / (4.0 * PI)).cbrt();
        let near = ball.min(disc).min(SPEED * 20.0);
        let mut first = [(); 2].map(|()| vec![0.0; samples(near + EARS) + 2]);
        let mut echoes = first.clone();
        let most = size.map(|side| (near / side) as i32 + 1);
        for x in -most[0]..=most[0] {
            for y in -most[1]..=most[1] {
                for z in -most[2]..=most[2] {
                    let order = [x, y, z];
                    let bounces: i32 = order.iter().map(|n| n.abs()).sum();
                    let echo = Arrival::new(std::array::from_fn(|axis| {
                        // Every other mirror room is the other way around.
                        let n = order[axis] as f32 * size[axis];
                        let turned = order[axis].rem_euclid(2) == 1;
                        let place = if turned { size[axis] - source[axis] } else { source[axis] };
                        n + place - listener[axis]
                    }));
                    if echo.distance > near {
                        continue;
                    }
                    // No wall is quite straight, or all echoes would come in step.
                    let late = noise.next().abs() * 0.03 * (bounces as f32).sqrt();
                    let whole = straight.powi(bounces).sqrt() / echo.distance;
                    let into = if bounces < 2 { &mut first } else { &mut echoes };
                    for (ear, echoes) in into.iter_mut().enumerate() {
                        let (distance, toward) = echo.at(ear);
                        if let Some(x) = echoes.get_mut(samples(distance + late)) {
                            *x += whole * toward;
                        }
                    }
                }
            }
        }

        let start = samples(sound.distance - EARS / 2.0);
        let since = |band: usize| (-13.8 * start as f32 / rate / rings[band]).exp();
        let power = 4.0 * PI * SPEED / volume;
        let energy: f32 = (0..BANDS)
            .map(|band| {
                let direct = 0.62 / (sound.distance * sound.distance);
                WEIGHTS[band]
                    * (direct + power / 3.0 * rings[band] / 13.8 * since(band))
                    * gain(DARK[band]).powi(2)
            })
            .sum::<f32>()
            / WEIGHTS.iter().sum::<f32>();
        let tones = Tones::new(size, source, listener, &rings, rate);
        let longest = rings.iter().fold(0.0f32, |most, ring| most.max(*ring));
        Self {
            age: start,
            start,
            things: 1.0 - straight,
            end: start + (longest * 2.0 * rate) as usize,
            loudness: 1.0 / energy.sqrt(),
            first,
            body: [Body::default(); 2],
            echoes,
            dense: samples(near),
            level: (power / rate).sqrt(),
            whole: straight.powf(bounces),
            coming: [(); 2].map(|()| vec![0.0; samples(EARS) + 2]),
            noise,
            splits: [Bank::new(rate); 2],
            fades: rings.map(|ring| (-6.91 / (ring * rate)).exp()),
            left: std::array::from_fn(|band| since(band).sqrt() * gain(DARK[band])),
            cut: Tuning::new(tones.top.max(20.0), 0.0, rate),
            cuts: Default::default(),
            tones,
        }
    }

    fn next(&mut self, rate: f32) -> [f32; 2] {
        if self.age >= self.end {
            return [0.0; 2];
        }
        let reach = self.coming[0].len();
        let apart = if self.age < self.dense { self.whole.powf(self.age as f32) } else { 0.0 };
        let height = self.noise.next();
        let (sin, cos) = (self.noise.next() * PI).sin_cos();
        let flat = (1.0 - height * height).sqrt();
        let echo = Arrival::new([cos * flat, sin * flat, height]);
        // Three times a flat noise is close to the bell curve of many echoes at once.
        let bell = self.noise.next() + self.noise.next() + self.noise.next();
        // Chairs, stands and people near by scatter it at once.
        let near = self.things * (-((self.age - self.start) as f32) / (0.02 * rate)).exp();
        let level = self.level * (1.0 - apart + near).sqrt() * bell;
        for (ear, coming) in self.coming.iter_mut().enumerate() {
            let (distance, toward) = echo.at(ear);
            let after = (distance - 1.0 + EARS / 2.0) / SPEED * rate;
            coming[(self.age + after as usize) % reach] += level * toward;
        }
        let tones = self.tones.next();
        let mut sound = [0.0; 2];
        for ear in 0..2 {
            let coming = std::mem::take(&mut self.coming[ear][self.age % reach]);
            let echo = self.echoes[ear].get(self.age).unwrap_or(&0.0) + coming;
            let mut x: f32 = (self.splits[ear].next(echo).iter().zip(&self.left))
                .map(|(band, left)| band * left)
                .sum();
            let first = self.first[ear].get(self.age).unwrap_or(&0.0) * self.left[4];
            x += self.body[ear].next(first, rate);
            for filter in &mut self.cuts[ear] {
                x = filter.next(x, &self.cut).high;
            }
            sound[ear] = (x + tones[ear]) * self.loudness;
        }
        self.left.iter_mut().zip(&self.fades).for_each(|(left, fade)| *left *= fade);
        self.age += 1;
        sound
    }
}

/// As dark as `DARK`, but with nothing late: `Bank` holds the lows back for some milliseconds, which
/// takes a hit apart.
#[derive(Clone, Copy, Default)]
struct Body {
    low: f32,
    middle: f32,
    high: f32,
}

impl Body {
    fn next(&mut self, x: f32, rate: f32) -> f32 {
        self.low += (x - self.low) * glide_hz(250.0, rate);
        self.middle += (x - self.middle) * glide_hz(1800.0, rate);
        let x = 0.26 * self.low + 0.42 * self.middle + 0.58 * x;
        self.high += (x - self.high) * glide_hz(13000.0, rate);
        self.high
    }
}

/// Splits a sound into octaves that add up to it.
#[derive(Clone, Copy)]
struct Bank {
    tunings: [Tuning; BANDS - 1],
    splits: [[Filter; 3]; BANDS - 1],
    /// Turns the octaves below a split the same way as the split does.
    turns: [[Filter; BANDS]; BANDS - 1],
}

impl Bank {
    fn new(rate: f32) -> Self {
        let edge = |split: usize| LOWEST * 2f32.powf(split as f32 + 0.5);
        Self {
            tunings: std::array::from_fn(|split| Tuning::new(edge(split), 0.0, rate)),
            splits: Default::default(),
            turns: Default::default(),
        }
    }

    fn next(&mut self, x: f32) -> [f32; BANDS] {
        let mut bands = [0.0; BANDS];
        let mut rest = x;
        for (split, tuning) in self.tunings.iter().enumerate() {
            for (band, turn) in bands[..split].iter_mut().zip(&mut self.turns[split]) {
                let turned = turn.next(*band, tuning);
                *band = turned.low - std::f32::consts::SQRT_2 * turned.band + turned.high;
            }
            let [first, low, high] = &mut self.splits[split];
            let both = first.next(rest, tuning);
            bands[split] = low.next(both.low, tuning).low;
            rest = high.next(both.high, tuning).high;
        }
        bands[BANDS - 1] = rest;
        bands
    }
}

/// The tones a place rings with. In a small one they are far apart, up to `top`, and heard as its
/// pitch; in a hall that is below hearing.
#[derive(Default)]
struct Tones {
    top: f32,
    re: Vec<f32>,
    im: Vec<f32>,
    cos: Vec<f32>,
    sin: Vec<f32>,
    gains: [Vec<f32>; 2],
}

impl Tones {
    fn new(
        size: [f32; 3],
        source: [f32; 3],
        listener: [f32; 3],
        rings: &[f32; BANDS],
        rate: f32,
    ) -> Self {
        let volume: f32 = size.iter().product();
        // Above this, of Schroeder, they are so close together that they make no pitch.
        let apart = 2000.0 * (rings[3] / volume).sqrt();
        let few = SPEED * (TONES * 3.0 / (4.0 * PI * volume)).cbrt() / 1.4;
        let mut tones = Self { top: apart.min(few).min(rate * 0.3), ..Self::default() };
        let highest = tones.top * 1.4;
        if highest < 20.0 {
            return tones;
        }
        let ears = [0, 1].map(|ear| {
            let side = [1.0, -1.0][ear] * (EARS / 2.0).min(size[1] * 0.2);
            [listener[0], listener[1] + side, listener[2]]
        });
        let most = size.map(|side| (highest * 2.0 * side / SPEED) as usize);
        for x in 0..=most[0] {
            for y in 0..=most[1] {
                for z in 0..=most[2] {
                    let order = [x, y, z];
                    let hz = (0..3)
                        .map(|axis| (order[axis] as f32 * SPEED / 2.0 / size[axis]).powi(2))
                        .sum::<f32>()
                        .sqrt();
                    if !(15.0..highest).contains(&hz) {
                        continue;
                    }
                    let shape = |at: &[f32; 3]| -> f32 {
                        (0..3)
                            .map(|axis| (order[axis] as f32 * PI * at[axis] / size[axis]).cos())
                            .product()
                    };
                    let doubled: f32 =
                        order.iter().map(|&n| if n == 0 { 1.0 } else { 2.0 }).product();
                    // Halfway at `top`, where the echoes take over.
                    let over = ((hz / tones.top - 0.7) / 0.7).clamp(0.0, 1.0);
                    let level =
                        4.0 * PI * SPEED * SPEED / (volume * rate) * doubled * shape(&source)
                            / (TAU * hz)
                            * 0.58
                            * (0.5 + 0.5 * (over * PI).cos());
                    let octave = (hz / LOWEST).log2().clamp(0.0, BANDS as f32 - 1.001);
                    let band = octave as usize;
                    let ring = mix(rings[band], rings[band + 1], octave.fract());
                    let level = level * gain(mix(DARK[band], DARK[band + 1], octave.fract()));
                    let turn = TAU * hz / rate;
                    let fade = (-6.91 / (ring * rate)).exp();
                    tones.re.push(1.0);
                    tones.im.push(0.0);
                    tones.cos.push(turn.cos() * fade);
                    tones.sin.push(turn.sin() * fade);
                    for (gains, ear) in tones.gains.iter_mut().zip(&ears) {
                        gains.push(level * shape(ear));
                    }
                }
            }
        }
        // So that they come in fours.
        let full = tones.re.len().next_multiple_of(4);
        let [left, right] = &mut tones.gains;
        for row in [&mut tones.re, &mut tones.im, &mut tones.cos, &mut tones.sin, left, right] {
            row.resize(full, 0.0);
        }
        tones
    }

    fn next(&mut self) -> [f32; 2] {
        let mut sums = [[0.0f32; 4]; 2];
        let (chunks_re, _) = self.re.as_chunks_mut::<4>();
        for (chunk, re) in chunks_re.iter_mut().enumerate() {
            let at = chunk * 4;
            let im: &mut [f32] = &mut self.im[at..at + 4];
            let (cos, sin) = (&self.cos[at..at + 4], &self.sin[at..at + 4]);
            let (left, right) = (&self.gains[0][at..at + 4], &self.gains[1][at..at + 4]);
            for i in 0..4 {
                sums[0][i] += im[i] * left[i];
                sums[1][i] += im[i] * right[i];
                (re[i], im[i]) = (re[i] * cos[i] - im[i] * sin[i], re[i] * sin[i] + im[i] * cos[i]);
            }
        }
        sums.map(|sums| sums.iter().sum())
    }
}
