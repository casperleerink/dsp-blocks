// The browser host in a simulated audio thread, against `dsp` itself. After ./build.sh: node --test
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join, relative } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import vm from "node:vm";
import { loadBlock } from "./dsp-blocks.js";

const RATE = 48000;
const DSP = fileURLToPath(new URL("../build/dsp", import.meta.url));
const folder = await mkdtemp(join(tmpdir(), "dsp-"));
const server = createServer(async (request, response) => response.end(await readFile(join(folder, request.url)))).listen(0, "127.0.0.1");
await new Promise((ready) => server.once("listening", ready));
const site = (path) => `http://127.0.0.1:${server.address().port}/${relative(folder, join(folder, path))}`;
after(() => Promise.all([rm(folder, { recursive: true }), server.close(), server.closeAllConnections()]));
const dsp = (...args) => promisify(execFile)(DSP, args, { cwd: folder });

/** Values over time by the rules of Web Audio, for the events that the script uses. */
class Param {
  constructor({ automationRate, defaultValue, minValue, maxValue }, value = defaultValue) {
    Object.assign(this, { automationRate, minValue, maxValue, first: value, events: [] });
  }
  add(kind, value, time) {
    // At the first sample that is not before it.
    const frame = Math.ceil(time * RATE - 1e-6);
    const index = this.events.findIndex((event) => event.frame > frame);
    this.events.splice(index < 0 ? this.events.length : index, 0, { kind, value, frame });
    return this;
  }
  setValueAtTime(value, time) {
    return this.add("set", value, time);
  }
  linearRampToValueAtTime(value, time) {
    return this.add("ramp", value, time);
  }
  cancelScheduledValues(time) {
    this.events = this.events.filter(({ frame }) => frame < Math.ceil(time * RATE - 1e-6));
    return this;
  }
  cancelAndHoldAtTime(time) {
    const frame = Math.ceil(time * RATE - 1e-6);
    const value = this.at(frame);
    // A ramp that is on its way goes on up to there.
    const kind = this.events.find((event) => event.frame >= frame)?.kind ?? "set";
    return this.cancelScheduledValues(time).add(kind, value, time);
  }
  at(frame) {
    const next = this.events.findIndex((event) => event.frame > frame);
    const last = this.events[next < 0 ? this.events.length - 1 : next - 1] ?? { value: this.first, frame: 0 };
    const to = this.events[next];
    const value =
      to?.kind === "ramp" ? last.value + ((to.value - last.value) * (frame - last.frame)) / (to.frame - last.frame) : last.value;
    return Math.fround(Math.min(this.maxValue, Math.max(this.minValue, value)));
  }
  quantum(frame, length) {
    // What is connected to it is added to its own value.
    const at = (frame) => Math.min(this.maxValue, Math.max(this.minValue, Math.fround(this.at(frame) + (this.connected?.[frame] ?? 0))));
    if (this.automationRate === "k-rate" || !(this.events.length || this.connected)) return Float32Array.of(at(frame));
    return Float32Array.from({ length }, (_, i) => at(frame + i));
  }
}

/** `made` is how many copies of a block were made in its audio thread. */
function audio(renderQuantumSize) {
  const processors = new Map();
  const made = { modules: 0, copies: 0 };
  const counted = (kind, Made) => new Proxy(Made, { construct: (_, args) => (made[kind]++, new Made(...args)) });
  const thread = vm.createContext({
    WebAssembly: { Module: counted("modules", WebAssembly.Module), Instance: counted("copies", WebAssembly.Instance) },
    sampleRate: RATE,
    currentTime: 0,
    AudioWorkletProcessor: class {
      port = {};
    },
    registerProcessor: (name, processor) => processors.set(name, processor),
  });
  const addModule = async (url) => vm.runInContext(await (await fetch(url)).text(), thread);
  const decodeAudioData = async (bytes) => heard(Buffer.from(bytes));
  return { sampleRate: RATE, currentTime: 0, renderQuantumSize, audioWorklet: { addModule }, decodeAudioData, processors, thread, made };
}

globalThis.AudioWorkletNode = class {
  constructor(context, name, { numberOfInputs, outputChannelCount, parameterData = {}, processorOptions }) {
    const Processor = context.processors.get(name);
    this.context = context;
    this.inputs = numberOfInputs;
    this.channels = outputChannelCount;
    this.parameters = new Map((Processor.parameterDescriptors ?? []).map((param) => [param.name, new Param(param, parameterData[param.name])]));
    for (const setting of Object.keys(parameterData)) assert(this.parameters.has(setting), setting);
    this.processor = new Processor({ processorOptions: structuredClone(processorOptions) });
    this.port = { postMessage: (data) => this.processor.port.onmessage({ data }) };
  }
  disconnect() {}
};

/** What a node makes from the start, until it ends or for so many seconds. `outputs` has the channels of each. */
function render(node, seconds, sounds = []) {
  return together([node], seconds, sounds)[0];
}

/** The same for nodes that play at the same time. */
function together(nodes, seconds, sounds = []) {
  const { thread, renderQuantumSize: length = 128 } = nodes[0].context;
  const all = nodes.map((node) => {
    const outputs = node.channels.map((count) => Array.from({ length: count }, () => []));
    return { sides: outputs[0], outputs, ended: false };
  });
  for (let frame = 0; frame < seconds * RATE && !all.every(({ ended }) => ended); frame += length) {
    thread.currentTime = frame / RATE;
    all.forEach((made, index) => made.ended || (made.ended = !advance(nodes[index], frame, length, made.outputs, sounds)));
  }
  return all;
}

/** Adds the next quantum to `outputs`. Gives whether the node goes on. */
function advance(node, frame, length, outputs, sounds) {
  const quantum = node.channels.map((count) => Array.from({ length: count }, () => new Float32Array(length)));
  const connected = Array.from({ length: node.inputs }, (_, input) =>
    (sounds[input] ?? []).map((side) => Float32Array.from({ length }, (_, i) => side[frame + i] ?? 0)),
  );
  const settings = Object.fromEntries([...node.parameters].map(([name, param]) => [name, param.quantum(frame, length)]));
  const goes = node.processor.process(connected, quantum, settings);
  outputs.forEach((channels, index) => channels.forEach((channel, side) => channel.push(...quantum[index][side])));
  return goes;
}

const load = (path, context = audio(), options = {}) => loadBlock(context, site(relative(folder, path)), options);

/** What an AudioBuffer has, of a WAV file of 32-bit floats. */
function heard(bytes) {
  const at = bytes.indexOf("data") + 8;
  const all = new Float32Array(bytes.buffer.slice(bytes.byteOffset + at, bytes.byteOffset + bytes.length));
  const numberOfChannels = bytes.readUInt16LE(22);
  const sides = Array.from({ length: numberOfChannels }, (_, side) => all.filter((_, i) => i % numberOfChannels === side));
  return { numberOfChannels, length: sides[0].length, sampleRate: bytes.readUInt32LE(24), getChannelData: (side) => sides[side] };
}

async function wav(path) {
  const sound = heard(await readFile(path));
  return [0, 1].map(sound.getChannelData);
}

async function writeWav(path, sides, rate = RATE) {
  const count = sides.length;
  const data = Float32Array.from({ length: count * sides[0].length }, (_, i) => sides[i % count][Math.floor(i / count)]);
  const head = Buffer.alloc(44);
  head.write("RIFF", 0);
  head.writeUInt32LE(36 + data.byteLength, 4);
  head.write("WAVEfmt ", 8);
  for (const [value, at] of [[16, 16], [rate, 24], [rate * 4 * count, 28], [data.byteLength, 40]]) head.writeUInt32LE(value, at);
  for (const [value, at] of [[3, 20], [count, 22], [4 * count, 32], [32, 34]]) head.writeUInt16LE(value, at);
  head.write("data", 36);
  await writeFile(path, Buffer.concat([head, Buffer.from(data.buffer)]));
}

const SECONDS = 1.25;
const NOTES = [
  { at: 0, length: 0.25, freq: 110, velocity: 0.75 },
  { at: 0.25, length: 0.25, freq: 165, velocity: 0.5 },
  { at: 0.5, length: 0.375, freq: 220 },
];
// Three that touch, on two voices, with a setting of the whole block that only one of them has.
const own = (name, value) => NOTES.map((note, index) => (index === 1 ? { ...note, [name]: value } : note));
const BUILT_IN = {
  compressor: { settings: { threshold: -30, key: 1, attack: 0.002 } },
  convolution: { samples: "in.wav", settings: { mix: 0.5, movement: 1 } },
  drum: { notes: own("metal", 0.5), settings: { players: 3 } },
  eq: { settings: { room: 6, bass: -3 } },
  filter: { settings: { cutoff: 700, resonance: 0.5 } },
  flute: { notes: own("breath", 3), settings: { player: 3 } },
  horn: { notes: own("blaze", 0.75), settings: { size: 0.75 } },
  limiter: { settings: { gain: 12 } },
  place: { settings: { length: 5, width: 4, height: 3, distance: 2, decay: 0.5 } },
  reverb: { settings: { size: 10, decay: 0.5 } },
  sampler: { samples: "bank.json", notes: own("start", 0.25), settings: { release: 0.5, vary: 0.5 } },
  synth: { notes: own("cutoff", 5000), settings: { body: 0.5, strike: 0.5, velocity: 0.25 } },
  throat: { notes: own("vowel", 3), settings: { singers: 2 } },
};

/** These make 128 samples at a time and no fewer. */
const FIXED = ["convolution", "eq", "reverb"];

const sound = [0, 1].map((side) => Float32Array.from({ length: 24000 }, (_, i) => 0.5 * Math.sin(i * (0.02 + 0.03 * side)) * Math.exp(-i / 6000)));
await writeWav(join(folder, "in.wav"), sound);
// Layers and takes of one note, one that goes round, and one that is mono and at another rate.
const low = sound.map((side) => side.map((x, i) => x * Math.cos(i / 50)));
await writeWav(join(folder, "low.wav"), low);
await writeWav(join(folder, "high.wav"), [sound[1]], 32000);
const BANK = [
  { file: "in.wav", note: "A2", velocity: 0.5, loop: [0.125, 0.25] },
  { file: "low.wav", note: "A2", velocity: 0.5 },
  { file: "low.wav", freq: 110 },
  { file: "high.wav", note: 57, velocity: 0.75, loop: [0.0625, 0.0703125] },
];
await writeFile(join(folder, "bank.json"), JSON.stringify(BANK));
await dsp("web", ".", ...Object.keys(BUILT_IN));

test("the blocks that are tested are all there are", async () => {
  const { stdout } = await dsp("list");
  assert.deepEqual(stdout.trim().split("\n").map((line) => line.split(" ")[0]), Object.keys(BUILT_IN));
});

for (const [name, { notes, samples, settings }] of Object.entries(BUILT_IN)) {
  test(`${name} sounds the same in a browser`, async () => {
    const options = samples && { samples: site(samples) };
    const block = await load(join(folder, `${name}.wasm`), audio(), options);
    const node = block.node(settings);
    const args = Object.entries(settings).map(([setting, value]) => `${setting}=${value}`);
    const compare = async (block, node, frames) => {
      await dsp("run", name, ...args, "--frames", `${frames}`, "--seconds", `${SECONDS}`, "-o", `${name}.wav`);
      const expected = await wav(join(folder, `${name}.wav`));
      const { sides } = render(node, SECONDS + block.latency / RATE, [sound, sound]);
      assert(expected[0].some((x) => Math.abs(x) > 0.01));
      for (const side of [0, 1]) {
        assert.deepEqual(Float32Array.from(sides[side].slice(block.latency, block.latency + SECONDS * RATE)), expected[side]);
      }
    };
    for (let input = 0; input < node.inputs; input++) args.push("in.wav");
    if (samples) args.push("--samples", samples);
    if (notes) {
      await writeFile(join(folder, `${name}.json`), JSON.stringify(notes));
      args.push("--notes", `${name}.json`);
      for (const note of notes) node.note(note);
    }
    await compare(block, node, 128);

    // In a browser with another quantum. What has no smaller step comes later, and is the same.
    const fixed = FIXED.includes(name);
    for (const quantum of fixed ? [32, 192, 256] : [32]) {
      const other = await load(join(folder, `${name}.wasm`), audio(quantum), options);
      const late = fixed ? { 32: 96, 192: 64, 256: 0 }[quantum] : 0;
      assert.equal(other.latency, block.latency + late);
      const node = other.node(settings);
      for (const note of notes ?? []) node.note(note);
      await compare(other, node, fixed ? 128 : quantum);
    }
  });
}

/** A block in C with these lines and this memory, of which `body` makes sample `i`. */
async function made(name, lines, memory, body, place = "&rows", more = "") {
  await writeFile(
    join(folder, `${name}.c`),
    `#include "block.h"
    static struct { float output[2][FRAMES]; ${memory} } rows;
    static int now;
    ${more}
    const char *describe(void) { return "about It.\\n${lines.join("\\n")}"; }
    void *prepare(float rate) { return ${place}; }
    int process(void) {
        int sounds = 0;
        for (int i = 0; i < FRAMES; i++, now++) { ${body} }
        return sounds;
    }`,
  );
  // Not with `dsp build`, which refuses what a browser has to refuse too.
  await promisify(execFile)("clang", [
    "--target=wasm32", "-O2", "-nostdlib", "-Wl,--no-entry", "-I", fileURLToPath(new URL("../sdk", import.meta.url)),
    join(folder, `${name}.c`), "-o", join(folder, `${name}.wasm`),
  ]);
  return join(folder, `${name}.wasm`);
}

test("notes that touch on one voice each begin at their own sample, with no gap", async () => {
  const probe = await load(
    await made(
      "probe",
      ["voices 2", "param onset a-rate 0 0 16777216 count New", "param gate a-rate 0 0 1 on Held"],
      "struct { float onset[FRAMES], gate[FRAMES]; } voices[2];",
      `static float last[2];
      rows.output[0][i] = rows.output[1][i] = 0;
      for (int v = 0; v < 2; v++) {
          rows.output[0][i] += rows.voices[v].onset[i] != last[v];
          last[v] = rows.voices[v].onset[i];
          rows.output[1][i] += rows.voices[v].gate[i];
      }`,
    ),
  );
  const node = probe.node();
  for (let i = 0; i < 20; i++) node.note({ at: (i * 480 + 7) / RATE, length: 960 / RATE });
  const { sides } = render(node, 0.25);
  sides[0].forEach((x, i) => assert.equal(x, i >= 7 && (i - 7) % 480 === 0 && i < 7 + 9600 ? 1 : 0, `sample ${i}`));
  for (let i = 487; i < 7 + 9600; i++) assert.equal(sides[1][i], 2);
  assert.throws(() => node.note({ gate: 1 }), /has no "gate"/);
});

test("a k-rate setting is one value per call, and unknown lines change nothing", async () => {
  const path = await made(
    "rates",
    ["color red", "param slow k-rate 0 0 1 ratio Slow = 1: or not", "license free", "param quick a-rate 0 0 1 ratio Quick", "start up slow=0.5 quick=1: Is a=b: or c=d?"],
    "float slow, quick[FRAMES];",
    "rows.output[0][i] = rows.slow; rows.output[1][i] = rows.quick[i];",
  );
  const block = await load(path);
  assert.deepEqual(block.params.map(({ name, automationRate, about }) => [name, automationRate, about]), [
    ["slow", "k-rate", "Slow = 1: or not"],
    ["quick", "a-rate", "Quick"],
  ]);
  assert.deepEqual(block.starts, { up: { slow: 0.5, quick: 1 } });
  for (const quantum of [128, 256]) {
    const node = (await load(path, audio(quantum))).node();
    for (const param of node.parameters.values()) param.setValueAtTime(0, 0).linearRampToValueAtTime(1, 0.1);
    const { sides } = render(node, 0.1);
    for (let i = 0; i < 4800; i++) {
      assert.equal(sides[1][i], Math.fround(i / 4800));
      assert.equal(sides[0][i], sides[1][i - (i % 128)]);
    }
  }
});

test("a note that takes a voice leaves what was on its way there, and notes come in order", async () => {
  const path = await made("glides", ["voices 1", "param freq a-rate 440 5 20000 Hz Pitch"], "float freq[FRAMES];", "rows.output[0][i] = rows.freq[i]; sounds = 1;");
  const node = (await load(path)).node();
  node.note({ at: 0, length: 0.2, freq: [[0, 100], [0.2, 200]] });
  node.note({ at: 0.1, length: 0.1, freq: 300 });
  assert.throws(() => node.note({ at: 0.05 }), /in order/);
  const [pitch] = render(node, 0.2).sides;
  assert.deepEqual([0, 2400, 4799, 4800, 9000].map((i) => Math.round(pitch[i])), [100, 125, 150, 300, 300]);
});

test("a node that is closed stops and lets go of its memory", async () => {
  const node = (await load(join(folder, "synth.wasm"))).node();
  assert(!render(node, 0.01).ended && node.processor.copy);
  node.close();
  assert(render(node, 0.01).ended && !node.processor.copy && !node.processor.shared);
});

/** A block by itself, with a recording of these samples if it plays any. */
async function bare(name, samples) {
  const { exports } = (await WebAssembly.instantiate(await readFile(join(folder, `${name}.wasm`)))).instance;
  if (samples) {
    const at = exports.samples(1, 32 + samples.length * 4) >>> 0;
    new Uint32Array(exports.memory.buffer, at, 3).set([at + 32, at + 32, samples.length]);
    new Float32Array(exports.memory.buffer, at + 12).set([RATE, 440, 1, 0, 0, ...samples]);
  }
  return exports;
}

test("a block can start again and again, with its samples and in the same memory", async () => {
  const reverb = await bare("reverb");
  const sampler = await bare("sampler", Array(4800).fill(0.5));
  for (const block of [reverb, sampler]) {
    block.prepare(RATE);
    const { byteLength } = block.memory.buffer;
    for (let i = 0; i < 5; i++) {
      const at = block.prepare(RATE) >>> 0;
      assert.equal(block.memory.buffer.byteLength, byteLength);
      if (block === reverb) continue;
      // After the output and six settings: the onset, gate, pitch and velocity of the first voice.
      const rows = new Float32Array(block.memory.buffer, at, 256 + 10 * 128);
      [1, 1, 440, 1].forEach((value, row) => rows.fill(value, 256 + (6 + row) * 128, 256 + (7 + row) * 128));
      block.process();
      assert(Math.abs(rows[100] - 0.5) < 1e-3);
    }
  }
});

test("a convolution takes no memory while it plays", async () => {
  const block = await bare("convolution", Array.from({ length: 5 * RATE }, (_, i) => Math.sin(i * i) * 0.01));
  const at = block.prepare(RATE) >>> 0;
  const { byteLength } = block.memory.buffer;
  // Only on the left, so that the middle and the difference both sound.
  new Float32Array(block.memory.buffer, at + 1024, 128).fill(0.5);
  for (let i = 0; i < (6 * RATE) / 128; i++) block.process();
  assert.equal(block.memory.buffer.byteLength, byteLength);
});

test("a note ends its node once the block says so, or else once it is silent for long", async () => {
  const lines = ["voices 1", "param gate a-rate 0 0 1 on Held"];
  const seconds = async (name, body) => {
    const { sides, ended } = render((await load(await made(name, lines, "float gate[FRAMES];", body))).play({ length: 0.1 }), 10);
    return ended ? sides[0].length / RATE : Infinity;
  };
  const near = (x, y) => assert(Math.abs(x - y) < 0.01, `${x} is not ${y}`);
  near(await seconds("says", "rows.output[0][i] = rows.output[1][i] = now < 48000; sounds = now < 48000;"), 1);
  near(await seconds("held", "sounds = 0;"), 0.1);
  near(await seconds("cannot", "rows.output[0][i] = now < 48000; sounds = 1;"), 5.1);
  assert.equal(await seconds("endless", "rows.output[0][i] = 1; sounds = 1;"), Infinity);
});

test("a block that makes 128 samples at a time plays whole notes at any quantum, only later", async () => {
  // A short note, of which the last sound is in the same step as its end.
  const path = await made("short", ["voices 1", "param gate a-rate 0 0 1 on Held"], "float gate[FRAMES];", "static int left; if (rows.gate[i]) left = 300; rows.output[0][i] = rows.output[1][i] = left ? left-- : 0; sounds = left > 0;");
  const whole = render((await load(path)).play({ length: 10 / RATE }), 1);
  for (const quantum of [1, 32, 96, 100, 128, 192, 441]) {
    const block = await load(path, audio(quantum));
    const { sides, ended } = render(block.play({ length: 10 / RATE }), 1);
    assert(ended);
    const heard = sides[0].slice(block.latency);
    assert.deepEqual(heard.filter((x) => x), whole.sides[0].filter((x) => x), `quantum ${quantum}`);
    assert.equal(heard.findIndex((x) => x), 0);
  }
});

test("notes play on copies that are there already, and each sounds as the first", async () => {
  for (const language of ["blood", "c"]) {
    await dsp("new", `pool_${language}.${language}`);
    await dsp("build", `pool_${language}.${language}`);
    const context = audio();
    const block = await load(join(folder, "blocks", `pool_${language}.wasm`), context);
    assert.deepEqual(context.made, { modules: 1, copies: 4 });
    // All planned at once, of which three sound together at most, each from the start of a quantum.
    const start = (index) => index * 1024;
    const nodes = Array.from({ length: 40 }, (_, index) => block.play({ at: start(index) / RATE, length: 0.02, soften: 0.001 }));
    const notes = together(nodes, 10).map(({ sides, ended }, index) => {
      assert(ended && sides[0].slice(0, start(index)).every((x) => x === 0));
      return sides[0].slice(start(index));
    });
    assert(notes[0].some((x) => Math.abs(x) > 0.1));
    for (const note of notes) assert.deepEqual(note, notes[0]);
    assert.deepEqual(context.made, { modules: 1, copies: 4 });
    // More at once than are ready.
    together(Array.from({ length: 6 }, () => block.play()), 10);
    assert.deepEqual(context.made, { modules: 1, copies: 6 });
  }
});

test("a block that cannot go back to its start gets a new copy per note", async () => {
  const context = audio();
  const path = await made("once", ["voices 1", "param gate a-rate 0 0 1 on Held"], "float gate[FRAMES];", "rows.output[0][i] = now == 5; sounds = 0;");
  const block = await load(path, context);
  for (let i = 0; i < 3; i++) assert.equal(render(block.play({ length: 0.01 }), 1).sides[0][5], 1);
  assert.deepEqual(context.made, { modules: 1, copies: 3 });
});

test("a block that gives a wrong place, text or number is refused", async () => {
  await assert.rejects(load(await made("odd", [], "", "", "(char *)&rows + 2")), /`prepare` gives/);
  await assert.rejects(load(await made("far", [], "", "", "(void *)-4")), /`prepare` gives/);
  for (const [index, [line, why]] of [
    ["param size 1 0 2 m How big", /a-rate or k-rate/],
    ["control loud b-rate 0 1 m Loud", /a-rate or k-rate/],
    ["control loud a-rate 0", /not a number/],
    ["step 3", /a power of 2/],
    ["step 1", /no `process_frames`/],
    ["output", /no name/],
    ["output wet Once\\ncontrol wet a-rate 0 1 m Twice", /has an output "wet" already/],
  ].entries()) {
    await assert.rejects(load(await made(`line${index}`, [line], "", "")), why);
  }
  for (const output of ["wet[1][i]", "level"]) {
    const lines = ["output wet Wet", "control level k-rate 0 1 ratio Level"];
    const block = await load(await made(`wrong${output.length}`, lines, "float wet[2][FRAMES], level;", `*(int *)&rows.${output} = 0x7f800000;`));
    assert.throws(() => render(block.node(), 0.1), /not a number/);
  }
  for (const bits of ["0x7fc00000", "0x7f800000"]) {
    const block = await load(await made(`bits${bits}`, [], "", `*(int *)&rows.output[1][i] = now == 200 ? ${bits} : 0;`));
    assert.throws(() => render(block.node(), 0.1), /not a number/);
  }
});

/** The same block in both languages: half of what goes in as another sound, and two controls. */
const FOLLOWER = {
  blood: `namespace NAME

/// How loud a sound is.
@repr(C) @derive(Copy, block.Rows)
pub struct Rows {
    pub input: [[f32; 128]; 2]
    /// How much of the sound comes through
    @block.Rows(default: "1", min: "0", max: "2", unit: "ratio")
    pub amount: f32
}

@repr(C) @derive(Copy, block.Outputs)
pub struct Outputs {
    pub output: [[f32; 128]; 2]
    /// Half of it
    pub half: [[f32; 128]; 2]
    /// Once per call,
    /// far over its range
    @block.Outputs(min: "0", max: "1", unit: "ratio")
    pub meter: f32
    /// Of the left side
    @block.Outputs(min: "0", max: "0.25", unit: "ratio")
    pub envelope: [f32; 128]
}

pub struct Block { level: f32 = 0.0 }

impl block.Block<Rows, Outputs> for Block {
    fn new(rate: f32) -> Block { Block {} }

    fn process(mut own: Block, rows: Rows, mut outputs: Outputs) -> bool {
        outputs.meter = 9.0 * rows.input[0][0]
        for i in 0..block.FRAMES {
            own.level += (rows.input[0][i].abs() - own.level) * 0.0625
            outputs.envelope[i] = own.level
            for side in 0..2 {
                outputs.output[side][i] = rows.amount * rows.input[side][i]
                outputs.half[side][i] = 0.5 * rows.input[side][i]
            }
        }
        block.heard(outputs.output) || block.heard(outputs.half)
    }
}
`,
  c: `#include "block.h"

static struct {
    float output[2][FRAMES];
    float half[2][FRAMES], meter, envelope[FRAMES];
    float input[2][FRAMES];
    float amount;
} rows;
static float level;

const char *describe(void) {
    return "about How loud a sound is.\\n"
           "output half Half of it\\n"
           "control meter k-rate 0 1 ratio Once per call, far over its range\\n"
           "control envelope a-rate 0 0.25 ratio Of the left side\\n"
           "inputs 1\\n"
           "param amount k-rate 1 0 2 ratio How much of the sound comes through\\n";
}

void *prepare(float rate) {
    level = 0;
    return &rows;
}

int process(void) {
    rows.meter = 9 * rows.input[0][0];
    for (int i = 0; i < FRAMES; i++) {
        level += (__builtin_fabsf(rows.input[0][i]) - level) * 0.0625f;
        rows.envelope[i] = level;
        for (int side = 0; side < 2; side++) {
            rows.output[side][i] = rows.amount * rows.input[side][i];
            rows.half[side][i] = 0.5f * rows.input[side][i];
        }
    }
    return 1;
}
`,
};

for (const [language, source] of Object.entries(FOLLOWER)) {
  test(`a block in ${language} gives all its outputs in both hosts, and one moves a setting of another`, async () => {
    const name = `follower_${language}`;
    await writeFile(join(folder, `${name}.${language}`), source.replace("NAME", name));
    await dsp("build", `${name}.${language}`);
    const block = await load(join(folder, "blocks", `${name}.wasm`));
    assert.deepEqual(block.outputs.map(({ name, about, control }) => [name, about, control]), [
      ["output", "", undefined],
      ["half", "Half of it", undefined],
      ["meter", "Once per call, far over its range", { minValue: 0, maxValue: 1, unit: "ratio" }],
      ["envelope", "Of the left side", { minValue: 0, maxValue: 0.25, unit: "ratio" }],
    ]);

    const files = block.outputs.map((output) => `${name}-${output.name}.wav`);
    const outs = block.outputs.flatMap((output, index) => ["-o", index ? `${output.name}=${files[index]}` : files[0]]);
    await dsp("run", name, "in.wav", "amount=1.5", "--seconds", "0.6", ...outs);
    const expected = await Promise.all(files.map((file) => wav(join(folder, file))));
    const made = render(block.node({ amount: 1.5 }), 0.6, [sound]).outputs;
    const controls = ["meter", "envelope"].map(block.output);
    made.forEach((channels, index) => {
      assert.equal(channels.length, controls.includes(index) ? 1 : 2);
      // A control is the same on both sides of its file.
      expected[index].forEach((side, n) => assert.deepEqual(Float32Array.from((channels[n] ?? channels[0]).slice(0, 28800)), side));
    });
    sound.forEach((side, n) => {
      assert.deepEqual(expected[0][n].slice(0, 24000), side.map((x) => 1.5 * x));
      assert.deepEqual(expected[1][n].slice(0, 24000), side.map((x) => 0.5 * x));
    });
    const [meter, envelope] = controls.map((index) => expected[index][0]);
    meter.forEach((x, i) => assert.equal(x, Math.min(1, Math.max(0, Math.fround(9 * (sound[0][i - (i % 128)] ?? 0))))));
    assert.equal(Math.max(...envelope), 0.25);
    assert(envelope.at(-1) < 0.02);

    await dsp("run", "filter", "in.wav", `cutoff=${files[block.output("envelope")]}:200:8200`, "--seconds", "0.5", "-o", "opened.wav");
    const filter = await load(join(folder, "filter.wasm"));
    const node = filter.node({ cutoff: 200 });
    node.parameters.get("cutoff").connected = Float32Array.from(made[block.output("envelope")][0], (x) => 8000 * x);
    const opened = render(node, 0.5 + filter.latency / RATE, [sound]).sides;
    const closed = render(filter.node({ cutoff: 200 }), 0.5 + filter.latency / RATE, [sound]).sides;
    for (const [side, heard] of (await wav(join(folder, "opened.wav"))).entries()) {
      assert.deepEqual(Float32Array.from(opened[side].slice(filter.latency, filter.latency + 24000)), heard);
      assert.notDeepEqual(closed[side], opened[side]);
    }

    await assert.rejects(dsp("run", name, "in.wav", "-o", "wet=x.wav"), /has no output `wet`. It has: output, half, meter, envelope/);
    assert.throws(() => block.output("wet"), /has no output "wet". It has: output, half, meter, envelope/);
  });
}

test("a note goes on while any of its sounds does, but not for a control", async () => {
  const block = await load(
    await made(
      "rings",
      ["output wet Wet", "control level k-rate 0 1 ratio Level", "voices 1", "param gate a-rate 0 0 1 on Held"],
      "float wet[2][FRAMES], level, gate[FRAMES];",
      "rows.wet[1][i] = now < 48000; rows.level = 1; sounds = 1;",
    ),
  );
  const { outputs, ended } = render(block.play({ length: 0.1 }), 10);
  assert(ended && Math.abs(outputs[0][0].length / RATE - 5.1) < 0.01);
});

for (const language of ["blood", "c"]) {
  test(`a new block in ${language} builds, plays and ends in both hosts`, async () => {
    const name = `new_${language}`;
    await dsp("new", `${name}.${language}`);
    await dsp("build", `${name}.${language}`);
    await dsp("run", name, "freq=220", "soften=0.05", "--hold", "0.25", "-o", `${name}.wav`);
    const expected = await wav(join(folder, `${name}.wav`));
    const block = await load(join(folder, "blocks", `${name}.wasm`));
    const { sides, ended } = render(block.play({ freq: 220, soften: 0.05, length: 0.25 }), 5);
    assert(ended && expected[0].length > 0.25 * RATE && expected[0].length <= sides[0].length);
    assert.deepEqual(Float32Array.from(sides[0].slice(0, expected[0].length)), expected[0]);
    assert.deepEqual(block.starts, { dark: { bright: 0.1 } });
  });
}

const KEEP = "static struct sample *all; static int count; void *samples(int n, int bytes) { count = n; return all = room(bytes); }";

test("a block in C finds all of each sample in its place, in both hosts", async () => {
  const path = await made(
    "fields",
    ["samples Any"],
    "",
    `if (now < 8 * count) {
        struct sample *s = all + now / 8;
        float fields[] = {s->sides[0][99], s->sides[1][99], s->frames, s->rate, s->freq, s->velocity, s->loops[0], s->loops[1]};
        rows.output[0][i] = fields[now % 8];
        rows.output[1][i] = s->sides[0] == s->sides[1];
    }`,
    "&rows",
    KEEP,
  );
  const left = [sound, low, low].map(([left]) => left[99]);
  const right = [sound, low, low].map(([, right]) => right[99]);
  const expected = [
    [left[0], right[0], 24000, 48000, 110, 0.5, 6000, 12000],
    [left[1], right[1], 24000, 48000, 110, 0.5, 0, 0],
    [left[2], right[2], 24000, 48000, 110, Math.fround(0.8), 0, 0],
    [sound[1][99], sound[1][99], 24000, 32000, 220, 0.75, 2000, 2250],
  ].flat();
  await dsp("run", path, "--samples", "bank.json", "--seconds", "0.01", "-o", "fields.wav");
  const { sides } = render((await load(path, audio(), { samples: site("bank.json") })).node(), 0.01);
  for (const [fields, mono] of [await wav(join(folder, "fields.wav")), sides]) {
    assert.deepEqual([...fields.slice(0, 32)], expected);
    assert.deepEqual([...mono.slice(0, 32)], expected.map((_, index) => (index < 24 ? 0 : 1)));
  }
});

/** The same wavetable in both languages. */
const TABLE = {
  blood: `namespace NAME

/// One of many waves.
@repr(C) @derive(Copy, block.Rows)
@block.Rows(samples: "A wavetable")
pub struct Rows {
    /// Which of its waves, from the first to the last
    @block.Rows(default: "0", min: "0", max: "1", unit: "ratio")
    pub position: [f32; 128]
    pub voice: block.Voice
}

pub struct Block { rate: f32, samples: block.Samples = block.Samples.none(), phase: f32 = 0.0 }

impl block.Block<Rows> for Block {
    fn new(rate: f32) -> Block { Block { rate } }

    fn load(mut own: Block, move samples: block.Samples) { own.samples = move samples }

    fn process(mut own: Block, rows: Rows, mut output: [[f32; 128]; 2]) -> bool {
        let table = own.samples.all[0]
        let wave = table.rate / table.freq
        let last = table.frames.to_f32() / wave - 1.0
        for i in 0..block.FRAMES {
            let at = ((rows.position[i] * last).floor() + own.phase) * wave
            for side in 0..2 { output[side][i] = rows.voice.gate[i] * own.samples.side(0, side)[at.to_u64()] }
            own.phase = (own.phase + rows.voice.freq[i] / own.rate).fract()
        }
        block.heard(output)
    }
}
`,
  c: `#include "block.h"

static struct {
    float output[2][FRAMES];
    float position[FRAMES];
    float gate[FRAMES], freq[FRAMES];
} rows;
static float rate, phase;
static struct sample *table;

const char *describe(void) {
    return "about One of many waves.\\n"
           "samples A wavetable\\n"
           "param position a-rate 0 0 1 ratio Which of its waves, from the first to the last\\n"
           "voices 1\\n"
           "param gate a-rate 0 0 1 on Held\\n"
           "param freq a-rate 440 5 20000 Hz Pitch\\n";
}

void *samples(int count, int bytes) { return table = room(bytes); }

void *prepare(float new_rate) {
    rate = new_rate;
    return &rows;
}

int process(void) {
    float wave = table->rate / table->freq, last = table->frames / wave - 1;
    for (int i = 0; i < FRAMES; i++) {
        int at = ((int)(rows.position[i] * last) + phase) * wave;
        for (int side = 0; side < 2; side++) rows.output[side][i] = rows.gate[i] * table->sides[side][at];
        phase += rows.freq[i] / rate;
        phase -= (int)phase;
    }
    return rows.gate[FRAMES - 1] > 0;
}
`,
};

for (const [language, source] of Object.entries(TABLE)) {
  test(`a wavetable in ${language} plays each of its waves as it is, in both hosts`, async () => {
    const name = `table_${language}`;
    // Four waves of 256 frames, each with more partials than the last.
    const waves = Float32Array.from({ length: 1024 }, (_, i) => 0.5 * Math.sin((i / 128) * Math.PI * (1 + (i >> 8))));
    await writeWav(join(folder, "table.wav"), [waves]);
    await writeFile(join(folder, "table.json"), JSON.stringify([{ file: "table.wav", freq: RATE / 256 }]));
    await writeFile(join(folder, `${name}.${language}`), source.replace("NAME", name));
    await dsp("build", `${name}.${language}`);
    const block = await load(join(folder, "blocks", `${name}.wasm`), audio(), { samples: site("table.json") });
    for (const [position, wave] of [[0, 0], [0.5, 1], [1, 3]]) {
      await dsp("run", name, "--samples", "table.json", `position=${position}`, `freq=${RATE / 256}`, "--hold", "0.1", "-o", `${name}.wav`);
      const { sides } = render(block.play({ position, freq: RATE / 256, length: 0.1 }), 1);
      for (const [made] of [await wav(join(folder, `${name}.wav`)), sides]) {
        for (let i = 0; i < 4700; i++) assert.equal(made[i], waves[wave * 256 + (i % 256)], `sample ${i}`);
      }
    }
  });
}

test("samples that are missing, wrong or not asked for are refused", async () => {
  const any = await made("any", ["samples Any"], "", "", "&rows", KEEP);
  const buffer = heard(await readFile(join(folder, "high.wav")));
  const refused = (samples, why, path = any) => assert.rejects(load(path, audio(), { samples }), why);
  await refused(undefined, /needs `samples`. They are: Any/);
  await refused([], /at least one/);
  await refused([{ note: "C4" }], /sample 1: it has no `file`/);
  await refused([{ file: buffer }, { file: buffer, root: 60 }], /sample 2: it has no "root"/);
  await refused([{ file: buffer, note: "H2" }], /"H2" is not a note/);
  await refused([{ file: buffer, freq: 0 }], /pitch must be above 0/);
  await refused([{ file: buffer, velocity: 90 }], /from 0 to 1/);
  await refused([{ file: buffer, loop: [0.5, 9] }], /within the sound/);
  await refused([{ file: buffer }], /plays no samples/, join(folder, "reverb.wasm"));
  for (const [name, place, why] of [
    ["full", "0", /no room for 0 MB/],
    ["crooked", "(char *)room(bytes) + 2", /`samples` gives/],
    ["short", "(char *)room(bytes) + 65532", /`samples` gives/],
  ]) {
    const path = await made(name, ["samples Any"], "", "", "&rows", `void *samples(int n, int bytes) { return ${place}; }`);
    await refused([{ file: buffer }], why, path);
  }
});

test("the samples of an instrument are in place before its first note, and its notes are on one copy", async () => {
  const context = audio();
  const sampler = await load(join(folder, "sampler.wasm"), context, { samples: [{ file: heard(await readFile(join(folder, "in.wav"))) }] });
  assert.deepEqual(context.made, { modules: 1, copies: 1 });
  const node = sampler.node({ vary: 0, touch: 0 });
  for (let i = 0; i < 20; i++) node.note({ at: i / 20, freq: 440 });
  const { sides } = render(node, 0.05);
  for (let i = 0; i < 2400; i++) assert(Math.abs(sides[0][i] - sound[0][i]) < 1e-6);
  assert.deepEqual(context.made, { modules: 1, copies: 1 });
});
