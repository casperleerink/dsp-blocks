---
name: dsp-blocks
description: Sounds that are hard to write yourself, and a way to check audio you cannot hear, with the `dsp` command line tool. Use it when you make music, sound effects or live game audio, or have an audio file to process, mix or measure.
---

# dsp-blocks

You write the score and the simple sounds yourself, in any language, as WAV files. `dsp` adds what takes months to build: deep instruments and effects, finishing, and measuring.

`dsp list` shows the blocks and `dsp info <block>` every setting with its range. Run these first and do not guess names: what is there differs per project.

```sh
dsp run drum --notes hits.json players=12 ring=1.5 -o drums.wav                   # many players, one hit per note
dsp run horn --notes brass.json players=6 blaze=0.6 -o brass.wav                 # velocity moves loudness and brightness
dsp run flute --notes tune.json breath=2 -o flute.wav                             # notes that touch are slurred, a gap is a new tongue
dsp run synth --notes lead.json solo=1 cutoff=0:600,8:3000 vibrato=13 -o lead.wav      # your own sounds, played by a hand
dsp run sampler --samples piano.json --notes tune.json -o piano.wav              # your recordings as an instrument
dsp run reverb brass.wav size=35 decay=2.5 mix=0.3 -o wet.wav                    # an effect
dsp run throat --notes chant.json singers=8 rasp=0.5 -o chant.wav                 # each note a syllable
dsp run filter saw.wav cutoff=0:200,4:3000 resonance=0.5 drive=6 -o warm.wav     # an analog ladder, or analog=0: clean
dsp run eq pad.wav lead.wav room=6 bass=-3 -o under.wav                          # the pad makes room only where the lead is
dsp run compressor pad.wav kick.wav key=1 threshold=-30 -o ducked.wav            # the kick pushes the pad down
dsp run reverb hit.wav mix=0:0,2:1 -o away.wav                                   # a setting that moves: seconds:value
dsp mix kick.wav wet.wav@0:-4 vocal.wav@8.5:-2 -o mix.wav                        # file@seconds:dB
dsp run limiter mix.wav gain=4 -o song.wav                                       # last
dsp measure song.wav wet.wav --image song.png
```

Some blocks have more outputs than their sound: `dsp info` lists them. Name each that you want with its own `-o`. A control among them, such as an envelope, moves a setting of another block:

```sh
dsp run compressor pad.wav kick.wav key=1 -o ducked.wav -o reduction=down.wav     # how many dB the kick pushes the pad down
dsp run eq choir.wav bass=down.wav:0:-1 -o thinner.wav                            # 0 in the file is 0 dB, 1 is -1 dB
dsp run filter choir.wav cutoff=down.wav:0:25:8000:800 -o duller.wav              # 0 in the file is 8000 Hz, 25 is 800
```

`dsp run` prints from where to where a control goes. All of it has to stay within the range of the setting.

WAV files come out as 32-bit float, so nothing between two steps clips.

## Notes

Write a script that makes the notes, not the JSON by hand:

```json
[{"at": 0, "length": 0.9, "note": "A2", "velocity": 0.9},
 {"at": 1, "length": 0.5, "freq": [[0, 110], [0.1, 131]]}]
```

`at` and `length` are seconds, or beats with `--bpm`. A list of `[seconds, value]` moves a value from the start of the note, here a slide. A note can set any setting of its block the same way. Those under `Its notes` in `dsp info` are for itself only. The others are of the whole block: with more than one voice they also change the notes that still sound, until the next note starts. What all notes share goes on the command line, also `freq` and `velocity`. To try a sound, leave out `--notes`: `dsp run horn freq=110 --hold 2 -o try.wav`.

A syllable for `throat`, here "bao" that swells and closes. Vary the vowels, lengths and pushes: the same syllable twice sounds like a machine.

```json
{"at": 0, "length": 1.5, "note": "D2", "velocity": [[0, 0.6], [0.6, 0.9], [1.5, 0.4]],
 "vowel": [[0, 2], [1.2, 1]], "mouth": [[0, -1], [0.05, -1], [0.08, 1], [1.43, 1], [1.5, 0.35]]}
```

`dsp info synth` ends with sounds to start from: a lead, a pad, a bass, struck wood, bells, a blown pipe. Pick the nearest, then move its material, waves and filter until it belongs to this game or song alone.

## Recordings as an instrument

`sampler` plays any WAV files at any pitch: recorded ones, or hits and notes that you made with other blocks. `--samples` is one file, or a list of more:

```json
[{"file": "low-soft.wav", "note": "C2", "velocity": 0.3, "loop": [0.8, 2.1]},
 {"file": "low-hard.wav", "note": "C2", "velocity": 1},
 {"file": "low-hard-2.wav", "note": "C2", "velocity": 1},
 {"file": "high.wav", "note": "C4", "velocity": 1}]
```

- `note` (or `freq`) and `velocity` say how it was played. Each note takes the nearest pitch, and of that the nearest velocity. Files with the same of both are takes, which play in turn.
- A recording every 3 to 5 semitones sounds real. One that is moved by an octave sounds like a toy, which can be what you want.
- `loop` is the seconds between which it goes round while the note is held. Start it after the attack, where the sound is steady: what is before its start is faded into its end.
- Drums are one `note` for each, and `track=0 release=20`.

## You cannot hear it, so measure it

After each part and after the mix, run `dsp measure` and look at the `--image`. Check:

- No part is SILENT, and none clips.
- The balance. One part should own the sub and bass. When two parts are strong in the same band, let one make `room` for the other with `eq`, turn it down there, or move it an octave.
- Contrast. `dsp mix` says how much the biggest moment rises, and how many parts already play before it. A rise of 3 dB is not felt, 8 to 10 is. Do not add parts to the big moment: take them out of what comes before, down to one or two.
- The end. A `fastest fall` of 10 dB or more in a second sounds cut off. Let the last sound ring, with nothing new after it. A short effect can die that fast, but not if it is `heard` until the very end of its file.
- Loudness. Compare two versions at the same loudness, as the louder one always seems better.

## A real place, or inside an object

`convolution` puts a sound in a place by its impulse response, a WAV file: what you would hear there after one perfect click.

```sh
dsp run place length=60 width=28 height=24 distance=18 decay=3.2 -o hall.wav     # make one, of any size in metres
dsp impulse church-recording.wav -o church.wav                                   # clean a recorded one: always do this
dsp run convolution drums.wav --samples church.wav mix=0.4 -o wet.wav
```

- Think of real numbers: how big it is, how long it rings, what the walls are of. `dsp info place` helps. Then vary what no real place could: a cathedral of 20 s, a room of glass, a jar of 20 cm.
- Anything that rings is one: a knock on a barrel, a hit of `drum`, a chord that dies. Put it through `dsp impulse`, which also makes it longer with `--stretch`.
- A place in a place: `dsp run convolution jar.wav --samples hall.wav mix=1 movement=0 -o jar-in-hall.wav` is an impulse response too.
- `mix=0.2` to `0.5` is a sound in a place, `mix=1` is inside an object. All parts of a piece in one place belong together.

Recorded ones that are free. Read the licence of each file again before you ship it:

| Where | In a commercial game | Sharing the file | Credit |
| --- | --- | --- | --- |
| [OpenAIR](https://webfiles.york.ac.uk/OPENAIR/IRs/): cathedrals, mausoleums, caves, forests. Take one from a `stereo` folder. The licence is at the end of its page on openair.hosted.york.ac.uk, mostly CC BY 4.0 | Yes | Yes | Required, and say you changed it |
| [Sonic Palimpsest](https://research.kent.ac.uk/sonic-palimpsest/impulse-responses/): a submarine, a warship, a ropery. CC BY 4.0 | Yes | Yes | Required, and say you changed it |
| [Freesound](https://freesound.org), search "impulse response" | CC0 and Attribution: yes. NonCommercial: no | The same | Not for CC0 |
| [Zenodo](https://zenodo.org), search "room impulse response" | CC BY: yes. NC: no | The same | Required |
| [Voxengo](https://www.voxengo.com/impulses/): 38 modelled places | Only in finished sounds | Only the whole pack, unchanged and free | No |
| [EchoThief](https://www.echothief.com): 115 caves, tunnels, bridges | Ask first. It allows sounds made with it, and sells commercial licences | No | Ask |

## A block of your own

Only for a sound that must also play live in a browser, or that others should use. For a file, a script that writes a WAV is just as good.

```sh
dsp new growl.blood     # or growl.c: a block that works, to change
dsp kit                 # the contract, and what a block in Blood can use: filters, delays, noise
dsp build growl.blood   # to ./blocks/growl.wasm, then `dsp run growl` like any other
```

To give more than one sound, or an envelope or a meter that others can follow, add outputs: `dsp kit` shows how, at `Block` and at `output` and `control`.

To play recordings, a wavetable or anything else that is too big to compute, add `samples`: `dsp kit` shows how, at `load` in Blood and at `samples` and `room` in C. They come in once, before the first sample, so do slow work on them there. Never put them in the block itself.

To get right:

- A setting that is read once per call is `k-rate`: `f32` in Blood, `float` in C. One that moves within it is `a-rate`: a row of 128.
- `process` gives whether it still sounds. `false` too early cuts its tail, so give whether what makes the sound is still going, as `own.level > 1e-6` for an instrument, and for an effect with a delay `Rest`. Only whether the output is heard is not enough: every wave passes through 0. In C, 1 is safe if you cannot know.
- Start a note where `onset` changes, not where `gate` rises: notes can touch.
- To be quick under a finger, a block makes fewer samples at a time: `frames` in Blood, `step` and `process_frames` in C, as in the new block. Then never go past `frames` in a row. Without it, it is always 128, which is fine for most. `dsp run growl --frames 32` plays it that way.
- `reset` lets the next note play on the same copy, so that fast notes never wait for a new one. Put back everything that `process` changes: `dsp build` checks it.

A block from someone else is one `.wasm` file: put it in `./blocks`. It cannot reach files or the network.

## Live, in a browser

`dsp web public/audio horn reverb` writes those blocks and `dsp-blocks.js`; its first lines show how to use it. The settings you found with `dsp run` sound the same there, and `node(synth.starts.lead)` is a sound to start from. Another output goes where you want with `node.connect(to, block.output("envelope"))`. What goes in with `--samples` also works there, next to its sounds: `loadBlock(context, "sampler.wasm", { samples: "piano.json" })`.

For keys and hits that must answer at once, `new AudioContext({ latencyHint: 0, renderSizeHint: 32 })` where the browser has it. `dsp info` shows which blocks can make 32 samples at a time. The others come later there, by what is in `block.latency`.
