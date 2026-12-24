use block::*;

block! {
    Horn,
    about: "Brass, from one far soft horn to a wall of trombones that tears the hall open. Velocity is loudness and brightness together: move it within the note to swell. Notes that follow each other are tongued; move freq within a note to slur.",
    inputs: 0,
    voices: 8,
    params: {
        players: 4.0 in 1.0..=12.0, count, "How many on each note";
        size: 1.0 in 0.45..=2.0, ratio, "The bell: 0.5 a trumpet, 0.85 a trombone, 1 a horn, 1.4 a tuba";
        blaze: 0.4 in 0.0..=1.0, ratio, "How far it tears open when loud: 0.2 a horn, 0.6 a trombone, 1 a film trailer";
        growl: 0.0 in 0.0..=1.0, ratio, "Roars into it, for menace";
    }
}

/// How often what the players do is read. The sound itself moves every sample.
const STEP: usize = 32;
const PLAYERS: usize = 12;
type Each = [f32; PLAYERS];

struct Horn {
    rate: f32,
    chairs: [Chair; 8],
    bells: [Filter; 2],
}

/// The players of one note.
struct Chair {
    index: usize,
    chance: Noise,
    held: bool,
    count: usize,
    begun: f32,
    freq: f32,
    slur: f32,
    late: Each,
    cents: Each,
    strong: Each,
    effort: Each,
    /// Follows the effort, as the highs always come after the lows.
    open: Each,
    drift: Each,
    drifts_to: Each,
    flutter: Each,
    now: Moment,
    // The sound, for all players at once.
    seeds: [u32; PLAYERS],
    phase: Each,
    beat: Each,
    air: Each,
}

/// What each player does at one moment.
#[derive(Clone, Copy, Default)]
struct Moment {
    /// Turns in a sample.
    turn: Each,
    /// How strong each overtone is against the one below it.
    next: Each,
    level: Each,
    breath: Each,
    /// How uneven the beats of the lips are. Slow ones are more so.
    rough: Each,
}

/// The sine of a phase in turns, without a branch so all players go at once.
fn sine(turns: f32) -> f32 {
    let phase = turns + 0.25;
    let x = std::f32::consts::TAU * (0.25 - (phase - phase.floor() - 0.5).abs());
    let square = x * x;
    x * (1.0
        - square
            * (1.0 / 6.0 - square * (1.0 / 120.0 - square * (1.0 / 5040.0 - square / 362_880.0))))
}

impl Horn {
    fn new(rate: f32) -> Self {
        Self { rate, chairs: std::array::from_fn(Chair::new), bells: Default::default() }
    }

    fn process(&mut self, _: &[Stereo; INPUTS], output: &mut Stereo, params: &Params) {
        *output = [[0.0; FRAMES]; 2];
        for start in (0..FRAMES).step_by(STEP) {
            for (chair, voice) in self.chairs.iter_mut().zip(&params.voices) {
                chair.play(output, voice, params, start, self.rate);
            }
        }
        // The bell keeps the lows in, favours what is near its own tone, and lets the rest out.
        let bell = Tuning::new(430.0 / params.size[0].powf(1.25), 0.45, self.rate);
        for (side, filter) in output.iter_mut().zip(&mut self.bells) {
            for x in side {
                let out = filter.next(*x, &bell);
                *x = out.high + 0.55 * out.band;
            }
        }
    }
}

impl Chair {
    fn new(index: usize) -> Self {
        let mut chance = Noise::new(index as u32 * 1319 + 3);
        Self {
            index,
            held: false,
            count: 0,
            begun: 0.0,
            freq: 0.0,
            slur: 0.0,
            late: [0.0; PLAYERS],
            cents: [0.0; PLAYERS],
            strong: [1.0; PLAYERS],
            effort: [0.0; PLAYERS],
            open: [0.0; PLAYERS],
            drift: [0.0; PLAYERS],
            drifts_to: [0.0; PLAYERS],
            flutter: std::array::from_fn(|_| chance.next().abs()),
            now: Moment::default(),
            seeds: std::array::from_fn(|i| {
                ((index * PLAYERS + i + 1) as u32).wrapping_mul(0x9E37_79B9)
            }),
            phase: std::array::from_fn(|_| chance.next().abs()),
            beat: [0.0; PLAYERS],
            air: [0.0; PLAYERS],
            chance,
        }
    }

    fn play(&mut self, output: &mut Stereo, voice: &Voice, params: &Params, i: usize, rate: f32) {
        let held = voice.gate[i] > 0.5;
        if held && !self.held {
            self.begin(voice.freq[i], voice.velocity[i], params.players[i].round() as usize);
        }
        self.held = held;
        if !held && self.effort.iter().all(|effort| *effort < 1e-3) {
            self.now = Moment::default();
            return;
        }
        let from = self.now;
        let seconds = STEP as f32 / rate;
        self.act(voice, params, i, seconds, rate);
        self.sound(&from, output, i);
        self.begun += seconds;
    }

    fn begin(&mut self, freq: f32, velocity: f32, count: usize) {
        let many = if count > 1 { 1.0 } else { 0.0 };
        for n in 0..PLAYERS {
            // Soft notes come in less together.
            self.late[n] = many * (0.01 + 0.025 * (1.0 - velocity)) * (1.0 + self.chance.next());
            self.cents[n] = (2.0 + 6.0 * many) * self.chance.next();
            self.strong[n] = 1.0 + (0.02 + 0.13 * many) * self.chance.next();
        }
        self.count = count;
        self.begun = 0.0;
        self.freq = freq;
    }

    fn act(&mut self, voice: &Voice, params: &Params, i: usize, seconds: f32, rate: f32) {
        // Between two notes of a slur the lips let go for a moment.
        let speed = 12.0 * (voice.freq[i] / self.freq).log2().abs() / seconds;
        self.freq = voice.freq[i];
        self.slur += ((speed / 70.0).min(1.0) - self.slur) * (seconds / 0.012).min(1.0);
        let velocity = voice.velocity[i];
        // In dB for each kHz, the highs fall this fast at full force.
        let loudest = 14.0 * (2.5_f32 / 14.0).powf(params.blaze[i]);
        for n in 0..self.count {
            let now = self.begun - self.late[n];
            let blows = self.held && now >= 0.0;
            // A hard note starts with a punch.
            let punch = 1.0 + 0.25 * velocity * (-now.max(0.0) / 0.12).exp();
            let aim = if blows {
                velocity * self.strong[n] * punch * (1.0 - 0.45 * self.slur)
            } else {
                0.0
            };
            let time = if blows { 0.05 - 0.03 * velocity } else { 0.07 };
            self.effort[n] += (aim - self.effort[n]) * (1.0 - (-seconds / time).exp());
            self.open[n] += (self.effort[n] - self.open[n]) * (1.0 - (-seconds / 0.04).exp());
            if self.chance.next() > 0.995 {
                self.drifts_to[n] = self.chance.next();
            }
            self.drift[n] += (self.drifts_to[n] - self.drift[n]) * (seconds / 0.25);
            self.flutter[n] = (self.flutter[n]
                + (27.0 + 5.0 * self.strong[n]) * (1.0 + 0.25 * self.drift[n]) * seconds)
                .fract();
            let flutter = params.growl[i] * sine(self.flutter[n]);
            // The lips look for the note before they lock on it.
            let search = (-now.max(0.0) / 0.025).exp();
            let cents = self.cents[n] + 4.0 * self.drift[n]
                - search * (45.0 - 30.0 * sine(31.0 * now.max(0.0)))
                - if self.held { 0.0 } else { 25.0 }
                + 25.0 * flutter;
            let hz = voice.freq[i] * (cents / 1200.0).exp2();
            let alive = 1.0 + 0.05 * self.drift[n] + 0.4 * flutter;
            let open = (self.open[n].min(self.effort[n] + 0.1) * alive).clamp(0.0, 1.15);
            let falls = 38.0 * (loudest / 38.0).powf(open.powf(1.4));
            self.now.turn[n] = hz / rate;
            self.now.next[n] = gain(-falls * hz / 1000.0);
            // A low note has more overtones to share the same strength.
            self.now.level[n] = 0.08
                * (self.effort[n] * alive).max(0.0).powf(1.1)
                * (hz / 200.0 / self.count as f32).sqrt();
            self.now.rough[n] = (130.0 / hz).clamp(1.0, 3.0);
            self.now.breath[n] = 0.025 + 0.3 * search;
        }
    }

    fn sound(&mut self, from: &Moment, output: &mut Stereo, start: usize) {
        let count = self.count as f32;
        let gains: [Each; 2] = [-1.0, 1.0].map(|side| {
            std::array::from_fn(|n| {
                let seat = (n + self.index) % self.count;
                let place = 0.75 * ((2 * seat + 1) as f32 / count - 1.0);
                if n < self.count { ((1.0 + side * place) / 2.0).sqrt() } else { 0.0 }
            })
        });
        let to = &self.now;
        for i in 0..STEP {
            let along = (i + 1) as f32 / STEP as f32;
            let mut sums = [[0.0; PLAYERS]; 2];
            for n in 0..PLAYERS {
                let mut seed = self.seeds[n];
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                self.seeds[n] = seed;
                let noise = seed as i32 as f32 / i32::MAX as f32;
                let phase = self.phase[n] + to.turn[n] * (1.0 + 0.004 * to.rough[n] * self.beat[n]);
                let over = phase >= 1.0;
                self.phase[n] = if over { phase - 1.0 } else { phase };
                // No two beats of the lips are the same.
                self.beat[n] = if over { noise } else { self.beat[n] };
                // Every overtone at once, each weaker than the last by the same share.
                let next = mix(from.next[n], to.next[n], along);
                let (sin, cos) = (sine(0.5 * self.phase[n]), sine(0.5 * self.phase[n] + 0.25));
                let less = 1.0 - next;
                let wave = 2.0 * next * sin * cos / (less * less + 4.0 * next * sin * sin + 1e-9);
                self.air[n] += 0.3 * (noise - self.air[n]);
                let level = mix(from.level[n], to.level[n], along);
                let x = level
                    * ((1.0 + 0.025 * to.rough[n] * self.beat[n]) * wave
                        + to.breath[n] * self.air[n]);
                sums[0][n] = x * gains[0][n];
                sums[1][n] = x * gains[1][n];
            }
            for (output, sum) in output.iter_mut().zip(&sums) {
                output[start + i] += sum.iter().sum::<f32>();
            }
        }
    }
}
