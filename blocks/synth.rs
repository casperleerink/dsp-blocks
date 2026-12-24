use std::f32::consts::TAU;

use block::*;

block! {
    Synth,
    about: "A synth to shape your own sounds with, from warm analog to glass, wood, bells and machines, played as a person would. Velocity is effort: louder, brighter and rougher together, so move it within a note.",
    inputs: 0,
    voices: 16,
    params: {
        shape: 2.0 in 0.0..=4.0, kind, "The wave: 0 sine, 1 triangle, 2 saw, 3 square, 4 a thin pulse, and all between";
        level: 1.0 in 0.0..=1.0, ratio, "How loud this wave is. With this, level2, sub and noise at 0 only the strike is left";
        shape2: 2.0 in 0.0..=4.0, kind, "The second wave, as shape";
        level2: 0.7 in 0.0..=1.0, ratio, "How loud the second wave is";
        tune2: 0.07 in -36.0..=48.0, semitones, "The second wave against the note: 0.07 beats slowly, 7 a fifth, 21.7 the clang of glass";
        fm: 0.0 in 0.0..=2.0, ratio, "The second wave shakes the first, best with shape 0: 0.1 glass, 0.3 metal, 1 a machine";
        sync: 1.0 in 1.0..=8.0, ratio, "The first wave starts over within each turn of the note, for a tearing edge. Best when it moves";
        fold: 0.0 in 0.0..=1.0, ratio, "Folds the peaks of the first wave back in: hollow, then buzzing";
        sub: 0.0 in 0.0..=1.0, ratio, "A sine an octave below";
        noise: 0.0 in 0.0..=1.0, ratio, "Air";
        unison: 1.0 in 1.0..=8.0, count, "How many of both waves";
        spread: 0.25 in 0.0..=1.0, ratio, "How far these are apart, in tune and from left to right";
        cutoff: 2000.0 in 20.0..=20000.0, Hz, "The analog filter of each note, as it is at middle C";
        resonance: 0.15 in 0.0..=1.0, ratio, "A peak at the cutoff. From 0.95 it sings by itself";
        kind: 0.0 in 0.0..=2.0, kind, "The filter keeps 0 the lows, 1 a band, 2 the highs";
        follow: 0.5 in 0.0..=1.0, ratio, "How far the cutoff goes along with the note";
        drive: 0.0 in 0.0..=36.0, dB, "Pushes the waves into the filter: 6 is warm, 20 tears";
        feedback: 0.0 in 0.0..=1.0, ratio, "What leaves the filter goes in again: 0.3 fatter, 0.6 it growls, 1 it fights back";
        env: 1.0 in -6.0..=8.0, octaves, "How much brighter a note begins: its cutoff, and with it fm and fold";
        env_attack: 0.0 in 0.0..=10.0, s, "Until it is brightest";
        env_decay: 0.6 in 0.01..=20.0, s, "From there until all of that is gone";
        attack: 0.01 in 0.0..=10.0, s, "Until it is loudest";
        decay: 1.0 in 0.01..=30.0, s, "From there down to sustain";
        sustain: 0.8 in 0.0..=1.0, ratio, "How loud it stays while held";
        release: 0.3 in 0.01..=30.0, s, "From the end of the note until silence";
        solo: 0.0 in 0.0..=1.0, on, "1: one note at a time, and notes that overlap slide into each other";
        glide: 0.06 in 0.0..=2.0, s, "How long such a slide takes";
        touch: 0.6 in 0.0..=1.0, ratio, "The hand of a player: how much velocity does, and how it leans into long notes";
        vibrato: 0.0 in 0.0..=200.0, cents, "How wide, through a whole phrase: 13 for a voice. Give single notes more or less";
        body: 0.0 in 0.0..=1.0, ratio, "How much goes through a body that rings, tuned to the note: its waves and air blow or rub it";
        strike: 0.0 in 0.0..=1.0, ratio, "Hits the body as the note begins. The cutoff is how hard the mallet is: 500 felt, 4000 metal";
        material: 1.0 in 0.0..=4.0, kind, "The body: 0 a tube, 1 a string, 2 a bar, 3 a bell, 4 a skin, and all between";
        body_tune: 0.0 in -36.0..=36.0, semitones, "The body against the note";
        ring: 2.0 in 0.02..=60.0, s, "How long the body rings at middle C. Higher notes ring shorter";
        damp: 0.3 in 0.0..=1.0, ratio, "How much sooner its highs die: 0.1 glass, 0.3 metal, 0.6 wood, 0.9 a hand on it";
        analog: 0.5 in 0.0..=1.0, ratio, "Old parts: every note a little off in its own way. 0 exact, 1 worn out";
    }
    starts: {
        lead: "shape2=3.4 level2=0.8 cutoff=1700 env=1.4 env_attack=0.05 attack=0.035 decay=0.5 solo=1 touch=1 vibrato=13", "Round and singing, for a slow melody. Overlap the notes of a phrase";
        bass: "shape=2.2 shape2=3 level2=0.8 cutoff=900 follow=0.3 resonance=0.3 feedback=0.35 drive=6 env=3 env_decay=0.45 attack=0.003 sustain=0.65 release=0.12 solo=1 touch=0.8", "Thick, with a bite at every start. Overlap some notes to slide";
        pad: "shape=2.4 level2=0.9 unison=5 spread=0.4 sub=0.15 noise=0.02 cutoff=1500 follow=0.35 env=0 attack=1.6 sustain=1 release=8 touch=0.8 analog=0.4", "Wide and dark. It opens as the velocity swells within each chord";
        glass: "shape=0 shape2=0 tune2=21.7 level2=0.06 fm=0.11 cutoff=9000 follow=0 resonance=0 env=2.6 env_decay=1.1 attack=0.001 decay=5 sustain=0 release=7 touch=0.8 analog=0.25", "Clear and struck. Soft notes are pure, hard ones clang";
        machine: "shape2=3.5 tune2=12.1 level2=0.6 unison=3 sub=0.3 sync=2.6 fold=0.1 cutoff=1300 follow=0 resonance=0.3 feedback=0.2 drive=3 env=0 attack=0.8 sustain=1 release=9 solo=1 touch=0.8", "Huge and low, at 30 to 60 Hz. Move sync, fold and cutoff over many seconds";
        pluck: "shape=3.35 tune2=12.05 level2=0.45 cutoff=1200 follow=0.6 resonance=0.25 env=2.6 env_decay=0.3 attack=0.001 decay=0.7 sustain=0 release=0.6 touch=1 body=0.45 strike=0.35 material=1.25 ring=1.6 damp=0.4", "Short and quick, for patterns. Move the cutoff over the pattern";
        wood: "level=0 level2=0 strike=1 body=1 material=2 cutoff=2600 ring=1.1 damp=0.4 touch=1 analog=0.3", "Struck bars. Most hits soft, a few hard";
        bells: "level=0 level2=0 strike=1 body=1 material=2.7 cutoff=2600 ring=5.6 damp=0.2 touch=1 analog=0.3", "Struck metal. For a deep one: low notes, material=3.3, ring=11, cutoff=900";
        pipe: "level2=0.3 noise=0.8 cutoff=3000 env_decay=0.12 attack=0.05 decay=0.5 sustain=0.9 solo=1 glide=0.09 touch=1 vibrato=14 body=0.8 material=0.12 ring=0.3 damp=0.18 analog=0.4", "Blown, with breath. Swell each note";
        bowl: "shape2=1 level2=0.5 noise=1 unison=2 spread=0.2 cutoff=4500 env=0 attack=1.2 sustain=1 release=4 body=0.9 material=2.4 ring=5.6 damp=0.12 analog=0.4", "Rubbed until it sings. Long chords, with the material moving slowly";
    }
}

/// How often the player and the envelopes are read. The sound glides in between.
const STEP: usize = 32;
/// The sound is made at a higher rate, so all that bends it stays free of grit.
const FAST: usize = STEP * Oversampled::TIMES;
type Quick = [f32; FAST];
/// Notes go through their filters four at a time, left and right.
const GROUP: usize = 4;
const GROUPS: usize = 4;
type Lanes = [f32; 2 * GROUP];
const COPIES: usize = 8;
const PARTIALS: usize = 48;
type Each = [f32; PARTIALS];

struct Synth {
    rate: f32,
    /// When each note of the host began, as a count, or 0 when it is not held.
    begun: [u32; GROUP * GROUPS],
    count: u32,
    groups: [Group; GROUPS],
    ends: [End; 2],
    analog: f32,
}

/// Four players and their filters.
struct Group {
    players: [Player; GROUP],
    ladders: Ladders<{ 2 * GROUP }>,
    /// What left the filters last, and the part of it that stands still.
    made: Lanes,
    rest: Lanes,
}

/// The one circuit all notes leave through, on one side.
#[derive(Default)]
struct End {
    down: Oversampled,
    top: f32,
    offset: f32,
}

struct Player {
    chance: Noise,
    parts: Parts,
    /// The note of the host it plays, and when that began.
    row: usize,
    note: u32,
    sounds: bool,
    /// Seconds in this note, and in this phrase.
    now: f32,
    phrase: f32,
    /// How far away the slide into this note started, in octaves.
    slid: f32,
    octave: f32,
    effort: f32,
    turned: f32,
    level: Envelope,
    bright: Envelope,
    phase: [[f32; COPIES]; 2],
    sub: f32,
    body: Body,
    last: Moment,
    next: Moment,
}

/// The parts of one voice: no two are quite the same, and heat moves them a little.
struct Parts {
    cents: [f32; 2],
    cutoff: f32,
    slow: f32,
    level: f32,
    shape: f32,
    peak: f32,
    env: f32,
    seat: f32,
    heat: [Wander; 4],
}

/// Wanders around 0, about 1 at its widest.
#[derive(Default)]
struct Wander {
    to: f32,
    half: f32,
    at: f32,
}

#[derive(Default)]
struct Envelope {
    level: f32,
    fell: bool,
}

/// What the player does at one moment.
struct Hand {
    effort: f32,
    /// In cents.
    vibrato: f32,
    /// How far it lets go between two notes of a slide.
    dip: f32,
}

/// Everything about the sound of a note at one moment.
#[derive(Clone, Copy, Default)]
struct Moment {
    /// Turns in a fast sample, of both waves.
    turn: [[f32; COPIES]; 2],
    gains: [[f32; COPIES]; 2],
    /// Turns of the sub in a fast sample.
    sub: f32,
    waves: [Wave; 2],
    /// How loud the first and the second wave, the sub and the air are.
    mix: [f32; 4],
    fm: f32,
    sync: f32,
    fold: f32,
    wide: f32,
    g: f32,
    resonance: f32,
    kinds: [f32; 3],
    push: f32,
    feedback: f32,
    out: [f32; 2],
    body: f32,
}

/// How much there is of each wave, and how wide the pulse.
#[derive(Clone, Copy, Default)]
struct Wave {
    sine: f32,
    triangle: f32,
    saw: f32,
    pulse: f32,
    width: f32,
}

/// Something that rings: every partial is a point that turns, and gets nearer to the middle.
/// The left and the right side are a little out of tune, so they beat as real bodies do.
struct Body {
    x: [Each; 2],
    y: [Each; 2],
    /// The cosine and the sine of how far each turns in a sample.
    turns: [[Each; 2]; 2],
    takes: Each,
    ratios: Each,
    material: f32,
    spot: f32,
    level: f32,
    was: [f32; 2],
    loud: f32,
    /// How far the mallet is through its strike, how fast it goes, and how hard on both sides.
    mallet: f32,
    speed: f32,
    hits: [f32; 2],
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let x = ((x - from) / (to - from)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// What is over 0. The `max` of `f32` is a call, which keeps the samples from going four at a time.
fn above(x: f32) -> f32 {
    if x > 0.0 { x } else { 0.0 }
}

fn below(x: f32, most: f32) -> f32 {
    if x < most { x } else { most }
}

/// How far through a step each of its samples is.
const ALONG: Quick = {
    let mut along = [0.0; FAST];
    let mut i = 0;
    while i < FAST {
        along[i] = (i + 1) as f32 / FAST as f32;
        i += 1;
    }
    along
};

impl Synth {
    fn new(rate: f32) -> Self {
        let groups = std::array::from_fn(|group| Group {
            players: std::array::from_fn(|index| Player::new(group * GROUP + index)),
            ladders: Ladders::default(),
            made: [0.0; 2 * GROUP],
            rest: [0.0; 2 * GROUP],
        });
        let begun = [0; GROUP * GROUPS];
        Self { rate, begun, count: 0, groups, ends: Default::default(), analog: 0.0 }
    }

    fn process(&mut self, _: &[Stereo; INPUTS], output: &mut Stereo, params: &Params) {
        for start in (0..FRAMES).step_by(STEP) {
            let end = start + STEP - 1;
            for (begun, voice) in self.begun.iter_mut().zip(&params.voices) {
                let gate = &voice.gate[start..=end];
                if gate[STEP - 1] < 0.5 {
                    *begun = 0;
                } else if *begun == 0 || gate.iter().any(|gate| *gate < 0.5) {
                    self.count += 1;
                    *begun = self.count;
                }
            }
            let solo = params.solo[end] > 0.5;
            // The last note that is still held.
            let last = (0..self.begun.len()).max_by_key(|row| self.begun[*row]).unwrap_or(0);
            let mut all = [[0.0; FAST]; 2];
            for (number, group) in self.groups.iter_mut().enumerate() {
                for (place, player) in group.players.iter_mut().enumerate() {
                    let index = number * GROUP + place;
                    let row = if solo { last } else { index };
                    let note = if solo && index > 0 { 0 } else { self.begun[row] };
                    let slept = !player.sounds;
                    player.play(note, row, params, end, self.rate);
                    if slept && player.sounds {
                        for lane in [2 * place, 2 * place + 1] {
                            group.ladders.clear(lane);
                            (group.made[lane], group.rest[lane]) = (0.0, 0.0);
                        }
                    }
                }
                if group.players.iter().any(|player| player.sounds) {
                    group.sound(&mut all);
                }
            }
            self.finish(&all, output, start, params.analog[end]);
        }
    }

    /// A chord pushes the last circuit harder than a note does, and it lets fewer highs through.
    fn finish(&mut self, all: &[Quick; 2], output: &mut Stereo, start: usize, analog: f32) {
        let top = glide_hz(4_700.0 / analog.max(0.1), self.rate);
        let slow = glide_hz(12.0, self.rate);
        for ((end, all), output) in self.ends.iter_mut().zip(all).zip(output) {
            let mut fast = all.iter().zip(&ALONG);
            for out in &mut output[start..start + STEP] {
                let x = end.down.next(0.0, |_| {
                    let Some((x, along)) = fast.next() else { return 0.0 };
                    let push = mix(self.analog, analog, *along).max(0.01);
                    let rest = bend(0.22 * push);
                    (bend(push * x + 0.22 * push) - rest) / (push * (1.0 - rest * rest))
                });
                end.offset += slow * (x - end.offset);
                end.top += top * (x - end.offset - end.top);
                *out = end.top;
            }
        }
        self.analog = analog;
    }
}

impl Group {
    fn sound(&mut self, all: &mut [Quick; 2]) {
        let mut waves = [[[0.0; FAST]; 2]; GROUP];
        for (player, waves) in self.players.iter_mut().zip(&mut waves) {
            if player.sounds {
                player.sound(waves);
            }
        }
        self.filter(&mut waves);
        for (player, waves) in self.players.iter_mut().zip(&mut waves) {
            let (from, to) = (player.last.body, player.next.body);
            if player.sounds && from + to > 0.0 {
                player.body.sound(waves, from, to);
            } else if player.body.loud > 0.0 {
                player.body = Body::default();
            }
            for (all, waves) in all.iter_mut().zip(waves) {
                for i in 0..FAST {
                    all[i] += waves[i];
                }
            }
        }
    }

    fn filter(&mut self, waves: &mut [[Quick; 2]; GROUP]) {
        let players = &self.players;
        // Where a value is, and how far it goes in a sample.
        let glides = |value: fn(&Moment, usize) -> f32| -> [Lanes; 2] {
            let from: Lanes = std::array::from_fn(|n| value(&players[n / 2].last, n % 2));
            let to: Lanes = std::array::from_fn(|n| value(&players[n / 2].next, n % 2));
            [from, std::array::from_fn(|n| (to[n] - from[n]) / FAST as f32)]
        };
        let mut values = [
            glides(|now, _| now.push),
            glides(|now, _| now.feedback),
            glides(|now, _| now.g),
            glides(|now, _| now.resonance),
            glides(|now, _| now.kinds[0]),
            glides(|now, _| now.kinds[1]),
            glides(|now, _| now.kinds[2]),
            glides(|now, side| now.out[side]),
        ];
        for i in 0..FAST {
            for [value, step] in &mut values {
                for n in 0..2 * GROUP {
                    value[n] += step[n];
                }
            }
            let [push, feedback, g, resonance, low, band, high, out] = values.map(|value| value[0]);
            let x: Lanes = std::array::from_fn(|n| {
                let around = feedback[n] * (self.made[n] - self.rest[n]);
                push[n] * waves[n / 2][n % 2][i] + around / (1.0 + around.abs())
            });
            let parts = self.ladders.next(x, g, resonance);
            for n in 0..2 * GROUP {
                let made =
                    low[n] * parts.low[n] + band[n] * parts.band[n] + high[n] * parts.high[n];
                self.made[n] = made;
                self.rest[n] += 0.0004 * (made - self.rest[n]);
                waves[n / 2][n % 2][i] = made * out[n];
            }
        }
    }
}

impl Player {
    fn new(index: usize) -> Self {
        let mut chance = Noise::new(index as u32 * 2711 + 17);
        for _ in 0..8 {
            chance.next();
        }
        // Some are always worse than the rest.
        let bad = if index % 7 == 5 { 1.8 } else { 1.0 };
        let mut off = |most: f32| bad * most * chance.next();
        Self {
            parts: Parts {
                cents: [off(9.0), off(9.0)],
                cutoff: off(0.32),
                slow: off(0.36),
                level: off(1.4),
                shape: off(0.12),
                peak: off(0.08),
                env: off(0.16),
                seat: 0.45 * ((index * 5 % 16) as f32 / 7.5 - 1.0),
                heat: Default::default(),
            },
            chance,
            row: index,
            note: 0,
            sounds: false,
            now: 0.0,
            phrase: 0.0,
            slid: 0.0,
            octave: 0.0,
            effort: 0.0,
            turned: 0.0,
            level: Envelope::default(),
            bright: Envelope::default(),
            phase: [[0.0; COPIES]; 2],
            sub: 0.0,
            body: Body::default(),
            last: Moment::default(),
            next: Moment::default(),
        }
    }

    /// Follows the note in `row` of the host, where 0 is none.
    fn play(&mut self, note: u32, row: usize, params: &Params, i: usize, rate: f32) {
        let held = note > 0;
        if !held && self.level.level < 1e-4 && self.body.loud < 3e-5 {
            (self.note, self.sounds) = (0, false);
            (self.last, self.next) = Default::default();
            return;
        }
        let gates = [self.row, row].map(|row| &params.voices[row].gate[i + 1 - STEP..=i]);
        let overlap = gates[0].iter().zip(gates[1]).any(|(a, b)| a.min(*b) > 0.5);
        // Or back to a note that was held all along.
        let slides =
            held && self.note > 0 && row != self.row && (overlap || note < self.note);
        let starts = held && !slides && note != self.note;
        self.note = note;
        if held {
            self.row = row;
        }
        let voice = &params.voices[self.row];
        let (octave, velocity) = (voice.freq[i].log2(), voice.velocity[i]);
        if starts {
            self.begin(params, i);
            self.effort = velocity;
        }
        if slides {
            (self.now, self.slid) = (0.0, self.octave - octave);
        }

        let seconds = STEP as f32 / rate;
        let heat = self.parts.heat.each_mut().map(|part| part.step(&mut self.chance, seconds));
        let hand = self.hand(params, i, octave, velocity, heat[3], seconds);

        let analog = params.analog[i];
        let touch = params.touch[i];
        let slow = (analog * self.parts.slow).exp();
        let sooner = mix(1.0, (1.7 - 1.1 * velocity).max(0.4), touch);
        let [attack, decay, release, env_attack, env_decay] =
            [&params.attack, &params.decay, &params.release, &params.env_attack, &params.env_decay]
                .map(|time| time[i] * slow);
        let times = [attack * sooner, decay, params.sustain[i], release];
        let level = self.level.step(held, times, seconds);
        let env = self.bright.step(true, [env_attack, env_decay, 0.0, env_decay], seconds);
        let bright = params.env[i] * (1.0 + analog * self.parts.env) * env
            + 2.6 * touch * (hand.effort - 0.6)
            - 0.35 * hand.dip
            + 0.0045 * hand.vibrato;

        let mut to = self.waves(params, i, &hand, bright, &heat, rate);
        let cutoff = (params.cutoff[i].log2()
            + params.follow[i] * (self.octave - 261.63_f32.log2())
            + bright
            + analog * (self.parts.cutoff + 0.2 * heat[2]))
            .exp2()
            .clamp(10.0, 24_000.0);
        let resonance = params.resonance[i] * (1.0 + analog * self.parts.peak);
        let tuning = Tuning::new(cutoff, resonance, rate * Oversampled::TIMES as f32);
        (to.g, to.resonance) = (tuning.g, tuning.resonance);
        to.kinds = [0.0, 1.0, 2.0].map(|kind| above(1.0 - (params.kind[i] - kind).abs()));
        to.feedback = 1.5 * params.feedback[i];
        let rough = params.drive[i] + 9.0 * touch * above(hand.effort - 0.24);
        to.push = gain(rough) * mix(0.06, 0.5, analog);

        let pan = if params.solo[i] > 0.5 { 0.0 } else { analog * self.parts.seat };
        let loud = mix(0.5 + 0.5 * velocity, 1.2 * hand.effort, touch)
            * gain(analog * self.parts.level - 2.0 * hand.dip + 0.03 * hand.vibrato);
        let sides = [-1.0, 1.0].map(|side: f32| loud * (1.0 + side * pan).sqrt());
        // What the filter takes off a sound it bends comes back here.
        let back = 0.22 * level * (1.0 + (to.push / 0.6).powi(2)).sqrt() / to.push;
        to.out = sides.map(|side| side * back);
        to.body = params.body[i];
        // It turns by itself, so how fast is only read now and then.
        if to.body > 0.0 && (starts || i + 1 == FRAMES) {
            let cents = 100.0 * params.body_tune[i] + analog * self.parts.cents[0] + hand.vibrato;
            self.body.tune((self.octave + cents / 1200.0).exp2(), to.mix[3], params, i, rate);
        }
        if to.body > 0.0 && starts {
            self.body.strike(sides.map(|side| 0.13 * params.strike[i] * side), cutoff, rate);
        }
        self.last = if self.sounds { self.next } else { Moment { out: [0.0; 2], ..to } };
        self.next = to;
        self.sounds = true;
    }

    fn begin(&mut self, params: &Params, i: usize) {
        if !self.sounds {
            self.body = Body::default();
            (self.level.level, self.bright.level, self.phrase) = (0.0, 0.0, 0.0);
        }
        if self.level.level < 1e-3 {
            // The waves of old parts never stop, so they are anywhere.
            let alone = params.unison[i] < 1.5;
            let far = if alone { 0.5 * params.analog[i] } else { 1.0 };
            self.sub = 0.0;
            for phase in self.phase.iter_mut().flatten() {
                *phase = (0.5 + 0.5 * self.chance.next()) * far;
            }
        }
        (self.now, self.slid) = (0.0, 0.0);
        (self.level.fell, self.bright.fell) = (false, false);
        // Nobody hits the same spot twice.
        self.body.spot = 0.19 + 0.09 * params.touch[i] * self.chance.next();
    }

    /// One effort moves loudness, brightness and roughness together.
    fn hand(
        &mut self,
        params: &Params,
        i: usize,
        octave: f32,
        velocity: f32,
        wobble: f32,
        seconds: f32,
    ) -> Hand {
        let (now, touch) = (self.now, params.touch[i]);
        // It leans into a note that turns out to be long, then lets go of it a little.
        let lean = if params.solo[i] > 0.5 {
            -0.12 * smooth(0.05, 0.3, now) + 0.26 * smooth(0.35, 1.2, now)
                - 0.18 * smooth(1.3, 2.8, now)
        } else {
            -0.14 + 0.2 * smooth(0.1, 1.5, now) - 0.14 * smooth(1.6, 3.2, now)
        };
        self.effort += (velocity * (1.0 + touch * lean) - self.effort) * (seconds / 0.035).min(1.0);

        // A wider slide takes longer, as a hand does, and eases off on the way.
        let wide = (12.0 * self.slid).abs().min(9.0);
        let slides = params.glide[i] * (0.7 + 0.11 * wide);
        self.octave = octave + self.slid * (1.0 - smooth(0.0, slides.max(1e-3), now));
        let slid = if self.slid == 0.0 { 0.0 } else { touch };
        let dip = slid * smooth(0.0, 0.02, now) * (1.0 - smooth(0.03, 0.12, now));
        if now > slides.max(0.12) {
            self.slid = 0.0;
        }

        // It belongs to the phrase: one that starts anew on each note sounds like a machine.
        let depth = (0.35 + 0.8 * self.effort) * smooth(0.1, 0.9, self.phrase);
        self.turned = (self.turned + (5.0 + 0.4 * depth + 0.4 * wobble) * seconds).fract();
        let vibrato = sine(self.turned) * depth * params.vibrato[i];
        self.now += seconds;
        self.phrase += seconds;
        Hand { effort: self.effort, vibrato, dip }
    }

    fn waves(
        &self,
        params: &Params,
        i: usize,
        hand: &Hand,
        bright: f32,
        heat: &[f32; 4],
        rate: f32,
    ) -> Moment {
        let analog = params.analog[i];
        let copies = params.unison[i].round();
        let spread = params.spread[i];
        let turns = |cents: f32| {
            let hz = (self.octave + (cents + hand.vibrato) / 1200.0).exp2();
            (hz / (rate * Oversampled::TIMES as f32)).min(0.24)
        };
        let own = [0, 1].map(|wave| analog * (self.parts.cents[wave] + 3.0 * heat[wave]));
        let mut to = Moment { sub: turns(own[0] - 1200.0), ..Moment::default() };
        for copy in 0..copies as usize {
            let place = if copies > 1.0 { 2.0 * copy as f32 / (copies - 1.0) - 1.0 } else { 0.0 };
            // Not evenly apart, or they beat together.
            let place = place * (0.75 + 0.25 * place.abs());
            for (wave, tune) in [0.0, params.tune2[i]].into_iter().enumerate() {
                to.turn[wave][copy] = turns(own[wave] + 100.0 * tune + 50.0 * spread * place);
            }
            // The outer ones to the sides in turn.
            let side = if copy % 2 == 0 { place.abs() } else { -place.abs() } * spread.sqrt();
            for (gains, sign) in to.gains.iter_mut().zip([-1.0, 1.0]) {
                gains[copy] = ((1.0 + sign * side) / copies).sqrt();
            }
        }
        to.waves = [params.shape[i], params.shape2[i]].map(|shape| {
            // No two pulses of old parts are as wide.
            Wave::new(shape + if shape > 2.0 { analog * self.parts.shape } else { 0.0 })
        });
        let parts = [params.level[i], params.level2[i], params.sub[i], params.noise[i]];
        let all = parts.iter().map(|part| part * part).sum::<f32>().sqrt().max(1e-3);
        to.mix = parts.map(|part| part / all);
        let more = (0.5 * bright).exp2();
        (to.fm, to.fold) = (params.fm[i] * more, params.fold[i] * more);
        to.sync = params.sync[i];
        to.wide = if copies > 1.0 { spread } else { 0.0 };
        to
    }

    /// The waves, before the filter.
    fn sound(&mut self, output: &mut [Quick; 2]) {
        let (from, to) = (&self.last, &self.next);
        for copy in 0..COPIES {
            if to.turn[0][copy] + from.turn[0][copy] == 0.0 {
                continue;
            }
            let mut turns = [[0.0; FAST]; 2];
            for (wave, turns) in turns.iter_mut().enumerate() {
                let (a, b) = (from.turn[wave][copy], to.turn[wave][copy]);
                // A copy that joins has nothing before it.
                let a = if a == 0.0 { b } else { a };
                let start = self.phase[wave][copy];
                for (turns, along) in turns.iter_mut().zip(&ALONG) {
                    *turns = start + along * FAST as f32 * (a + 0.5 * along * (b - a));
                }
                self.phase[wave][copy] = turns[FAST - 1].fract();
            }
            let [mut at, mut second] = turns;
            second.iter_mut().for_each(|t| *t -= t.floor());
            let over = [1.0 / to.turn[1][copy].max(1e-6); FAST];
            let second = from.waves[1].glide(&to.waves[1], &second, &over);
            let mut over = [1.0 / to.turn[0][copy].max(1e-6); FAST];
            if from.fm + to.fm > 0.0 {
                for i in 0..FAST {
                    at[i] += mix(from.fm, to.fm, ALONG[i]) * second[i];
                }
                for i in 1..FAST {
                    over[i] = 1.0 / below((at[i] - at[i - 1]).abs() + 1e-6, 0.45);
                }
                over[0] = over[1];
            }
            at.iter_mut().for_each(|t| *t -= t.floor());
            let mut jumps = [0.0; FAST];
            if from.sync + to.sync > 2.0 {
                // Starting over is a jump too.
                let end = to.sync - to.sync.floor();
                let begin = to.waves[0].plain(1e-4);
                let jump = 0.5 * (begin - to.waves[0].plain(end));
                // The jump the wave has by itself is already soft.
                let own = 0.5 * (begin - to.waves[0].plain(1.0 - 1e-4));
                // A whole number of turns ends where the wave jumps anyway.
                let (jump, own) = if end > 1e-3 { (jump, own) } else { (0.0, 0.0) };
                for i in 0..FAST {
                    let after = above(1.0 - at[i] * over[i]);
                    let before = above(1.0 - (1.0 - at[i]) * over[i]);
                    jumps[i] = jump * before * before - (jump - own) * after * after;
                    let sync = mix(from.sync, to.sync, ALONG[i]);
                    let inner = at[i] * sync;
                    at[i] = inner - inner.floor();
                    over[i] /= sync;
                }
            }
            let mut first = from.waves[0].glide(&to.waves[0], &at, &over);
            for i in 0..FAST {
                first[i] += jumps[i];
            }
            if from.fold + to.fold > 0.0 {
                for i in 0..FAST {
                    let fold = mix(from.fold, to.fold, ALONG[i]);
                    let x = first[i];
                    let folded = sine(x * (0.25 + 1.25 * fold) + 0.08 * fold);
                    first[i] = mix(x, folded, below(8.0 * fold, 1.0));
                }
            }
            for (side, output) in output.iter_mut().enumerate() {
                let (a, b) = (from.gains[side][copy], to.gains[side][copy]);
                for i in 0..FAST {
                    let along = ALONG[i];
                    output[i] += mix(a, b, along)
                        * (mix(from.mix[0], to.mix[0], along) * first[i]
                            + mix(from.mix[1], to.mix[1], along) * second[i]);
                }
            }
        }
        if from.mix[2] + to.mix[2] + from.mix[3] + to.mix[3] > 0.0 {
            for i in 0..FAST {
                self.sub += to.sub;
                self.sub -= self.sub.floor();
                let sub = sine(self.sub) * mix(from.mix[2], to.mix[2], ALONG[i]);
                let air = 1.6 * mix(from.mix[3], to.mix[3], ALONG[i]);
                let (a, b) = (self.chance.next(), self.chance.next());
                output[0][i] += sub + air * a;
                output[1][i] += sub + air * mix(a, b, to.wide);
            }
        }
    }
}

/// A falling saw. The jump is spread over the two samples around it.
fn saw(t: f32, over: f32) -> f32 {
    let after = above(1.0 - t * over);
    let before = above(1.0 - (1.0 - t) * over);
    1.0 - 2.0 * t - after * after + before * before
}

fn triangle(t: f32) -> f32 {
    let quarter = t + 0.75;
    4.0 * (quarter - quarter.floor() - 0.5).abs() - 1.0
}

impl Wave {
    fn new(shape: f32) -> Self {
        let near = |n: f32| (1.0 - (shape - n).abs()).max(0.0);
        let pulse = (shape - 2.0).clamp(0.0, 1.0);
        let thin = (shape - 3.0).clamp(0.0, 1.0);
        Self {
            sine: near(0.0),
            triangle: near(1.0) * 1.15,
            saw: if shape > 2.0 { 1.0 - 0.3 * pulse + 0.4 * thin } else { near(2.0) },
            pulse: pulse * (0.7 + 0.4 * thin),
            width: 0.5 * (0.12_f32).powf(thin),
        }
    }

    /// `at` is where in its turn it is, from 0 to 1, and `over` how many samples a turn takes.
    fn glide(&self, to: &Self, at: &Quick, over: &Quick) -> Quick {
        let mut out = [0.0; FAST];
        let mut add = |from: f32, to: f32, wave: &dyn Fn(&mut Quick)| {
            if from + to > 0.0 {
                let mut made = [0.0; FAST];
                wave(&mut made);
                for i in 0..FAST {
                    out[i] += mix(from, to, ALONG[i]) * made[i];
                }
            }
        };
        add(self.sine, to.sine, &|out| {
            for i in 0..FAST {
                out[i] = sine(at[i]);
            }
        });
        add(self.triangle, to.triangle, &|out| {
            for i in 0..FAST {
                out[i] = triangle(at[i]);
            }
        });
        add(self.saw, to.saw, &|out| {
            for i in 0..FAST {
                out[i] = saw(at[i], over[i]);
            }
        });
        add(self.pulse, to.pulse, &|out| {
            for i in 0..FAST {
                let later = at[i] + 1.0 - mix(self.width, to.width, ALONG[i]);
                out[i] = -saw(later - later.floor(), over[i]);
            }
        });
        out
    }

    /// One sample of it, without its jumps made soft.
    fn plain(&self, at: f32) -> f32 {
        let later = at + 1.0 - self.width;
        self.sine * sine(at) + self.triangle * triangle(at) + self.saw * (1.0 - 2.0 * at)
            - self.pulse * (1.0 - 2.0 * later.fract())
    }
}

impl Default for Body {
    fn default() -> Self {
        Self {
            x: [[0.0; PARTIALS]; 2],
            y: [[0.0; PARTIALS]; 2],
            turns: [[[0.0; PARTIALS]; 2]; 2],
            takes: [0.0; PARTIALS],
            ratios: [0.0; PARTIALS],
            material: -1.0,
            spot: 0.19,
            was: [0.0; 2],
            loud: 0.0,
            level: 1.0,
            mallet: 1.0,
            speed: 0.0,
            hits: [0.0; 2],
        }
    }
}

/// How far above the note partial `k` of a material is, counted from 0.
fn partial(material: usize, k: usize) -> f32 {
    const BELL: [f32; 12] = [0.5, 1.0, 1.19, 1.5, 2.0, 2.51, 2.66, 3.01, 4.17, 5.43, 6.8, 8.21];
    const SKIN: [f32; 16] = [
        1.0, 1.593, 2.136, 2.296, 2.653, 2.918, 3.156, 3.501, 3.6, 3.652, 4.06, 4.154, 4.23, 4.601,
        4.61, 4.832,
    ];
    let n = k as f32;
    match material {
        0 => 2.0 * n + 1.0,
        1 => (n + 1.0) * (1.0 + 0.00012 * n * n).sqrt(),
        2 => ((2.0 * n + 3.0) / 3.0112).powi(2),
        3 => BELL.get(k).copied().unwrap_or(8.21 + 1.23 * (n - 11.0) + 0.2 * (n * 2.4).sin()),
        _ => SKIN.get(k).copied().unwrap_or(4.832 * ((n + 2.0) / 17.0).sqrt()),
    }
}

impl Body {
    fn tune(&mut self, hz: f32, air: f32, params: &Params, i: usize, rate: f32) {
        let (material, damp) = (params.material[i], params.damp[i]);
        if self.material != material {
            self.material = material;
            let below = material.floor().min(3.0);
            for k in 0..PARTIALS {
                let near = [0, 1].map(|n| partial(below as usize + n, k).log2());
                self.ratios[k] = mix(near[0], near[1], material - below).exp2();
            }
        }
        let ring = params.ring[i] * (261.63 / hz).sqrt();
        // How long it is fed decides how loud it gets, so this keeps it as loud as the rest.
        // Waves add up in step, and air does not.
        let fed = params.attack[i] + 0.1 * params.decay[i] + params.sustain[i];
        let adds = 0.5 * rate / (1.0 / fed.max(0.004) + 6.9 / ring);
        let level = 1.6 / ((1.0 - air * air).max(0.0).sqrt() * adds + 1.5 * air * adds.sqrt());
        self.level = level;
        let split = 0.0004 + 0.0012 * params.analog[i];
        for k in 0..PARTIALS {
            let ratio = self.ratios[k];
            let turn = hz * ratio / rate;
            let high = hz * ratio / 9000.0;
            let sooner = 1.0 + 4.0 * damp * damp * above(ratio - 1.0) + high * high;
            let x = 6.9 * sooner / (ring * rate);
            let near = 1.0 / (1.0 + x + 0.5 * x * x);
            // Each partial is split by its own amount, or all of them would beat at once.
            let own = split * (0.6 + 0.4 * sine(0.37 * k as f32));
            for (side, turns) in self.turns.iter_mut().enumerate() {
                let turn = turn * if side == 0 { 1.0 - own } else { 1.0 + own };
                // Exact, as an error here is one more turn after turn: it would never die.
                let (sin, cos) = (TAU * turn).sin_cos();
                (turns[0][k], turns[1][k]) = (near * cos, near * sin);
            }
            let hearing = above(1.0 - above(turn - 0.3) * 8.0);
            self.takes[k] = level * hearing * sine(0.5 * self.spot * (k + 1) as f32);
        }
    }

    /// A mallet stays on it for a moment: the softer, the longer, and the fewer partials it wakes.
    fn strike(&mut self, sides: [f32; 2], hardness: f32, rate: f32) {
        let samples = (rate / hardness).max(2.0);
        let wakes = |k: usize| {
            let over = self.turns[0][1][k].abs().asin() * samples / TAU;
            self.takes[k] / self.level / (1.0 + over * over).powi(2)
        };
        // Equally loud, however many partials there are.
        let all = (0..PARTIALS).map(|k| wakes(k).powi(2)).sum::<f32>().sqrt().max(0.05);
        self.hits = sides.map(|side| 2.0 * side / (samples * self.level * all));
        (self.mallet, self.speed) = (0.0, 1.0 / samples);
    }

    fn sound(&mut self, waves: &mut [Quick; 2], from: f32, to: f32) {
        const TIMES: usize = Oversampled::TIMES;
        self.loud *= 0.9;
        let struck: [f32; STEP] = std::array::from_fn(|i| {
            let at = self.mallet + self.speed * (i as f32 + 0.5);
            if at < 1.0 { 0.5 - 0.5 * sine(at + 0.25) } else { 0.0 }
        });
        self.mallet = (self.mallet + self.speed * STEP as f32).min(1.0);
        for (side, waves) in waves.iter_mut().enumerate() {
            let (x, y, [cos, sin]) = (&mut self.x[side], &mut self.y[side], &self.turns[side]);
            for (i, fast) in waves.chunks_exact_mut(TIMES).enumerate() {
                let hit = fast.iter().sum::<f32>() / TIMES as f32 + struck[i] * self.hits[side];
                let mut out = [0.0; PARTIALS];
                // The last bit keeps numbers from getting so small that they are slow.
                for k in 0..PARTIALS {
                    let turned = x[k] * cos[k] - y[k] * sin[k] + hit * self.takes[k] + 1e-20;
                    y[k] = x[k] * sin[k] + y[k] * cos[k];
                    x[k] = turned;
                    out[k] = y[k];
                }
                let out = sum(&out);
                let body = mix(from, to, (i + 1) as f32 / STEP as f32);
                for (n, fast) in fast.iter_mut().enumerate() {
                    let ringing = mix(self.was[side], out, (n + 1) as f32 / TIMES as f32);
                    *fast = mix(*fast, ringing, body);
                }
                self.was[side] = out;
                self.loud = self.loud.max(out.abs());
            }
        }
    }
}

/// Four at a time, which the compiler may not do by itself as it rounds otherwise.
fn sum(all: &Each) -> f32 {
    let mut sums = [0.0; 4];
    for four in all.as_chunks::<4>().0 {
        for i in 0..4 {
            sums[i] += four[i];
        }
    }
    sums.iter().sum()
}

impl Wander {
    fn step(&mut self, chance: &mut Noise, seconds: f32) -> f32 {
        if chance.next().abs() < 0.8 * seconds {
            self.to = 1.4 * chance.next();
        }
        self.half += (self.to - self.half) * (seconds / 0.5);
        self.at += (self.half - self.at) * (seconds / 0.5);
        self.at
    }
}

impl Envelope {
    /// Bends like a capacitor that fills and empties.
    fn step(&mut self, held: bool, [attack, decay, rest, release]: [f32; 4], seconds: f32) -> f32 {
        // It falls 60 dB in the time that is set.
        let part = |time: f32| 1.0 - (-6.9 * seconds / time.max(1e-3)).exp();
        if !held {
            self.level -= self.level * part(release);
        } else if self.fell {
            self.level += (rest - self.level) * part(decay);
        } else {
            self.level += (1.25 - self.level) * (1.0 - (-1.6 * seconds / attack.max(1e-4)).exp());
            if self.level >= 1.0 {
                (self.level, self.fell) = (1.0, true);
            }
        }
        self.level
    }
}
