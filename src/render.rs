//! Runs a block over a sound or over notes.

use std::array::from_fn;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Map, Number, Value as Json};

use crate::host::{Block, FRAMES, Param, VOICE_ROWS};
use crate::sound::Sound;

/// Quieter than this is silence.
const QUIET: f32 = 1e-5;
/// As quiet as a note must be to be over: far less, as many notes or a whole piece through an
/// impulse response add up.
const NOTE_QUIET: f32 = 1e-6;
/// How long a note must be silent before it is over.
const NOTE_REST: f32 = 0.25;
/// How long a whole piece must be, which is longer than the space between two echoes.
const WHOLE_REST: f32 = 4.1;

/// What a setting is over time.
#[derive(Clone, Debug, PartialEq)]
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

    fn json(json: &Json, param: &Param) -> Result<Self> {
        match json {
            Json::Number(_) => Self::fixed(serde_json::from_value(json.clone())?, param),
            _ => serde_json::from_value(json.clone())
                .context("not a number or a list of [seconds, value]")
                .and_then(|points| Self::points(points, param)),
        }
        .with_context(|| param.name.clone())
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

    /// After `index` samples.
    fn at(&self, index: usize, rate: u32) -> f32 {
        match self {
            Self::Fixed(value) => *value,
            Self::Sound(sound) => *sound.get(index).or(sound.last()).unwrap_or(&0.0),
            Self::Points(points) => {
                let time = index as f32 / rate as f32;
                let after = points.partition_point(|point| point.0 <= time);
                match (after.checked_sub(1).map(|i| points[i]), points.get(after)) {
                    (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (time - a.0) / (b.0 - a.0),
                    (Some(a), None) => a.1,
                    (None, Some(b)) => b.1,
                    (None, None) => 0.0,
                }
            }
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

    /// Its settings, with its pitch as `freq`.
    fn settings(&self) -> Result<Map<String, Json>> {
        ensure!(self.at >= 0.0, "`at` is before the start");
        ensure!(self.length > 0.0, "`length` must be above 0");
        let mut params = self.params.clone();
        if let Some(note) = &self.note {
            let freq = Number::from_f64(f64::from(frequency(note)?)).context("no such pitch")?;
            ensure!(params.insert("freq".into(), freq.into()).is_none(), "give `note` or `freq`");
        }
        Ok(params)
    }

    /// The settings of the block for this note, over those of the whole run.
    fn values(&self, block: &Block, shared: &[Option<Value>]) -> Result<Vec<Option<Value>>> {
        let mut values = shared.to_vec();
        for (name, json) in &self.settings()? {
            let index = param(block, name)?;
            ensure!(name != "gate", "`length` sets the gate");
            values[index] = Some(Value::json(json, &block.description.params[index])?);
        }
        Ok(values)
    }

    /// This note for a block that hears all notes. The voice comes later.
    fn heard(&self, block: &Block, rate: u32) -> Result<Heard> {
        let settings = self.settings()?;
        let own = (settings.iter())
            .filter(|(name, _)| !["freq", "velocity"].contains(&name.as_str()))
            .map(|(name, json)| {
                let index = param(block, name)?;
                Ok((index, Value::json(json, &block.description.params[index])?))
            })
            .collect::<Result<_>>()?;
        let value = |name: &str, min, max, unit: &str| {
            let param = Param {
                name: name.into(),
                default: 0.8,
                min,
                max,
                unit: unit.into(),
                about: String::new(),
            };
            settings.get(name).map(|json| Value::json(json, &param)).transpose()
        };
        let start = frames(self.at, rate);
        Ok(Heard {
            voice: 0,
            start,
            end: start + frames(self.length, rate).max(1),
            freq: value("freq", 5.0, 20000.0, "Hz")?.context("give it a `note` or a `freq`")?,
            velocity: value("velocity", 0.0, 1.0, "ratio")?.unwrap_or(Value::Fixed(0.8)),
            own,
        })
    }
}

/// A note as one voice of a block hears it, in samples.
struct Heard {
    voice: usize,
    start: usize,
    end: usize,
    freq: Value,
    velocity: Value,
    /// Settings of the block that this note sets, until the next note starts.
    own: Vec<(usize, Value)>,
}

impl Heard {
    /// Gives every note the voice that has been free for longest, so the last note can ring out.
    fn all(notes: &[Note], block: &Block, rate: u32) -> Result<Vec<Self>> {
        let voices = block.description.voices;
        let mut heard = (notes.iter().enumerate())
            .map(|(i, note)| note.heard(block, rate).with_context(|| format!("note {}", i + 1)))
            .collect::<Result<Vec<_>>>()?;
        heard.sort_by_key(|note| note.start);
        for pair in heard.windows(2).filter(|pair| pair[0].start == pair[1].start) {
            ensure!(
                pair[0].own == pair[1].own,
                "notes that start together at {:.2} s have other settings: put them in two runs",
                pair[0].start as f32 / rate as f32
            );
        }
        let mut free = vec![None; voices];
        for note in &mut heard {
            // A voice needs a sample of rest to hear that the next note is a new one.
            note.voice = (0..voices)
                .filter(|&voice| free[voice].is_none_or(|end| end < note.start))
                .min_by_key(|&voice| free[voice])
                .with_context(|| {
                    let time = note.start as f32 / rate as f32;
                    format!("more than {voices} notes at once at {time:.2} s")
                })?;
            free[note.voice] = Some(note.end);
        }
        Ok(heard)
    }

    /// The values of a setting that notes set, or `None` if none does.
    fn setting(
        notes: &[Self],
        param: usize,
        shared: impl Fn(usize) -> f32,
        start: usize,
        rate: u32,
    ) -> Option<[f32; FRAMES]> {
        notes.iter().any(|note| note.own.iter().any(|(index, _)| *index == param)).then(|| {
            from_fn(|i| {
                let now = start + i;
                let last = notes[..notes.partition_point(|note| note.start <= now)].last();
                last.and_then(|note| {
                    let own = note.own.iter().find(|(index, _)| *index == param);
                    own.map(|(_, value)| value.at(now - note.start, rate))
                })
                .unwrap_or_else(|| shared(now))
            })
        })
    }

    /// The rows of `voice`, which keeps its pitch after the note.
    fn rows(notes: &[Self], voice: usize, start: usize, rate: u32) -> [[f32; FRAMES]; VOICE_ROWS] {
        let begun = &notes[..notes.partition_point(|note| note.start < start + FRAMES)];
        let mut own = Vec::new();
        for note in begun.iter().rev().filter(|note| note.voice == voice) {
            own.push(note);
            if note.start <= start {
                break;
            }
        }
        let mut rows = [[0.0; FRAMES], [440.0; FRAMES], [0.0; FRAMES]];
        for note in own.into_iter().rev() {
            let from = note.start.saturating_sub(start);
            let since = start + from - note.start;
            let [gate, freq, velocity] = rows.each_mut().map(|row| &mut row[from..]);
            for (i, gate) in gate.iter_mut().enumerate() {
                *gate = f32::from(u8::from(note.start + since + i < note.end));
            }
            for (i, freq) in freq.iter_mut().enumerate() {
                *freq = note.freq.at(since + i, rate);
            }
            for (i, velocity) in velocity.iter_mut().enumerate() {
                *velocity = note.velocity.at(since + i, rate);
            }
        }
        rows
    }
}

fn frames(seconds: f32, rate: u32) -> usize {
    (seconds * rate as f32).round() as usize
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
        quiet: f32,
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
    notes: &[Heard],
    length: Length,
) -> Result<Sound> {
    let mut running = block.start(rate)?;
    for (param, spec) in block.description.params.iter().enumerate() {
        running.set_param(param, &[spec.default; FRAMES]);
    }
    let latency = (block.description.latency_ms * rate as f32 / 1000.0).round() as usize;
    let mut sound = Sound::silent(rate, 0);
    let quiet = match length {
        Length::Exact(_) => QUIET,
        Length::UntilSilent { quiet, .. } => quiet,
    };
    let mut heard = 0;
    loop {
        let start = sound.len();
        let over = match length {
            Length::Exact(length) => start >= length + latency,
            Length::UntilSilent { least, rest, longest, .. } => {
                start >= least + latency && (start >= heard + rest || start >= least + longest)
            }
        };
        if over {
            break;
        }
        for (index, input) in inputs.iter().enumerate() {
            for (side, samples) in input.sides.iter().enumerate() {
                let samples = samples.get(start..).unwrap_or_default();
                let mut row = [0.0; FRAMES];
                row.iter_mut().zip(samples).for_each(|(x, sample)| *x = *sample);
                running.set_input(index, side, &row);
            }
        }
        for (param, value) in values.iter().enumerate() {
            let default = block.description.params[param].default;
            let shared = |now| value.as_ref().map_or(default, |value| value.at(now, rate));
            if let Some(row) = Heard::setting(notes, param, shared, start, rate) {
                running.set_param(param, &row);
                continue;
            }
            match value {
                None => {}
                Some(Value::Fixed(_)) if start > 0 => {}
                Some(value) => {
                    running.set_param(param, &from_fn(|i| value.at(start + i, rate)));
                }
            }
        }
        for voice in 0..block.description.voices {
            for (index, row) in Heard::rows(notes, voice, start, rate).iter().enumerate() {
                running.set_voice(voice, index, row);
            }
        }
        let frames = running.process()?;
        if let Some(i) = (0..FRAMES).find(|&i| !(frames[0][i] + frames[1][i]).is_finite()) {
            let time = (start + i) as f32 / rate as f32;
            bail!("`{}` gives a value that is not a number at {time:.3} s", block.name);
        }
        for (side, frames) in sound.sides.iter_mut().zip(&frames) {
            side.extend_from_slice(frames);
            if let Some(last) = frames.iter().rposition(|x| x.abs() > quiet) {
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
    let mut whole = Sound::silent(rate, 0);
    for (index, note) in notes.iter().enumerate() {
        let sound = (|| {
            let mut values = note.values(block, shared)?;
            let held = frames(note.length, rate).max(1);
            let mut on = vec![1.0; held];
            on.push(0.0);
            values[gate] = Some(Value::Sound(on));
            let length = Length::UntilSilent {
                least: held,
                quiet: NOTE_QUIET,
                rest: frames(NOTE_REST, rate),
                longest: frames(tail, rate),
            };
            let mut sound = run(block, rate, &[], &values, &[], length)?;
            sound.resize(sound.end(NOTE_QUIET));
            Ok::<_, anyhow::Error>(sound)
        })()
        .with_context(|| format!("note {}", index + 1))?;
        whole.add(&sound, frames(note.at, rate), 1.0);
    }
    Ok(whole)
}

/// One copy of the block for the whole piece: an effect, or a block that hears all notes.
pub fn whole(
    block: &Block,
    rate: u32,
    inputs: &[Sound],
    notes: &[Note],
    values: &[Option<Value>],
    seconds: Option<f32>,
    tail: f32,
) -> Result<Sound> {
    let notes = Heard::all(notes, block, rate)?;
    let ends = inputs.iter().map(Sound::len).chain(notes.iter().map(|note| note.end));
    let length = match seconds {
        Some(seconds) => Length::Exact(frames(seconds, rate)),
        None => Length::UntilSilent {
            least: ends.max().unwrap_or(0),
            quiet: QUIET,
            rest: frames(WHOLE_REST, rate),
            longest: frames(tail, rate),
        },
    };
    run(block, rate, inputs, values, &notes, length)
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use super::*;
    use crate::{compile, host, measure};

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
    fn a_block_with_voices_hears_every_note() {
        let folder = tempfile::tempdir().unwrap();
        let (source, wasm) = (folder.path().join("organ.rs"), folder.path().join("organ.wasm"));
        let organ = "use block::*;
            block! { Organ, about: \"Sines.\", inputs: 0, voices: 2, params: {} }
            struct Organ { rate: f32, phases: [f64; 2] }
            impl Organ {
                fn new(rate: f32) -> Self { Self { rate, phases: [0.0; 2] } }
                fn process(&mut self, _: &[Stereo; INPUTS], output: &mut Stereo, params: &Params) {
                    for i in 0..FRAMES {
                        output[0][i] = 0.0;
                        for (voice, phase) in params.voices.iter().zip(&mut self.phases) {
                            *phase += f64::from(voice.freq[i] / self.rate);
                            output[0][i] += (*phase * std::f64::consts::TAU).sin() as f32
                                * voice.gate[i] * voice.velocity[i];
                        }
                    }
                }
            }";
        std::fs::write(&source, organ).unwrap();
        compile::compile(&source, folder.path(), &wasm).unwrap();
        let block = Block::open(&wasm).unwrap();
        let play = |score: &str| {
            whole(&block, RATE, &[], &Note::score(score, 1.0).unwrap(), &[], None, 1.0)
        };

        let chord = r#"{"at": 0, "length": 1, "note": "A3"}, {"at": 0, "length": 1, "note": "E4", "velocity": 0.5}"#;
        let sound =
            play(&format!(r#"[{chord}, {{"at": 1.5, "length": 0.5, "note": "C4"}}]"#)).unwrap();
        for hz in [220.0, 329.628] {
            assert!(cents_off(&sound, hz).abs() < 3.0);
        }
        let left = &sound.sides[0];
        let peak = |from: f32, to: f32| {
            let range = frames(from, RATE)..frames(to, RATE);
            left[range].iter().fold(0f32, |most, x| most.max(x.abs()))
        };
        assert!((peak(0.0, 1.0) - 1.3).abs() < 0.01, "both notes, each as loud as it was asked");
        assert_eq!(peak(1.0, 1.5), 0.0);
        assert_eq!(left.len(), frames(2.0, RATE));

        let error = play(&format!(r#"[{chord}, {{"at": 0.5, "length": 1, "note": "C4"}}]"#));
        assert!(error.is_err_and(|error| error.to_string().contains("more than 2 notes")));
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
                        let inputs = vec![loud(); block.description.inputs];
                        let notes = match block.description.voices {
                            0 => vec![],
                            _ => Note::score(r#"[{"at": 0, "length": 1, "freq": 20}, {"at": 0.2, "length": 1, "freq": 12000}]"#, 1.0).unwrap(),
                        };
                        let sound = whole(&block, RATE, &inputs, &notes, &ends, None, 5.0).unwrap();
                        let peak = sound.peak();
                        // Two loud tones convolved are this loud by right. What runs away gets far beyond.
                        assert!(peak < 1e5, "{} runs away to {peak}", block.name);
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
        let limited = whole(&limiter, RATE, &[sound.clone()], &[], &set, None, 1.0).unwrap();
        assert!(limited.peak() <= 10f32.powf(-3.0 / 20.0) + 1e-6);

        sound.sides.iter_mut().flatten().for_each(|x| *x *= 0.05);
        let quiet = whole(&limiter, RATE, &[sound.clone()], &[], &values(&limiter, &[]), None, 1.0)
            .unwrap();
        assert_eq!(quiet.len(), sound.len());
        for (a, b) in quiet.sides.iter().flatten().zip(sound.sides.iter().flatten()) {
            assert!((a - b).abs() < 1e-5);
        }
    }

    /// Seconds of noise that dies, different on both sides.
    fn echo(seconds: f32) -> Sound {
        let mut seed = 1u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed as i32 as f32 / i32::MAX as f32
        };
        let sides = [(); 2].map(|()| {
            (0..frames(seconds, RATE))
                .map(|i| noise() * (-4.0 * i as f32 / RATE as f32 / seconds).exp())
                .collect()
        });
        Sound { rate: RATE, sides }
    }

    #[test]
    fn convolution_is_exact_and_not_late_even_while_the_response_comes_in() {
        let block = Block::find("convolution").unwrap();
        let response = echo(0.7);
        let [dry, _] = echo(0.5).sides;
        let sound = Sound { rate: RATE, sides: [dry.clone(), dry.clone()] };
        let set = values(&block, &[("mix", 1.0), ("movement", 0.0)]);
        let wet = whole(&block, RATE, &[sound, response.clone()], &[], &set, None, 5.0).unwrap();
        for at in (0..wet.len()).step_by(331) {
            for (wet, response) in wet.sides.iter().zip(&response.sides) {
                let sum: f64 = (0..dry.len().min(at + 1))
                    .filter_map(|i| Some(f64::from(dry[i]) * f64::from(*response.get(at - i)?)))
                    .sum();
                assert!((sum - f64::from(wet[at])).abs() < 1e-4, "{sum} is {} at {at}", wet[at]);
            }
        }
    }

    #[test]
    fn a_sound_from_one_side_fills_the_place() {
        let block = Block::find("convolution").unwrap();
        let [dry, _] = echo(0.5).sides;
        let sound = Sound { rate: RATE, sides: [dry.clone(), vec![0.0; dry.len()]] };
        let set = values(&block, &[("mix", 1.0)]);
        let wet = whole(&block, RATE, &[sound, echo(1.5)], &[], &set, None, 5.0).unwrap();
        let level = |side: &[f32], from, to| {
            let part = &side[frames(from, RATE)..frames(to, RATE)];
            measure::db((part.iter().map(|x| x * x).sum::<f32>() / part.len() as f32).sqrt())
        };
        let [left, right] = &wet.sides;
        assert!(level(left, 0.0, 0.02) > level(right, 0.0, 0.02) + 20.0, "it lost its side");
        assert!((level(left, 0.8, 1.5) - level(right, 0.8, 1.5)).abs() < 2.0, "half a place");
    }

    #[test]
    fn a_place_rings_as_long_as_asked_and_is_as_loud_as_any_other() {
        let block = Block::find("place").unwrap();
        for (size, distance, decay) in [(3.0, 1.0, 0.5), (30.0, 10.0, 2.0), (90.0, 30.0, 6.0)] {
            let set = [("length", size), ("width", size * 0.6), ("height", size * 0.4)];
            let set =
                [&set[..], &[("distance", distance), ("decay", decay), ("bass", 1.0)]].concat();
            let answer =
                notes(&block, RATE, &[Note::single(0.01)], &values(&block, &set), 20.0).unwrap();
            let (_, found) = crate::impulse::clean(&answer, 1.0);
            let ring: f32 = (found.split("500 Hz ").nth(1).unwrap().split(' ').next().unwrap())
                .parse()
                .unwrap();
            assert!((ring / decay - 1.0).abs() < 0.2, "{decay} s became {ring} s");
            let energy: f32 = answer.sides.iter().flatten().map(|x| x * x / 2.0).sum();
            assert!((0.1..2.0).contains(&energy), "{size} m is {energy} times as loud");
        }
    }

    #[test]
    fn a_drum_rings_and_never_hits_the_same_way_twice() {
        let drum = Block::find("drum").unwrap();
        let score = r#"[{"at": 0, "length": 0.1, "freq": 70, "velocity": 0.9}, {"at": 6, "length": 0.1, "freq": 70, "velocity": 0.9}]"#;
        let notes = Note::score(score, 1.0).unwrap();
        let sound = whole(&drum, RATE, &[], &notes, &values(&drum, &[]), None, 20.0).unwrap();
        let left = |from: f32, to: f32| &sound.sides[0][frames(from, RATE)..frames(to, RATE)];
        let energy = |x: &[f32]| x.iter().map(|x| x * x).sum::<f32>();
        assert!(energy(left(0.1, 0.6)) > 0.4 * energy(left(0.0, 0.1)), "a slap, not a boom");
        let apart: Vec<_> = left(0.0, 1.0).iter().zip(left(6.0, 7.0)).map(|(a, b)| a - b).collect();
        assert!(energy(&apart) > 0.1 * energy(left(0.0, 1.0)));
    }

    #[test]
    fn a_note_moves_a_setting_for_itself_only() {
        let throat = Block::find("throat").unwrap();
        let score = r#"[{"at": 0, "length": 1, "freq": 73, "mouth": [[0, -1], [0.5, -1], [0.6, 1]]}, {"at": 2, "length": 1, "freq": 73}]"#;
        let notes = Note::score(score, 1.0).unwrap();
        let set = values(&throat, &[("singers", 1.0), ("mouth", -1.0)]);
        let sound = whole(&throat, RATE, &[], &notes, &set, None, 1.0).unwrap();
        let peak = |from: f32, to: f32| {
            let range = frames(from, RATE)..frames(to, RATE);
            sound.sides[0][range].iter().fold(0.0_f32, |most, x| most.max(x.abs()))
        };
        assert!(peak(0.7, 1.0) > 0.05);
        assert_eq!((peak(0.0, 0.5), peak(2.0, 3.0)), (0.0, 0.0));
    }

    #[test]
    fn a_space_starts_at_once_and_rings_as_long_and_as_loud_as_asked() {
        let reverb = Block::find("reverb").unwrap();
        let mut hit = Sound::silent(RATE, 1000);
        for i in 0..1000 {
            let x = (i as f32 / RATE as f32 * 500.0 * TAU as f32).sin();
            hit.sides[i / 500][i] = x;
        }
        let energy = |x: &[f32]| x.iter().map(|x| x * x).sum::<f32>();
        for (size, decay) in [(5.0, 0.4), (35.0, 2.0), (100.0, 7.0)] {
            let set = [("size", size), ("decay", decay), ("bass", 1.0), ("mix", 1.0)];
            let sound =
                whole(&reverb, RATE, &[hit.clone()], &[], &values(&reverb, &set), None, 9.0)
                    .unwrap();
            let [left, right] = &sound.sides;
            let within = |from: f32, to: f32| {
                let range = frames(from, RATE).min(left.len())..frames(to, RATE).min(left.len());
                energy(&left[range.clone()]) + energy(&right[range])
            };
            let rest = |from: f32| 10.0 * within(from, 1e3).log10();
            let rings = 60.0 / (rest(0.2 * decay) - rest(0.6 * decay)) * 0.4 * decay;
            assert!((rings / decay - 1.0).abs() < 0.12, "{rings} s, not {decay}");
            let louder = 10.0
                * (within(0.0, 1e3) / hit.sides.iter().map(|side| energy(side)).sum::<f32>())
                    .log10();
            assert!(louder.abs() < 2.0, "{louder} dB louder at {size} m");
            let ideal = 1.0 - 10f32.powf(-6.0 * 0.1 / decay);
            let early = within(0.0, 0.1) / within(0.0, 1e3);
            assert!(early > ideal / 3.0, "a gap at {size} m: {early} of {ideal}");
            let alike = left.iter().zip(right).map(|(a, b)| a * b).sum::<f32>();
            assert!(alike.abs() < 0.2 * (energy(left) * energy(right)).sqrt());
        }

        let mut click = Sound::silent(RATE, FRAMES);
        click.sides[0][0] = 1.0;
        let highs = [2500.0, 5000.0, 9000.0, 18000.0].map(|damp| {
            let set = values(&reverb, &[("damp", damp), ("mix", 1.0)]);
            let sound = whole(&reverb, RATE, &[click.clone()], &[], &set, None, 3.0).unwrap();
            sound.sides[0].windows(2).map(|x| (x[1] - x[0]).powi(2)).sum::<f32>()
        });
        assert!(highs.is_sorted_by(|a, b| a < b), "a higher `damp` is not brighter: {highs:?}");
    }

    /// A second of tones: how high in Hz, how loud and until when in seconds.
    fn tones(tones: &[(f64, f32, f64)]) -> Sound {
        let mut sound = Sound::silent(RATE, RATE as usize);
        for (i, at) in (0..RATE as usize).map(|i| (i, i as f64 / f64::from(RATE))) {
            for (hz, level, _) in tones.iter().filter(|(.., until)| at < *until) {
                let x = level * (at * hz * TAU).sin() as f32;
                sound.sides.iter_mut().for_each(|side| side[i] += x);
            }
        }
        sound
    }

    /// In dB, how much there is of a tone in the half second that starts at `from`.
    fn tone(sound: &Sound, hz: f64, from: f32) -> f64 {
        let [mut re, mut im] = [0.0; 2];
        let half = RATE as usize / 2;
        for (i, x) in sound.sides[0].iter().enumerate().skip(frames(from, RATE)).take(half) {
            let (sin, cos) = (i as f64 / f64::from(RATE) * hz * TAU).sin_cos();
            re += f64::from(*x) * cos;
            im += f64::from(*x) * sin;
        }
        20.0 * (re.hypot(im) / (half / 2) as f64 + 1e-9).log10()
    }

    #[test]
    fn the_filter_cuts_the_same_clean_or_analog_but_only_the_ladder_warms() {
        let filter = Block::find("filter").unwrap();
        let through = |hz: f64, level: f32, set: &[(&str, f32)]| {
            let sound = tones(&[(hz, level, 1.0)]);
            whole(&filter, RATE, &[sound], &[], &values(&filter, set), None, 0.0).unwrap()
        };
        for analog in [0.0, 1.0] {
            for (kind, kept, cut) in [(0.0, 100.0, 4000.0), (2.0, 8000.0, 250.0)] {
                let set =
                    [("analog", analog), ("kind", kind), ("cutoff", 1000.0), ("resonance", 0.0)];
                let quiet = |hz: f64| tone(&through(hz, 0.01, &set), hz, 0.25) + 40.0;
                assert!(quiet(kept).abs() < 1.5, "{analog} {kind} loses {}", quiet(kept));
                assert!(quiet(cut) < -44.0, "{analog} {kind} leaves {}", quiet(cut));
            }
            let loud = through(200.0, 0.5, &[("analog", analog), ("drive", 6.0)]);
            let second = tone(&loud, 400.0, 0.25) - tone(&loud, 200.0, 0.25);
            assert_eq!(second > -60.0, analog > 0.5, "{second} dB of an even overtone");
        }
    }

    #[test]
    fn the_eq_sets_each_band_and_nothing_else() {
        let eq = Block::find("eq").unwrap();
        let mut click = Sound::silent(RATE, RATE as usize);
        click.sides.iter_mut().for_each(|side| side[4800] = 1.0);
        let bands = [
            ("sub", 34.0, -30.0),
            ("bass", 110.0, 6.0),
            ("low_mid", 316.0, -9.0),
            ("mid", 1000.0, 0.0),
            ("high_mid", 3162.0, 12.0),
            ("high", 7071.0, -6.0),
            ("air", 14142.0, 3.0),
        ];
        let set = values(&eq, &bands.map(|(name, _, db)| (name, db)));
        let made = whole(&eq, RATE, &[click.clone()], &[], &set, None, 0.0).unwrap();
        for (name, hz, asked) in bands {
            let is = tone(&made, hz, 0.0) - tone(&click, hz, 0.0);
            assert!((is - f64::from(asked)).abs() < 0.5, "{name} is {is:.1} dB, not {asked}");
        }
        assert!(made.sides[0][..4799].iter().all(|x| x.abs() < 1e-4), "it comes too early");
        let still = whole(&eq, RATE, &[click.clone()], &[], &values(&eq, &[]), None, 0.0).unwrap();
        for (was, is) in click.sides[0].iter().zip(&still.sides[0]) {
            assert!((was - is).abs() < 1e-4, "it changes a sound with nothing set");
        }
    }

    #[test]
    fn the_eq_makes_room_only_where_and_while_a_second_sound_is_covered() {
        let eq = Block::find("eq").unwrap();
        let pad = tones(&[(300.0, 0.1, 1.0), (3000.0, 0.1, 1.0)]);
        let after = |level: f32, until: f64| {
            let lead = tones(&[(3000.0, level, until)]);
            let set = values(&eq, &[("room", 6.0)]);
            let made = whole(&eq, RATE, &[pad.clone(), lead], &[], &set, None, 0.0).unwrap();
            [300.0, 3000.0].map(|hz| tone(&made, hz, 0.5) - tone(&pad, hz, 0.5))
        };
        let [low, high] = after(0.1, 1.0);
        assert!(low.abs() < 0.5 && (-6.0..-2.0).contains(&high), "covered: {low:.1} {high:.1}");
        let [low, high] = after(1.0, 1.0);
        assert!(low.abs() < 0.5 && high.abs() < 0.5, "not covered: {low:.1} {high:.1}");
        let [_, high] = after(0.1, 0.1);
        assert!(high.abs() < 1.0, "it stays away when the second sound is over: {high:.1}");
    }

    #[test]
    fn every_sound_to_start_from_plays() {
        let score = r#"[{"at": 0, "length": 1, "note": "C3"}]"#;
        let note = Note::score(score, 1.0).unwrap();
        for (block, _) in host::list().unwrap() {
            for start in &block.description.starts {
                let mut set = values(&block, &[]);
                for setting in &start.settings {
                    let (name, value) = setting.split_once('=').unwrap();
                    let index = param(&block, name).unwrap();
                    let param = &block.description.params[index];
                    set[index] = Some(Value::parse(value, param, RATE).unwrap());
                }
                let peak = whole(&block, RATE, &[], &note, &set, None, 2.0).unwrap().peak();
                assert!((0.01..1.0).contains(&peak), "{} peaks at {peak}", start.name);
            }
        }
    }

    #[test]
    fn a_synth_is_in_tune_and_a_loud_chord_adds_no_notes_of_its_own() {
        let synth = Block::find("synth").unwrap();
        let play = |chord: &[f32], analog: f32| {
            let notes: Vec<_> = (chord.iter())
                .map(|hz| format!(r#"{{"at": 0, "length": 1, "freq": {hz}, "velocity": 1}}"#))
                .collect();
            let notes = Note::score(&format!("[{}]", notes.join(",")), 1.0).unwrap();
            let set = [("shape", 0.0), ("level2", 0.0), ("analog", analog), ("touch", 1.0)];
            whole(&synth, RATE, &[], &notes, &values(&synth, &set), None, 1.0).unwrap()
        };
        for hz in [55.0, 440.0, 2500.0] {
            let off = cents_off(&play(&[hz], 0.0), f64::from(hz));
            assert!(off.abs() < 1.0, "{hz} Hz is {off:.1} cents off");
        }

        let sound = play(&[73.0, 110.0, 233.0, 349.0, 440.0, 587.0], 0.5);
        let level = |hz: f64| {
            let [mut re, mut im] = [0.0; 2];
            for i in 0..12_000 {
                let window = 1.0 - (TAU * i as f64 / 12_000.0).cos();
                let x = f64::from(sound.sides[0][24_000 + i]) * window;
                let (sin, cos) = (TAU * hz * i as f64 / f64::from(RATE)).sin_cos();
                (re, im) = (re + x * cos, im + x * sin);
            }
            20.0 * re.hypot(im).log10()
        };
        for between in [587.0 - 440.0, 2.0 * 440.0 - 587.0, 2.0 * 587.0 - 440.0] {
            let added = level(between) - level(440.0);
            assert!(added < -30.0, "{added:.0} dB at {between} Hz, which nobody played");
        }
    }

    #[test]
    fn a_solo_synth_strikes_each_note_that_does_not_overlap_and_every_ring_dies() {
        let synth = Block::find("synth").unwrap();
        let play = |score: &str, set: &[(&str, f32)]| {
            let notes = Note::score(score, 1.0).unwrap();
            let set = values(&synth, &[&[("solo", 1.0)], set].concat());
            whole(&synth, RATE, &[], &notes, &set, None, 12.0).unwrap()
        };
        let peak = |sound: &Sound, from: f32, to: f32| {
            let range = frames(from, RATE)..frames(to, RATE);
            sound.sides[0][range].iter().fold(0f32, |most, x| most.max(x.abs()))
        };
        let short = [("decay", 0.1), ("sustain", 0.0)];
        let first = r#"{"at": 0, "length": 0.5, "note": "A3"}"#;
        let touching = format!(r#"[{first}, {{"at": 0.5, "length": 0.5, "note": "C4"}}]"#);
        assert!(peak(&play(&touching, &short), 0.5, 1.0) > 0.05);
        let overlapping = format!(r#"[{first}, {{"at": 0.4, "length": 0.6, "note": "C4"}}]"#);
        assert!(peak(&play(&overlapping, &short), 0.5, 1.0) < 0.01);

        let struck = [("level", 0.0), ("level2", 0.0), ("strike", 1.0), ("body", 1.0)];
        let sound = play(&format!("[{first}]"), &[&struck[..], &[("ring", 60.0)]].concat());
        assert!(peak(&sound, 10.0, 12.0) < 0.5 * peak(&sound, 0.0, 2.0));
    }

    #[test]
    fn a_flute_is_in_tune_and_slurs_only_what_a_player_can() {
        let flute = Block::find("flute").unwrap();
        let play = |first: &str, length: f32, second: &str| {
            let score = format!(
                r#"[{{"at": 0, "length": {length}, "note": "{first}"}},
                    {{"at": 0.5, "length": 0.5, "note": "{second}"}}]"#
            );
            let notes = Note::score(&score, 1.0).unwrap();
            let set = values(&flute, &[("vibrato", 0.0)]);
            whole(&flute, RATE, &[], &notes, &set, None, 1.0).unwrap()
        };
        let off = cents_off(&play("D5", 0.5, "E5"), 587.33);
        assert!(off.abs() < 6.0, "{off:.1} cents off");

        // How far it falls between the notes, in dB.
        let dip = |sound: Sound| {
            let level = |at: f32| {
                let range = frames(at, RATE)..frames(at + 0.006, RATE);
                sound.sides[0][range].iter().map(|x| x * x).sum::<f32>()
            };
            let lowest = (0..40).map(|i| level(0.48 + 0.002 * i as f32)).fold(f32::MAX, f32::min);
            10.0 * (level(0.4).min(level(0.7)) / lowest).log10()
        };
        let slurred = dip(play("D5", 0.5, "E5"));
        assert!(slurred < 7.0, "a slur dips {slurred:.1} dB");
        for (what, sound) in
            [("a gap", play("D5", 0.47, "E5")), ("the same note", play("D5", 0.5, "D5"))]
        {
            let tongued = dip(sound);
            assert!(tongued > slurred + 3.0, "{what} dips {tongued:.1} dB, a slur {slurred:.1}");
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
