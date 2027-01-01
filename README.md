# dsp-blocks

Audio building blocks for AI agents: sounds an agent cannot easily write itself, a command line tool to use and measure them, and a small standard to share them. The same block runs in the terminal and live in a browser.

```sh
./build.sh   # needs Blood, clang and wasm-ld on the PATH
ln -s "$PWD/build/dsp" ~/.local/bin/dsp
mkdir -p .claude/skills/dsp-blocks && dsp skill > .claude/skills/dsp-blocks/SKILL.md
```

Then ask your agent for a song, a sound effect or live game audio. `blood test --release` runs the tests, and `node --test` those of the browser.

A block belongs here only if an agent could not easily write it itself.

## The standard

A block is one `.wasm` file that imports nothing and exports its `memory` and these functions, which all give an `i32`:

| Function | |
| --- | --- |
| `describe() -> pointer` | What it does, its sound inputs, other outputs, settings and voices, and sounds to start from, as lines of text |
| `samples(count, bytes) -> pointer` | Only with a `samples` line. Gives room for recordings, which its host puts there before `prepare` |
| `prepare(sample rate) -> pointer` | Resets it. Gives the floats it shares: the outputs, the inputs, the settings, then those of each voice |
| `latency() -> samples` | Only if a sound comes out later than it went in |
| `process() -> 0 or 1` | Makes the next 128 samples. 0: nothing more can be heard until a sound or a note comes |
| `process_frames(count) -> 0 or 1` | Only with a `step` line: the same for fewer samples, a multiple of that step |
| `reset() -> 0 or 1` | Only if it can go back to how `prepare` left it without taking memory. 0: it cannot |

- A setting is `a-rate`, with a value for every sample, or `k-rate`, with one per call. Anything can move anything.
- A block with `voices 16` hears up to 16 notes at once. The settings after that line are of each voice. An instrument with `voices 1` gets a copy per note, and one with `reset` plays the next note on a copy that is over.
- The rows always have room for 128 samples. A host that is quicker, at 32 or 64, has no delay with a block whose `step` allows that. Any other block works there too, but later by what it has to wait for.
- Every block makes one stereo sound. It can have more outputs, each with a name: another sound, such as only the echoes, or a control, such as an envelope, that moves a setting of another block.
- A block can play recordings. Each comes with its pitch, its velocity and where it can loop, so several are the zones, layers and takes of an instrument, or a wavetable. They are never part of the block.
- Only the outputs are the block's to write.
- Any language that compiles to WebAssembly works. `dsp new` starts one in Blood or C.

[sdk/block.h](sdk/block.h) has all of it, and [templates](templates) a block in both languages. A block with dependencies is a package that uses [sdk](sdk).
