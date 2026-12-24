use block::*;

block! {
    Throat,
    about: "Low throat singers, one man or a group, who chant a single line. Notes that touch slide into each other; a gap is a new breath. Best from A1 to A2. Give each note a vowel and a mouth, and it is a syllable.",
    inputs: 0,
    voices: 2,
    params: {
        singers: 8.0 in 1.0..=12.0, count, "How many";
        apart: 1.0 in 0.0..=1.0, ratio, "How much each is someone else: his body, timing and vowels, and when he skips a phrase to breathe";
        rasp: 0.5 in 0.0..=1.0, ratio, "How rough he gets when he pushes, so with velocity. Soft notes stay clean";
        vowel: 1.6 in 0.0..=4.0, vowel, "0 u, 1 o, 2 a, 3 e, 4 i. Move it within a long note: [[0,0],[0.8,2],[2,1]]";
        mouth: 1.0 in -1.0..=1.0, ratio, "1 open, 0 closed as in m, -1 shut. [[0,0],[0.09,0],[0.17,1]] says ma, [[0,-1],[0.05,-1],[0.08,1]] says ba";
        size: 1.0 in 0.6..=1.5, ratio, "The body: 1 a big man, 0.8 a woman, 1.4 a giant";
        vibrato: 14.0 in 0.0..=100.0, cents, "At its widest, on long notes";
        inhale: 0.0 in 0.0..=1.0, ratio, "How loud he breathes in after a phrase. For one singer, up close";
    }
}

/// How often the line is read. Everything a body does is slower than this.
const STEP: usize = 32;
const SINGERS: usize = 12;
/// The most a singer is behind the line, in steps.
const BEHIND: usize = 1024;

/// u, o, a, e, i: the way the mouth opens and then widens. Hz of the five resonances.
const VOWELS: [[f32; 5]; 5] = [
    [304.0, 720.0, 2160.0, 2800.0, 3920.0],
    [448.0, 768.0, 2200.0, 2840.0, 3920.0],
    [688.0, 1080.0, 2280.0, 2920.0, 3960.0],
    [480.0, 1680.0, 2360.0, 2960.0, 4000.0],
    [272.0, 2080.0, 2600.0, 3120.0, 4040.0],
];
const WIDTHS: [f32; 5] = [85.0, 100.0, 140.0, 210.0, 320.0];
/// How strongly each resonance sounds, relaxed and pushed. Their signs alternate, as in a tube.
const LEVELS: [[f32; 2]; 5] = [[1.0, 1.0], [-0.55, -0.9], [0.3, 1.15], [-0.22, -1.0], [0.15, 0.6]];
/// What passes the throat without a resonance, relaxed and pushed.
const PAST: [f32; 2] = [0.013, 0.038];

/// The line at one moment.
#[derive(Clone, Copy, Default)]
struct Moment {
    held: bool,
    /// Counts the notes, so a singer knows a new one.
    note: u32,
    /// The note began while the one before was still held.
    slides: bool,
    /// In semitones.
    key: f32,
    velocity: f32,
    vowel: f32,
    mouth: f32,
}

struct Throat {
    rate: f32,
    gates: [bool; 2],
    playing: usize,
    now: Moment,
    line: [Moment; BEHIND],
    /// Counts the steps.
    at: usize,
    singers: [Singer; SINGERS],
}

struct Singer {
    index: usize,
    chance: Noise,
    /// Their own, as rounding can move a beat by a sample, which may change nothing else.
    cords: Noise,
    // The body, which stays.
    size: f32,
    cents: f32,
    rasp: f32,
    dark: f32,
    late: f32,
    pitch_wander: Wander,
    level_wander: Wander,
    mouth_wander: Wander,
    rasp_wander: Wander,
    vibrato_wander: Wander,
    // This phrase.
    phrases: usize,
    sings: bool,
    /// How many steps he is behind the line.
    behind: usize,
    waits: usize,
    note: u32,
    begun: f32,
    held: f32,
    /// Seconds since the line let go, and how long he goes on.
    after: f32,
    goes_on: f32,
    scoop: f32,
    settles: f32,
    vowel: f32,
    before: f32,
    slides: bool,
    // The sound.
    effort: f32,
    vibrato: f32,
    controls: Option<[f32; 5]>,
    phase: f32,
    tilted: f32,
    beat: u32,
    beats: u32,
    stays: i32,
    cycle_length: f32,
    cycle_level: f32,
    resonances: [Resonance; 5],
    gasp: f32,
    gasp_length: f32,
    gasps: [Filter; 3],
}

/// A value that wanders between -1 and 1.
struct Wander {
    hz: f32,
    from: f32,
    to: f32,
    at: f32,
}

impl Wander {
    fn new(hz: f32, chance: &mut Noise) -> Self {
        Self { hz, from: chance.next(), to: chance.next(), at: 0.0 }
    }

    fn next(&mut self, seconds: f32, chance: &mut Noise) -> f32 {
        self.at += self.hz * seconds;
        if self.at >= 1.0 {
            self.at -= 1.0;
            self.from = std::mem::replace(&mut self.to, chance.next());
        }
        mix(self.from, self.to, smooth(0.0, 1.0, self.at))
    }
}

/// A band around one resonance, 1 at its top, that moves with every sample.
#[derive(Clone, Copy, Default)]
struct Resonance {
    /// Tangent, width and level, and how far each moves in a sample.
    now: [f32; 3],
    step: [f32; 3],
    begun: bool,
    a: f32,
    b: f32,
}

impl Resonance {
    fn tune(&mut self, hz: f32, width: f32, level: f32, rate: f32) {
        let hz = hz.min(0.45 * rate);
        let to = [(std::f32::consts::PI * hz / rate).tan(), width / hz, level];
        if !std::mem::replace(&mut self.begun, true) {
            self.now = to;
        }
        self.step = std::array::from_fn(|i| (to[i] - self.now[i]) / STEP as f32);
    }

    fn next(&mut self, x: f32) -> f32 {
        self.now.iter_mut().zip(self.step).for_each(|(now, step)| *now += step);
        let [g, k, level] = self.now;
        let high = (x - (k + g) * self.a - self.b) / (1.0 + g * (g + k));
        let band = g * high + self.a;
        let low = g * band + self.b;
        self.a = g * high + band;
        self.b = g * band + low;
        band * k * level
    }
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let x = ((x - from) / (to - from)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

impl Throat {
    fn new(rate: f32) -> Self {
        Self {
            rate,
            gates: [false; 2],
            playing: 0,
            now: Moment::default(),
            line: [Moment::default(); BEHIND],
            at: 0,
            singers: std::array::from_fn(Singer::new),
        }
    }

    /// Reads where the line is: the note that began last, of those that are held.
    fn listen(&mut self, i: usize, params: &Params) {
        let was_held = self.now.held;
        let gates = params.voices.each_ref().map(|voice| voice.gate[i] > 0.5);
        for (index, gate) in gates.into_iter().enumerate() {
            if gate && !self.gates[index] {
                self.playing = index;
                self.now.note += 1;
                self.now.slides = was_held;
            }
        }
        self.gates = gates;
        let voice = &params.voices[self.playing];
        self.now.held = gates.contains(&true);
        self.now.key = 69.0 + 12.0 * (voice.freq[i].max(5.0) / 440.0).log2();
        self.now.velocity = voice.velocity[i];
        self.now.vowel = params.vowel[i];
        self.now.mouth = params.mouth[i];
        self.at += 1;
        self.line[self.at % BEHIND] = self.now;
    }

    fn process(&mut self, _: &[Stereo; INPUTS], output: &mut Stereo, params: &Params) {
        *output = [[0.0; FRAMES]; 2];
        for start in (0..FRAMES).step_by(STEP) {
            self.listen(start, params);
            let count = params.singers[start].round().clamp(1.0, SINGERS as f32);
            for (index, singer) in self.singers.iter_mut().take(count as usize).enumerate() {
                let Some(sound) =
                    singer.step(&self.line, self.at, count as usize, start, params, self.rate)
                else {
                    continue;
                };
                let place = 0.8 * ((2 * index + 1) as f32 / count - 1.0);
                for (side, output) in [-1.0, 1.0].into_iter().zip(output.iter_mut()) {
                    let gain = 2.4 * ((1.0 + side * place) / 2.0).sqrt() / count.sqrt();
                    for (out, x) in output[start..].iter_mut().zip(&sound) {
                        *out += gain * x;
                    }
                }
            }
        }
    }
}

impl Singer {
    fn new(index: usize) -> Self {
        let mut chance = Noise::new(index as u32 * 7717 + 61);
        let mut wander = |hz| Wander::new(hz, &mut chance);
        let [pitch_wander, level_wander, mouth_wander, rasp_wander, vibrato_wander] =
            [2.3, 3.1, 1.3, 1.9, 0.9].map(&mut wander);
        Self {
            index,
            size: chance.next(),
            cents: chance.next(),
            rasp: chance.next(),
            dark: chance.next(),
            late: 0.5 + 0.5 * chance.next(),
            pitch_wander,
            level_wander,
            mouth_wander,
            rasp_wander,
            vibrato_wander,
            chance,
            cords: Noise::new(index as u32 * 7717 + 62),
            phrases: 0,
            sings: false,
            behind: 0,
            waits: 0,
            note: 0,
            begun: 0.0,
            held: 0.0,
            after: 0.0,
            goes_on: 0.0,
            scoop: 0.0,
            settles: 0.1,
            vowel: 0.0,
            before: 0.0,
            slides: false,
            effort: 0.0,
            vibrato: 0.0,
            controls: None,
            phase: 0.0,
            tilted: 0.0,
            beat: 0,
            beats: 2,
            stays: 12,
            cycle_length: 1.0,
            cycle_level: 1.0,
            resonances: [Resonance::default(); 5],
            gasp: f32::INFINITY,
            gasp_length: 0.4,
            gasps: [Filter::default(); 3],
        }
    }

    /// Follows the line in his own time, and gives the next samples if he makes any sound.
    fn step(
        &mut self,
        line: &[Moment; BEHIND],
        at: usize,
        count: usize,
        i: usize,
        params: &Params,
        rate: f32,
    ) -> Option<[f32; STEP]> {
        let seconds = STEP as f32 / rate;
        let apart = params.apart[i];
        let group = count > 1;
        if self.waits > 0 {
            self.waits -= 1;
            self.behind += 1;
        }
        // Between phrases he catches up, but not past the start of the next one.
        let usual = if group { (0.08 * apart * self.late / seconds) as usize } else { 0 };
        let read = |behind: usize| line[(at + BEHIND - behind.min(BEHIND - 1)) % BEHIND];
        while !self.sings
            && self.waits == 0
            && self.behind > usual
            && read(self.behind).note == self.note
        {
            self.behind -= 1;
        }
        self.behind = self.behind.max(if self.sings { 0 } else { usual.min(self.behind + 1) });
        let moment = read(self.behind);

        if moment.note != self.note && moment.held && self.waits == 0 {
            if self.sings && moment.slides {
                self.note = moment.note;
                self.held = 0.0;
                self.slides = true;
            } else {
                self.begin(&moment, count, apart, seconds);
            }
        }
        let gasp = self.gasp(params.inhale[i], seconds, rate);
        if !self.sings || self.waits > 0 {
            return gasp;
        }
        let mut sound = self.sing(&moment, i, params, group, rate);
        if let Some(gasp) = gasp {
            sound.iter_mut().zip(gasp).for_each(|(sum, x)| *sum += x);
        }
        self.begun += seconds;
        self.held += seconds;
        if !moment.held {
            self.after += seconds;
            if self.after > self.goes_on + 0.5 {
                self.sings = false;
                self.gasp = 0.0;
            }
        }
        Some(sound)
    }

    /// Never two phrases the same: he comes in, bends up and lets go in his own time.
    fn begin(&mut self, moment: &Moment, count: usize, apart: f32, seconds: f32) {
        let chance = &mut self.chance;
        self.note = moment.note;
        self.phrases += 1;
        // Now and then someone needs a breath while the others go on.
        self.sings =
            count == 1 || self.phrases % count == self.index || chance.next() < 1.0 - 0.35 * apart;
        self.waits = if count > 1 {
            (0.09 * apart * (0.5 + 0.5 * chance.next()) / seconds) as usize
        } else {
            0
        };
        self.goes_on = if count > 1 { 0.06 * apart * (1.0 + chance.next()) } else { 0.0 };
        self.scoop = 0.18 + apart * (0.3 + 0.45 * (1.0 + chance.next()));
        self.settles = 0.07 + 0.1 * (1.0 + chance.next());
        self.vowel = 0.3 * apart * chance.next();
        (self.begun, self.held, self.after) = (0.0, 0.0, 0.0);
        (self.before, self.slides) = (moment.key, false);
        self.effort = moment.velocity;
        self.controls = None;
        self.resonances = [Resonance::default(); 5];
        self.phase = 0.0;
        self.tilted = 0.0;
        self.gasp = f32::INFINITY;
    }

    fn sing(
        &mut self,
        moment: &Moment,
        i: usize,
        params: &Params,
        group: bool,
        rate: f32,
    ) -> [f32; STEP] {
        let apart = params.apart[i];
        let seconds = STEP as f32 / rate;
        let (begun, held) = (self.begun, self.held);
        let ending = smooth(self.goes_on - 0.02, self.goes_on + 0.16, self.after - 1e-4)
            * f32::from(u8::from(!moment.held));

        // Leans into a note that turns out to be long, then lets go of it a little.
        let lean = 1.0 - 0.12 * smooth(0.05, 0.3, held) + 0.26 * smooth(0.35, 1.2, held)
            - 0.18 * smooth(1.3, 2.8, held);
        self.effort += (moment.velocity * lean - self.effort) * (seconds / 0.035).min(1.0);
        let (mut key, mut dip) = (moment.key, 0.0);
        if self.slides {
            // A wider step takes longer.
            let time = 0.045 + 0.007 * (moment.key - self.before).abs().min(9.0);
            key = mix(self.before, moment.key, smooth(0.0, time, held));
            dip = smooth(0.0, 0.02, held) * (1.0 - smooth(0.03, 0.12, held));
            if held > time {
                self.before = moment.key;
            }
        } else {
            self.before = moment.key;
        }

        // There soon after the note, widest where it leans in, and gone with it.
        let depth = smooth(0.14, 0.6, held)
            * (1.0 - 0.65 * smooth(1.0, 2.2, held))
            * (0.35 + 0.8 * self.effort);
        let chance = &mut self.chance;
        let wobble = self.vibrato_wander.next(seconds, chance);
        self.vibrato = (self.vibrato + (5.0 + 0.4 * depth + 0.35 * wobble) * seconds).fract();
        let vibrato = (std::f32::consts::TAU * self.vibrato).sin() * depth * params.vibrato[i];

        let effort = (self.effort
            * (1.0 - 0.5 * ending)
            * (1.0 + 0.05 * self.level_wander.next(seconds, chance)))
        .clamp(0.02, 1.2);
        let cents = if apart > 0.0 { self.cents * (11.0 + 12.0 * apart) } else { 0.0 };
        let key = key + (vibrato + cents) / 100.0 + 0.13 * self.pitch_wander.next(seconds, chance)
            - 0.7 * ending
            - self.scoop * (1.0 - smooth(0.0, self.settles, begun));
        let hz = 440.0 * ((key - 69.0) / 12.0).exp2();
        // The cords start loose and end loose: breath first, then the tone.
        let press = (effort * smooth(-0.03, 0.09, begun) * (1.0 - 0.8 * ending)).min(1.0);
        let closed = 1.0 - moment.mouth.clamp(0.0, 1.0);
        let push = 0.9 * (self.effort - 0.6);
        let level = smooth(0.0, 0.05, begun)
            * (1.0 - ending)
            * mix(1.0, 0.45, closed)
            * (1.0 + moment.mouth.min(0.0))
            * (0.8 * (1.0 + push / 0.6)).max(0.04)
            * gain(0.0005 * vibrato * 100.0 - 2.0 * dip);
        let open = mix(0.85, 0.42, press);
        let tilt =
            585.0 * (0.4 * apart * self.dark).exp() * (press * 3.4).exp2() * mix(1.0, 0.3, closed);
        let air = 0.045 * (1.3 - 0.8 * press);
        let controls = [hz, level, open, tilt, air];
        let from = self.controls.replace(controls).unwrap_or(controls);

        let vowel = moment.vowel
            + (0.08 + 0.12 * apart) * self.mouth_wander.next(seconds, chance)
            + self.vowel;
        let vowel = mix(vowel, 0.0, closed).clamp(0.0, 4.0);
        let index = (vowel as usize).min(3);
        let size = (0.14 * apart * self.size).exp() / params.size[i];
        for (number, resonance) in self.resonances.iter_mut().enumerate() {
            let [one, two] = [VOWELS[index][number], VOWELS[index + 1][number]];
            let mut hz_now = one * (two / one).powf(vowel - index as f32) * size;
            if number == 0 {
                hz_now = hz_now.max(1.02 * hz);
            }
            // Pushed, the upper three close up: the ring that carries over an orchestra.
            if number >= 2 {
                let ring = 2520.0 * size + 380.0 * (number as f32 - 2.0) - 300.0;
                hz_now = mix(hz_now, ring, 0.55 * press);
            }
            let width = WIDTHS[number] * mix(1.6, 1.1, press);
            resonance.tune(hz_now, width, mix(LEVELS[number][0], LEVELS[number][1], press), rate);
        }

        // The rasp is what pushing does. He also creaks a little as he starts and ends.
        let rasp = params.rasp[i] * if group { 1.0 + 0.45 * apart * self.rasp } else { 1.0 };
        let creak = rasp * apart * (0.35 * (1.0 - smooth(0.02, 0.18, begun)) + 0.25 * ending);
        let comes = 1.0 + 0.55 * apart * self.rasp_wander.next(seconds, chance);
        let growl =
            (rasp * mix(0.12, 1.2, smooth(0.35, 1.0, press)) * comes + creak).clamp(0.0, 1.0);
        let rough = 0.009 + 0.0135 * apart * growl;
        let past = (1.0 - closed) * mix(PAST[0], PAST[1], press);

        std::array::from_fn(|sample| {
            let along = (sample + 1) as f32 / STEP as f32;
            let [hz, level, open, tilt, air] =
                std::array::from_fn(|n| mix(from[n], controls[n], along));
            let step = (hz * self.cycle_length / rate).min(0.4);
            self.phase += step;
            if self.phase >= 1.0 {
                self.phase -= 1.0;
                self.beat = (self.beat + 1) % self.beats;
                self.stays -= 1;
                if self.stays < 0 {
                    // A rasp slips: mostly every second beat of the cords is weak, at times two of three.
                    self.beats = if self.cords.next() < 1.0 - 0.6 * apart * growl { 2 } else { 3 };
                    self.stays = (50.0 + 38.0 * self.cords.next()) as i32;
                }
                let weak = f32::from(u8::from(self.beat != 0));
                // No two beats of the cords are the same.
                self.cycle_length =
                    1.0 + rough * self.cords.next() + growl * 0.05 * (2.0 * weak - 1.0);
                self.cycle_level =
                    1.0 + (0.075 + 0.1 * apart * growl) * self.cords.next() - 0.75 * growl * weak;
            }
            let (mut pulse, mut flow) = (0.0, 0.0);
            if self.phase < open {
                let x = self.phase / open;
                pulse = 2.0 * x - 3.0 * x * x;
                flow = 6.75 * x * x * (1.0 - x);
            }
            // The cords slap shut: a corner that folds back into the highs unless it is rounded.
            let shut = (self.phase - open) / step;
            if shut.abs() < 1.0 {
                pulse += 0.5 * (1.0 - shut.abs()).powi(2) * if shut < 0.0 { 1.0 } else { -1.0 };
            }
            let noise =
                chance.next() * air * (0.25 + flow) * 1.6 * (1.0 + 1.5 * apart * growl * flow);
            self.tilted +=
                glide_hz(tilt.min(0.4 * rate), rate) * (pulse * self.cycle_level - self.tilted);
            let x = level * (self.tilted + noise);
            past * x + self.resonances.iter_mut().map(|resonance| resonance.next(x)).sum::<f32>()
        })
    }

    /// The breath after a phrase: it swells, and stops short.
    fn gasp(&mut self, inhale: f32, seconds: f32, rate: f32) -> Option<[f32; STEP]> {
        if self.gasp == 0.0 {
            self.gasp_length = 0.32 + 0.12 * self.chance.next();
        }
        self.gasp += seconds;
        let along = self.gasp / self.gasp_length;
        if inhale <= 0.0 || along > 1.0 {
            return None;
        }
        let level = 0.06 * inhale * smooth(0.0, 0.7, along) * (1.0 - smooth(0.82, 0.99, along));
        let bands = [500.0, 850.0, 2400.0].map(|hz| Tuning::new(hz, 0.7, rate));
        Some(std::array::from_fn(|_| {
            let x = level * self.chance.next();
            self.gasps.iter_mut().zip(&bands).map(|(filter, band)| filter.next(x, band).band).sum()
        }))
    }
}
