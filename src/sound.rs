//! A stereo sound in memory, and its WAV file.

use std::f64::consts::PI;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use hound::{SampleFormat, WavReader, WavSpec, WavWriter};

#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub rate: u32,
    pub sides: [Vec<f32>; 2],
}

impl Sound {
    pub fn silent(rate: u32, length: usize) -> Self {
        Self { rate, sides: [vec![0.0; length], vec![0.0; length]] }
    }

    pub fn len(&self) -> usize {
        self.sides[0].len()
    }

    pub fn seconds(&self) -> f32 {
        self.len() as f32 / self.rate as f32
    }

    pub fn peak(&self) -> f32 {
        self.sides.iter().flatten().fold(0.0, |peak, x| x.abs().max(peak))
    }

    pub fn resize(&mut self, length: usize) {
        for side in &mut self.sides {
            side.resize(length, 0.0);
        }
    }

    /// The end of the last sample louder than `level`.
    pub fn end(&self, level: f32) -> usize {
        let end = |side: &Vec<f32>| side.iter().rposition(|x| x.abs() > level).map_or(0, |i| i + 1);
        end(&self.sides[0]).max(end(&self.sides[1]))
    }

    /// Adds a sound from the frame `at`, making room for it.
    pub fn add(&mut self, other: &Self, at: usize, gain: f32) {
        self.resize(self.len().max(at + other.len()));
        for (side, other) in self.sides.iter_mut().zip(&other.sides) {
            for (x, y) in side[at..].iter_mut().zip(other) {
                *x += y * gain;
            }
        }
    }

    /// The same sound with another number of samples per second.
    pub fn at_rate(self, rate: u32) -> Self {
        if self.rate == rate {
            return self;
        }
        const REACH: f64 = 32.0;
        let step = f64::from(self.rate) / f64::from(rate);
        // Going down, what does not fit under the new rate has to go.
        let cut = (1.0 / step).min(1.0) * 0.97;
        let length = (self.len() as f64 / step).ceil() as usize;
        let sides = self.sides.map(|side| {
            (0..length)
                .map(|i| {
                    let at = i as f64 * step;
                    let from = (at - REACH / cut).ceil().max(0.0) as usize;
                    let to = ((at + REACH / cut) as usize + 1).min(side.len());
                    (from..to)
                        .map(|from| {
                            let away = (from as f64 - at) * cut;
                            let wave =
                                if away == 0.0 { 1.0 } else { (PI * away).sin() / (PI * away) };
                            let window = 0.5 + 0.5 * (PI * away / REACH).cos();
                            f64::from(side[from]) * wave * window * cut
                        })
                        .sum::<f64>() as f32
                })
                .collect()
        });
        Self { rate, sides }
    }

    pub fn read(path: &Path) -> Result<Self> {
        (|| {
            let mut reader = WavReader::open(path)?;
            let spec = reader.spec();
            let samples: Vec<f32> = match spec.sample_format {
                SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>()?,
                SampleFormat::Int => {
                    let full = (1u32 << (spec.bits_per_sample - 1)) as f32;
                    (reader.samples::<i32>().map(|x| x.map(|x| x as f32 / full)))
                        .collect::<Result<_, _>>()?
                }
            };
            let channels = usize::from(spec.channels);
            ensure!((1..=2).contains(&channels), "it has {channels} channels, not 1 or 2");
            let side = |side: usize| samples.iter().skip(side).step_by(channels).copied().collect();
            Ok(Self { rate: spec.sample_rate, sides: [side(0), side(channels - 1)] })
        })()
        .with_context(|| path.display().to_string())
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        let spec = WavSpec {
            channels: 2,
            sample_rate: self.rate,
            bits_per_sample: 32,
            sample_format: SampleFormat::Float,
        };
        let mut writer =
            WavWriter::create(path, spec).with_context(|| path.display().to_string())?;
        for (left, right) in self.sides[0].iter().zip(&self.sides[1]) {
            writer.write_sample(*left)?;
            writer.write_sample(*right)?;
        }
        Ok(writer.finalize()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_rate_keeps_the_sound_and_adds_none() {
        let tone = |rate: u32, hz: f64| -> Vec<f32> {
            let turn = 2.0 * PI * hz / f64::from(rate);
            (0..rate / 4).map(|i| (f64::from(i) * turn).sin() as f32).collect()
        };
        let sound = Sound { rate: 96000, sides: [tone(96000, 5000.0), tone(96000, 30000.0)] };
        let [kept, gone] = sound.at_rate(44100).sides;
        for (i, x) in tone(44100, 5000.0).iter().enumerate().skip(200).take(10000) {
            assert!((kept[i] - x).abs() < 1e-3, "{} is not {x}", kept[i]);
            assert!(gone[i].abs() < 1e-3, "{} above what it can hold", gone[i]);
        }
    }
}
