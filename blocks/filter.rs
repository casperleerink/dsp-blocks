use block::*;

block! {
    Filters,
    about: "A filter: lowpass as it stands; set low, band and high for a highpass, bandpass, notch or tone control.",
    inputs: 1,
    params: {
        cutoff: 1000.0 in 20.0..=20000.0, Hz, "Where it works";
        resonance: 0.0 in 0.0..=1.0, ratio, "Peak at the cutoff";
        low: 1.0 in -4.0..=4.0, ratio, "Level of what is below the cutoff";
        band: 0.0 in -4.0..=4.0, ratio, "Level of what is around it";
        high: 0.0 in -4.0..=4.0, ratio, "Level of what is above it";
    }
}

struct Filters {
    rate: f32,
    sides: [Filter; 2],
}

impl Filters {
    fn new(rate: f32) -> Self {
        Self { rate, sides: Default::default() }
    }

    fn process(&mut self, inputs: &[Stereo; INPUTS], output: &mut Stereo, params: &Params) {
        for i in 0..FRAMES {
            let tuning = Tuning::new(params.cutoff[i], params.resonance[i], self.rate);
            for (side, filter) in self.sides.iter_mut().enumerate() {
                let out = filter.next(inputs[0][side][i] + 1e-20, &tuning);
                output[side][i] = out.low * params.low[i]
                    + out.band * std::f32::consts::SQRT_2 * params.band[i]
                    + out.high * params.high[i];
            }
        }
    }
}
