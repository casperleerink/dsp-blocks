use block::*;

block! {
    Drum,
    about: "Drums and hits: a sine whose pitch falls, plus filtered noise. Kick, snare, hat, tom, zap or impact, by its settings.",
    inputs: 0,
    params: {
        gate: 0.0 in 0.0..=1.0, on, "Going to 1 starts the hit; its length does not matter";
        velocity: 0.8 in 0.0..=1.0, ratio, "How hard it is hit";
        freq: 50.0 in 10.0..=10000.0, Hz, "Pitch the tone falls to";
        tone: 1.0 in 0.0..=1.0, ratio, "Level of the tone";
        decay: 0.35 in 0.005..=10.0, s, "How long the tone rings";
        sweep: 2.5 in -6.0..=6.0, octaves, "How far above the pitch the tone starts";
        sweep_time: 0.06 in 0.001..=5.0, s, "How long the fall takes";
        noise: 0.0 in 0.0..=1.0, ratio, "Level of the noise";
        noise_freq: 5000.0 in 30.0..=18000.0, Hz, "Where the noise is loudest";
        noise_decay: 0.12 in 0.002..=10.0, s, "How long the noise rings";
        drive: 0.2 in 0.0..=1.0, ratio, "Punch and grit";
    }
}

struct Drum {
    rate: f32,
    held: bool,
    phase: f32,
    tone: f32,
    noise: f32,
    sweep: f32,
    rise: f32,
    sources: [Noise; 2],
    filters: [Filter; 2],
}

impl Drum {
    fn new(rate: f32) -> Self {
        Self {
            rate,
            held: false,
            phase: 0.0,
            tone: 0.0,
            noise: 0.0,
            sweep: 0.0,
            rise: 0.0,
            sources: [Noise::new(1), Noise::new(2)],
            filters: Default::default(),
        }
    }

    fn process(&mut self, _inputs: &[Stereo; INPUTS], output: &mut Stereo, params: &Params) {
        let tone_fall = glide(params.decay[0] / 5.0, self.rate);
        let noise_fall = glide(params.noise_decay[0] / 5.0, self.rate);
        let sweep_fall = glide(params.sweep_time[0] / 4.0, self.rate);
        let rise = glide(0.0005, self.rate);
        for i in 0..FRAMES {
            let held = params.gate[i] > 0.5;
            if held && !self.held {
                (self.phase, self.rise) = (0.0, 0.0);
                (self.tone, self.noise, self.sweep) = (1.0, 1.0, 1.0);
            }
            self.held = held;
            self.tone -= self.tone * tone_fall;
            self.noise -= self.noise * noise_fall;
            self.sweep -= self.sweep * sweep_fall;
            self.rise += (1.0 - self.rise) * rise;

            let hz = params.freq[i] * 2f32.powf(params.sweep[i] * self.sweep);
            self.phase = (self.phase + hz / self.rate).fract();
            let tone = (self.phase * std::f32::consts::TAU).sin() * self.tone * params.tone[i];
            let tuning = Tuning::new(params.noise_freq[i], 0.3, self.rate);
            let push = 1.0 + params.drive[i] * 8.0;
            let level = params.velocity[i] * self.rise * 0.8;
            for side in 0..2 {
                let filtered = self.filters[side].next(self.sources[side].next(), &tuning);
                let noise = (filtered.band + filtered.high * 0.5) * self.noise * params.noise[i];
                output[side][i] = ((tone + noise) * push).tanh() / push.tanh() * level;
            }
        }
    }
}
