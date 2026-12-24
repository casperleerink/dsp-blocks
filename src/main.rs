use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{fs, io};

use anyhow::{Context, Result, anyhow, bail, ensure};
use clap::{Parser, Subcommand};

mod compile;
mod host;
mod impulse;
mod measure;
mod render;
mod sound;

use host::Block;
use render::{Note, Value};
use sound::Sound;

/// Audio building blocks. Sounds go in and out as WAV files, so they fit any other tool.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// All blocks: built-in, and those in ./blocks
    List,
    /// What a block does and all its settings
    Info { block: String },
    /// Run a block: play an instrument, or put sounds through an effect
    Run(Run),
    /// Put sounds together
    Mix {
        /// file.wav, file.wav@SECONDS or file.wav@SECONDS:DB
        #[arg(required = true)]
        sounds: Vec<String>,
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Loudness, clipping, frequency balance, stereo and silence
    Measure {
        #[arg(required = true)]
        sounds: Vec<PathBuf>,
        /// Also draw the waveform and spectrogram of the first sound to this PNG
        #[arg(long)]
        image: Option<PathBuf>,
    },
    /// Make a clean impulse response, for `convolution`, of a recording of one or of anything that
    /// rings: no silence before it, no noise in its tail, and as loud as any other
    Impulse {
        recording: PathBuf,
        /// How many times as long it rings
        #[arg(long, default_value_t = 1.0)]
        stretch: f32,
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Start a block of your own, from a file that already works: name.rs or name.c
    New { source: PathBuf },
    /// Print what `use block::*` gives a block in Rust: filters, delays, noise
    Kit,
    /// Compile a block to ./blocks, where the other commands find it by name
    Build { source: PathBuf },
    /// Write blocks, and the script that plays them, to a folder of a web page
    Web {
        folder: PathBuf,
        #[arg(required = true)]
        blocks: Vec<String>,
    },
    /// Print the skill that tells an agent how to use all this
    Skill,
}

#[derive(clap::Args)]
struct Run {
    block: String,
    /// Sounds that go in (file.wav), and settings: name=0.8, name=0:200,2:4000 to move it over
    /// time in seconds, or name=file.wav to follow a sound
    arguments: Vec<String>,
    #[arg(short, long)]
    out: PathBuf,
    /// A JSON file of notes, or - for stdin:
    /// [{"at": 0, "length": 0.5, "note": "C4", "velocity": 0.8}]. A note can hold any setting of
    /// the block, as a number or as [[seconds, value], ...] from its start
    #[arg(long)]
    notes: Option<PathBuf>,
    /// Count `at` and `length` of the notes in beats of this tempo, not seconds
    #[arg(long, requires = "notes")]
    bpm: Option<f32>,
    /// Without --notes: how long an instrument holds its one note
    #[arg(long, default_value_t = 0.5, conflicts_with = "notes")]
    hold: f32,
    /// The exact length
    #[arg(long)]
    seconds: Option<f32>,
    /// The most a sound rings on after its end, in seconds
    #[arg(long, default_value_t = 20.0)]
    tail: f32,
    /// The sample rate of an instrument. An effect takes that of its input
    #[arg(long, default_value_t = 48000)]
    rate: u32,
}

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(command: Command) -> Result<()> {
    match command {
        Command::List => {
            for (block, own) in host::list()? {
                let kind = match (block.description.inputs, block.description.plays_notes()) {
                    (0, true) => "instrument",
                    (0, false) => "source",
                    (_, false) => "effect",
                    (_, true) => "effect that hears notes",
                };
                let own = if own { " (in ./blocks)" } else { "" };
                println!("{:12} {kind:23}  {}{own}", block.name, block.description.about);
            }
            Ok(())
        }
        Command::Info { block } => info(&Block::find(&block)?),
        Command::Run(run) => run.run(),
        Command::Mix { sounds, out } => mix(&sounds, &out),
        Command::Measure { sounds, image } => {
            for path in &sounds {
                print!("{}", measure::report(&path.display().to_string(), &Sound::read(path)?));
            }
            if let Some(image) = image {
                println!("{}", measure::picture(&Sound::read(&sounds[0])?, &image)?);
            }
            Ok(())
        }
        Command::Impulse { recording, stretch, out } => {
            ensure!((0.1..=10.0).contains(&stretch), "--stretch is from 0.1 to 10");
            let sound = Sound::read(&recording)?;
            ensure!(sound.peak() > 0.0, "{} is silent", recording.display());
            let (response, found) = impulse::clean(&sound, stretch);
            save(&response, &out)?;
            print!("{found}");
            Ok(())
        }
        Command::New { source } => new(&source),
        Command::Kit => {
            print!("{}", compile::SDK_RUST);
            Ok(())
        }
        Command::Build { source } => build(&source),
        Command::Web { folder, blocks } => web(&folder, &blocks),
        Command::Skill => {
            print!("{}", include_str!("../skill/SKILL.md"));
            Ok(())
        }
    }
}

fn info(block: &Block) -> Result<()> {
    let description = &block.description;
    println!("{}: {}\n", block.name, description.about);
    for param in &description.params {
        let range = format!("{} to {} {}", param.min, param.max, param.unit);
        println!("  {:12} {range:24} default {:<8} {}", param.name, param.default, param.about);
    }
    let sounds: String = (0..description.inputs).map(|i| format!(" in{}.wav", i + 1)).collect();
    let notes = if description.plays_notes() { " --notes notes.json" } else { "" };
    let first = description.params.iter().find(|param| param.name != "gate");
    let setting = first.map_or(String::new(), |param| format!(" {}={}", param.name, param.default));
    println!("\n  dsp run {}{sounds}{notes}{setting} -o out.wav", block.name);
    if !description.starts.is_empty() {
        println!("\nSounds to start from. Change them until they are yours:");
    }
    for start in &description.starts {
        println!("\n  {}: {}\n    {}", start.name, start.about, start.settings.join(" "));
    }
    Ok(())
}

impl Run {
    fn run(self) -> Result<()> {
        let block = Block::find(&self.block)?;
        let description = &block.description;
        let (settings, sounds): (Vec<_>, Vec<_>) =
            self.arguments.iter().partition(|argument| argument.contains('='));
        let sounds =
            (sounds.iter()).map(|path| Sound::read(Path::new(path))).collect::<Result<Vec<_>>>()?;
        ensure!(
            sounds.len() <= description.inputs,
            "`{}` takes {} sounds, not {}",
            block.name,
            description.inputs,
            sounds.len()
        );
        let rate = sounds.first().map_or(self.rate, |sound| sound.rate);
        let sounds: Vec<_> = sounds.into_iter().map(|sound| sound.at_rate(rate)).collect();

        let mut values = vec![None; description.params.len()];
        for setting in settings {
            let (name, value) = setting.split_once('=').unwrap_or_default();
            let index = render::param(&block, name)?;
            let value = Value::parse(value, &description.params[index], rate);
            values[index] = Some(value.with_context(|| name.to_owned())?);
        }

        ensure!(
            description.inputs == 0 || !sounds.is_empty(),
            "`{}` is an effect: give it a sound, in.wav",
            block.name
        );
        let notes = (self.notes.as_ref())
            .map(|path| Note::score(&read(path)?, 60.0 / self.bpm.unwrap_or(60.0)))
            .transpose()?;
        ensure!(notes.is_none() || description.plays_notes(), "`{}` plays no notes", block.name);

        let sound = if description.inputs > 0 || description.voices > 0 {
            ensure!(
                description.voices == 0 || notes.is_some(),
                "`{}` hears notes: give it --notes",
                block.name
            );
            let notes = notes.unwrap_or_default();
            render::whole(&block, rate, &sounds, &notes, &values, self.seconds, self.tail)?
        } else if description.gate().is_some() {
            let notes = notes.unwrap_or_else(|| vec![Note::single(self.hold)]);
            let mut sound = render::notes(&block, rate, &notes, &values, self.tail)?;
            if let Some(seconds) = self.seconds {
                sound.resize((seconds * rate as f32).round() as usize);
            }
            sound
        } else {
            let seconds = self.seconds.context("it plays until it is stopped: give --seconds")?;
            render::whole(&block, rate, &[], &[], &values, Some(seconds), self.tail)?
        };
        save(&sound, &self.out)
    }
}

fn read(path: &Path) -> Result<String> {
    if path == Path::new("-") {
        let mut text = String::new();
        io::stdin().read_to_string(&mut text)?;
        return Ok(text);
    }
    fs::read_to_string(path).with_context(|| path.display().to_string())
}

/// Says at once what a render often gets wrong.
fn save(sound: &Sound, out: &Path) -> Result<()> {
    sound.write(out)?;
    let peak = sound.peak();
    let note = if peak < 1e-4 {
        "  SILENT"
    } else if peak > 1.0 {
        "  over 0 dB: turn it down or put it through `limiter`"
    } else {
        ""
    };
    println!("{}: {:.2} s, peak {:.1} dB{note}", out.display(), sound.seconds(), measure::db(peak));
    Ok(())
}

fn mix(sounds: &[String], out: &Path) -> Result<()> {
    let mut whole: Option<Sound> = None;
    let mut parts = Vec::new();
    for text in sounds {
        let (path, place) = text.rsplit_once('@').unwrap_or((text, "0"));
        let (at, db) = place.split_once(':').unwrap_or((place, "0"));
        let number = |text: &str| -> Result<f32> {
            text.parse().with_context(|| format!("{path}: `{text}` is not a number"))
        };
        let (at, db) = (number(at)?, number(db)?);
        ensure!(at >= 0.0, "{path}: it starts before 0 s");
        let sound = Sound::read(Path::new(path))?;
        let whole = whole.get_or_insert_with(|| Sound::silent(sound.rate, 0));
        ensure!(whole.rate == sound.rate, "{path} is at {} Hz, not {}", sound.rate, whole.rate);
        let mut part = Sound::silent(sound.rate, 0);
        part.add(&sound, (at * sound.rate as f32).round() as usize, 10f32.powf(db / 20.0));
        whole.add(&part, 0, 1.0);
        parts.push(part);
    }
    let whole = whole.context("no sounds")?;
    save(&whole, out)?;
    print!("{}", measure::arrangement(&whole, &parts));
    Ok(())
}

fn new(source: &Path) -> Result<()> {
    ensure!(!source.exists(), "{} is already there", source.display());
    let template = match source.extension().and_then(|extension| extension.to_str()) {
        Some("rs") => include_str!("../templates/block.rs"),
        Some("c") => include_str!("../templates/block.c"),
        _ => bail!("name it something.rs or something.c"),
    };
    fs::write(source, template)?;
    println!("{0}: a working block to change. Then: dsp build {0}", source.display());
    Ok(())
}

fn build(source: &Path) -> Result<()> {
    let name = source.file_stem().context("no file name")?.to_string_lossy();
    let work = tempfile::tempdir()?;
    let made = work.path().join(format!("{name}.wasm"));
    compile::compile(source, work.path(), &made).map_err(|error| anyhow!(error))?;
    Block::open(&made)?.start(48000)?;
    fs::create_dir_all(host::FOLDER)?;
    let out = Path::new(host::FOLDER).join(format!("{name}.wasm"));
    fs::copy(&made, &out)?;
    println!("{}: use it as `{name}`", out.display());
    Ok(())
}

fn web(folder: &Path, blocks: &[String]) -> Result<()> {
    fs::create_dir_all(folder)?;
    fs::write(folder.join("dsp-blocks.js"), include_str!("../web/dsp-blocks.js"))?;
    for name in blocks {
        let block = Block::find(name)?;
        fs::write(folder.join(format!("{}.wasm", block.name)), &block.wasm)?;
    }
    println!(
        "{}: dsp-blocks.js and {} blocks. How to use them is at the top of the script",
        folder.display(),
        blocks.len()
    );
    Ok(())
}
