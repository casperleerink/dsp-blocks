use block::*;

block! {
    Compressor,
    about: "Evens out loud and quiet. With a second sound as its key it ducks: a bass that makes room for the kick.",
    inputs: 2,
    params: {
        threshold: -18.0 in -60.0..=0.0, dB, "Turns down what is louder than this";
        ratio: 4.0 in 1.0..=50.0, ratio, "How strongly";
        attack: 0.01 in 0.0001..=1.0, s, "How fast it turns down: slower lets hits through";
        release: 0.12 in 0.005..=5.0, s, "How fast it comes back";
        makeup: 0.0 in -24.0..=36.0, dB, "Level after it";
        key: 0.0 in 0.0..=1.0, ratio, "0 listens to the sound itself, 1 to the second input";
        mix: 1.0 in 0.0..=1.0, ratio, "From the dry sound to the compressed one";
    }
}

struct Compressor {
    rate: f32,
    /// How far it is turned down, in dB.
    down: f32,
}

const KNEE: f32 = 6.0;

impl Compressor {
    fn new(rate: f32) -> Self {
        Self { rate, down: 0.0 }
    }

    fn process(&mut self, inputs: &[Stereo; INPUTS], output: &mut Stereo, params: &Params) {
        let attack = glide(params.attack[0], self.rate);
        let release = glide(params.release[0], self.rate);
        for i in 0..FRAMES {
            let loud = |input: &Stereo| input[0][i].abs().max(input[1][i].abs());
            let level = mix(loud(&inputs[0]), loud(&inputs[1]), params.key[i]);
            let over = 20.0 * level.max(1e-6).log10() - params.threshold[i];
            let over = if over <= -KNEE / 2.0 {
                0.0
            } else if over < KNEE / 2.0 {
                (over + KNEE / 2.0).powi(2) / (2.0 * KNEE)
            } else {
                over
            };
            let target = over * (1.0 - 1.0 / params.ratio[i]);
            let speed = if target > self.down { attack } else { release };
            self.down += (target - self.down) * speed;
            let turned = gain(params.makeup[i] - self.down);
            for side in 0..2 {
                let dry = inputs[0][side][i];
                output[side][i] = mix(dry, dry * turned, params.mix[i]);
            }
        }
    }
}
