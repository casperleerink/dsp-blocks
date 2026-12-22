use block::*;

block! {
    Pluck,
    about: "A plucked string: guitar, harp, bass, koto or, with a short decay, wood.",
    inputs: 0,
    params: {
        gate: 0.0 in 0.0..=1.0, on, "1 while the note is held";
        freq: 220.0 in 25.0..=8000.0, Hz, "Pitch";
        velocity: 0.8 in 0.0..=1.0, ratio, "How hard it is plucked: also brighter";
        bright: 0.5 in 0.0..=1.0, ratio, "From a soft thumb to a hard pick";
        decay: 3.0 in 0.02..=30.0, s, "How long the string rings";
        damp: 0.3 in 0.0..=1.0, ratio, "How much sooner the highs die than the lows";
        release: 0.2 in 0.005..=10.0, s, "How long it rings after the note is let go";
    }
}

struct Pluck {
    rate: f32,
    held: bool,
    string: Delay,
    lowpassed: f32,
    pick: Noise,
    /// Samples of the pick still to come.
    picking: f32,
    picked: f32,
    blocked: (f32, f32),
}

impl Pluck {
    fn new(rate: f32) -> Self {
        Self {
            rate,
            held: false,
            string: Delay::new(0.05, rate),
            lowpassed: 0.0,
            pick: Noise::new(7),
            picking: 0.0,
            picked: 0.0,
            blocked: (0.0, 0.0),
        }
    }

    fn process(&mut self, _inputs: &[Stereo; INPUTS], output: &mut Stereo, params: &Params) {
        for i in 0..FRAMES {
            let held = params.gate[i] > 0.5;
            let hz = params.freq[i];
            if held && !self.held {
                self.picking = self.rate / hz;
            }
            self.held = held;

            let hard = params.bright[i] * (0.4 + 0.6 * params.velocity[i]);
            let mut pick = 0.0;
            if self.picking > 0.0 {
                self.picking -= 1.0;
                pick = self.pick.next() * params.velocity[i];
            }
            self.picked +=
                (pick - self.picked) * glide_hz(200.0 + 14000.0 * hard * hard, self.rate);

            let damp = params.damp[i] * 0.7;
            let turn = std::f32::consts::TAU * hz / self.rate;
            // What the damping delays the pitch by, which the string is shorter by.
            let late = (damp * turn.sin()).atan2(1.0 - damp * turn.cos()) / turn;
            let ring = if held { params.decay[i] } else { params.release[i].min(params.decay[i]) };
            let back = 10f32.powf(-3.0 / (hz * ring));
            let string = self.string.read(self.rate / hz - late);
            self.lowpassed = mix(string, self.lowpassed, damp) + 1e-20;
            let sound = self.picked + self.lowpassed * back;
            self.string.write(sound);

            let blocked = sound - self.blocked.0 + 0.998 * self.blocked.1;
            self.blocked = (sound, blocked);
            output[0][i] = blocked * 1.1;
            output[1][i] = blocked * 1.1;
        }
    }
}
