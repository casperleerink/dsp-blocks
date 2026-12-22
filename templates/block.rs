use block::*;

block! {
    Tone,
    about: "A plain tone with a soft start and end.",
    inputs: 0,
    params: {
        gate: 0.0 in 0.0..=1.0, on, "1 while the note is held";
        freq: 440.0 in 20.0..=20000.0, Hz, "Pitch";
        velocity: 0.8 in 0.0..=1.0, ratio, "How hard the note is played";
    }
}

struct Tone {
    rate: f32,
    phase: f32,
    level: f32,
}

impl Tone {
    fn new(rate: f32) -> Self {
        Self { rate, phase: 0.0, level: 0.0 }
    }

    fn process(&mut self, _inputs: &[Stereo; INPUTS], output: &mut Stereo, params: &Params) {
        let soften = glide(0.02, self.rate);
        for i in 0..FRAMES {
            self.level += (params.gate[i] * params.velocity[i] - self.level) * soften;
            self.phase = (self.phase + params.freq[i] / self.rate).fract();
            let sound = (self.phase * std::f32::consts::TAU).sin() * self.level * 0.5;
            output[0][i] = sound;
            output[1][i] = sound;
        }
    }
}
