use std::collections::VecDeque;

use block::*;

block! {
    Limiter,
    about: "Makes a finished mix loud and never lets it pass the ceiling. Last in the chain.",
    inputs: 1,
    latency_ms: 5,
    params: {
        gain: 0.0 in -24.0..=36.0, dB, "Level into it: more is louder and denser";
        ceiling: -1.0 in -24.0..=0.0, dB, "No sample is louder than this";
        release: 0.1 in 0.005..=2.0, s, "How fast it comes back";
    }
}

struct Limiter {
    rate: f32,
    /// The samples it looks ahead.
    ahead: usize,
    late: VecDeque<[f32; 2]>,
    now: usize,
    /// The lowest gain of the samples ahead: frames and gains, both rising.
    lowest: VecDeque<(usize, f32)>,
    held: f32,
    window: VecDeque<f32>,
    sum: f64,
}

impl Limiter {
    fn new(rate: f32) -> Self {
        let ahead = (rate * 0.005).round() as usize;
        Self {
            rate,
            ahead,
            late: VecDeque::from(vec![[0.0; 2]; ahead]),
            now: 0,
            lowest: VecDeque::with_capacity(ahead + 2),
            held: 1.0,
            window: VecDeque::from(vec![1.0; ahead + 1]),
            sum: (ahead + 1) as f64,
        }
    }

    fn process(&mut self, inputs: &[Stereo; INPUTS], output: &mut Stereo, params: &Params) {
        let release = glide(params.release[0], self.rate);
        for i in 0..FRAMES {
            let push = gain(params.gain[i]);
            let ceiling = gain(params.ceiling[i]);
            let sound = [inputs[0][0][i] * push, inputs[0][1][i] * push];
            let peak = sound[0].abs().max(sound[1].abs());
            let wanted = if peak > ceiling { ceiling / peak } else { 1.0 };

            while self.lowest.back().is_some_and(|&(_, gain)| gain >= wanted) {
                self.lowest.pop_back();
            }
            self.lowest.push_back((self.now, wanted));
            if self.lowest[0].0 + self.ahead < self.now {
                self.lowest.pop_front();
            }
            self.now += 1;
            let lowest = self.lowest[0].1;
            self.held = if lowest < self.held {
                lowest
            } else {
                self.held + (lowest - self.held) * release
            };
            self.window.push_back(self.held);
            self.sum += f64::from(self.held) - f64::from(self.window.pop_front().unwrap_or(1.0));
            let turned = (self.sum / self.window.len() as f64) as f32;

            self.late.push_back(sound);
            let late = self.late.pop_front().unwrap_or_default();
            for side in 0..2 {
                output[side][i] = (late[side] * turned).clamp(-ceiling, ceiling);
            }
        }
    }
}
