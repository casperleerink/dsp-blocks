// Plays blocks live in a browser. A block is a node of the Web Audio API like any other, and its
// settings are its AudioParams.
//
//   import { loadBlock } from "./dsp-blocks.js";
//   const context = new AudioContext(); // after a click: browsers block sound before one
//   const tone = await loadBlock(context, "tone.wasm");
//   const horn = await loadBlock(context, "horn.wasm");
//   const reverb = await loadBlock(context, "reverb.wasm");
//
//   const space = reverb.node({ size: 60, decay: 4 });
//   space.connect(context.destination);
//   space.parameters.get("mix").linearRampToValueAtTime(0.6, context.currentTime + 2);
//
//   // One note or hit of any instrument, as a node of its own that cleans up after itself.
//   tone.play({ freq: 440, length: 0.2 }).connect(space);
//
//   // Or one node that stays, for all notes. It hears as many at once as the block has voices.
//   const brass = horn.node({ players: 6 });
//   brass.connect(space);
//   // Any setting can move within the note: [[seconds, value], ...] from its start.
//   brass.note({ at: context.currentTime + 1, length: 2, freq: [[0, 220], [0.1, 247]], velocity: 0.8 });
//
//   // Recordings that a block plays: a sound, the JSON file that `dsp run --samples` takes, or a list of
//   // the same, in which a `file` can also be an AudioBuffer. Each node holds all of them, so play the
//   // notes of an instrument on one node.
//   const convolution = await loadBlock(context, "convolution.wasm", { samples: "hall.wav" });
//   const sampler = await loadBlock(context, "sampler.wasm", { samples: "piano.json" });
//   const bell = await loadBlock(context, "sampler.wasm", { samples: [{ file: buffer, note: "C4", loop: [0.8, 2.1] }] });
//
//   // A node that stays holds its memory until you close it.
//   brass.close();
//
//   // A sound to start from, of those that `dsp info synth` shows.
//   const lead = synth.node({ ...synth.starts.lead, cutoff: 2000 });
//
//   // A block can have more outputs than its sound. `compressor.outputs` lists them. Here its control
//   // `reduction` takes as many dB of bass out of a choir as the kick pushes the pad down.
//   const duck = compressor.node({ key: 1, threshold: -30 });
//   const choir = eq.node();
//   duck.connect(new GainNode(context, { gain: -1 }), compressor.output("reduction")).connect(choir.parameters.get("bass"));
//
//   // How many samples later a sound comes out than it went in, at the rate of the context.
//   const late = limiter.latency / context.sampleRate;
//
//   // Where the browser can, 32 samples at a time and not 128, so that a key is heard sooner. A block
//   // that cannot make so few waits for more, which is in its `latency`.
//   const quick = new AudioContext({ latencyHint: 0, renderSizeHint: 32 });
//
// A node whose block breaks, with a value that is not a number, falls silent with a `processorerror`.

const FRAMES = 128;
/** The settings of a voice that only `note` sets. */
const PLAYED = ["gate", "onset"];

/**
 * Loads a block once per context. `url` is its .wasm, and `samples` the recordings it plays, if it does.
 * A note of `play` that is over leaves its copy of the block to a next one, if the block has a `reset`.
 * `ready` is how many copies there are from the start. If more notes than that sound at once, more are
 * made, and kept.
 */
export async function loadBlock(context, url, { samples, ready = samples ? 1 : 4 } = {}) {
  const wasm = await (await get(url)).arrayBuffer();
  const { exports } = (await WebAssembly.instantiate(wasm)).instance;
  const { outputs, inputs, voices, params, voice, step, starts, samples: about } = parse(describe(exports));
  if (about && !samples) throw new Error(`${url} needs \`samples\`. They are: ${about}`);
  if (samples && !about) throw new Error(`${url} plays no samples`);
  const recordings = samples && (await record(context, samples));
  // As they are in its memory, each an AudioParam: `freq`, or `freq1`, `freq2` where there are more voices.
  const named = (name, number) => (voices > 1 ? `${name}${number}` : name);
  const numbers = Array.from({ length: voices }, (_, index) => index + 1);
  const rows = [...params, ...numbers.flatMap((number) => voice.map((param) => ({ ...param, name: named(param.name, number) })))];
  const floats = (all) => all.reduce((sum, { values }) => sum + values, 0);
  const inputsAt = floats(outputs);
  const size = inputsAt + inputs * 2 * FRAMES + floats(rows);

  const at = start(exports, recordings, context.sampleRate);
  if (at % 4 !== 0 || at + size * 4 > exports.memory.buffer.byteLength) {
    throw new Error(`${url}: \`prepare\` gives ${at}, where its floats cannot be`);
  }
  if (step < FRAMES && !exports.process_frames) throw new Error(`${url} has a \`step\`, but no \`process_frames\``);
  const quantum = context.renderQuantumSize ?? FRAMES;
  // The biggest part that both a quantum and a step are made of. With less than a step at a time, the
  // block has to wait for the rest of it.
  const part = Math.min(step, quantum & -quantum);
  const latency = (exports.latency?.() ?? 0) + step - part;

  const name = `dsp-block-${++loaded}`;
  const bytes = Array.from(new Uint8Array(wasm), (byte) => String.fromCharCode(byte)).join("");
  const spare = recordings ? Math.max(1, ready) : voices > 0 && inputs === 0 ? ready : 0;
  const loads = `${name}-samples`;
  const given = { name, loads, bytes, outputs, inputsAt, inputs, rows, size, step, part, spare, waits: !!recordings, FRAMES, quiet: 1e-6 };
  const source = `(${worklet})(${JSON.stringify(given)}, ${start})`;
  const script = URL.createObjectURL(new Blob([source], { type: "text/javascript" }));
  await context.audioWorklet.addModule(script);
  URL.revokeObjectURL(script);
  // Nodes are made in order on the audio thread, so this one is there before any that plays.
  if (recordings) new AudioWorkletNode(context, loads, { numberOfInputs: 0, processorOptions: { recordings } });

  const every = [...params, ...voice.filter(({ name }) => !PLAYED.includes(name))];
  const check = (settings) => {
    for (const setting of Object.keys(settings)) {
      if (!every.some((param) => param.name === setting)) {
        throw new Error(`${url} has no "${setting}". It has: ${every.map((param) => param.name).join(", ")}`);
      }
    }
  };

  /**
   * The block as an AudioWorkletNode, until you `close` it. Settings left out keep their default.
   * With `until`, a time, it ends by itself once nothing can be heard after that. It is silent before
   * the time `from`.
   */
  const node = (settings = {}, until = Infinity, from = 0) => {
    check(settings);
    const parameterData = Object.fromEntries(
      Object.entries(settings).flatMap(([name, value]) =>
        voice.some((param) => param.name === name) ? numbers.map((number) => [named(name, number), value]) : [[name, value]],
      ),
    );
    const made = new AudioWorkletNode(context, name, {
      numberOfInputs: inputs,
      numberOfOutputs: outputs.length,
      outputChannelCount: outputs.map(({ control }) => (control ? 1 : 2)),
      parameterData,
      processorOptions: { from, until },
    });
    made.close = () => {
      made.disconnect();
      made.port.postMessage("close");
    };
    if (voices > 0) made.note = player(context, made, { params, voice, voices, named, check, settings });
    return made;
  };

  /** Plays one note of an instrument, `length` seconds from the time `at`. */
  const play = ({ at = 0, length = 0.2, ...settings } = {}) => {
    if (voices === 0) throw new Error(`${url} plays no notes`);
    const fixed = Object.entries(settings).filter(([, value]) => typeof value === "number");
    const start = Math.max(at, context.currentTime);
    const made = node(Object.fromEntries(fixed), start + length, start);
    made.note({ at: start, length, ...settings });
    return made;
  };

  /** The number of an output, for `connect`. */
  const output = (name) => {
    const index = outputs.findIndex((output) => output.name === name);
    if (index < 0) throw new Error(`${url} has no output "${name}". It has: ${outputs.map(({ name }) => name).join(", ")}`);
    return index;
  };

  return { params: every, outputs, output, starts, latency, node, play };
}

let loaded = 0;

async function get(url) {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: ${response.status}`);
  return response;
}

/** The recordings that `samples` stands for, each as `start` gives it to a block. */
async function record(context, samples) {
  let list = samples;
  let folder;
  if (typeof samples === "string") {
    list = [{ file: samples }];
    if (/\.json$/.test(samples)) {
      const response = await get(samples);
      folder = response.url;
      list = await response.json();
    }
  }
  if (!Array.isArray(list) || list.length === 0) throw new Error("`samples` is a sound, a .json file, or a list with at least one");
  return Promise.all(
    list.map(async ({ file, note, freq = note === undefined ? 440 : frequency(note), velocity = 0.8, loop = [0, 0], ...other }, index) => {
      const fail = (reason) => {
        throw new Error(`sample ${index + 1}: ${reason}`);
      };
      for (const name of Object.keys(other)) fail(`it has no "${name}". It has: file, note, freq, velocity, loop`);
      if (!file) fail("it has no `file`");
      const url = folder ? new URL(file, folder).href : file;
      const buffer = typeof file === "string" ? await context.decodeAudioData(await (await get(url)).arrayBuffer()) : file;
      const loops = loop.map((seconds) => seconds * buffer.sampleRate);
      const [from, to] = loops;
      if (!(freq > 0 && freq < Infinity)) fail("its pitch must be above 0 Hz");
      if (!(velocity >= 0 && velocity <= 1)) fail("its `velocity` is from 0 to 1");
      if (to !== 0 && !(from >= 0 && to >= from + 16 && to <= buffer.length)) {
        fail("its `loop` is [start, end] in seconds, within the sound and at least 16 samples long");
      }
      const sides = Array.from({ length: Math.min(2, buffer.numberOfChannels) }, (_, side) => buffer.getChannelData(side));
      return { sides, rate: buffer.sampleRate, freq, velocity, loops };
    }),
  );
}

/** Of `C4`, `Bb3`, `F#5` or a MIDI number. */
function frequency(note) {
  const [, letter, signs, octave] = /^([A-G])([#b]*)(-?\d+)$/i.exec(note) ?? [];
  const named = () => {
    if (!letter) throw new Error(`"${note}" is not a note such as C4, F#3 or Bb2`);
    const sharp = [...signs].reduce((sum, sign) => sum + (sign === "#" ? 1 : -1), 0);
    return (Number(octave) + 1) * 12 + "C D EF G A B".indexOf(letter.toUpperCase()) + sharp;
  };
  return 440 * 2 ** (((typeof note === "number" ? note : named()) - 69) / 12);
}

/**
 * Gives a block its recordings, if it plays any, and starts it. Gives where the floats it shares are. This
 * also runs on the audio thread, so it sees nothing of this file.
 */
function start(block, recordings, rate) {
  if (recordings) {
    // As many floats as `struct sample` of sdk/block.h takes.
    const HEAD = 8;
    const size = recordings.reduce((sum, { sides }) => sum + HEAD + sides.length * sides[0].length, 0);
    const at = size * 4 < 2 ** 31 ? block.samples(recordings.length, size * 4) >>> 0 : 0;
    if (at === 0) throw new Error(`the block has no room for ${Math.round(size / 250000)} MB of samples`);
    if (at % 4 !== 0 || at + size * 4 > block.memory.buffer.byteLength) throw new Error(`\`samples\` gives ${at}, where they cannot be`);
    const floats = new Float32Array(block.memory.buffer, at, size);
    const whole = new Uint32Array(block.memory.buffer, at, size);
    let next = HEAD * recordings.length;
    recordings.forEach(({ sides, rate, freq, velocity, loops }, index) => {
      const { length } = sides[0];
      // Both sides of a mono sound are in one place.
      whole.set([at + next * 4, at + (next + (sides.length - 1) * length) * 4, length], index * HEAD);
      floats.set([rate, freq, velocity, ...loops], index * HEAD + 3);
      for (const side of sides) {
        floats.set(side, next);
        next += length;
      }
    });
  }
  return block.prepare(rate) >>> 0;
}

/** Gives each note the voice that has been free for longest, or takes the one that ends first. */
function player(context, node, { params, voice, voices, named, check, settings }) {
  const free = Array(voices).fill(-Infinity);
  let count = 0;
  let last = 0;
  // Takes away what comes after, but not what is on its way there.
  const hold = (param, start) => param.cancelAndHoldAtTime?.(start) ?? param.cancelScheduledValues(start);
  const set = (param, value, start) => {
    if (typeof value === "number") return param.setValueAtTime(value, start);
    param.setValueAtTime(value[0][1], start);
    for (const [seconds, to] of value) param.linearRampToValueAtTime(to, start + seconds);
  };
  // What notes have set of the whole block, which goes back once a note does not set it.
  const own = new Set();
  return ({ at = context.currentTime, length = 0.2, ...more } = {}) => {
    check(more);
    const start = Math.max(at, context.currentTime);
    if (start < last) throw new Error(`a note at ${start} s comes after one at ${last} s: give the notes of a node in order`);
    last = start;
    const number = free.indexOf(Math.min(...free)) + 1;
    free[number - 1] = start + length;
    for (const { name, defaultValue } of voice) {
      const param = hold(node.parameters.get(named(name, number)), start);
      if (name === "onset") param.setValueAtTime(++count, start);
      else if (name === "gate") param.setValueAtTime(1, start).setValueAtTime(0, start + length);
      else set(param, more[name] ?? settings[name] ?? defaultValue, start);
    }
    for (const { name, defaultValue } of params) {
      if (name in more) own.add(name);
      if (!own.has(name)) continue;
      const param = hold(node.parameters.get(name), start);
      set(param, more[name] ?? settings[name] ?? defaultValue, start);
    }
  };
}

/** The text a block says of itself. */
function describe(exports) {
  // First this, as it can grow the memory, which leaves the old buffer empty.
  const at = exports.describe() >>> 0;
  const bytes = new Uint8Array(exports.memory.buffer, at);
  const end = bytes.indexOf(0);
  if (end < 0) throw new Error("the description of the block has no end");
  return new TextDecoder().decode(bytes.slice(0, end));
}

/** `params` are of the whole block and `voice` those of each voice. `sdk/block.h` has the format. */
function parse(text) {
  // The first output is the sound that every block makes. `values` is how many floats one has.
  const outputs = [{ name: "output", about: "", values: 2 * FRAMES }];
  const found = { about: "", outputs, inputs: 0, samples: "", voices: 0, params: [], voice: [], step: FRAMES, starts: {} };
  for (const line of text.split("\n")) {
    const [word, ...rest] = line.split(" ");
    const fail = (reason) => {
      throw new Error(`${reason}, in the description of the block: ${line}`);
    };
    const number = (text) => (text && Number.isFinite(Number(text)) ? Number(text) : fail(`"${text}" is not a number`));
    const count = (rate) => (rate === "a-rate" ? FRAMES : rate === "k-rate" ? 1 : fail("the rate is a-rate or k-rate"));
    if (word === "about") found.about = rest.join(" ");
    if (word === "inputs") found.inputs = number(rest[0]);
    if (word === "samples") found.samples = rest.join(" ") || fail("it does not say what they are");
    if (word === "voices") found.voices = found.voices ? fail("it has voices already") : number(rest[0]);
    if (word === "output" || word === "control") {
      const [name, ...more] = rest;
      if (!name) fail("it has no name");
      if (outputs.some((output) => output.name === name)) fail(`it has an output "${name}" already`);
      if (word === "output") outputs.push({ name, about: more.join(" "), values: 2 * FRAMES });
      else {
        const [rate, minValue, maxValue, unit, ...about] = more;
        const control = { minValue: number(minValue), maxValue: number(maxValue), unit };
        outputs.push({ name, about: about.join(" "), values: count(rate), control });
      }
    }
    if (word === "param") {
      const [name, automationRate, defaultValue, minValue, maxValue, unit, ...about] = rest;
      (found.voices ? found.voice : found.params).push({
        name,
        automationRate,
        values: count(automationRate),
        defaultValue: number(defaultValue),
        minValue: number(minValue),
        maxValue: number(maxValue),
        unit,
        about: about.join(" "),
      });
    }
    if (word === "step") {
      found.step = number(rest[0]);
      if (!(found.step >= 1 && FRAMES % found.step === 0)) fail("a step is a power of 2, from 1 to 64");
    }
    if (word === "start") {
      const [settings] = rest.join(" ").split(": ", 1);
      const [name, ...pairs] = settings.split(" ");
      found.starts[name] = Object.fromEntries(pairs.map((pair) => pair.split("=")).map(([name, value]) => [name, number(value)]));
    }
    // Any other word is from a later version of the contract. No such line changes where anything is.
  }
  if (!found.about) throw new Error("the description of the block has no `about`");
  return found;
}

// Runs on the audio thread, so it sees nothing of this file.
function worklet({ name, loads, bytes, outputs, inputsAt, inputs, rows, size, step, part, spare, waits, FRAMES, quiet }, start) {
  const module = new WebAssembly.Module(Uint8Array.from(bytes, (byte) => byte.charCodeAt(0)));
  let recordings;
  const begin = () => {
    const block = new WebAssembly.Instance(module).exports;
    return { block, at: start(block, recordings, sampleRate) };
  };
  // Copies that are as they started. Nothing is compiled or made while notes play, unless these run out.
  const idle = [];
  const leave = (copy) => copy.block.reset?.() && idle.push(copy);
  const fill = () => {
    if (spare > 0) idle.push(begin());
    // More only help if they can go back to their start.
    const again = idle[0]?.block.reset?.();
    while (again && idle.length < spare) idle.push(begin());
  };
  if (!waits) fill();
  else {
    registerProcessor(
      loads,
      class extends AudioWorkletProcessor {
        constructor({ processorOptions }) {
          super();
          recordings = processorOptions.recordings;
          fill();
        }
        process() {
          return false;
        }
      },
    );
  }

  registerProcessor(
    name,
    class extends AudioWorkletProcessor {
      // All per sample, as a quantum can have several calls, each with its own value at k-rate.
      static parameterDescriptors = rows.map((row) => ({ ...row, automationRate: "a-rate" }));

      constructor({ processorOptions: { from, until } }) {
        super();
        this.from = from;
        // By then all up to `until` has gone into the block.
        this.until = until + (part < step ? step / sampleRate : 0);
        this.silent = 0;
        // How much of a step has gone in, where a quantum is not a whole number of them.
        this.filled = 0;
        this.called = false;
        // How much is still to be read of what the block made up to where it said it is over.
        this.left = Infinity;
        this.ended = false;
        this.port.onmessage = () => {
          this.ended = true;
          this.copy = this.shared = undefined;
        };
      }

      process(connected, made, settings) {
        const quantum = made[0][0].length;
        if (this.ended) return false;
        // Half a sample less, as times are rounded.
        if (currentTime + (quantum - 0.5) / sampleRate <= this.from) return true;
        this.copy ??= idle.pop() ?? begin();
        let heard = false;
        for (let start = 0, count; start < quantum; start += count) {
          count = part < step ? part : Math.min(FRAMES, quantum - start);
          this.write(connected, settings, start, count);
          this.filled += count;
          if (part === step || this.filled === step) {
            const { block } = this.copy;
            const goes = this.filled === FRAMES ? block.process() : block.process_frames(this.filled);
            this.left = goes ? Infinity : Math.min(this.filled, currentTime < this.until ? Infinity : this.left);
            this.filled = 0;
            this.called = true;
          }
          // The start of the row, or if it has to wait, what comes after that which was read last.
          if (this.called && this.read(made, start, count, this.filled)) heard = true;
          this.left -= count;
        }
        this.silent = heard || currentTime < this.until ? 0 : this.silent + quantum / sampleRate;
        // Once the block says so, or if it never does, once it is silent for long.
        if (currentTime < this.until || (this.left > 0 && this.silent <= 4.1)) return true;
        if (inputs === 0) {
          this.ended = true;
          leave(this.copy);
          this.copy = undefined;
        }
        return false;
      }

      /** Gives the block its next samples. */
      write(connected, settings, start, count) {
        const memory = this.view();
        let at = inputsAt + this.filled;
        for (let input = 0; input < inputs; input++) {
          for (let side = 0; side < 2; side++) {
            const sound = (connected[input][side] ?? connected[input][0])?.subarray(start, start + count);
            memory.fill(0, at, at + count);
            if (sound) memory.set(sound, at);
            at += FRAMES;
          }
        }
        for (const { name, values } of rows) {
          const setting = settings[name];
          if (values === 1) {
            // One per call, so that of its first sample.
            if (this.filled === 0) memory[at] = setting[start] ?? setting[0];
          } else if (setting.length === 1) memory.fill(setting[0], at, at + count);
          else memory.set(setting.subarray(start, start + count), at);
          at += values;
        }
      }

      /** Takes what the block made, from `place` in its rows. Gives whether any sound in it is heard. */
      read(made, start, count, place) {
        const memory = this.view();
        let heard = false;
        let at = 0;
        outputs.forEach(({ values, control }, index) => {
          made[index].forEach((channel, side) => {
            const row = at + side * FRAMES + place;
            for (let i = 0; i < count; i++) {
              const x = memory[values === 1 ? at : row + i];
              if (!Number.isFinite(x)) throw new Error("the block gives a value that is not a number");
              channel[start + i] = control ? Math.min(control.maxValue, Math.max(control.minValue, x)) : x;
              if (!control && Math.abs(x) > quiet) heard = true;
            }
          });
          at += values;
        });
        return heard;
      }

      /** The memory it shares. A block that grows its memory leaves the old view empty. */
      view() {
        const { block, at } = this.copy;
        if (this.shared?.buffer !== block.memory.buffer) this.shared = new Float32Array(block.memory.buffer, at, size);
        return this.shared;
      }
    },
  );
}
