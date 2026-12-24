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
//   // One note or hit, which cleans up after itself.
//   tone.play({ freq: 440, length: 0.2 }).connect(space);
//
//   // A block with `voices` is one node that hears all notes.
//   const brass = horn.node({ players: 6 });
//   brass.connect(space);
//   // Any setting can move within the note: [[seconds, value], ...] from its start.
//   brass.note({ at: context.currentTime + 1, length: 2, freq: [[0, 220], [0.1, 247]], velocity: 0.8 });
//
//   // A sound that goes in from the first moment, here an impulse response as input 1.
//   const wav = await fetch("hall.wav").then((response) => response.arrayBuffer());
//   const hall = convolution.node({ mix: 0.3 }, { 1: await context.decodeAudioData(wav) });

/** Loads a block once per context. `url` is its .wasm. */
export async function loadBlock(context, url) {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: ${response.status}`);
  const wasm = await response.arrayBuffer();
  const { exports } = (await WebAssembly.instantiate(wasm)).instance;
  const { inputs, voices, params } = parse(exports);
  const name = `dsp-block-${++loaded}`;
  const source = `(${worklet})(${JSON.stringify({ name, inputs, params, quiet: 1e-5 })})`;
  const script = URL.createObjectURL(new Blob([source], { type: "text/javascript" }));
  await context.audioWorklet.addModule(script);
  URL.revokeObjectURL(script);

  /**
   * The block as an AudioWorkletNode, until you disconnect it. Settings left out keep their default.
   * `sounds` are AudioBuffers by input, which start with the block, in place of what is connected.
   */
  const node = (settings = {}, sounds = {}, once = false) => {
    for (const setting of Object.keys(settings)) {
      if (!params.some((param) => param.name === setting)) {
        throw new Error(`${url} has no "${setting}". It has: ${params.map((param) => param.name).join(", ")}`);
      }
    }
    const made = new AudioWorkletNode(context, name, {
      numberOfInputs: inputs,
      outputChannelCount: [2],
      parameterData: settings,
      processorOptions: { wasm, once, sounds: Object.entries(sounds).map(sides) },
    });
    if (voices > 0) made.note = player(context, made, voices, settings);
    return made;
  };

  /** Plays one note of an instrument, `length` seconds from the time `at`. */
  const play = ({ at = context.currentTime, length = 0.2, ...settings } = {}) => {
    const note = node(settings, {}, true);
    note.parameters.get("gate").setValueAtTime(1, at).setValueAtTime(0, at + length);
    return note;
  };

  return { params, node, play };
}

let loaded = 0;

/** The input a sound goes to, and its left and right. */
function sides([input, buffer]) {
  const right = Math.min(1, buffer.numberOfChannels - 1);
  return [Number(input), [buffer.getChannelData(0), buffer.getChannelData(right)]];
}

/** Gives each note the voice that has been free for longest, or takes the one that ends first. */
function player(context, node, voices, settings) {
  const free = Array(voices).fill(-Infinity);
  const set = (name, value, start) => {
    const param = node.parameters.get(name);
    if (!param) throw new Error(`no setting ${name}`);
    if (typeof value === "number") return param.setValueAtTime(value, start);
    param.setValueAtTime(value[0][1], start);
    for (const [seconds, to] of value) param.linearRampToValueAtTime(to, start + seconds);
  };
  // What notes have set, which goes back once a note does not set it.
  const own = new Set();
  return ({ at = context.currentTime, length = 0.2, freq, velocity = 0.8, ...more }) => {
    const voice = free.indexOf(Math.min(...free)) + 1;
    const param = (name) => node.parameters.get(`${name}${voice}`);
    let start = Math.max(at, context.currentTime);
    if (free[voice - 1] >= start) {
      // A voice needs a sample of rest to hear that the next note is a new one.
      param("gate").cancelScheduledValues(start).setValueAtTime(0, start);
      start += 2 / context.sampleRate;
    }
    param("freq").cancelScheduledValues(start);
    param("velocity").cancelScheduledValues(start);
    set(`freq${voice}`, freq, start);
    set(`velocity${voice}`, velocity, start);
    for (const name of new Set([...own, ...Object.keys(more)])) {
      const setting = node.parameters.get(name);
      setting?.cancelAndHoldAtTime?.(start) ?? setting?.cancelScheduledValues(start);
      set(name, more[name] ?? settings[name] ?? setting.defaultValue, start);
      own.add(name);
    }
    param("gate").setValueAtTime(1, start).setValueAtTime(0, start + length);
    free[voice - 1] = start + length;
  };
}

function parse(exports) {
  const bytes = new Uint8Array(exports.memory.buffer, exports.describe());
  const lines = new TextDecoder().decode(bytes.slice(0, bytes.indexOf(0))).split("\n");
  const after = (word) => lines.filter((line) => line.startsWith(`${word} `)).map((line) => line.slice(word.length + 1));
  const params = after("param").map((line) => {
    const [name, defaultValue, minValue, maxValue, unit, ...about] = line.split(" ");
    return {
      name,
      defaultValue: Number(defaultValue),
      minValue: Number(minValue),
      maxValue: Number(maxValue),
      unit,
      about: about.join(" "),
    };
  });
  // Their rows come after those of the settings, so here they are settings too.
  const voices = Number(after("voices")[0] ?? 0);
  for (let voice = 1; voice <= voices; voice++) {
    params.push(
      { name: `gate${voice}`, defaultValue: 0, minValue: 0, maxValue: 1 },
      { name: `freq${voice}`, defaultValue: 440, minValue: 5, maxValue: 20000 },
      { name: `velocity${voice}`, defaultValue: 0, minValue: 0, maxValue: 1 },
    );
  }
  return { inputs: Number(after("inputs")[0] ?? 0), voices, params };
}

// Runs on the audio thread, so it sees nothing of this file.
function worklet({ name, inputs, params, quiet }) {
  const FRAMES = 128;
  registerProcessor(
    name,
    class extends AudioWorkletProcessor {
      static parameterDescriptors = params.map(({ name, defaultValue, minValue, maxValue }) => ({
        name,
        defaultValue,
        minValue,
        maxValue,
        automationRate: "a-rate",
      }));

      constructor({ processorOptions: { wasm, once, sounds } }) {
        super();
        this.block = new WebAssembly.Instance(new WebAssembly.Module(wasm)).exports;
        this.at = this.block.prepare(sampleRate);
        this.once = once;
        this.sounds = new Map(sounds);
        this.frame = 0;
        this.played = false;
        this.silent = 0;
      }

      process(connected, [output], values) {
        const rows = this.view();
        for (let input = 0; input < inputs; input++) {
          const own = this.sounds.get(input);
          for (let side = 0; side < 2; side++) {
            const start = (input * 2 + side) * FRAMES;
            const sound = own
              ? own[side].subarray(this.frame, this.frame + FRAMES)
              : (connected[input][side] ?? connected[input][0]);
            rows.fill(0, start, start + FRAMES);
            if (sound) rows.set(sound, start);
          }
        }
        this.frame += FRAMES;
        let row = (inputs * 2 + 2) * FRAMES;
        for (const { name } of params) {
          const value = values[name];
          if (value.length === 1) rows.fill(value[0], row, row + FRAMES);
          else rows.set(value, row);
          row += FRAMES;
        }
        this.block.process();
        const made = inputs * 2 * FRAMES;
        output[0].set(this.view().subarray(made, made + FRAMES));
        output[1].set(this.view().subarray(made + FRAMES, made + 2 * FRAMES));
        return !this.once || !this.over(output, values.gate);
      }

      /** The rows of the block. One that grows its memory leaves the old view empty. */
      view() {
        const { buffer } = this.block.memory;
        if (this.rows?.buffer !== buffer) {
          this.rows = new Float32Array(buffer, this.at, (inputs * 2 + 2 + params.length) * FRAMES);
        }
        return this.rows;
      }

      over(output, gate) {
        const held = gate.some((value) => value > 0);
        this.played ||= held;
        const heard = held || output.some((side) => side.some((x) => Math.abs(x) > quiet));
        this.silent = heard ? 0 : this.silent + FRAMES / sampleRate;
        return this.played && this.silent > 0.25;
      }
    },
  );
}
