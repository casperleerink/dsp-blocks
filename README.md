# dsp-blocks

Audio building blocks for AI agents: sounds an agent cannot easily write itself, a command line tool to use and measure them, and a small standard to share them. The same block runs in the terminal and live in a browser.

```sh
rustup target add wasm32-unknown-unknown   # once, to build blocks
cargo install --path .
mkdir -p .claude/skills/dsp-blocks && dsp skill > .claude/skills/dsp-blocks/SKILL.md
```

Then ask your agent for a song, a sound effect or live game audio.

A block belongs here only if an agent could not easily write it itself.

## The standard

A block is one `.wasm` file that imports nothing and exports its `memory` and three functions:

| Function | |
| --- | --- |
| `describe() -> pointer` | What it does, its sound inputs, its settings and sounds to start from, as lines of text |
| `prepare(sample rate) -> pointer` | Resets it. Gives rows of 128 floats: left and right of each input, left and right of the output, then one row per setting, then those of the voices |
| `process()` | Makes the next 128 samples |

- Every setting has a value for every sample, so anything can move anything.
- A block with a setting `gate` plays one note: the host runs a copy per note.
- A block with `voices 16` hears up to 16 notes at once, for notes that affect each other. Each voice has three rows: gate, freq and velocity.
- Any language that compiles to WebAssembly works. `dsp new` starts one in Rust or C.

The exact text of `describe` is in [templates/block.c](templates/block.c). A block with dependencies is a crate that uses [sdk](sdk).
