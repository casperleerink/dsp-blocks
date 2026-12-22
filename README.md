# dsp-blocks

Audio building blocks for AI agents. A command line tool with instruments, effects and a way to measure sound, and a small standard for blocks of your own. The same block runs in the terminal and live in a browser.

```sh
rustup target add wasm32-unknown-unknown   # once, to build blocks
cargo install --path .
mkdir -p .claude/skills/dsp-blocks && dsp skill > .claude/skills/dsp-blocks/SKILL.md
```

Then ask your agent for a sound effect, a song or live game audio. [examples/song.py](examples/song.py) is a whole piece.

## The standard

A block is one `.wasm` file that imports nothing and exports its `memory` and three functions:

| Function | |
| --- | --- |
| `describe() -> pointer` | What it does, its sound inputs and its settings, as lines of text |
| `prepare(sample rate) -> pointer` | Resets it. Gives rows of 128 floats: left and right of each input, left and right of the output, then one row per setting |
| `process()` | Makes the next 128 samples |

- Every setting has a value for every sample, so anything can move anything.
- A block with a setting `gate` is an instrument. It plays one note: the host runs a copy per note.
- Any language that compiles to WebAssembly works. `dsp new` starts one in Rust or C.

The exact text of `describe` is in [templates/block.c](templates/block.c).
