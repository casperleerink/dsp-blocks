#!/bin/sh
# Sound effects for a game, each one command. Writes to examples/out.
set -e
cd "$(dirname "$0")"
mkdir -p out
dsp run synth sine=0.6 saw=0.4 freq=0:1800,0.12:300,0.3:90 cutoff=6000 attack=0.001 decay=0.25 sustain=0 --hold 0.3 -o out/laser.wav
dsp run synth saw=0 square=0.6 sine=0.4 freq=0:988,0.07:988,0.0701:1319 attack=0.001 decay=0.5 sustain=0 --hold 0.5 -o out/coin.wav
dsp run drum freq=32 sweep=3 sweep_time=0.4 decay=1.2 noise=0.9 noise_freq=0:2500,0.6:200 noise_decay=1.4 drive=0.9 -o out/blast.wav
dsp run reverb out/blast.wav decay=2.5 size=0.8 mix=0.25 -o out/explosion.wav
rm out/blast.wav
