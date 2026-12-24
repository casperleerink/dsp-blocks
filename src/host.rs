//! Finds a block, reads what it says of itself, and runs it.

use std::path::{Path, PathBuf};
use std::{fs, str};

use anyhow::{Context, Result, anyhow, bail, ensure};
use wasmtime::{Engine, Instance, Memory, Module, Store, TypedFunc};

pub const FRAMES: usize = 128;
pub type Frames = [f32; FRAMES];
/// Gate, freq and velocity.
pub const VOICE_ROWS: usize = 3;

const BUILT_IN: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/builtin.rs"));
/// Where a project keeps its own blocks and those of others.
pub const FOLDER: &str = "blocks";

#[derive(Clone, Debug)]
pub struct Param {
    pub name: String,
    pub default: f32,
    pub min: f32,
    pub max: f32,
    pub unit: String,
    pub about: String,
}

/// Settings that make a sound of their own, to go on from.
#[derive(Clone, Debug)]
pub struct Start {
    pub name: String,
    /// As `name=value`.
    pub settings: Vec<String>,
    pub about: String,
}

#[derive(Clone, Debug, Default)]
pub struct Description {
    pub about: String,
    pub inputs: usize,
    /// How many notes one copy hears at the same time. 0: a block with a gate plays one note.
    pub voices: usize,
    pub latency_ms: f32,
    pub params: Vec<Param>,
    pub starts: Vec<Start>,
}

impl Description {
    fn parse(text: &str) -> Result<Self> {
        let mut description = Self::default();
        for line in text.lines() {
            let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
            (|| {
                match word {
                    "about" => description.about = rest.into(),
                    "inputs" => description.inputs = rest.parse()?,
                    "voices" => description.voices = rest.parse()?,
                    "latency_ms" => description.latency_ms = rest.parse()?,
                    "param" => description.params.push(Param::parse(rest)?),
                    "start" => description.starts.push(Start::parse(rest)?),
                    _ => bail!("no such word: `{word}`"),
                }
                Ok(())
            })()
            .with_context(|| format!("in its description, line `{line}`"))?;
        }
        ensure!(!description.about.is_empty(), "its description has no `about`");
        Ok(description)
    }

    pub fn param(&self, name: &str) -> Option<usize> {
        self.params.iter().position(|param| param.name == name)
    }

    pub fn gate(&self) -> Option<usize> {
        self.param("gate")
    }

    pub fn plays_notes(&self) -> bool {
        self.voices > 0 || self.gate().is_some()
    }

    fn rows(&self) -> usize {
        self.inputs * 2 + 2 + self.params.len() + self.voices * VOICE_ROWS
    }
}

impl Start {
    fn parse(text: &str) -> Result<Self> {
        let (name, rest) = text.split_once(' ').context("a start is: name settings about")?;
        let words: Vec<_> = rest.split(' ').collect();
        let (settings, about) =
            words.split_at(words.iter().take_while(|word| word.contains('=')).count());
        let settings = settings.iter().map(|&setting| setting.into()).collect();
        Ok(Self { name: name.into(), settings, about: about.join(" ") })
    }
}

impl Param {
    fn parse(text: &str) -> Result<Self> {
        let mut words = text.splitn(6, ' ');
        let mut word = || words.next().context("a param is: name default min max unit about");
        let param = Self {
            name: word()?.into(),
            default: word()?.parse()?,
            min: word()?.parse()?,
            max: word()?.parse()?,
            unit: word()?.into(),
            about: word()?.into(),
        };
        ensure!(
            param.min < param.max && (param.min..=param.max).contains(&param.default),
            "the default must be between min and max"
        );
        Ok(param)
    }
}

pub struct Block {
    pub name: String,
    pub description: Description,
    pub wasm: Vec<u8>,
    module: Module,
}

impl Block {
    /// A path of a `.wasm`, or a name: of the project's `blocks/` first, then of the built-in.
    pub fn find(name: &str) -> Result<Self> {
        let path = if name.ends_with(".wasm") {
            PathBuf::from(name)
        } else {
            Path::new(FOLDER).join(format!("{name}.wasm"))
        };
        if path.exists() || name.ends_with(".wasm") {
            return Self::open(&path);
        }
        match BUILT_IN.iter().find(|(built_in, _)| *built_in == name) {
            Some((_, wasm)) => Self::new(name, wasm.to_vec()),
            None => bail!("no block `{name}`. `dsp list` shows them all"),
        }
    }

    pub fn open(path: &Path) -> Result<Self> {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let wasm = fs::read(path).with_context(|| path.display().to_string())?;
        Self::new(&name, wasm).with_context(|| path.display().to_string())
    }

    fn new(name: &str, wasm: Vec<u8>) -> Result<Self> {
        let module = Module::new(&Engine::default(), &wasm).map_err(|error| anyhow!(error))?;
        if let Some(import) = module.imports().next() {
            bail!("it asks for `{}`, but a block gets nothing from outside", import.name());
        }
        let mut store = Store::new(module.engine(), ());
        let instance = Instance::new(&mut store, &module, &[]).map_err(|error| anyhow!(error))?;
        let describe = export::<(), u32>(&mut store, &instance, "describe")?;
        let at = describe.call(&mut store, ()).map_err(|error| anyhow!(error))? as usize;
        let memory = memory(&mut store, &instance)?;
        let text = memory.data(&store).get(at..).unwrap_or_default();
        let end = text.iter().position(|&byte| byte == 0).context("`describe` has no end")?;
        let description = Description::parse(str::from_utf8(&text[..end])?)?;
        Ok(Self { name: name.into(), description, wasm, module })
    }

    pub fn start(&self, rate: u32) -> Result<Running> {
        let mut store = Store::new(self.module.engine(), ());
        let instance =
            Instance::new(&mut store, &self.module, &[]).map_err(|error| anyhow!(error))?;
        let memory = memory(&mut store, &instance)?;
        let prepare = export::<f32, u32>(&mut store, &instance, "prepare")?;
        let process = export::<(), ()>(&mut store, &instance, "process")?;
        let at = prepare.call(&mut store, rate as f32).map_err(|error| anyhow!(error))? as usize;
        let Description { inputs, ref params, .. } = self.description;
        ensure!(
            at + self.description.rows() * FRAMES * 4 <= memory.data_size(&store),
            "`prepare` points outside its memory"
        );
        Ok(Running { store, memory, process, at, inputs, params: params.len() })
    }
}

/// The names of all blocks a project can use, and whether each is its own.
pub fn list() -> Result<Vec<(Block, bool)>> {
    let mut blocks = Vec::new();
    if let Ok(entries) = fs::read_dir(FOLDER) {
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_some_and(|extension| extension == "wasm") {
                blocks.push((Block::open(&path)?, true));
            }
        }
    }
    for (name, wasm) in BUILT_IN {
        if !blocks.iter().any(|(block, _)| block.name == *name) {
            blocks.push((Block::new(name, wasm.to_vec())?, false));
        }
    }
    blocks.sort_by(|(a, _), (b, _)| a.name.cmp(&b.name));
    Ok(blocks)
}

fn export<P: wasmtime::WasmParams, R: wasmtime::WasmResults>(
    store: &mut Store<()>,
    instance: &Instance,
    name: &str,
) -> Result<TypedFunc<P, R>> {
    instance
        .get_typed_func(store, name)
        .map_err(|error| anyhow!(error))
        .with_context(|| format!("it does not export the function `{name}`"))
}

fn memory(store: &mut Store<()>, instance: &Instance) -> Result<Memory> {
    instance.get_memory(store, "memory").context("it does not export its `memory`")
}

/// One running copy of a block, with its own memory.
pub struct Running {
    store: Store<()>,
    memory: Memory,
    process: TypedFunc<(), ()>,
    at: usize,
    inputs: usize,
    params: usize,
}

impl Running {
    fn row(&self, row: usize) -> std::ops::Range<usize> {
        let start = self.at + row * FRAMES * 4;
        start..start + FRAMES * 4
    }

    fn write(&mut self, row: usize, values: &Frames) {
        let row = self.row(row);
        let bytes = &mut self.memory.data_mut(&mut self.store)[row];
        for (bytes, value) in bytes.as_chunks_mut().0.iter_mut().zip(values) {
            *bytes = value.to_le_bytes();
        }
    }

    pub fn set_input(&mut self, input: usize, side: usize, values: &Frames) {
        self.write(input * 2 + side, values);
    }

    pub fn set_param(&mut self, param: usize, values: &Frames) {
        self.write(self.inputs * 2 + 2 + param, values);
    }

    /// `row` is one of `VOICE_ROWS`.
    pub fn set_voice(&mut self, voice: usize, row: usize, values: &Frames) {
        self.write(self.inputs * 2 + 2 + self.params + voice * VOICE_ROWS + row, values);
    }

    pub fn process(&mut self) -> Result<[Frames; 2]> {
        self.process.call(&mut self.store, ()).map_err(|error| anyhow!(error))?;
        Ok([0, 1].map(|side| {
            let bytes = &self.memory.data(&self.store)[self.row(self.inputs * 2 + side)];
            let samples = bytes.as_chunks().0;
            std::array::from_fn(|i| f32::from_le_bytes(samples[i]))
        }))
    }
}
