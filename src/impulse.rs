//! Makes a clean impulse response of a recording of one: it starts at once, dies away the way the
//! place rang instead of into the noise of the recording, and is as loud as any other.

use std::ops::Range;

use realfft::RealFftPlanner;
use realfft::num_complex::Complex;

use crate::sound::Sound;

/// The centre of the lowest band, each of which is half an octave.
const LOWEST: f32 = 31.25;
/// How far a response dies away before it ends, in dB.
const DEPTH: f32 = 90.0;
/// The most seconds that the block `convolution` hears.
const LONGEST: f32 = 20.0;
/// How long the recorded and the made tail overlap, in seconds.
const OVERLAP: f32 = 0.08;

/// How one band dies: along a line, in dB.
#[derive(Clone, Copy)]
struct Decay {
    /// Of the line at 0 s.
    level: f32,
    /// Per second.
    fall: f32,
    /// The time from which the recording is no longer clear of its noise, or over.
    clear: f32,
}

/// The response, and what was found in the recording. It rings `stretch` times as long.
pub fn clean(recording: &Sound, stretch: f32) -> (Sound, String) {
    let rate = recording.rate as f32;
    let mut sound = trim(recording);
    let first = energy(&sound, 0..seconds(0.005, rate));
    let clear = db(first / energy(&sound, seconds(0.005, rate)..sound.len()).max(1e-20));
    let mono = sound.sides[0] == sound.sides[1];
    if mono {
        widen(&mut sound);
    }

    let bands = Bands::new(sound.len() + seconds(LONGEST, rate), rate);
    let spectra = sound.sides.each_ref().map(|side| bands.spectrum(side));
    let decays: Vec<_> = (0..bands.count)
        .map(|band| {
            let sides = spectra.each_ref().map(|spectrum| bands.band(spectrum, band, sound.len()));
            Decay::of(&sides, bands.hz(band), rate)
        })
        .collect();
    let mut text = format!("  the first sound is {clear:+.0} dB against its echoes\n");
    if decays.iter().any(Option::is_some) {
        let hiss = [1, 2].map(|seed| bands.spectrum(&hiss(seed, seconds(LONGEST, rate))));
        let mut whole = Sound::silent(recording.rate, seconds(LONGEST, rate));
        let loudest = decays.iter().flatten().fold(f32::MIN, |most, decay| most.max(decay.level));
        let mut end = 0;
        text += "  rings";
        for band in 0..bands.count {
            let (decay, sure) = nearest(&decays, band);
            let sides = spectra.each_ref().map(|spectrum| bands.band(spectrum, band, sound.len()));
            let hiss = hiss.each_ref().map(|spectrum| bands.band(spectrum, band, whole.len()));
            end = end.max(decay.extend(&sides, &hiss, stretch, loudest - DEPTH, &mut whole));
            if band % 2 == 0 && bands.hz(band) > 50.0 {
                let (hz, ring) = (bands.hz(band), 60.0 * stretch / decay.fall);
                text +=
                    &format!(" {hz:.0} Hz {ring:.1} s{}", if sure { "," } else { " (a guess)," });
            }
        }
        text.pop();
        let (decay, _) = nearest(&decays, bands.count / 2);
        text += &format!(
            "\n  recorded up to {:.1} s, where its noise begins; after that the same decay goes on\n",
            decay.clear
        );
        whole.resize(end.min(whole.len()));
        sound = whole;
    }
    if mono {
        text += "  it was mono: now its echoes differ between the ears, as in a real place\n";
    }
    fade(&mut sound);
    let loudness = bands.loudness(&sound);
    sound.sides.iter_mut().flatten().for_each(|x| *x /= loudness);
    (sound, text)
}

fn seconds(seconds: f32, rate: f32) -> usize {
    (seconds * rate) as usize
}

fn db(energy: f32) -> f32 {
    10.0 * energy.max(1e-20).log10()
}

fn gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// Of both sides, together.
fn energy(sound: &Sound, range: Range<usize>) -> f32 {
    let range = range.start.min(sound.len())..range.end.min(sound.len());
    sound.sides.iter().flat_map(|side| &side[range.clone()]).map(|x| x * x).sum()
}

/// From just before the first sound arrives.
fn trim(recording: &Sound) -> Sound {
    let loud = recording.peak() * 0.05;
    let arrives = (0..recording.len())
        .find(|&i| recording.sides.iter().any(|side| side[i].abs() > loud))
        .unwrap_or(0);
    let soft = seconds(0.0005, recording.rate as f32).max(1);
    let start = arrives.saturating_sub(soft);
    let sides = recording.sides.each_ref().map(|side| {
        let mut side = side[start..].to_vec();
        for (i, x) in side[..arrives - start].iter_mut().enumerate() {
            *x *= i as f32 / soft as f32;
        }
        side
    });
    Sound { rate: recording.rate, sides }
}

fn fade(sound: &mut Sound) {
    let length = seconds(0.02, sound.rate as f32).min(sound.len() / 4);
    for side in &mut sound.sides {
        for (i, x) in side.iter_mut().rev().take(length).enumerate() {
            *x *= i as f32 / length as f32;
        }
    }
}

/// Smears the echoes of a mono response over a few milliseconds, differently for each ear. The
/// first sound stays in the middle.
fn widen(sound: &mut Sound) {
    let rate = sound.rate as f32;
    let length = seconds(0.02, rate);
    let size = (sound.len() + length).next_power_of_two();
    let mut planner = RealFftPlanner::<f32>::new();
    let (forward, inverse) = (planner.plan_fft_forward(size), planner.plan_fft_inverse(size));
    let spectrum = |samples: &[f32]| {
        let mut time = samples.to_vec();
        time.resize(size, 0.0);
        let mut spectrum = forward.make_output_vec();
        forward.process(&mut time, &mut spectrum).expect("the sizes fit");
        spectrum
    };
    for (seed, side) in sound.sides.iter_mut().enumerate() {
        let mut smear = hiss(seed as u32 + 3, length);
        let decay = (-6.0 / length as f32).exp();
        smear.iter_mut().fold(1.0, |level, x| {
            *x *= level;
            level * decay
        });
        let energy = smear.iter().map(|x| x * x).sum::<f32>().sqrt() * size as f32;
        let mut both = spectrum(side);
        (both.iter_mut().zip(spectrum(&smear))).for_each(|(a, b)| *a *= b / energy);
        // Rounding may leave a little of what a real sound cannot have there.
        both[0].im = 0.0;
        both[size / 2].im = 0.0;
        let mut smeared = inverse.make_output_vec();
        inverse.process(&mut both, &mut smeared).expect("the sizes fit");
        for (i, x) in side.iter_mut().enumerate() {
            let turn = ((i as f32 / rate - 0.005) / 0.035).clamp(0.0, 1.0);
            *x = *x * (1.0 - turn).sqrt() + smeared[i] * turn.sqrt();
        }
    }
}

/// Noise with the bell curve of very many echoes at once.
fn hiss(seed: u32, length: usize) -> Vec<f32> {
    let mut seed = seed.wrapping_mul(0x9E37_79B9) | 1;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as i32 as f32 / i32::MAX as f32
    };
    (0..length).map(|_| next() + next() + next()).collect()
}

/// The decay of a band, or of the nearest that has one, and whether it is its own.
fn nearest(decays: &[Option<Decay>], band: usize) -> (Decay, bool) {
    let nearest = (decays.iter().enumerate())
        .filter_map(|(other, decay)| Some((other.abs_diff(band), (*decay)?)))
        .min_by_key(|(apart, _)| *apart);
    let (apart, decay) = nearest.expect("one of them rings");
    (decay, apart == 0)
}

impl Decay {
    /// By Lundeby: the line and the noise under it, each found with the other, until both fit.
    fn of(sides: &[Vec<f32>; 2], hz: f32, rate: f32) -> Option<Self> {
        let block = seconds((4.0 / hz).max(0.004), rate);
        let levels: Vec<f32> = (sides[0].chunks_exact(block).zip(sides[1].chunks_exact(block)))
            .map(|(left, right)| {
                left.iter().chain(right).map(|x| x * x).sum::<f32>() / (2 * block) as f32
            })
            .collect();
        let mean = |range: Range<usize>| {
            levels[range.clone()].iter().sum::<f32>() / range.len().max(1) as f32
        };
        let count = levels.len();
        if count < 8 {
            return None;
        }
        // Over three blocks, as noise goes up and down.
        let smooth = |i: usize| db(mean(i.saturating_sub(1)..(i + 2).min(count)));
        // The first sound is not part of the decay, and often far louder.
        let first = (seconds(0.02, rate) / block).clamp(1, count / 4);
        let loudest = (first..count).max_by(|&a, &b| levels[a].total_cmp(&levels[b]))?;
        let pause = (seconds(0.15, rate) / block).clamp(1, count / 8);
        let deepest = db(levels[loudest]) - DEPTH;
        // The middle one, as a recording may end in silence or a cough.
        let noise_after = |after: usize| {
            let mut levels = levels[after..].to_vec();
            levels.sort_by(f32::total_cmp);
            db(levels[levels.len() / 2]).max(deepest)
        };
        let mut noise = noise_after(count / 2);
        let mut found = None;
        for _ in 0..10 {
            // Not deeper than 50 dB: what is left under that is often a hum that dies slower.
            let floor = (noise + 8.0).max(db(levels[loudest]) - 50.0);
            // Between the first echoes it can be silent for a moment.
            let over = |i: usize| (i..(i + pause).min(count)).all(|i| smooth(i) < floor);
            let to = (loudest..count).find(|&i| over(i)).unwrap_or(count);
            let from = (loudest..to).find(|&i| smooth(i) < db(levels[loudest]) - 5.0);
            let range = from.unwrap_or(loudest)..to;
            if range.len() < 5 {
                break;
            }
            let time = |i: usize| (i as f32 + 0.5) * block as f32 / rate;
            let centre = |range: Range<usize>| {
                let count = range.len() as f32;
                let sum = range.fold((0.0, 0.0), |sum, i| (sum.0 + time(i), sum.1 + db(levels[i])));
                (sum.0 / count, sum.1 / count)
            };
            let (middle, _) = centre(range.clone());
            let slope = range.clone().map(|i| (time(i) - middle) * db(levels[i])).sum::<f32>()
                / range.clone().map(|i| (time(i) - middle).powi(2)).sum::<f32>();
            if slope > -60.0 / (LONGEST * 2.0) {
                break;
            }
            // The line goes through the end of it, where the made tail takes over.
            let (at, level) = centre(range.start + range.len() * 2 / 3..range.end);
            // The mean of levels in dB is under the level of the mean.
            let level = level - slope * at + 1.0;
            let clear = time(to).min((level - noise - 6.0) / -slope);
            found = Some(Self { level, fall: -slope, clear });
            let after = ((clear + 14.0 / -slope) * rate) as usize / block;
            if after < count * 19 / 20 {
                noise = noise_after(after);
            }
        }
        found.filter(|decay| decay.clear > 0.0)
    }

    /// Adds a band to `whole`, and says where it ends. Once the recording is not clear, `hiss` goes
    /// on along the line, as much the same in both ears as the recording was.
    fn extend(
        &self,
        sides: &[Vec<f32>; 2],
        hiss: &[Vec<f32>; 2],
        stretch: f32,
        silence: f32,
        whole: &mut Sound,
    ) -> usize {
        let rate = whole.rate as f32;
        let clear = self.clear.min(sides[0].len() as f32 / rate - 0.01);
        let from = (clear - OVERLAP).max(clear * 0.5);
        let power = |x: &[f32]| x.iter().map(|x| x * x).sum::<f32>().max(1e-20);
        let heard = sides.each_ref().map(|side| &side[..seconds(clear, rate)]);
        let product: f32 = heard[0].iter().zip(heard[1]).map(|(a, b)| a * b).sum();
        let same = product / (power(heard[0]) * power(heard[1])).sqrt();
        let (sin, cos) = (same.clamp(-1.0, 1.0).asin() / 2.0).sin_cos();
        let level = gain(self.level) / (power(&hiss[0]) / hiss[0].len() as f32).sqrt();

        let slower = self.fall / stretch;
        let end =
            ((self.level - silence) / slower).max(clear.min((self.level - silence) / self.fall));
        let end = seconds(end, rate).min(whole.len());
        for (i, (a, b)) in hiss[0].iter().zip(&hiss[1]).enumerate().take(end) {
            let time = i as f32 / rate;
            let made = ((time - from) / (clear - from)).clamp(0.0, 1.0);
            let longer = gain((self.fall - slower) * time.min(clear));
            let line = level * gain(-slower * time) * made.sqrt();
            let noise = [cos * a + sin * b, sin * a + cos * b];
            for side in 0..2 {
                let recorded = sides[side].get(i).unwrap_or(&0.0) * (1.0 - made).sqrt();
                whole.sides[side][i] += recorded * longer + noise[side] * line;
            }
        }
        end
    }
}

type Spectrum = Vec<Complex<f32>>;

/// Splits a sound into bands that add up to it.
struct Bands {
    size: usize,
    rate: f32,
    count: usize,
}

impl Bands {
    fn new(length: usize, rate: f32) -> Self {
        let count = ((rate * 0.45 / LOWEST).log2() * 2.0) as usize + 1;
        Self { size: length.next_power_of_two(), rate, count }
    }

    fn hz(&self, band: usize) -> f32 {
        LOWEST * 2f32.powf(band as f32 / 2.0)
    }

    /// How much of a frequency is in a band.
    fn share(&self, band: usize, bin: usize) -> f32 {
        let hz = bin as f32 * self.rate / self.size as f32;
        let place = ((hz.max(1.0) / LOWEST).log2() * 2.0).clamp(0.0, (self.count - 1) as f32);
        let apart = (place - band as f32).abs().min(1.0);
        0.5 + 0.5 * (std::f32::consts::PI * apart).cos()
    }

    fn spectrum(&self, samples: &[f32]) -> Spectrum {
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(self.size);
        let mut time = samples.to_vec();
        time.resize(self.size, 0.0);
        let mut spectrum = fft.make_output_vec();
        fft.process(&mut time, &mut spectrum).expect("the sizes fit");
        spectrum
    }

    /// The first `length` samples of a band.
    fn band(&self, spectrum: &Spectrum, band: usize, length: usize) -> Vec<f32> {
        let fft = RealFftPlanner::<f32>::new().plan_fft_inverse(self.size);
        let scale = 1.0 / self.size as f32;
        let mut own: Spectrum = (spectrum.iter().enumerate())
            .map(|(bin, x)| x * self.share(band, bin) * scale)
            .collect();
        let mut time = fft.make_output_vec();
        fft.process(&mut own, &mut time).expect("the sizes fit");
        time.truncate(length);
        time
    }

    /// How much louder it makes music, which counts most from 100 Hz to 6 kHz.
    fn loudness(&self, sound: &Sound) -> f32 {
        let spectra = sound.sides.each_ref().map(|side| self.spectrum(side));
        let (mut sum, mut weights) = (0.0f64, 0.0f64);
        for (bin, (left, right)) in spectra[0].iter().zip(&spectra[1]).enumerate().skip(1) {
            let octaves = (bin as f32 * self.rate / self.size as f32 / 800.0).log2().abs();
            // As many octaves count the same, a bin counts less the higher it is.
            let weight = f64::from((4.0 - octaves).clamp(0.0, 1.0)) / bin as f64;
            sum += weight * f64::from(left.norm_sqr() + right.norm_sqr()) / 2.0;
            weights += weight;
        }
        ((sum / weights).sqrt() as f32).max(1e-10)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_starts_at_once_and_dies_below_its_noise() {
        let rate = 48000;
        let (silence, fall) = (rate / 2, 30.0);
        let noise = [5, 6].map(|seed| hiss(seed, 4 * rate));
        let ring = [7, 8].map(|seed| hiss(seed, 4 * rate));
        let sides = [0, 1].map(|side| {
            (0..4 * rate)
                .map(|i| {
                    let since = i.checked_sub(silence).map(|i| i as f32 / rate as f32);
                    let ring = since.map_or(0.0, |t| ring[side][i] * gain(-fall * t));
                    0.2 * ring + 0.0005 * noise[side][i]
                })
                .collect()
        });
        let (response, _) = clean(&Sound { rate: rate as u32, sides }, 1.0);
        // The level at a time, against the start.
        let level = |from: f32| {
            let at = |time: f32| (time * rate as f32) as usize;
            let part = |from: f32| energy(&response, at(from)..at(from + 0.1));
            db(part(from)) - db(part(0.0))
        };
        for time in [0.5, 1.0, 1.5, 2.0, 2.4] {
            let asked = -fall * time;
            assert!((level(time) - asked).abs() < 3.0, "{} dB at {time} s", level(time));
        }
    }
}
