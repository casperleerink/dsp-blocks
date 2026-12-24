use block::*;

block! {
    Drum,
    about: "Drums from a hand drum to a wall of war drums, and struck metal. Each note is a hit, no two alike. freq is the size: 35 a deep drop, 70 a big skin, 105 a mid one.",
    inputs: 0,
    voices: 16,
    params: {
        players: 12.0 in 1.0..=16.0, count, "How many hit together, spread over the stereo";
        loose: 0.015 in 0.0..=0.2, s, "From the first player to the last";
        ring: 1.5 in 0.03..=12.0, s, "How long it rings. Short is a slap, and never sounds big";
        bend: 0.9 in 0.0..=4.0, ratio, "How far a hard hit starts sharp and falls: the punch";
        air: 0.5 in 0.0..=1.0, ratio, "The rush of air a big skin throws";
        stick: 0.5 in 0.0..=1.0, ratio, "The knock of the stick";
        metal: 0.0 in 0.0..=1.0, ratio, "From a skin to a plate: gongs, anvils, hulls. Give it a long ring and little bend";
    }
}

/// The modes of a round skin against its lowest, with air below it.
const SKIN: [f32; 9] = [1.0, 1.51, 1.99, 2.24, 2.61, 2.92, 3.17, 3.61, 4.15];
const PLATE: usize = 34;
const PLAYERS: usize = 16;
/// Hits that ring at once. One more takes the place of the oldest.
const HITS: usize = 12;
/// Under this nothing can be heard.
const QUIET: f32 = 4e-4;

struct Drum {
    rate: f32,
    struck: u32,
    players: [Player; PLAYERS],
    /// The modes of the plate, against its lowest.
    plate: [f32; PLATE],
    held: [bool; 16],
    hits: Vec<Hit>,
}

/// Everyone has a drum and a hand of their own, and keeps them.
struct Player {
    size: f32,
    late: f32,
}

/// One player's part in one hit.
struct Hit {
    /// Samples until it sounds, then since.
    wait: usize,
    age: usize,
    force: f32,
    noise: Noise,
    gains: [f32; 2],
    bend: f32,
    modes: Vec<Mode>,
    air: [Filter; 2],
    air_tuning: Tuning,
    air_level: f32,
    air_fall: f32,
    stick: Filter,
    stick_tuning: Tuning,
    stick_level: f32,
}

struct Mode {
    step: f32,
    phase: f32,
    level: f32,
    /// What is left of it after one block.
    fall: f32,
    /// How far a plate has woken it, and how much of the rest wakes in a block.
    awake: f32,
    wakes: f32,
}

/// `sin(2π phase)`, without a branch so a whole block of it goes at once.
fn sine(phase: f32) -> f32 {
    let phase = phase + 0.25;
    let at = 0.25 - (phase - phase.floor() - 0.5).abs();
    let x = std::f32::consts::TAU * at;
    let square = x * x;
    x * (1.0
        - square
            * (1.0 / 6.0 - square * (1.0 / 120.0 - square * (1.0 / 5040.0 - square / 362_880.0))))
}

impl Drum {
    fn new(rate: f32) -> Self {
        let mut noise = Noise::new(17);
        Self {
            rate,
            players: std::array::from_fn(|_| Player {
                size: 1.0 + 0.05 * noise.next(),
                late: 0.5 + 0.5 * noise.next(),
            }),
            plate: std::array::from_fn(|n| {
                let n = n as f32;
                (1.0 + 0.42 * n + 0.012 * n * n) * (1.0 + 0.16 * noise.next())
            }),
            struck: 0,
            held: [false; 16],
            hits: Vec::with_capacity(HITS * PLAYERS),
        }
    }

    fn strike(&mut self, offset: usize, freq: f32, velocity: f32, params: &Params) {
        let players = (params.players[offset].round() as usize).clamp(1, PLAYERS);
        while self.hits.len() + players > HITS * PLAYERS {
            self.hits.remove(0);
        }
        let metal = params.metal[offset];
        let ring = params.ring[offset];
        let block = FRAMES as f32 / self.rate;
        for (index, player) in self.players.iter().take(players).enumerate() {
            // A chance of its own, so moving one hit changes no other.
            self.struck += 1;
            let mut noise = Noise::new(self.struck + 100);
            let force = (velocity * (1.0 + 0.1 * noise.next())).clamp(0.0, 1.1);
            // Mostly the habit of the player, and a little chance.
            let late = params.loose[offset] * (0.7 * player.late + 0.15 * (1.0 + noise.next()));
            let place = 0.8 * ((2 * index + 1) as f32 / players as f32 - 1.0);
            let level = 0.4 * force.powf(1.2) / (players as f32).sqrt();
            let mut modes = Vec::with_capacity(2 * PLATE);
            for number in 0..PLATE {
                let n = number as f32;
                // A hard hit wakes the high modes.
                let skin =
                    if number < SKIN.len() { (-n * (0.8 - 0.42 * force)).exp() } else { 0.0 };
                let plate = 0.35 * (-n * (0.16 - 0.09 * force)).exp();
                let ratio = match SKIN.get(number) {
                    Some(skin) => mix(*skin, self.plate[number], metal),
                    None => self.plate[number],
                };
                let falls = ring * 0.45 / (1.0 + mix(0.4, 0.07, metal) * n);
                // Two heads, or two sides of a plate, never quite agree, so every mode beats.
                for side in [-1.0, 1.0] {
                    let hz = freq
                        * player.size
                        * ratio
                        * (1.0 + side * (0.004 + 0.004 * noise.next().abs()));
                    let phase = if number == 0 { 0.0 } else { 0.5 + 0.5 * noise.next() };
                    let level = 0.5 * mix(skin, plate, metal);
                    if hz < 0.45 * self.rate && level > QUIET {
                        let wakes = 1.0 - (-block / (metal * (0.004 + 0.004 * n)).max(1e-6)).exp();
                        modes.push(Mode {
                            step: hz / self.rate,
                            phase,
                            level,
                            fall: (-block / falls).exp(),
                            awake: if wakes > 0.999 { 1.0 } else { 0.0 },
                            wakes,
                        });
                    }
                }
            }
            let air_hz = freq * mix(4.0, 33.0, metal);
            let air_seconds = mix((11.0 / freq).min(0.3), 0.9, metal);
            self.hits.push(Hit {
                wait: offset + (late * self.rate) as usize,
                age: 0,
                force,
                noise,
                gains: [(1.0 - place).sqrt() * level, (1.0 + place).sqrt() * level],
                bend: params.bend[offset],
                modes,
                air: [Filter::default(); 2],
                air_tuning: Tuning::new(air_hz.min(9000.0), 0.0, self.rate),
                air_level: 14.0 * params.air[offset].max(1e-3) * force * (1.0 - 0.5 * metal),
                air_fall: (-1.0 / (air_seconds * self.rate)).exp(),
                stick: Filter::default(),
                stick_tuning: Tuning::new(2300.0, 0.0, self.rate),
                stick_level: 14.0 * params.stick[offset] * force * force,
            });
        }
    }

    fn process(&mut self, _: &[Stereo; INPUTS], output: &mut Stereo, params: &Params) {
        for i in 0..FRAMES {
            for (index, voice) in params.voices.iter().enumerate() {
                let held = voice.gate[i] > 0.5;
                if held && !std::mem::replace(&mut self.held[index], held) {
                    self.strike(i, voice.freq[i], voice.velocity[i], params);
                }
                self.held[index] = held;
            }
        }
        *output = [[0.0; FRAMES]; 2];
        for hit in &mut self.hits {
            hit.play(output, self.rate);
        }
        self.hits.retain(|hit| hit.age == 0 || !hit.modes.is_empty());
    }
}

/// Close to `tanh`, and without a branch.
fn bend_over(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

impl Hit {
    fn play(&mut self, output: &mut Stereo, rate: f32) {
        if self.wait >= FRAMES {
            self.wait -= FRAMES;
            return;
        }
        let first = std::mem::take(&mut self.wait);
        let count = FRAMES - first;
        let seconds = |i: usize| (self.age + i) as f32 / rate;

        // How far the lowest mode has turned, sharp at first and then falling to its pitch.
        let mut turned: Frames = std::array::from_fn(|i| (i + 1) as f32);
        if seconds(0) < 1.5 {
            let bend = self.bend * self.force;
            let mut now = 0.0;
            for (i, turned) in turned.iter_mut().enumerate() {
                let t = seconds(i);
                now += 1.0 + bend * ((-t / 0.03).exp() + 0.12 * (-t / 0.22).exp());
                *turned = now;
            }
        }
        let part = count as f32 / FRAMES as f32;
        let mut sound = [0.0; FRAMES];
        for mode in &mut self.modes {
            let from = mode.level * mode.awake;
            mode.level *= if first == 0 { mode.fall } else { mode.fall.powf(part) };
            mode.awake += (1.0 - mode.awake) * mode.wakes * part;
            let step = (mode.level * mode.awake - from) / count as f32;
            for i in 0..FRAMES {
                sound[i] += (from + step * i as f32) * sine(mode.phase + mode.step * turned[i]);
            }
            mode.phase = (mode.phase + mode.step * turned[count - 1]).fract();
        }
        self.modes.retain(|mode| mode.level > QUIET);
        if self.age == 0 || self.air_level > QUIET {
            for (i, x) in sound.iter_mut().enumerate().take(count) {
                let t = seconds(i);
                let white = self.noise.next();
                let low = self.air[0].next(white, &self.air_tuning).band;
                let air = self.air[1].next(low, &self.air_tuning).band;
                let stick = self.stick.next(white * (-t / 0.004).exp(), &self.stick_tuning).band;
                *x = *x * (1.0 - (-t / 0.0015).exp())
                    + air * self.air_level * (1.0 - (-t / 0.003).exp())
                    + stick * self.stick_level;
                self.air_level *= self.air_fall;
            }
        }
        // Hard hits are past what a skin does cleanly, so they are also heard on small speakers.
        let push = 1.8 * self.force;
        sound.iter_mut().for_each(|x| *x = bend_over(push * *x));
        for (side, gain) in output.iter_mut().zip(self.gains) {
            for (out, x) in side[first..].iter_mut().zip(&sound) {
                *out += x * gain;
            }
        }
        self.age += count;
    }
}
