//! What an agent hears with: loudness, balance and a picture of a sound.

use std::f64::consts::PI;
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use anyhow::Result;
use realfft::RealFftPlanner;

use crate::sound::Sound;

pub fn db(amplitude: f32) -> f32 {
    20.0 * amplitude.max(1e-10).log10()
}

/// The edges of the bands of `Report::bands`, in Hz, and what each is called.
const BANDS: [(&str, f32, f32); 7] = [
    ("sub", 20.0, 60.0),
    ("bass", 60.0, 200.0),
    ("low-mid", 200.0, 500.0),
    ("mid", 500.0, 2000.0),
    ("high-mid", 2000.0, 5000.0),
    ("high", 5000.0, 10000.0),
    ("air", 10000.0, 20000.0),
];
const SIZE: usize = 4096;

/// The integrated loudness of ITU-R BS.1770, in LUFS. `None` for silence, or under 0.4 s.
pub fn loudness(sound: &Sound) -> Option<f64> {
    let rate = f64::from(sound.rate);
    let weighted = sound.sides.each_ref().map(|side| weigh(side, rate));
    let (block, hop) = ((rate * 0.4) as usize, (rate * 0.1) as usize);
    let energies: Vec<f64> = (0..(sound.len() + hop).saturating_sub(block) / hop)
        .map(|i| {
            let energy = |side: &Vec<f64>| {
                side[i * hop..(i * hop + block).min(side.len())].iter().map(|x| x * x).sum::<f64>()
            };
            (energy(&weighted[0]) + energy(&weighted[1])) / block as f64
        })
        .collect();
    let level = |energy: f64| -0.691 + 10.0 * energy.max(1e-20).log10();
    let mean = |gate: f64| {
        let loud: Vec<f64> = energies.iter().copied().filter(|&e| level(e) > gate).collect();
        (!loud.is_empty()).then(|| level(loud.iter().sum::<f64>() / loud.len() as f64))
    };
    mean(mean(-70.0)? - 10.0)
}

/// The K weighting: how loud each frequency seems.
fn weigh(side: &[f32], rate: f64) -> Vec<f64> {
    let biquad = |b: [f64; 3], a: [f64; 3], x: Vec<f64>| {
        let mut z = [0.0; 2];
        x.into_iter()
            .map(|x| {
                let y = (b[0] * x + z[0]) / a[0];
                z = [b[1] * x - a[1] * y + z[1], b[2] * x - a[2] * y];
                y
            })
            .collect::<Vec<f64>>()
    };
    let k = (PI * 1681.974450955533 / rate).tan();
    let (q, high) = (0.7071752369554196, 10f64.powf(3.999843853973347 / 20.0));
    let band = high.powf(0.4996667741545416);
    let shelf = biquad(
        [high + band * k / q + k * k, 2.0 * (k * k - high), high - band * k / q + k * k],
        [1.0 + k / q + k * k, 2.0 * (k * k - 1.0), 1.0 - k / q + k * k],
        side.iter().map(|&x| f64::from(x)).collect(),
    );
    let k = (PI * 38.13547087602444 / rate).tan();
    let q = 0.5003270373238773;
    let scale = 1.0 + k / q + k * k;
    biquad([scale, -2.0 * scale, scale], [scale, 2.0 * (k * k - 1.0), 1.0 - k / q + k * k], shelf)
}

/// How loud a sound is in each tenth of a second, as energy.
fn moments(sound: &Sound) -> Vec<f64> {
    let weighted = sound.sides.each_ref().map(|side| weigh(side, f64::from(sound.rate)));
    let hop = sound.rate as usize / 10;
    let energy = |side: &[f64]| side.iter().map(|x| x * x).sum::<f64>() / hop as f64;
    (weighted[0].chunks(hop).zip(weighted[1].chunks(hop)))
        .map(|(left, right)| energy(left) + energy(right))
        .collect()
}

/// The level of some moments together, in dB.
fn level(moments: &[f64]) -> f64 {
    10.0 * (moments.iter().sum::<f64>() / moments.len().max(1) as f64).max(1e-12).log10()
}

/// The moment a sound rises the most into its loudest level, and by how many dB.
fn rise(moments: &[f64]) -> Option<(usize, f64)> {
    let loudest = level_most(moments);
    (PART..moments.len().saturating_sub(PART))
        .map(|at| (level(&moments[at - PART..at]), at, level(&moments[at..at + PART])))
        // From nothing is a start, not a rise.
        .filter(|(before, _, after)| *after > loudest - 3.0 && *before > loudest - 40.0)
        .map(|(before, at, after)| (at, after - before))
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

/// The level of its loudest part, in dB.
fn level_most(moments: &[f64]) -> f64 {
    moments.windows(PART).map(level).fold(f64::NEG_INFINITY, f64::max)
}

/// 4 s, in moments.
const PART: usize = 40;

/// How many parts of a mix are left out before its big moment. A rise needs room.
pub fn arrangement(whole: &Sound, parts: &[Sound]) -> String {
    let whole = moments(whole);
    let parts: Vec<_> = parts.iter().map(moments).collect();
    let heard = |part: &[f64], from: usize, to: usize| {
        let range = |all: &[f64]| level(all.get(from..to.min(all.len())).unwrap_or_default());
        range(part) > range(&whole) - 25.0
    };
    let Some((at, db)) = rise(&whole) else { return String::new() };
    let playing = |from: usize| parts.iter().filter(|part| heard(part, from, from + PART)).count();
    format!(
        "  biggest rise {db:+.0} dB at {:.1} s: {} of {} parts play before it, {} after\n",
        at as f32 / 10.0,
        playing(at - PART),
        parts.len(),
        playing(at)
    )
}

/// Where it falls the fastest and nothing louder follows, and by how many dB in a second.
fn fall(moments: &[f64]) -> Option<(usize, f64)> {
    (10..moments.len().saturating_sub(PART))
        .filter(|&at| {
            let before = level(&moments[at - 10..at]);
            before > level_most(moments) - 25.0
                && level_most(&moments[at + 5..(at + 65).min(moments.len())]) < before - 1.0
        })
        .map(|at| (at, level(&moments[at - 5..at]) - level(&moments[at + 5..at + 10])))
        .map(|(at, db)| (at, db.min(40.0)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

/// The power of each frequency, of `columns` moments spread over a sound.
fn spectra(sound: &Sound, columns: usize) -> Vec<Vec<f32>> {
    let fft = RealFftPlanner::<f32>::new().plan_fft_forward(SIZE);
    let window: Vec<f32> = (0..SIZE)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / SIZE as f32).cos())
        .collect();
    let (mut time, mut bins) = (fft.make_input_vec(), fft.make_output_vec());
    (0..columns)
        .map(|column| {
            let centre = (column as f64 + 0.5) / columns as f64 * sound.len() as f64;
            let start = centre as isize - (SIZE / 2) as isize;
            let mut powers = vec![0.0; bins.len()];
            for side in &sound.sides {
                for (i, x) in time.iter_mut().enumerate() {
                    let sample = usize::try_from(start + i as isize).ok().and_then(|i| side.get(i));
                    *x = sample.unwrap_or(&0.0) * window[i];
                }
                if fft.process(&mut time, &mut bins).is_ok() {
                    for (power, bin) in powers.iter_mut().zip(&bins) {
                        // A sine of 1 is a power of 1.
                        *power += bin.norm_sqr() * (4.0 / SIZE as f32).powi(2) / 2.0;
                    }
                }
            }
            powers
        })
        .collect()
}

pub fn report(name: &str, sound: &Sound) -> String {
    let rate = sound.rate as f32;
    let loudness = loudness(sound).map_or("silent or too short".into(), |l| format!("{l:.1} LUFS"));
    let peak = sound.peak();
    let over = sound.sides.iter().flatten().filter(|x| x.abs() > 1.0).count();
    let clipping =
        if over > 0 { format!(", {over} SAMPLES OVER 0 dB: it clips") } else { String::new() };
    let mut text = format!(
        "{name}: {:.2} s, {} Hz\n  loudness {loudness}, peak {:.1} dB{clipping}\n",
        sound.seconds(),
        sound.rate,
        db(peak)
    );
    if peak < 1e-4 {
        return text + "  SILENT: nothing in it can be heard\n";
    }

    let columns = (sound.len() / (SIZE / 2)).clamp(1, 4000);
    let spectra = spectra(sound, columns);
    let power = |low: f32, high: f32| {
        let bin = |hz: f32| ((hz * SIZE as f32 / rate).round() as usize).clamp(1, SIZE / 2);
        spectra.iter().flat_map(|powers| &powers[bin(low)..bin(high)]).sum::<f32>()
    };
    let total = power(20.0, 20000.0).max(1e-20);
    text += "  balance, dB of the whole:";
    for (band, low, high) in BANDS {
        text += &format!(" {band} {:.0}", 10.0 * (power(low, high) / total).max(1e-10).log10());
    }

    let (mut middle, mut side) = (0.0f64, 0.0f64);
    for (left, right) in sound.sides[0].iter().zip(&sound.sides[1]) {
        middle += f64::from(left + right).powi(2);
        side += f64::from(left - right).powi(2);
    }
    let width = if side < middle * 1e-8 {
        "mono".into()
    } else {
        format!("sides {:.0} dB of the middle", 10.0 * (side / middle.max(1e-20)).log10())
    };
    text += &format!("\n  stereo: {width}\n  level over time, dB:");
    const PARTS: usize = 16;
    for part in 0..PARTS {
        let range = sound.len() * part / PARTS..sound.len() * (part + 1) / PARTS;
        let energy: f32 =
            sound.sides.iter().flat_map(|side| &side[range.clone()]).map(|x| x * x).sum();
        let rms = (energy / (range.len().max(1) * 2) as f32).sqrt();
        text += &if rms < 1e-4 { " -".into() } else { format!(" {:.0}", db(rms)) };
    }
    let start = (sound.sides[0].iter().zip(&sound.sides[1]))
        .position(|(left, right)| left.abs().max(right.abs()) > 1e-3);
    text += &format!(
        "\n  heard from {:.3} s to {:.3} s\n",
        start.unwrap_or(0) as f32 / rate,
        sound.end(1e-3) as f32 / rate
    );
    let moments = moments(sound);
    if let Some((at, db)) = rise(&moments) {
        text += &format!("  biggest rise {db:+.0} dB at {:.1} s\n", at as f32 / 10.0);
    }
    if let Some((at, db)) = fall(&moments) {
        text += &format!("  fastest fall {:.0} dB in a second at {:.1} s\n", -db, at as f32 / 10.0);
    }
    text
}

const WIDTH: usize = 1400;
const WAVE: usize = 120;
const PICTURE: usize = 560;
const LOWEST: f32 = 30.0;

/// Draws the waveform over a spectrogram, and says how to read it.
pub fn picture(sound: &Sound, path: &Path) -> Result<String> {
    let height = WAVE + PICTURE;
    let mut pixels = vec![0u8; WIDTH * height * 3];
    let mut set = |x: usize, y: usize, colour: [u8; 3]| {
        pixels[(y * WIDTH + x) * 3..][..3].copy_from_slice(&colour);
    };
    let highest = (sound.rate as f32 / 2.0).min(20000.0);
    let hz_at = |y: f32| highest * (LOWEST / highest).powf(y / PICTURE as f32);
    let spectra = spectra(sound, WIDTH);
    let line_every = [0.01, 0.05, 0.1, 0.5, 1.0, 5.0, 10.0, 60.0]
        .into_iter()
        .find(|every| sound.seconds() / every <= 24.0)
        .unwrap_or(600.0);
    for (x, powers) in spectra.iter().enumerate() {
        let range = sound.len() * x / WIDTH
            ..(sound.len() * (x + 1) / WIDTH).max(sound.len() * x / WIDTH + 1);
        let peak = (sound.sides.iter())
            .flat_map(|side| side.get(range.clone()).unwrap_or_default())
            .fold(0.0f32, |peak, x| peak.max(x.abs()));
        let tall = (peak.min(1.0) * (WAVE / 2 - 2) as f32) as usize;
        for y in WAVE / 2 - tall..=WAVE / 2 + tall {
            set(x, y, if peak > 1.0 { [255, 70, 70] } else { [110, 190, 255] });
        }
        for y in 0..PICTURE {
            let bin = |y: f32| hz_at(y) * SIZE as f32 / sound.rate as f32;
            let (low, high) = (bin(y as f32 + 1.0), bin(y as f32));
            // Low rows are narrower than a bin, so they read between two; high rows cover several.
            let power = if high - low < 1.0 {
                let whole = (low as usize).min(powers.len() - 2);
                let t = low - whole as f32;
                powers[whole] * (1.0 - t) + powers[whole + 1] * t
            } else {
                let end = (high as usize + 1).min(powers.len());
                powers[(low as usize).min(end - 1)..end].iter().fold(0.0, |a: f32, b| a.max(*b))
            };
            set(x, WAVE + y, heat((10.0 * power.max(1e-12).log10() + 90.0) / 80.0));
        }
        let line = |x: usize| (x as f32 / WIDTH as f32 * sound.seconds() / line_every) as usize;
        if x > 0 && line(x) != line(x - 1) {
            (0..height).step_by(4).for_each(|y| set(x, y, [150, 150, 150]));
        }
    }
    for hz in [100.0, 1000.0, 10000.0] {
        let y = (PICTURE as f32 * (hz / highest).ln() / (LOWEST / highest).ln()) as usize;
        (0..WIDTH).step_by(4).for_each(|x| set(x, WAVE + y, [150, 150, 150]));
    }

    let mut encoder =
        png::Encoder::new(BufWriter::new(File::create(path)?), WIDTH as u32, height as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.write_header()?.write_image_data(&pixels)?;
    Ok(format!(
        "{}: waveform on top (red clips), spectrogram below. A dotted line every {line_every} s, and at 100 Hz, 1 kHz and 10 kHz from the bottom up; brighter is louder, over 80 dB",
        path.display()
    ))
}

/// Black, purple, orange, pale yellow.
fn heat(level: f32) -> [u8; 3] {
    const STOPS: [[f32; 3]; 5] = [
        [0.0, 0.0, 8.0],
        [70.0, 15.0, 110.0],
        [190.0, 50.0, 85.0],
        [250.0, 150.0, 30.0],
        [255.0, 250.0, 190.0],
    ];
    let at = level.clamp(0.0, 1.0) * (STOPS.len() - 1) as f32;
    let whole = (at as usize).min(STOPS.len() - 2);
    std::array::from_fn(|i| {
        (STOPS[whole][i] + (STOPS[whole + 1][i] - STOPS[whole][i]) * (at - whole as f32)) as u8
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seconds of a tone at each level.
    fn tone(levels: &[(f32, f32)]) -> Sound {
        let rate = 48000;
        let side: Vec<f32> = (levels.iter())
            .flat_map(|&(seconds, level)| vec![level; (seconds * rate as f32) as usize])
            .enumerate()
            .map(|(i, level)| level * (i as f32 * 0.05).sin())
            .collect();
        Sound { rate, sides: [side.clone(), side] }
    }

    #[test]
    fn a_rise_and_a_cut_are_found_but_not_a_fade_in_or_a_hole_before_something_big() {
        let song = tone(&[(5.0, 0.002), (10.0, 0.1), (2.0, 0.001), (8.0, 0.4), (6.0, 0.02)]);
        let moments = moments(&song);
        let (at, db) = rise(&moments).unwrap();
        assert_eq!(at, 170);
        assert!((14.0..16.0).contains(&db), "{db}");
        let (at, db) = fall(&moments).unwrap();
        assert!((248..=252).contains(&at), "{at}");
        assert!((25.0..27.0).contains(&db), "{db}");

        let all = [tone(&[(31.0, 0.05)]), tone(&[(17.0, 0.0), (8.0, 0.4)])];
        assert!(arrangement(&song, &all).contains("1 of 2 parts play before it, 2 after"));
    }
}
