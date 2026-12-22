use block::*;

block! {
    Synth,
    about: "Subtractive synth for bass, leads, pads and sweeps: saw, square, sine and noise into a 24 dB lowpass.",
    inputs: 0,
    params: {
        gate: 0.0 in 0.0..=1.0, on, "1 while the note is held";
        freq: 220.0 in 10.0..=20000.0, Hz, "Pitch";
        velocity: 0.8 in 0.0..=1.0, ratio, "How hard the note is played";
        saw: 1.0 in 0.0..=1.0, ratio, "Level of three saws, left, middle and right";
        detune: 8.0 in 0.0..=100.0, cents, "How far the outer saws are from the middle: wider and thicker";
        square: 0.0 in 0.0..=1.0, ratio, "Level of the square";
        width: 0.5 in 0.02..=0.98, ratio, "Pulse width of the square";
        sine: 0.0 in 0.0..=1.0, ratio, "Level of a sine at the pitch";
        sub: 0.0 in 0.0..=1.0, ratio, "Level of a sine an octave down";
        noise: 0.0 in 0.0..=1.0, ratio, "Level of white noise";
        cutoff: 4000.0 in 20.0..=20000.0, Hz, "Lowpass cutoff";
        resonance: 0.1 in 0.0..=1.0, ratio, "Peak at the cutoff";
        sweep: 0.0 in -8.0..=8.0, octaves, "How far above the cutoff each note starts";
        sweep_time: 0.2 in 0.001..=10.0, s, "How long that takes to fall back";
        attack: 0.005 in 0.0005..=20.0, s, "Fade in of a note";
        decay: 0.2 in 0.001..=20.0, s, "Fall from the top to the sustain";
        sustain: 0.7 in 0.0..=1.0, ratio, "Level while held";
        release: 0.15 in 0.001..=20.0, s, "Fade out after the note";
    }
}

struct Synth {
    rate: f32,
    saws: [f32; 3],
    square: f32,
    sub: f32,
    noise: Noise,
    filters: [[Filter; 2]; 2],
    held: bool,
    attacking: bool,
    level: f32,
    sweep: f32,
}

/// Rounds the jump of a saw or square at `phase` 0, so it does not alias.
fn round_jump(phase: f32, step: f32) -> f32 {
    if phase < step {
        let t = phase / step;
        t + t - t * t - 1.0
    } else if phase > 1.0 - step {
        let t = (phase - 1.0) / step;
        t * t + t + t + 1.0
    } else {
        0.0
    }
}

fn turn(phase: &mut f32, step: f32) -> f32 {
    *phase += step;
    *phase -= phase.floor();
    *phase
}

fn sine(phase: f32) -> f32 {
    (phase * std::f32::consts::TAU).sin()
}

impl Synth {
    fn new(rate: f32) -> Self {
        Self {
            rate,
            saws: [0.0, 0.37, 0.71],
            square: 0.0,
            sub: 0.0,
            noise: Noise::new(1),
            filters: Default::default(),
            held: false,
            attacking: false,
            level: 0.0,
            sweep: 0.0,
        }
    }

    fn process(&mut self, _inputs: &[Stereo; INPUTS], output: &mut Stereo, params: &Params) {
        let apart = 2f32.powf(params.detune[0] / 1200.0);
        let ratios = [1.0 / apart, 1.0, apart];
        let attack = 1.0 / (params.attack[0] * self.rate);
        // The times are how long a stage takes, a one-pole's four time constants.
        let decay = glide(params.decay[0] / 4.0, self.rate);
        let release = glide(params.release[0] / 4.0, self.rate);
        let sweep_fall = glide(params.sweep_time[0] / 4.0, self.rate);

        for i in 0..FRAMES {
            let held = params.gate[i] > 0.5;
            if held && !self.held {
                self.attacking = true;
                self.sweep = 1.0;
            }
            self.held = held;
            if !held {
                self.attacking = false;
                self.level -= self.level * release;
            } else if self.attacking {
                self.level += attack;
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.attacking = false;
                }
            } else {
                self.level += (params.sustain[i] - self.level) * decay;
            }
            self.sweep -= self.sweep * sweep_fall;

            let step = (params.freq[i] / self.rate).min(0.45);
            let mut saws = [0.0; 3];
            for ((saw, phase), ratio) in saws.iter_mut().zip(&mut self.saws).zip(ratios) {
                let step = (step * ratio).min(0.49);
                let phase = turn(phase, step);
                *saw = (2.0 * phase - 1.0 - round_jump(phase, step)) * params.saw[i];
            }
            let phase = turn(&mut self.square, step);
            let width = params.width[i];
            let fall = (phase + 1.0 - width).fract();
            let square = if phase < width { 1.0 } else { -1.0 } + round_jump(phase, step)
                - round_jump(fall, step)
                - (2.0 * width - 1.0);
            let sub = sine(turn(&mut self.sub, step * 0.5));
            // The sub turns once in two turns of the pitch.
            let middle = saws[1] * 0.7
                + square * params.square[i]
                + sine(phase) * params.sine[i]
                + sub * params.sub[i]
                + self.noise.next() * params.noise[i];
            let sides = [saws[0] * 0.7 + saws[2] * 0.2, saws[2] * 0.7 + saws[0] * 0.2];

            let cutoff = params.cutoff[i] * 2f32.powf(params.sweep[i] * self.sweep);
            let first = Tuning::new(cutoff, params.resonance[i], self.rate);
            let second = Tuning::new(cutoff, 0.0, self.rate);
            let level = self.level * params.velocity[i] * 0.3;
            for (side, filters) in self.filters.iter_mut().enumerate() {
                let once = filters[0].next(middle + sides[side], &first).low;
                output[side][i] = filters[1].next(once, &second).low * level;
            }
        }
    }
}
