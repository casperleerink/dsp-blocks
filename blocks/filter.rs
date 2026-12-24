use block::*;

block! {
    Sweep,
    about: "Takes away what is above or below a point, and moves it while the sound plays. As the ladder of an old analog synth, which warms what goes through it, or clean.",
    inputs: 1,
    latency_ms: 1,
    params: {
        cutoff: 1000.0 in 20.0..=20000.0, Hz, "Where it starts to cut, by 24 dB per octave. Sweep it: 0:200,4:3000";
        resonance: 0.2 in 0.0..=1.0, ratio, "A peak at the cutoff: 0.5 is a voice of its own, and from 0.95 the ladder sings by itself";
        kind: 0.0 in 0.0..=2.0, kind, "0 keeps the lows, 1 a band, 2 the highs";
        analog: 1.0 in 0.0..=1.0, on, "1 the ladder, 0 clean: only cuts and adds nothing";
        drive: 0.0 in -12.0..=36.0, dB, "How hard the ladder is pushed, at about the same loudness: 6 is warm, 12 growls, 24 tears";
    }
}

/// How often the settings are read.
const STEP: usize = 8;

struct Sweep {
    rate: f32,
    chance: Noise,
    sides: [Side; 2],
}

struct Side {
    late: Delay,
    clean: [Filter; 2],
    ladder: Ladder,
    oversampled: Oversampled,
    /// In cents. No two of the old filters agreed, and none stood still.
    off: f32,
    drift: f32,
    drifts_to: f32,
}

impl Sweep {
    fn new(rate: f32) -> Self {
        let mut chance = Noise::new(5);
        let sides = std::array::from_fn(|_| Side {
            late: Delay::new(0.002, rate),
            clean: Default::default(),
            ladder: Ladder::default(),
            oversampled: Oversampled::default(),
            off: 12.0 * chance.next(),
            drift: 0.0,
            drifts_to: 0.0,
        });
        Self { rate, chance, sides }
    }

    fn process(&mut self, inputs: &[Stereo; INPUTS], output: &mut Stereo, params: &Params) {
        let late = (0.001 * self.rate).round();
        let drifts = glide(1.8, self.rate / STEP as f32);
        for (n, side) in self.sides.iter_mut().enumerate() {
            if self.chance.next() > 0.998 {
                side.drifts_to = 18.0 * self.chance.next();
            }
            for start in (0..FRAMES).step_by(STEP) {
                side.drift += drifts * (side.drifts_to - side.drift);
                let (cutoff, resonance) = (params.cutoff[start], params.resonance[start]);
                let kind = params.kind[start];
                let part = |out: Filtered| {
                    out.low * (1.0 - kind).max(0.0)
                        + out.band * (1.0 - (kind - 1.0).abs())
                        + out.high * (kind - 1.0).max(0.0)
                };
                let sound = inputs[0][n][start..].iter().zip(&mut output[n][start..]).take(STEP);
                if params.analog[start] > 0.5 {
                    let hz = cutoff * ((side.off + side.drift) / 1200.0).exp2();
                    let tuning = Tuning::new(hz, resonance, Oversampled::TIMES as f32 * self.rate);
                    let push = 1.4 * gain(params.drive[start]);
                    // Pushing it changes the colour, not how loud a middling sound is.
                    let level = 0.25 / (0.25 * push).tanh();
                    let mut bend = |x| level * part(side.ladder.next(push * x, &tuning));
                    for (x, out) in sound {
                        side.late.write(*x);
                        let x = side.late.read(late - Oversampled::LATE as f32 + 1.0);
                        *out = side.oversampled.next(x, &mut bend);
                    }
                } else {
                    let peak = 28.0_f32.powf(resonance);
                    let sections = [peak, 1.0]
                        .map(|peak| (Tuning::new(cutoff, 1.0 - 1.0 / peak, self.rate), peak));
                    for (x, out) in sound {
                        side.late.write(*x);
                        *out = side.late.read(late + 1.0);
                        for (filter, (tuning, peak)) in side.clean.iter_mut().zip(&sections) {
                            let Filtered { low, band, high } = filter.next(*out, tuning);
                            // The rest gives way to half of the peak, as in the ladder.
                            let level = 1.0 / peak.sqrt();
                            let band = band * std::f32::consts::SQRT_2 / peak;
                            *out = part(Filtered { low: low * level, band, high: high * level });
                        }
                    }
                }
            }
        }
    }
}
