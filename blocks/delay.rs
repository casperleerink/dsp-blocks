use block::*;

block! {
    Echo,
    about: "Echoes that get darker as they repeat, straight or bouncing left and right.",
    inputs: 1,
    params: {
        time: 0.375 in 0.001..=4.0, s, "Between the echoes; moving it bends their pitch";
        feedback: 0.4 in 0.0..=0.98, ratio, "How much of each echo comes back";
        damp: 5000.0 in 100.0..=20000.0, Hz, "Highs above this die sooner";
        bounce: 0.0 in 0.0..=1.0, ratio, "0 keeps the sides, 1 is ping-pong";
        mix: 0.3 in 0.0..=1.0, ratio, "From only the dry sound to only the echoes";
    }
}

struct Echo {
    rate: f32,
    time: Option<f32>,
    lines: [Delay; 2],
    damped: [f32; 2],
}

impl Echo {
    fn new(rate: f32) -> Self {
        Self {
            rate,
            time: None,
            lines: [Delay::new(4.0, rate), Delay::new(4.0, rate)],
            damped: [0.0; 2],
        }
    }

    fn process(&mut self, inputs: &[Stereo; INPUTS], output: &mut Stereo, params: &Params) {
        let follow = glide(0.05, self.rate);
        let damp = glide_hz(params.damp[0], self.rate);
        for i in 0..FRAMES {
            let time = self.time.get_or_insert(params.time[i]);
            *time += (params.time[i] - *time) * follow;
            let samples = *time * self.rate;
            let wet = [self.lines[0].read(samples), self.lines[1].read(samples)];
            for side in 0..2 {
                self.damped[side] += (wet[side] - self.damped[side]) * damp + 1e-20;
            }
            let dry = [inputs[0][0][i], inputs[0][1][i]];
            let bounce = params.bounce[i];
            let middle = (dry[0] + dry[1]) * 0.5;
            let into = [mix(dry[0], middle, bounce), mix(dry[1], 0.0, bounce)];
            for side in 0..2 {
                let back = mix(self.damped[side], self.damped[1 - side], bounce);
                self.lines[side].write(into[side] + back * params.feedback[i]);
                output[side][i] = mix(dry[side], wet[side], params.mix[i]);
            }
        }
    }
}
