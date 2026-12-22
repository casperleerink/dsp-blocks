"""A short piece: a plain Python score played by dsp-blocks. Writes examples/out/song.wav."""

import json
import random
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

OUT = Path(__file__).parent / "out"
OUT.mkdir(exist_ok=True)
BPM, BARS = 88, 20
BEAT = 60 / BPM
random.seed(4)

# Dm9, Bbmaj7, Fmaj9, C6/9: root of the bass, then the notes above it.
CHORDS = [(38, [53, 57, 60, 64]), (34, [53, 57, 58, 62]), (41, [52, 57, 60, 67]), (36, [52, 55, 57, 62])]


def dsp(*arguments, notes=None):
    text = json.dumps(notes) if notes else None
    extra = ["--notes", "-", "--bpm", str(BPM)] if notes else []
    subprocess.run(["dsp", "run", *map(str, arguments), *extra], input=text, text=True, check=True)


def path(name):
    return str(OUT / f"{name}.wav")


def human(at, by=0.012):
    return max(0, at + random.gauss(0, by))


def score():
    parts = {name: [] for name in ["kick", "snare", "hat", "bass", "pad", "harp", "lead"]}
    for bar in range(BARS):
        start = bar * 4
        root, chord = CHORDS[bar % 4]
        last = bar == BARS - 1
        for i, pitch in enumerate(chord):
            parts["pad"].append({"at": start + i * 0.05, "length": 3.8, "note": pitch, "velocity": 0.5,
                                 "cutoff": 500 + 90 * min(bar, 12)})
        up = sorted(chord + [pitch + 12 for pitch in chord])
        for step in range(8 if not last else 1):
            if bar >= 2 or step % 2 == 0:
                pitch = up[[0, 2, 4, 6, 3, 5, 7, 4][step] if bar % 2 else [0, 3, 5, 2, 6, 4, 7, 5][step]]
                parts["harp"].append({"at": human(start + step / 2), "length": 1.2, "note": pitch,
                                      "velocity": random.uniform(0.35, 0.6) + (0.2 if step == 0 else 0)})
        if bar >= 4:
            hits = [(0, 1.4, root), (1.75, 0.4, root), (2.5, 1.2, root + (7 if bar % 2 else 12))]
            for at, length, pitch in hits if not last else [(0, 3.5, root)]:
                parts["bass"].append({"at": start + at, "length": length, "note": pitch,
                                      "velocity": random.uniform(0.75, 0.9)})
        if 4 <= bar and not last and bar != 11:
            for at in [0, 2.5] + ([3.75] if bar % 4 == 3 else []):
                parts["kick"].append({"at": start + at, "length": 0.1, "velocity": 0.9})
            for at, velocity in [(1, 0.8), (3, 0.85)] + ([(3.75, 0.3)] if bar % 2 else []):
                parts["snare"].append({"at": human(start + at, 0.006), "length": 0.1, "velocity": velocity})
            for step in range(8 if bar < 8 else 16):
                at = step / (2 if bar < 8 else 4)
                swing = 0.05 if step % 2 else 0
                loud = 0.6 if at % 1 == 0.5 else random.uniform(0.2, 0.4)
                parts["hat"].append({"at": human(start + at + swing, 0.005), "length": 0.1, "velocity": loud,
                                     "noise_decay": 0.25 if at == 3.5 else 0.05})
    tune = [(0, 1.5, 69), (1.5, 0.5, 72), (2, 2, 76), (4, 1, 74), (5, 1, 72), (6, 2, 69),
            (8, 1.5, 67), (9.5, 0.5, 69), (10, 2, 72), (12, 3, 67)]
    answer = tune[:7] + [(8, 1, 76), (9, 1, 77), (10, 2, 79), (12, 1.5, 76), (13.5, 2, 74)]
    for start, phrase in [(32, tune), (48, answer)]:
        for at, length, pitch in phrase:
            hz = 440 * 2 ** ((pitch - 69) / 12)
            parts["lead"].append({"at": human(start + at), "length": length * 0.92, "velocity": random.uniform(0.6, 0.75),
                                  "freq": [[0, hz * 0.97], [0.07, hz], [length * BEAT, hz * 1.003]]})
    return parts


SOUNDS = {
    "kick": ["drum", "freq=46", "sweep=2.6", "sweep_time=0.05", "decay=0.32", "drive=0.35"],
    "snare": ["drum", "freq=185", "tone=0.5", "sweep=0.8", "decay=0.12", "noise=0.8", "noise_freq=3200", "noise_decay=0.18"],
    "hat": ["drum", "tone=0", "noise=0.7", "noise_freq=9500", "drive=0"],
    "bass": ["synth", "saw=0.5", "detune=3", "sine=0.7", "cutoff=260", "sweep=2", "sweep_time=0.18", "sustain=0.6", "release=0.1"],
    "pad": ["synth", "saw=0.7", "detune=14", "square=0.25", "attack=0.9", "decay=1", "release=1.8", "resonance=0.2"],
    "harp": ["pluck", "bright=0.55", "decay=2.5", "release=0.9"],
    "lead": ["synth", "saw=0.6", "detune=5", "sine=0.7", "cutoff=3200", "attack=0.04", "release=0.35"],
}


def main():
    parts = score()
    with ThreadPoolExecutor(4) as pool:
        list(pool.map(lambda name: dsp(*SOUNDS[name], "-o", path(name), notes=parts[name]), parts))
    # A room for the parts that need one, and the pad ducks under the kick.
    dsp("filter", path("pad"), "cutoff=300", "low=0", "band=1", "high=1", "-o", path("pad-thin"))
    dsp("compressor", path("pad-thin"), path("kick"), "key=1", "threshold=-24", "ratio=3", "release=0.25", "-o", path("pad-ducked"))
    dsp("delay", path("harp"), f"time={BEAT * 0.75}", "bounce=1", "feedback=0.45", "damp=3500", "mix=0.35", "-o", path("harp-echo"))
    dsp("delay", path("lead"), f"time={BEAT}", "feedback=0.35", "damp=2500", "mix=0.25", "-o", path("lead-echo"))
    subprocess.run(["dsp", "mix", path("pad-ducked") + "@0:-9", path("harp-echo") + "@0:4", path("lead-echo") + "@0:0",
                    path("snare") + "@0:-8", "-o", path("send")], check=True)
    dsp("reverb", path("send"), "mix=1", "decay=3.2", "size=0.7", "damp=8000", "predelay=0.03", "-o", path("room"))
    subprocess.run(["dsp", "mix", path("kick") + "@0:-5", path("snare") + "@0:-7", path("hat") + "@0:-6",
                    path("bass") + "@0:3", path("pad-ducked") + "@0:-9", path("harp-echo") + "@0:6",
                    path("lead-echo") + "@0:1", path("room") + "@0:-8", "-o", path("mix")], check=True)
    dsp("limiter", path("mix"), "gain=2", "-o", path("song"))


main()
