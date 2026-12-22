// Plays blocks live in a browser. A block is a node of the Web Audio API like any other, and its
// settings are its AudioParams.
//
//   import { loadBlock } from "./dsp-blocks.js";
//   const context = new AudioContext(); // after a click: browsers block sound before one
//   const synth = await loadBlock(context, "synth.wasm");
//   const reverb = await loadBlock(context, "reverb.wasm");
//
//   const space = reverb.node({ size: 0.8 });
//   space.connect(context.destination);
//   space.parameters.get("mix").linearRampToValueAtTime(0.6, context.currentTime + 2);
//
//   // One note or hit, which cleans up after itself.
//   synth.play({ freq: 440, length: 0.2 }).connect(space);

/** Loads a block once per context. `url` is its .wasm. */
export async function loadBlock(context, url) {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: ${response.status}`);
  const wasm = await response.arrayBuffer();
  const { exports } = (await WebAssembly.instantiate(wasm)).instance;
  const { inputs, params } = parse(exports);
  const name = `dsp-block-${++loaded}`;
  const source = `(${worklet})(${JSON.stringify({ name, inputs, params, quiet: 1e-5 })})`;
  const script = URL.createObjectURL(new Blob([source], { type: "text/javascript" }));
  await context.audioWorklet.addModule(script);
  URL.revokeObjectURL(script);

  /** The block as an AudioWorkletNode, until you disconnect it. Settings left out keep their default. */
  const node = (settings = {}, once = false) => {
    for (const setting of Object.keys(settings)) {
      if (!params.some((param) => param.name === setting)) {
        throw new Error(`${url} has no "${setting}". It has: ${params.map((param) => param.name).join(", ")}`);
      }
    }
    return new AudioWorkletNode(context, name, {
      numberOfInputs: inputs,
      outputChannelCount: [2],
      parameterData: settings,
      processorOptions: { wasm, once },
    });
  };

  /** Plays one note of an instrument, `length` seconds from the time `at`. */
  const play = ({ at = context.currentTime, length = 0.2, ...settings } = {}) => {
    const note = node(settings, true);
    note.parameters.get("gate").setValueAtTime(1, at).setValueAtTime(0, at + length);
    return note;
  };

  return { params, node, play };
}

let loaded = 0;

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
  return { inputs: Number(after("inputs")[0] ?? 0), params };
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

      constructor({ processorOptions: { wasm, once } }) {
        super();
        this.block = new WebAssembly.Instance(new WebAssembly.Module(wasm)).exports;
        this.at = this.block.prepare(sampleRate);
        this.once = once;
        this.played = false;
        this.silent = 0;
      }

      process(sounds, [output], values) {
        const { memory, process } = this.block;
        // A block that grew its memory left the old view empty.
        if (this.rows?.buffer !== memory.buffer) {
          this.rows = new Float32Array(memory.buffer, this.at, (inputs * 2 + 2 + params.length) * FRAMES);
        }
        const rows = this.rows;
        for (let input = 0; input < inputs; input++) {
          for (let side = 0; side < 2; side++) {
            const start = (input * 2 + side) * FRAMES;
            const sound = sounds[input][side] ?? sounds[input][0];
            if (sound) rows.set(sound, start);
            else rows.fill(0, start, start + FRAMES);
          }
        }
        let row = (inputs * 2 + 2) * FRAMES;
        for (const { name } of params) {
          const value = values[name];
          if (value.length === 1) rows.fill(value[0], row, row + FRAMES);
          else rows.set(value, row);
          row += FRAMES;
        }
        process();
        const made = inputs * 2 * FRAMES;
        output[0].set(rows.subarray(made, made + FRAMES));
        output[1].set(rows.subarray(made + FRAMES, made + 2 * FRAMES));
        return !this.once || !this.over(output, values.gate);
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
