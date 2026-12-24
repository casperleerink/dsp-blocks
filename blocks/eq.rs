use block::*;

block! {
    Eq,
    about: "Sets the balance of a sound in the bands of `dsp measure`. And it listens: it takes down what is harsh or muddy only while it is, and steps aside for a second sound, only where and while that one plays.",
    inputs: 2,
    latency_ms: 10,
    params: {
        harsh: 0.0 in 0.0..=24.0, dB, "Takes down what stings from 2 to 10 kHz, while it does, by at most this. 6 for a mix, 12 for a part that hurts";
        mud: 0.0 in 0.0..=24.0, dB, "The same for what clouds, from 150 to 500 Hz";
        room: 0.0 in 0.0..=24.0, dB, "Makes room for the second input by at most this: a pad under a lead 6, music under a voice 9";
        sub: 0.0 in -48.0..=24.0, dB, "20 to 60 Hz";
        bass: 0.0 in -48.0..=24.0, dB, "60 to 200 Hz";
        low_mid: 0.0 in -48.0..=24.0, dB, "200 to 500 Hz: body";
        mid: 0.0 in -48.0..=24.0, dB, "500 to 2000 Hz";
        high_mid: 0.0 in -48.0..=24.0, dB, "2 to 5 kHz: near and clear";
        high: 0.0 in -48.0..=24.0, dB, "5 to 10 kHz: bright";
        air: 0.0 in -48.0..=24.0, dB, "Above 10 kHz";
    }
}

/// Where one band goes over into the next, in Hz.
const EDGES: [f32; 6] = [60.0, 200.0, 500.0, 2000.0, 5000.0, 10000.0];
/// How many steps long the transform is.
const SIZE: usize = 16;
/// A step of the slow ear is this many steps.
const SLOW: usize = 4;
/// Below this the slow ear listens, which hears notes apart, and above it the quick one.
const LOW: f32 = 600.0;
const NOTHING: f32 = 1e-10;

struct Eq {
    rate: f32,
    /// The samples from one curve to the next. Each goes over into the next one.
    step: usize,
    filled: usize,
    steps: usize,
    late: [Delay; 2],
    /// The last samples of the sound and of the second one, and those of the sound a little later.
    heard: [[Vec<f32>; 2]; INPUTS],
    delayed: [Vec<f32>; 2],
    made: [Vec<f32>; 2],
    ears: [Ear; 2],
    /// How loud both sounds are at each point, as power.
    loud: [Vec<f32>; INPUTS],
    points: Vec<Point>,
    /// The place of each frequency of the curve between two points.
    places: Vec<(usize, f32)>,
    harsh: Fault,
    mud: Fault,
    aside: Vec<f32>,
    /// The curve in dB at each point, and the filter with that curve.
    curve: Vec<f32>,
    filter: Vec<f32>,
    fft: Fft,
    window: Vec<f32>,
    segment: Vec<f32>,
    spectrum: Vec<f32>,
    product: Vec<f32>,
}

/// A place on the scale of the ear, half of what it hears as one apart.
struct Point {
    hz: f32,
    /// How loud music that sounds even is here, in dB.
    even: f32,
    /// How much of each band is here.
    bands: [f32; 7],
}

impl Eq {
    fn new(rate: f32) -> Self {
        let mut step = FRAMES;
        while (4 * step - FRAMES) as f32 <= 0.01 * rate {
            step *= 2;
        }
        let size = SIZE * step;
        let top = 18000.0_f32.min(0.45 * rate);
        let count = (2.0 * (place(top) - place(30.0))) as usize + 1;
        let points: Vec<Point> = (0..count)
            .map(|i| {
                let hz = frequency(place(30.0) + 0.5 * i as f32);
                // Music that sounds good falls by about 5 dB per octave.
                let falls = 5.0 * above((hz / 100.0).log2());
                let mut bands = [0.0; 7];
                let mut rest = 1.0;
                for (band, edge) in EDGES.iter().enumerate().rev() {
                    let over = smooth((hz / edge).log2() + 0.5);
                    bands[band + 1] = rest * over;
                    rest *= 1.0 - over;
                }
                bands[0] = rest;
                Point { hz, even: 10.0 * width(hz).log10() - falls, bands }
            })
            .collect();
        let places = (0..=size / 2)
            .map(|k| {
                let at = 2.0 * (place(k as f32 * rate / size as f32) - place(30.0));
                let at = at.clamp(0.0, (count - 1) as f32 - 1e-3);
                (at as usize, at.fract())
            })
            .collect();
        let both = |length: usize| [vec![0.0; length], vec![0.0; length]];
        let quick = points.iter().position(|point| point.hz > LOW).unwrap_or(count);
        Self {
            rate,
            step,
            filled: 0,
            steps: 0,
            late: std::array::from_fn(|_| Delay::new(0.012, rate)),
            heard: std::array::from_fn(|_| both(size)),
            delayed: both(2 * step),
            made: both(size + step),
            ears: [
                Ear::new(size, 0, &points[..quick], rate),
                Ear::new(size / 4, quick, &points[quick..], rate),
            ],
            loud: std::array::from_fn(|_| vec![0.0; count]),
            harsh: Fault::new(&points, [1700.0, 2600.0, 9000.0, 15000.0], [200.0, 2000.0]),
            mud: Fault::new(&points, [120.0, 180.0, 400.0, 600.0], [500.0, 3000.0]),
            aside: vec![0.0; count],
            curve: vec![0.0; count],
            filter: vec![0.0; size + 2],
            fft: Fft::new(size),
            window: hann(2 * step),
            segment: vec![0.0; size],
            spectrum: vec![0.0; size + 2],
            product: vec![0.0; size + 2],
            points,
            places,
        }
    }

    fn process(&mut self, inputs: &[Stereo; INPUTS], output: &mut Stereo, params: &Params) {
        let late = (0.01 * self.rate).round() - (2 * self.step - FRAMES) as f32;
        for side in 0..2 {
            for (heard, input) in self.heard.iter_mut().zip(inputs) {
                let end = heard[side].len() - self.step + self.filled;
                heard[side][end..end + FRAMES].copy_from_slice(&input[side]);
            }
            let end = self.step + self.filled;
            for (x, out) in inputs[0][side].iter().zip(&mut self.delayed[side][end..]) {
                self.late[side].write(*x);
                *out = self.late[side].read(late + 1.0);
            }
        }
        self.filled += FRAMES;
        if self.filled == self.step {
            self.filled = 0;
            self.made.iter_mut().for_each(|made| forget(made, self.step));
            self.listen(params);
            self.shape();
            self.play();
            self.heard.iter_mut().flatten().for_each(|heard| forget(heard, self.step));
            self.delayed.iter_mut().for_each(|delayed| forget(delayed, self.step));
        }
        for (made, out) in self.made.iter().zip(output) {
            out.copy_from_slice(&made[self.filled..self.filled + FRAMES]);
        }
    }

    /// Decides on the curve.
    fn listen(&mut self, params: &Params) {
        let bands = [
            params.sub[0],
            params.bass[0],
            params.low_mid[0],
            params.mid[0],
            params.high_mid[0],
            params.high[0],
            params.air[0],
        ];
        for (curve, point) in self.curve.iter_mut().zip(&self.points) {
            *curve = bands.iter().zip(point.bands).map(|(db, share)| db * share).sum();
        }
        let (harsh, mud, room) = (params.harsh[0], params.mud[0], params.room[0]);
        for (input, on) in [harsh + mud + room > 0.0, room > 0.0].into_iter().enumerate() {
            let slow = usize::from(self.steps % SLOW != 0);
            for ear in self.ears[slow..].iter_mut().filter(|_| on) {
                ear.hear(&self.heard[input], &mut self.loud[input]);
            }
        }
        self.steps += 1;

        let seconds = self.step as f32 / self.rate;
        // How loud it is, next to music that sounds even.
        let level = |loud: f32, point: &Point| 10.0 * (loud + NOTHING).log10() - point.even;
        let sound: Vec<f32> = (self.loud[0].iter().zip(&self.points).zip(&self.curve))
            .map(|((loud, point), set)| level(*loud, point) + set)
            .collect();
        let second: Vec<f32> =
            self.loud[1].iter().zip(&self.points).map(|(loud, point)| level(*loud, point)).collect();
        let loudest = second.iter().copied().fold(-60.0, f32::max);
        let speeds = [glide(0.015, 1.0 / seconds), glide(0.25, 1.0 / seconds)];
        for (aside, (sound, second)) in self.aside.iter_mut().zip(sound.iter().zip(&second)) {
            // Only where the second sound has something to say, and is covered, but not hopelessly.
            let there = ((second - loudest + 36.0) / 15.0).clamp(0.0, 1.0);
            let covered = sound + 4.0 - second;
            let hope = (2.0 - covered / room.max(0.01)).clamp(0.0, 1.0);
            follow(aside, there * hope * at_most(room, covered), speeds);
        }
        self.harsh.find(&sound, harsh, seconds);
        self.mud.find(&sound, mud, seconds);
        for (cuts, spread) in [(&self.harsh.cuts, 1), (&self.mud.cuts, 4), (&self.aside, 2)] {
            for (i, curve) in self.curve.iter_mut().enumerate() {
                let near = &cuts[i.saturating_sub(spread)..(i + spread + 1).min(cuts.len())];
                *curve -= near.iter().sum::<f32>() / near.len() as f32;
            }
        }
    }

    /// The filter with this curve that is the least late: all of it comes at once or after.
    fn shape(&mut self) {
        let half = self.places.len() - 1;
        const NEPERS: f32 = std::f32::consts::LN_10 / 20.0;
        self.spectrum.fill(0.0);
        for (level, (at, along)) in self.spectrum.iter_mut().zip(&self.places) {
            *level = NEPERS * mix(self.curve[*at], self.curve[at + 1], *along);
        }
        self.fft.inverse(&self.spectrum, &mut self.segment);
        self.segment[1..half].iter_mut().for_each(|x| *x *= 2.0);
        self.segment[half + 1..].fill(0.0);
        self.fft.forward([&self.segment[..half], &self.segment[half..]], &mut self.spectrum);
        let (level, turn) = self.spectrum.split_at(half + 1);
        let (re, im) = self.filter.split_at_mut(half + 1);
        for (((re, im), level), turn) in re.iter_mut().zip(im).zip(level).zip(turn) {
            let (sin, cos) = turn.sin_cos();
            let level = level.exp();
            (*re, *im) = (level * cos, level * sin);
        }
    }

    /// Puts the last two steps of the sound through the filter.
    fn play(&mut self) {
        let half = self.places.len() - 1;
        for (delayed, made) in self.delayed.iter().zip(&mut self.made) {
            self.segment.fill(0.0);
            for ((x, delayed), window) in self.segment.iter_mut().zip(delayed).zip(&self.window) {
                *x = delayed * window;
            }
            self.fft.forward([&self.segment[..half], &self.segment[half..]], &mut self.spectrum);
            self.product.fill(0.0);
            let (re, im) = self.product.split_at_mut(half + 1);
            let (sound, filter) =
                (self.spectrum.split_at(half + 1), self.filter.split_at(half + 1));
            multiply_add([re, im], sound.into(), filter.into(), 1.0);
            self.fft.inverse(&self.product, &mut self.segment);
            made.iter_mut().zip(&self.segment).for_each(|(made, x)| *made += x);
        }
    }
}

/// Hears how loud a sound is around each of some points.
struct Ear {
    fft: Fft,
    window: Vec<f32>,
    now: Vec<f32>,
    spectrum: Vec<f32>,
    power: Vec<f32>,
    /// The first of its points, and for each the first frequency it hears and how much of it.
    from: usize,
    hears: Vec<(usize, Vec<f32>)>,
}

impl Ear {
    fn new(size: usize, from: usize, points: &[Point], rate: f32) -> Self {
        let window = hann(size);
        let power = window.iter().map(|x| x * x).sum::<f32>() * size as f32 / 2.0;
        let hears = points
            .iter()
            .map(|point| {
                let share = |k: usize| {
                    let away = place(k as f32 * rate / size as f32) - place(point.hz);
                    (-3.0 * away * away).exp()
                };
                let ks: Vec<usize> = (1..size / 2).filter(|&k| share(k) > 0.01).collect();
                (ks[0], ks.iter().map(|&k| share(k) / power).collect())
            })
            .collect();
        Self {
            fft: Fft::new(size),
            window,
            now: vec![0.0; size],
            spectrum: vec![0.0; size + 2],
            power: vec![0.0; size / 2 + 1],
            from,
            hears,
        }
    }

    fn hear(&mut self, sound: &[Vec<f32>; 2], loud: &mut [f32]) {
        let half = self.power.len() - 1;
        self.power.fill(0.0);
        for side in sound {
            let last = &side[side.len() - 2 * half..];
            for ((now, x), window) in self.now.iter_mut().zip(last).zip(&self.window) {
                *now = x * window;
            }
            self.fft.forward([&self.now[..half], &self.now[half..]], &mut self.spectrum);
            let (re, im) = self.spectrum.split_at(half + 1);
            for ((power, re), im) in self.power.iter_mut().zip(re).zip(im) {
                *power += 0.5 * (re * re + im * im);
            }
        }
        for (loud, (first, shares)) in loud[self.from..].iter_mut().zip(&self.hears) {
            *loud = self.power[*first..].iter().zip(shares).map(|(a, b)| a * b).sum();
        }
    }
}

/// Something that can be too much somewhere, next to the sound around it.
struct Fault {
    zone: Vec<f32>,
    around: Vec<f32>,
    /// How loud it is around it, as power.
    body: f32,
    cuts: Vec<f32>,
}

impl Fault {
    /// `zone` is where it starts, is all there, starts to end and has ended. All in Hz.
    fn new(points: &[Point], zone: [f32; 4], around: [f32; 2]) -> Self {
        let along = |hz: f32, from: f32, to: f32| smooth((hz / from).ln() / (to / from).ln());
        let share = |weights: Vec<f32>| {
            let sum: f32 = weights.iter().sum();
            weights.into_iter().map(|weight| weight / sum).collect()
        };
        let there = |p: &Point| along(p.hz, zone[0], zone[1]) * (1.0 - along(p.hz, zone[2], zone[3]));
        let near = |p: &Point| f32::from(p.hz > around[0] && p.hz < around[1]);
        Self {
            zone: points.iter().map(there).collect(),
            around: share(points.iter().map(near).collect()),
            body: 0.0,
            cuts: vec![0.0; points.len()],
        }
    }

    fn find(&mut self, sound: &[f32], most: f32, seconds: f32) {
        let power = |db: f32| 10f32.powf(db / 10.0);
        let around: f32 = sound.iter().zip(&self.around).map(|(db, share)| share * power(*db)).sum();
        let whole: f32 = self.zone.iter().sum();
        let itself: f32 =
            sound.iter().zip(&self.zone).map(|(db, share)| share * power(*db)).sum::<f32>() / whole;
        // A sound with nothing around it, as a cymbal alone, is only next to itself.
        let body = around.max(0.25 * itself);
        follow(&mut self.body, body, [glide(0.02, 1.0 / seconds), glide(0.8, 1.0 / seconds)]);
        let even = 10.0 * (self.body + NOTHING).log10();
        let speeds = [glide(0.008, 1.0 / seconds), glide(0.1, 1.0 / seconds)];
        for ((cut, zone), db) in self.cuts.iter_mut().zip(&self.zone).zip(sound) {
            follow(cut, zone * at_most(most, db - even - 1.0), speeds);
        }
    }
}

/// How far to go down for what is `over`: firmly at first, then less and less, never past `most`.
fn at_most(most: f32, over: f32) -> f32 {
    if most <= 0.0 { 0.0 } else { most * (1.0 - (-2.0 * above(over) / most).exp()) }
}

/// Goes to a target with one speed up and another one down.
fn follow(now: &mut f32, target: f32, [up, down]: [f32; 2]) {
    *now += (target - *now) * if target > *now { up } else { down };
}

fn above(x: f32) -> f32 {
    x.max(0.0)
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The place of a frequency on the scale of the ear, on which what it hears as one is 1 wide.
fn place(hz: f32) -> f32 {
    21.4 * (1.0 + 0.00437 * hz).log10()
}

fn frequency(place: f32) -> f32 {
    (10f32.powf(place / 21.4) - 1.0) / 0.00437
}

/// How many Hz the ear hears as one, around one.
fn width(hz: f32) -> f32 {
    24.7 * (1.0 + 0.00437 * hz)
}

/// Rises and falls, so that two of them, half as far apart as they are long, make 1.
fn hann(size: usize) -> Vec<f32> {
    (0..size)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / size as f32).cos())
        .collect()
}

/// Drops the oldest samples, and makes place for as many.
fn forget(samples: &mut [f32], oldest: usize) {
    samples.copy_within(oldest.., 0);
    let end = samples.len() - oldest;
    samples[end..].fill(0.0);
}
