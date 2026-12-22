---
name: dsp-blocks
description: Make sound effects, instruments, music and live game audio with the `dsp` command line tool. Use it whenever a task needs sound, such as a game, a video or an app, or when you have an audio file to process, mix or measure.
---

# dsp-blocks

Blocks are instruments and effects that read and write WAV files. Use as many or as few as help: write the score, and any sound of your own, in whatever language you like, and pass files.

`dsp list` shows the blocks, `dsp info <block>` every setting with its range. Run these before you use a block; do not guess names.

```sh
dsp run drum freq=90 sweep=4 sweep_time=0.25 decay=0.4 drive=0.6 -o zap.wav     # one hit
dsp run synth --notes bass.json --bpm 96 cutoff=400 sweep=2 -o bass.wav         # a part
dsp run synth --hold 2 freq=0:200,2:1600 -o riser.wav                           # a setting over time
dsp run reverb bass.wav size=0.7 mix=0.3 -o wet.wav                             # an effect
dsp run compressor pad.wav kick.wav key=1 threshold=-30 -o ducked.wav           # the kick pushes the pad down
dsp mix kick.wav bass.wav@0:-4 vocal.wav@8.5:-2 -o mix.wav                      # file@seconds:dB
dsp run limiter mix.wav gain=4 -o song.wav                                      # last
dsp measure song.wav bass.wav --image song.png
```

## Notes

Write a script that makes the notes, not the JSON by hand. Any setting of the block can be in a note, for accents and variation:

```json
[{"at": 0, "length": 0.9, "note": "A2", "velocity": 0.9, "cutoff": 800},
 {"at": 1, "length": 0.5, "freq": [[0, 110], [0.1, 131]]}]
```

A list of `[seconds, value]` moves a setting from the start of the note, here a slide. `at` and `length` are seconds, or beats with `--bpm`. Every note is a copy of the block, so chords and overlaps just work.

## You cannot hear it, so measure it

After each part and after the mix, run `dsp measure` and look at the `--image`. Check:

- No part is SILENT, and none clips.
- The balance. One part should own the sub and bass. When two parts are strong in the same band, turn one down there with `filter`, or move it an octave.
- The level over time. It should follow the form you meant: a build that does not rise is not a build.
- Loudness of the finished file: about -14 LUFS for music, up to -9 for dense electronic music. Compare two versions at the same loudness, as the louder one always seems better.

What sounds made by a machine: every note at the same velocity and exactly on the grid, one section repeated without change, everything dry and in the middle, no silence. Vary velocity and timing by small amounts from a seeded random, change something every 4 or 8 bars, give parts their own place left to right and in depth.

## A block of your own

When no block makes the sound, write one. It is real code, sample by sample, with no limit on what it does.

```sh
dsp new growl.rs     # or growl.c: a block that works, to change
dsp build growl.rs   # to ./blocks/growl.wasm, then `dsp run growl` like any other
```

A block from someone else is one `.wasm` file: put it in `./blocks`. It cannot reach files or the network.

For a sound that is only ever a file, a script that writes a WAV is just as good.

## Live, in a browser

`dsp web public/audio synth reverb growl` writes those blocks and `dsp-blocks.js`; its first lines show how to use it. The settings you found with `dsp run` sound the same there. Use it when the sound must follow the game, such as an engine or a filter that opens with danger. Otherwise ship the rendered file.
