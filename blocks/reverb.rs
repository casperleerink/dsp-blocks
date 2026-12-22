use block::*;

block! {
    Reverb,
    about: "A smooth space, from a small room to an endless hall.",
    inputs: 1,
    params: {
        decay: 2.0 in 0.05..=60.0, s, "How long it rings";
        size: 0.5 in 0.0..=1.0, ratio, "From a closet to a cathedral";
        damp: 6000.0 in 200.0..=20000.0, Hz, "Highs above this die sooner: lower is softer and darker";
        predelay: 0.01 in 0.0..=0.5, s, "Before it starts, which keeps the dry sound clear";
        width: 1.0 in 0.0..=1.0, ratio, "From mono to wide";
        mix: 0.25 in 0.0..=1.0, ratio, "From only the dry sound to only the space";
    }
}

const LINES: usize = 8;
/// The seconds of each line at size 0.5, with no common factor so no pitch stands out.
const TIMES: [f32; LINES] = [0.0317, 0.0371, 0.0413, 0.0479, 0.0533, 0.0611, 0.0679, 0.0737];
const DIFFUSERS: [[f32; 4]; 2] =
    [[0.0047, 0.0036, 0.0127, 0.0093], [0.0051, 0.0033, 0.0119, 0.0101]];

struct Diffuser {
    line: Delay,
    samples: f32,
}

impl Diffuser {
    fn next(&mut self, x: f32) -> f32 {
        let old = self.line.read(self.samples);
        let new = x - old * 0.6;
        self.line.write(new);
        old + new * 0.6
    }
}

struct Reverb {
    rate: f32,
    before: [Delay; 2],
    diffusers: [Vec<Diffuser>; 2],
    lines: [Delay; LINES],
    damped: [f32; LINES],
    wander: f32,
    scale: Option<f32>,
}

impl Reverb {
    fn new(rate: f32) -> Self {
        Self {
            rate,
            before: [Delay::new(0.5, rate), Delay::new(0.5, rate)],
            diffusers: DIFFUSERS.map(|side| {
                (side.iter())
                    .map(|&s| Diffuser { line: Delay::new(s, rate), samples: (s * rate).round() })
                    .collect()
            }),
            lines: TIMES.map(|seconds| Delay::new(seconds * 2.2, rate)),
            damped: [0.0; LINES],
            wander: 0.0,
            scale: None,
        }
    }

    fn process(&mut self, inputs: &[Stereo; INPUTS], output: &mut Stereo, params: &Params) {
        let target = 0.25 * 8f32.powf(params.size[0]);
        let scale = *self.scale.get_or_insert(target);
        let scale_step = (target - scale) * 0.05 / FRAMES as f32;
        let damp = glide_hz(params.damp[0], self.rate);
        let back = TIMES.map(|seconds| 10f32.powf(-3.0 * seconds * target / params.decay[0]));
        // Each line drifts by a fraction of a millisecond, so a long tail does not ring.
        self.wander = (self.wander + 0.7 * FRAMES as f32 / self.rate).fract();
        let drift: [f32; LINES] = std::array::from_fn(|line| {
            let turn = |wander: f32| {
                let phase = wander + line as f32 / LINES as f32;
                (phase * std::f32::consts::TAU).sin() * 0.0002 * self.rate
            };
            turn(self.wander)
        });
        let next_wander = 0.7 * FRAMES as f32 / self.rate;
        let drift_step: [f32; LINES] = std::array::from_fn(|line| {
            let phase = self.wander + next_wander + line as f32 / LINES as f32;
            let next = (phase * std::f32::consts::TAU).sin() * 0.0002 * self.rate;
            (next - drift[line]) / FRAMES as f32
        });

        for i in 0..FRAMES {
            let scale = scale + scale_step * i as f32;
            let predelay = params.predelay[i] * self.rate + 2.0;
            let mut into = [0.0; 2];
            for side in 0..2 {
                self.before[side].write(inputs[0][side][i] + 1e-20);
                into[side] = self.before[side].read(predelay);
                for diffuser in &mut self.diffusers[side] {
                    into[side] = diffuser.next(into[side]);
                }
            }

            let mut taps = [0.0; LINES];
            for line in 0..LINES {
                let samples =
                    TIMES[line] * scale * self.rate + drift[line] + drift_step[line] * i as f32;
                let read = self.lines[line].read(samples);
                self.damped[line] += (read - self.damped[line]) * damp;
                taps[line] = self.damped[line] * back[line];
            }
            let wet = [
                (taps[0] - taps[2] + taps[4] - taps[6]) * 0.7,
                (taps[1] - taps[3] + taps[5] - taps[7]) * 0.7,
            ];
            // A Hadamard matrix: every line feeds every other, and the energy stays.
            let mut half = LINES / 2;
            while half > 0 {
                for start in (0..LINES).step_by(half * 2) {
                    for a in start..start + half {
                        (taps[a], taps[a + half]) =
                            (taps[a] + taps[a + half], taps[a] - taps[a + half]);
                    }
                }
                half /= 2;
            }
            for line in 0..LINES {
                self.lines[line].write(into[line % 2] * 0.5 + taps[line] * (1.0 / 8f32.sqrt()));
            }

            let middle = (wet[0] + wet[1]) * 0.5;
            for side in 0..2 {
                let wet = mix(middle, wet[side], params.width[i]);
                output[side][i] = mix(inputs[0][side][i], wet, params.mix[i]);
            }
        }
        self.scale = Some(scale + scale_step * FRAMES as f32);
    }
}
