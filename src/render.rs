//! Runs a block over a sound or over notes.

use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Map, Number, Value as Json};

use crate::host::{Block, FRAMES, Frames, Param};
use crate::sound::Sound;

/// Quieter than this is silence.
const QUIET: f32 = 1e-5;
/// How long a note must be silent before it is over.
const NOTE_REST: f32 = 0.25;
/// How long an effect must be, which is longer than the space between two echoes.
const EFFECT_REST: f32 = 4.1;

/// What a setting is over time.
#[derive(Clone, Debug)]
pub enum Value {
    Fixed(f32),
    /// Seconds and values, with straight lines between them.
    Points(Vec<(f32, f32)>),
    /// The left side of a sound.
    Sound(Vec<f32>),
}

impl Value {
    /// `0.8`, `0:200,2:4000` or `lfo.wav`.
    pub fn parse(text: &str, param: &Param, rate: u32) -> Result<Self> {
        if text.ends_with(".wav") {
            let sound = Sound::read(Path::new(text))?;
            ensure!(sound.rate == rate, "{text} is at {} Hz, not {rate}", sound.rate);
            let [left, _] = sound.sides;
            return Ok(Self::Sound(left.iter().map(|x| x.clamp(param.min, param.max)).collect()));
        }
        let number = |text: &str| -> Result<f32> {
            text.trim().parse().with_context(|| format!("`{text}` is not a number"))
        };
        if text.contains(':') {
            let points = (text.split(','))
                .map(|point| {
                    let (time, value) = point.split_once(':').context("points are time:value")?;
                    Ok((number(time)?, number(value)?))
                })
                .collect::<Result<Vec<_>>>()?;
            return Self::points(points, param);
        }
        Self::fixed(number(text)?, param)
    }

    fn fixed(value: f32, param: &Param) -> Result<Self> {
        check(value, param)?;
        Ok(Self::Fixed(value))
    }

    fn points(points: Vec<(f32, f32)>, param: &Param) -> Result<Self> {
        ensure!(!points.is_empty(), "no points");
        ensure!(points.windows(2).all(|pair| pair[0].0 <= pair[1].0), "the times must go up");
        points.iter().try_for_each(|(_, value)| check(*value, param))?;
        Ok(Self::Points(points))
    }

    fn fill(&self, start: usize, rate: u32, frames: &mut Frames) {
        for (i, frame) in frames.iter_mut().enumerate() {
            *frame = match self {
                Self::Fixed(value) => *value,
                Self::Sound(sound) => *sound.get(start + i).or(sound.last()).unwrap_or(&0.0),
                Self::Points(points) => {
                    let time = (start + i) as f32 / rate as f32;
                    let after = points.partition_point(|point| point.0 <= time);
                    match (after.checked_sub(1).map(|i| points[i]), points.get(after)) {
                        (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (time - a.0) / (b.0 - a.0),
                        (Some(a), None) => a.1,
                        (None, Some(b)) => b.1,
                        (None, None) => 0.0,
                    }
                }
            };
        }
    }
}

fn check(value: f32, param: &Param) -> Result<()> {
    let Param { min, max, unit, .. } = param;
    ensure!((*min..=*max).contains(&value), "{value} is outside {min} to {max} {unit}");
    Ok(())
}

/// One note of a score: a time, a length, and any setting of the block for this note.
#[derive(Clone, Debug, Deserialize)]
pub struct Note {
    at: f32,
    length: f32,
    /// A name such as `F#3`, or a MIDI number, instead of `freq`.
    note: Option<Json>,
    #[serde(flatten)]
    params: Map<String, Json>,
}

impl Note {
    pub fn single(length: f32) -> Self {
        Self { at: 0.0, length, note: None, params: Map::new() }
    }

    pub fn score(text: &str, seconds_per_beat: f32) -> Result<Vec<Self>> {
        let mut notes: Vec<Self> = serde_json::from_str(text)
            .context(r#"notes are a list such as [{"at": 0, "length": 0.5, "note": "C4"}]"#)?;
        for note in &mut notes {
            note.at *= seconds_per_beat;
            note.length *= seconds_per_beat;
        }
        Ok(notes)
    }

    /// The settings of the block for this note, over those of the whole run.
    fn values(&self, block: &Block, shared: &[Option<Value>]) -> Result<Vec<Option<Value>>> {
        ensure!(self.at >= 0.0, "`at` is before the start");
        ensure!(self.length > 0.0, "`length` must be above 0");
        let mut params = self.params.clone();
        if let Some(note) = &self.note {
            let freq = Number::from_f64(f64::from(frequency(note)?)).context("no such pitch")?;
            ensure!(params.insert("freq".into(), freq.into()).is_none(), "give `note` or `freq`");
        }
        let mut values = shared.to_vec();
        for (name, json) in &params {
            let index = param(block, name)?;
            ensure!(name != "gate", "`length` sets the gate");
            let param = &block.description.params[index];
            let value = match json {
                Json::Number(_) => Value::fixed(serde_json::from_value(json.clone())?, param),
                _ => serde_json::from_value(json.clone())
                    .context("not a number or a list of [seconds, value]")
                    .and_then(|points| Value::points(points, param)),
            };
            values[index] = Some(value.with_context(|| name.clone())?);
        }
        Ok(values)
    }
}

/// The frequency of `C4`, `Bb3`, `F#5` or a MIDI number.
fn frequency(note: &Json) -> Result<f32> {
    let midi = match note {
        Json::Number(number) => number.as_f64().unwrap_or_default() as f32,
        Json::String(name) => {
            let parse = || {
                let semitone =
                    "C D EF G A B".find(name.chars().next()?.to_ascii_uppercase())? as i32;
                let octave = name[1..].trim_start_matches(['#', 'b']);
                let signs = &name[1..name.len() - octave.len()];
                let sharp = signs.matches('#').count() as i32 - signs.matches('b').count() as i32;
                Some(((octave.parse::<i32>().ok()? + 1) * 12 + semitone + sharp) as f32)
            };
            parse().with_context(|| format!("`{name}` is not a note such as C4, F#3 or Bb2"))?
        }
        _ => bail!("`note` is a name such as C4, or a MIDI number"),
    };
    Ok(440.0 * 2f32.powf((midi - 69.0) / 12.0))
}

pub fn param(block: &Block, name: &str) -> Result<usize> {
    block.description.param(name).with_context(|| {
        let names: Vec<_> =
            (block.description.params.iter()).map(|param| param.name.as_str()).collect();
        format!("`{}` has no `{name}`. It has: {}", block.name, names.join(", "))
    })
}

pub enum Length {
    Exact(usize),
    /// At least this long, then until it is silent for a while, but at most so much longer.
    UntilSilent {
        least: usize,
        rest: usize,
        longest: usize,
    },
}

/// Runs one copy of a block from its first sample.
fn run(
    block: &Block,
    rate: u32,
    inputs: &[Sound],
    values: &[Option<Value>],
    length: Length,
) -> Result<Sound> {
    let mut running = block.start(rate)?;
    for (param, spec) in block.description.params.iter().enumerate() {
        running.set_param(param, &[spec.default; FRAMES]);
    }
    let latency = (block.description.latency_ms * rate as f32 / 1000.0).round() as usize;
    let mut sound = Sound::silent(rate, 0);
    let mut heard = 0;
    let mut row = [0.0; FRAMES];
    loop {
        let start = sound.len();
        let over = match length {
            Length::Exact(length) => start >= length + latency,
            Length::UntilSilent { least, rest, longest } => {
                start >= least + latency && (start >= heard + rest || start >= least + longest)
            }
        };
        if over {
            break;
        }
        for (index, input) in inputs.iter().enumerate() {
            for (side, samples) in input.sides.iter().enumerate() {
                let samples = samples.get(start..).unwrap_or_default();
                row = [0.0; FRAMES];
                row.iter_mut().zip(samples).for_each(|(x, sample)| *x = *sample);
                running.set_input(index, side, &row);
            }
        }
        for (param, value) in values.iter().enumerate() {
            match value {
                None => {}
                Some(Value::Fixed(_)) if start > 0 => {}
                Some(value) => {
                    value.fill(start, rate, &mut row);
                    running.set_param(param, &row);
                }
            }
        }
        let frames = running.process()?;
        if let Some(i) = (0..FRAMES).find(|&i| !(frames[0][i] + frames[1][i]).is_finite()) {
            let time = (start + i) as f32 / rate as f32;
            bail!("`{}` gives a value that is not a number at {time:.3} s", block.name);
        }
        for (side, frames) in sound.sides.iter_mut().zip(&frames) {
            side.extend_from_slice(frames);
            if let Some(last) = frames.iter().rposition(|x| x.abs() > QUIET) {
                heard = heard.max(start + last + 1);
            }
        }
    }
    let end = match length {
        Length::Exact(length) => length + latency,
        Length::UntilSilent { least, .. } => heard.max(least + latency),
    };
    sound.resize(end);
    for side in &mut sound.sides {
        side.drain(..latency.min(end));
    }
    Ok(sound)
}

/// Plays each note with a copy of the block of its own.
pub fn notes(
    block: &Block,
    rate: u32,
    notes: &[Note],
    shared: &[Option<Value>],
    tail: f32,
) -> Result<Sound> {
    let gate = block.description.gate().context("it has no `gate`, so it plays no notes")?;
    let frames = |seconds: f32| (seconds * rate as f32).round() as usize;
    let mut whole = Sound::silent(rate, 0);
    for (index, note) in notes.iter().enumerate() {
        let sound = (|| {
            let mut values = note.values(block, shared)?;
            let held = frames(note.length).max(1);
            let mut on = vec![1.0; held];
            on.push(0.0);
            values[gate] = Some(Value::Sound(on));
            let length =
                Length::UntilSilent { least: held, rest: frames(NOTE_REST), longest: frames(tail) };
            let mut sound = run(block, rate, &[], &values, length)?;
            sound.resize(sound.end(QUIET));
            Ok::<_, anyhow::Error>(sound)
        })()
        .with_context(|| format!("note {}", index + 1))?;
        whole.add(&sound, frames(note.at), 1.0);
    }
    Ok(whole)
}

pub fn effect(
    block: &Block,
    inputs: &[Sound],
    values: &[Option<Value>],
    seconds: Option<f32>,
    tail: f32,
) -> Result<Sound> {
    let rate = inputs[0].rate;
    let frames = |seconds: f32| (seconds * rate as f32).round() as usize;
    let length = match seconds {
        Some(seconds) => Length::Exact(frames(seconds)),
        None => Length::UntilSilent {
            least: inputs[0].len(),
            rest: frames(EFFECT_REST),
            longest: frames(tail),
        },
    };
    run(block, rate, inputs, values, length)
}

pub fn source(block: &Block, rate: u32, values: &[Option<Value>], seconds: f32) -> Result<Sound> {
    let length = Length::Exact((seconds * rate as f32).round() as usize);
    run(block, rate, &[], values, length)
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use super::*;
    use crate::{compile, host};

    const RATE: u32 = 48000;

    fn values(block: &Block, set: &[(&str, f32)]) -> Vec<Option<Value>> {
        let mut values = vec![None; block.description.params.len()];
        for (name, value) in set {
            values[param(block, name).unwrap()] = Some(Value::Fixed(*value));
        }
        values
    }

    /// A tone with a hit in it, far over 0 dB.
    fn loud() -> Sound {
        let side = |hz: f32| -> Vec<f32> {
            (0..RATE / 2)
                .map(|i| {
                    let hit = if (9000..9100).contains(&i) { 8.0 } else { 1.5 };
                    hit * (std::f32::consts::TAU * hz * i as f32 / RATE as f32).sin()
                })
                .collect()
        };
        Sound { rate: RATE, sides: [side(110.0), side(3000.0)] }
    }

    /// How far the partial nearest `hz` is from it, in cents: by how its phase turns in 50 ms.
    fn cents_off(sound: &Sound, hz: f64) -> f64 {
        let phase = |start: usize| {
            let (mut re, mut im) = (0.0, 0.0);
            for i in 0..9600 {
                let window = 0.5 - 0.5 * (TAU * i as f64 / 9600.0).cos();
                let x = f64::from(sound.sides[0][start + i]) * window;
                let turn = TAU * hz * (start + i) as f64 / f64::from(RATE);
                re += x * turn.cos();
                im -= x * turn.sin();
            }
            im.atan2(re)
        };
        let turned = phase(12400) - phase(10000);
        let turned = turned - TAU * (turned / TAU).round();
        1200.0 * (1.0 + turned / TAU / 0.05 / hz).log2()
    }

    fn assert_in_tune(block: &Block, set: &[(&str, f32)]) {
        for hz in [55.0, 220.0, 880.0, 2500.0] {
            let set = [set, &[("freq", hz)]].concat();
            let sound =
                notes(block, RATE, &[Note::single(1.0)], &values(block, &set), 1.0).unwrap();
            let off = cents_off(&sound, f64::from(hz));
            assert!(off.abs() < 3.0, "{} at {hz} Hz is {off:.1} cents off", block.name);
        }
    }

    #[test]
    fn instruments_are_in_tune() {
        let synth = [("detune", 0.0), ("cutoff", 20000.0)];
        assert_in_tune(&Block::find("synth").unwrap(), &synth);
        for damp in [0.0, 0.5, 1.0] {
            assert_in_tune(&Block::find("pluck").unwrap(), &[("decay", 20.0), ("damp", damp)]);
        }
    }

    #[test]
    fn every_block_survives_the_ends_of_its_ranges() {
        std::thread::scope(|scope| {
            for (block, _) in host::list().unwrap() {
                scope.spawn(move || {
                    for end in [|param: &Param| param.min, |param: &Param| param.max] {
                        let ends: Vec<_> = (block.description.params.iter())
                            .map(|param| Some(Value::Fixed(end(param))))
                            .collect();
                        // It fails by itself on a value that is not a number.
                        let sound = if block.description.gate().is_some() {
                            notes(&block, RATE, &[Note::single(0.5)], &ends, 1.0).unwrap()
                        } else {
                            let inputs = vec![loud(); block.description.inputs];
                            effect(&block, &inputs, &ends, None, 5.0).unwrap()
                        };
                        let peak = sound.peak();
                        assert!(peak < 1000.0, "{} runs away to {peak}", block.name);
                    }
                });
            }
        });
    }

    #[test]
    fn the_limiter_holds_its_ceiling_and_is_not_late() {
        let limiter = Block::find("limiter").unwrap();
        let mut sound = loud();
        let set = values(&limiter, &[("gain", 20.0), ("ceiling", -3.0)]);
        let limited = effect(&limiter, &[sound.clone()], &set, None, 1.0).unwrap();
        assert!(limited.peak() <= 10f32.powf(-3.0 / 20.0) + 1e-6);

        sound.sides.iter_mut().flatten().for_each(|x| *x *= 0.05);
        let quiet = effect(&limiter, &[sound.clone()], &values(&limiter, &[]), None, 1.0).unwrap();
        assert_eq!(quiet.len(), sound.len());
        for (a, b) in quiet.sides.iter().flatten().zip(sound.sides.iter().flatten()) {
            assert!((a - b).abs() < 1e-5);
        }
    }

    #[test]
    fn a_new_block_builds_and_plays_in_both_languages() {
        for (name, template) in [
            ("tone.rs", include_str!("../templates/block.rs")),
            ("tone.c", include_str!("../templates/block.c")),
        ] {
            let folder = tempfile::tempdir().unwrap();
            let (source, wasm) = (folder.path().join(name), folder.path().join("tone.wasm"));
            std::fs::write(&source, template).unwrap();
            compile::compile(&source, folder.path(), &wasm).unwrap();
            assert_in_tune(&Block::open(&wasm).unwrap(), &[]);
        }
    }
}
