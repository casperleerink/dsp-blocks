use block::*;

block! {
    Flute,
    about: "One flute player. Velocity is the breath, so loudness, brightness and pitch together: move it within a long note to shape it. Notes that touch or overlap are slurred, and a gap of 0.02 s or more tongues the next one. Quick tunes live from accents, so big steps in velocity, and from long notes that stop halfway.",
    inputs: 0,
    voices: 8,
    params: {
        size: 1.0 in 0.5..=4.0, ratio, "The pipe: 0.5 a piccolo, 1 a concert flute, 1.33 an alto, 2 a bass. Below its lowest note it only gets duller";
        breath: 1.0 in 0.0..=6.0, ratio, "How much air is heard: 1 a concert player, 4 a breathy one close by";
        vibrato: 1.0 in 0.0..=2.0, ratio, "0 for folk and early music, 1 a concert player. Quick notes get none";
        player: 1.0 in 1.0..=16.0, count, "Who plays: run each flute of a group as another player";
    }
}

/// How often what the player does is read. The sound itself moves every sample.
const STEP: usize = 32;
const VOICES: usize = 8;
const OVERTONES: usize = 12;
type Each = [f32; OVERTONES];

const LEVEL: f32 = 0.12;
/// Seconds in which a note that is let go starts to fall, and falls, and in which the tongue ends
/// what is left of it. These and the slurs follow a recorded player, measured note by note.
const LAG: f32 = 0.025;
const FADE: f32 = 0.022;
const CUT: f32 = 0.012;

struct Flute {
    rate: f32,
    player: f32,
    chance: Noise,
    /// Which note each voice holds, counted from the first, or 0.
    held: [u32; VOICES],
    count: u32,
    note: u32,
    voice: usize,
    /// How long the last note was held, and how long ago that ended.
    lasted: f32,
    rested: f32,
    lungs: Lungs,
    /// A slur is one tone over into the next.
    tones: [Tone; 4],
    tone: usize,
    air: [Filter; 3],
}

/// What the player's breath does, whatever the notes are.
struct Lungs {
    breath: [f32; 2],
    depth: f32,
    phase: f32,
    speed: Wander,
    sway: Wander,
    strength: [Wander; 2],
    pitch: [Wander; 2],
    /// No two overtones move together.
    each: [[Wander; 2]; OVERTONES],
    now: Blown,
}

#[derive(Clone, Copy)]
struct Blown {
    /// Without the vibrato.
    calm: f32,
    breath: f32,
    cents: f32,
    each: Each,
}

struct Tone {
    voice: usize,
    chance: Noise,
    /// Seconds since it began, since it was let go, and since the tongue came for the next note.
    age: f32,
    gone: Option<f32>,
    cut: Option<f32>,
    /// The seconds a slur takes, in and out. Without one it is the tongue that starts or stops it.
    slurs: [Option<f32>; 2],
    /// When each overtone starts, and how long it takes to be there.
    late: Each,
    time: Each,
    /// How long it was silent before: 0 for a quick note, 1 for a new phrase.
    fresh: f32,
    strong: f32,
    /// Cents above the note as it starts, and all along.
    slip: f32,
    off: f32,
    freq: f32,
    key: f32,
    phase: f32,
    pipe: Delay,
    deep: [f32; 2],
    now: Moment,
}

/// A tone at one moment.
#[derive(Clone, Copy, Default)]
struct Moment {
    /// Turns in a sample.
    turn: f32,
    levels: Each,
    air: f32,
    deep: f32,
    /// How much the tone chops the air.
    chop: f32,
}

/// A slow random walk that always comes back, about 1 wide.
struct Wander {
    keep: f32,
    a: f32,
    b: f32,
}

impl Wander {
    fn new(hz: f32, rate: f32, chance: &mut Noise) -> Self {
        let keep = (-std::f32::consts::TAU * hz * STEP as f32 / rate).exp();
        Self { keep, a: 1.7 * chance.next(), b: 1.2 * chance.next() }
    }

    fn next(&mut self, chance: &mut Noise) -> f32 {
        let keep = self.keep;
        self.a = keep * self.a + (1.0 - keep * keep).sqrt() * 1.73 * chance.next();
        self.b += (1.0 - keep) * (self.a - self.b);
        1.4 * self.b
    }
}

/// From 0 to 1, slow at both ends.
fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn key(freq: f32) -> f32 {
    69.0 + 12.0 * (freq / 440.0).log2()
}

/// The lowest notes speak late and are full of air.
fn low(key: f32) -> f32 {
    ((74.0 - key) / 15.0).clamp(0.0, 1.0)
}

/// How often the pipe is overblown: each register takes a smaller part of it.
fn part(key: f32) -> f32 {
    if key < 73.5 {
        1.0
    } else if key < 86.5 {
        2.0
    } else {
        3.0
    }
}

impl Flute {
    fn new(rate: f32) -> Self {
        Self::with(rate, 1.0)
    }

    fn with(rate: f32, player: f32) -> Self {
        let mut chance = Noise::new(player as u32 * 7919);
        Self {
            rate,
            player,
            held: [0; VOICES],
            count: 0,
            note: 0,
            voice: 0,
            lasted: 1.0,
            rested: 1.0,
            lungs: Lungs::new(rate, &mut chance),
            tones: std::array::from_fn(|i| Tone::new(rate, player as u32 * 4 + i as u32)),
            tone: 0,
            air: Default::default(),
            chance,
        }
    }

    fn process(&mut self, _: &[Stereo; INPUTS], output: &mut Stereo, params: &Params) {
        if params.player[0].round() != self.player {
            *self = Self::with(self.rate, params.player[0].round());
        }
        let seconds = STEP as f32 / self.rate;
        let highs = Tuning::new(1_000.0, 0.0, self.rate);
        let lows = Tuning::new(5_000.0, 0.0, self.rate);
        let top = Tuning::new(8_000.0, 0.0, self.rate);
        for start in (0..FRAMES).step_by(STEP) {
            let i = start + STEP - 1;
            self.listen(params, start, i);
            let silent = self.tones.iter().all(|tone| !tone.sounds());
            if silent {
                self.rested += seconds;
                for side in &mut *output {
                    side[start..=i].fill(0.0);
                }
                continue;
            }
            let voice = &params.voices[self.voice];
            // Quick notes leave no time for a vibrato, and a new phrase starts with it.
            let long = self.tones[self.tone].age.max(self.lasted);
            self.lungs.blow(voice.velocity[i], params.vibrato[i], long, seconds, &mut self.chance);
            let (mut sound, mut air) = ([0.0; STEP], [0.0; STEP]);
            for tone in self.tones.iter_mut().filter(|tone| tone.sounds()) {
                let freq = &params.voices[tone.voice].freq;
                let from = tone.now;
                tone.act(freq[i], params.size[i], params.breath[i], &self.lungs.now, self.rate);
                tone.sound(&from, &mut sound, &mut air, self.rate);
                tone.age += seconds;
                tone.gone = tone.gone.map(|gone| gone + seconds);
                tone.cut = tone.cut.map(|cut| cut + seconds);
            }
            if self.note == 0 {
                self.rested += seconds;
            }
            // Soft air is dull, and little of it is low.
            let bright = 0.17 + 0.28 * self.lungs.now.breath;
            for (n, (sound, air)) in sound.iter().zip(air).enumerate() {
                let dull = self.air[0].next(air, &highs).high;
                let dull = self.air[1].next(dull, &lows).low;
                let x = LEVEL * (sound + dull + bright * self.air[2].next(air, &top).high);
                output[0][start + n] = x;
                output[1][start + n] = x;
            }
        }
    }

    /// Finds the last note that is still held, and starts it or lets it go.
    fn listen(&mut self, params: &Params, start: usize, end: usize) {
        for (held, voice) in self.held.iter_mut().zip(&params.voices) {
            let gate = &voice.gate[start..=end];
            if gate[STEP - 1] < 0.5 {
                *held = 0;
            } else if *held == 0 || gate.iter().any(|gate| *gate < 0.5) {
                self.count += 1;
                *held = self.count;
            }
        }
        let voice = (0..VOICES).max_by_key(|voice| self.held[*voice]).unwrap_or(0);
        let note = self.held[voice];
        if note == self.note {
            return;
        }
        let last = &mut self.tones[self.tone];
        if self.note > 0 {
            self.lasted = last.age;
            self.rested = 0.0;
            last.gone = Some(0.0);
        }
        if note > 0 {
            let voiced = &params.voices[voice];
            let freq = voiced.freq[end] * params.size[end];
            let (from, to) = (last.key, key(freq));
            // The same note again needs the tongue.
            let slur = (self.rested < 0.005 && (to - from).abs() > 0.5).then(|| {
                let over = if part(from) == part(to) { 0.0 } else { 0.006 };
                0.009 + 0.0006 * (to - from).abs() + over + 0.005 * low(from.min(to))
            });
            (last.slurs[1], last.cut) = (slur, Some(0.0));
            if self.rested > 0.4 {
                self.lasted = 1.0;
            }
            if self.tones.iter().all(|tone| !tone.sounds()) {
                // The breath is still rising as a phrase starts.
                self.lungs.breath = [0.45 * voiced.velocity[end]; 2];
                self.lungs.depth = 1.0;
            }
            self.tone = (self.tone + 1) % self.tones.len();
            let fresh = ease((self.rested - 0.03) / 0.25);
            let velocity = voiced.velocity[end];
            self.tones[self.tone].begin(voice, to, slur, from > to, fresh, velocity);
        }
        (self.note, self.voice) = (note, if note > 0 { voice } else { self.voice });
    }
}

impl Lungs {
    fn new(rate: f32, chance: &mut Noise) -> Self {
        let mut wander = |hz| Wander::new(hz, rate, chance);
        Self {
            breath: [0.0; 2],
            depth: 1.0,
            phase: 0.0,
            speed: wander(0.5),
            sway: wander(1.5),
            strength: [wander(0.6), wander(9.0)],
            pitch: [wander(1.2), wander(14.0)],
            each: std::array::from_fn(|_| [wander(3.0), wander(18.0)]),
            now: Blown { calm: 0.0, breath: 0.0, cents: 0.0, each: [0.0; OVERTONES] },
        }
    }

    fn blow(&mut self, aim: f32, vibrato: f32, long: f32, seconds: f32, chance: &mut Noise) {
        let glides = 1.0 - (-seconds / 0.025).exp();
        self.breath[0] += glides * (aim - self.breath[0]);
        self.breath[1] += glides * (self.breath[0] - self.breath[1]);
        let calm = self.breath[1];
        let depth = 0.08 + 0.92 * ease((long - 0.12) / 0.4);
        self.depth += (1.0 - (-seconds / 0.2).exp()) * (depth - self.depth);
        self.phase += (4.7 + 1.3 * calm + 0.2 * self.speed.next(chance)) * seconds;
        self.phase -= self.phase.floor();
        let wave = vibrato * self.depth * sine(self.phase) * (1.0 + 0.18 * self.sway.next(chance));
        let strength = 0.05 * self.strength[0].next(chance) + 0.03 * self.strength[1].next(chance);
        let steady = calm * (1.0 + strength);
        let cents = 30.0 * (steady - 0.65)
            + 22.0 * (0.15 + 0.85 * calm) * wave
            + 1.6 * self.pitch[0].next(chance)
            + 1.2 * self.pitch[1].next(chance);
        let mut each = [0.0; OVERTONES];
        for (h, (each, [slow, fast])) in each.iter_mut().zip(&mut self.each).enumerate() {
            let much = [0.4, 1.2, 1.7, 2.2].get(h).unwrap_or(&2.6);
            *each = much * (slow.next(chance) + 0.6 * fast.next(chance));
        }
        let breath = (steady + 0.4 * calm * wave * (1.0 - 0.35 * calm)).clamp(0.0, 1.15);
        self.now = Blown { calm, breath, cents, each };
    }
}

impl Tone {
    fn new(rate: f32, seed: u32) -> Self {
        Self {
            voice: 0,
            chance: Noise::new(seed),
            age: 0.0,
            gone: Some(f32::MAX),
            cut: None,
            slurs: [None; 2],
            late: [0.0; OVERTONES],
            time: [0.0; OVERTONES],
            fresh: 1.0,
            strong: 0.0,
            slip: 0.0,
            off: 0.0,
            freq: 440.0,
            key: 69.0,
            phase: 0.0,
            pipe: Delay::new(0.1, rate),
            deep: [0.0; 2],
            now: Moment::default(),
        }
    }

    fn sounds(&self) -> bool {
        self.gone.is_none_or(|gone| gone < 0.7)
    }

    fn begin(
        &mut self,
        voice: usize,
        key: f32,
        slur: Option<f32>,
        down: bool,
        fresh: f32,
        strong: f32,
    ) {
        let low = low(key);
        let slow = 1.2 * (1.7 - strong) * (1.0 + low);
        for h in 0..OVERTONES {
            let (n, luck) = (h as f32, self.chance.next().abs());
            (self.late[h], self.time[h]) = match slur {
                Some(span) if h < 3 => (0.0, span),
                Some(span) => (0.1 * span, span * (1.0 + 0.3 * n) + 0.02 * low * luck),
                // Each overtone finds its feet at its own moment.
                None if h == 0 => (0.002 + 0.006 * luck + 0.012 * low, 0.01 * slow),
                None => {
                    let time = 0.012 + 0.03 * low * n.min(5.0) * self.chance.next().abs();
                    (0.002 + 0.006 * luck + 0.003 * low * n, time * slow)
                }
            };
        }
        self.voice = voice;
        (self.age, self.gone, self.cut, self.slurs) = (0.0, None, None, [slur, None]);
        (self.fresh, self.strong, self.key) = (fresh, strong, key);
        self.slip = match slur {
            Some(_) if down => 14.0,
            Some(_) => -14.0,
            None => -6.0 - 10.0 * low,
        };
        self.off = 2.5 * self.chance.next();
        self.phase = self.chance.next().abs();
        self.now = Moment::default();
    }

    /// How open an overtone is, from 0 to 1.
    fn open(&self, h: usize) -> f32 {
        let now = (self.age - self.late[h]).max(0.0);
        let starts = if self.slurs[0].is_some() {
            ease(now / self.time[h]) * (1.0 - 0.32 * (-now / 0.03).exp())
        } else {
            let opens = 1.0 - (-1.6 * now / self.time[h]).exp();
            opens * opens * (1.0 - 0.3 * (1.0 - self.fresh) * (-now / 0.035).exp())
        };
        let stops = match (self.gone, self.slurs[1]) {
            (None, _) => 1.0,
            (Some(gone), Some(span)) => 1.0 - ease(gone / span),
            (Some(gone), None) => {
                let slowly = gone * gone / (gone + LAG);
                let fades = (-slowly * (1.0 + 0.35 * h as f32) / FADE).exp();
                fades * self.cut.map_or(1.0, |cut| (-cut / CUT).exp())
            }
        };
        starts * stops
    }

    fn act(&mut self, freq: f32, size: f32, breath: f32, blown: &Blown, rate: f32) {
        if self.gone.is_none() {
            self.freq = freq;
            self.key = key(freq * size);
        }
        let slips = if self.slurs[0].is_some() { 0.012 } else { 0.06 };
        let falls = match (self.gone, self.slurs[1]) {
            (Some(gone), None) => 25.0 * (1.0 - (-gone / 0.08).exp()),
            _ => 0.0,
        };
        let cents = blown.cents + self.off + self.slip * (-self.age / slips).exp() - falls;
        let hz = self.freq * (cents / 1200.0).exp2();
        self.now.turn = hz / rate;
        // Under a whisper the tone gives way before the air does.
        let whisper = 30.0 * (1.0 - blown.calm / 0.15).max(0.0).powf(1.3);
        let place = (self.key - 59.0).clamp(0.0, 35.999);
        let (semitone, between) = (place as usize, place.fract());
        let (low, along) = if blown.breath < 0.55 {
            (0, (blown.breath - 0.15) / 0.4)
        } else {
            (1, (blown.breath - 0.55) / 0.45)
        };
        for h in 0..OVERTONES {
            let level = |force: usize| {
                let row = &OVERTONE_LEVELS[force][h];
                mix(row[semitone] as f32, row[semitone + 1] as f32, between)
            };
            let db = 11.0 + 1.25 * (mix(level(low), level(low + 1), along) - 91.0);
            let heard = ((0.45 * rate / hz - h as f32) / 2.0).clamp(0.0, 1.0);
            self.now.levels[h] = heard * self.open(h) * gain(db + blown.each[h] - whisper);
        }
        let burst = 0.1 + self.fresh * (1.25 + 1.7 * (1.0 - self.strong));
        let starts = match self.slurs[0] {
            Some(_) => ease(self.age / 0.012).sqrt(),
            None => ease(self.age / 0.004) * (1.0 + burst * (-self.age / 0.028).exp()),
        };
        let stops = match (self.gone, self.slurs[1]) {
            (None, _) => 1.0,
            (Some(gone), Some(_)) => (1.0 - ease(gone / 0.012)).sqrt(),
            (Some(gone), None) => (-gone / 0.05).exp(),
        };
        let db = 18.0 * blown.breath + 0.35 * (self.key.min(90.0) - 71.0) - 45.0;
        self.now.air = breath * starts * stops * gain(db);
        self.now.deep = self.now.air * if part(self.key) == 1.0 { 0.12 } else { 0.5 };
        self.now.chop = self.open(0);
    }

    fn sound(&mut self, from: &Moment, sound: &mut [f32; STEP], air: &mut [f32; STEP], rate: f32) {
        let to = self.now;
        // The air rings in the pipe, which is longer than the note once that is overblown.
        let rings = part(self.key) / to.turn;
        let hz = to.turn * rate;
        let deep = [0.3, 1.7].map(|times| glide_hz(times * hz, rate));
        for i in 0..STEP {
            let along = (i + 1) as f32 / STEP as f32;
            self.phase += to.turn;
            self.phase -= self.phase.floor();
            let mut tone = 0.0;
            for h in 0..OVERTONES {
                let n = h as f32;
                let level = mix(from.levels[h], to.levels[h], along);
                tone += level * sine((n + 1.0) * self.phase + 0.207 * n);
            }
            // The jet of air swings in and out of the pipe with the tone.
            let swing = 1.0 + 0.85 * sine(self.phase + 0.41) + 0.5 * sine(2.0 * self.phase + 0.57);
            let chops = mix(1.0, swing.max(0.0).sqrt(), mix(from.chop, to.chop, along));
            let noise = 1.73 * self.chance.next() * chops;
            let ring = noise
                + 0.4 * self.pipe.read(rings)
                + 0.2 * (self.pipe.read(rings - 1.0) + self.pipe.read(rings + 1.0));
            self.pipe.write(ring);
            self.deep[0] += deep[0] * (ring - self.deep[0]);
            self.deep[1] += deep[1] * (ring - self.deep[0] - self.deep[1]);
            sound[i] += tone + mix(from.deep, to.deep, along) * self.deep[1];
            air[i] += mix(from.air, to.air, along) * (0.5 * noise + 0.55 * ring);
        }
    }
}

/// How strong each overtone is, blown softly, freely and hard, for each semitone from B3 to B6:
/// `[` is the loudest, and a letter less is 1.25 dB. Measured from the flutes of the University of
/// Iowa, which anyone may use.
#[rustfmt::skip]
const OVERTONE_LEVELS: [[[u8; 37]; OVERTONES]; 3] = [
    [
        *b"CDDFFECDCCEFGHHLHIJIKMNMKHLOLLLMPMNGM",
        *b"04:9<<>>=>>;:97:78;>?A=<<@<;;;8694423",
        *b"87385879<778669;885496887988456337,,/",
        *b"+//1//244+1/-12*0&+&&%'**.++)+*%*.'%'",
        *b"./,4/0433-/-)*))#$##$$%$%)%((%*%((##%",
        *b"('-./.-+,#'###############$$$#$#$##%%",
        *b"---+)&##)#$$####################&'##&",
        *b"#'%()&#&######################$#####%",
        *b"'*%%&############################$#&(",
        *b"#$#$##############################$&'",
        *b"###################################$%",
        *b"#####################################",
    ],
    [
        *b"DDEGFGHHJILMNONMNQRRPORTRSTSSTUSPUSRS",
        *b"EDEGIIJJKHKIIKKLJJIJEICDGIHKFEADD@GC@",
        *b">BCA=@@EHGKKJIFDFHGFCA>@C?<<@BAA=?=<:",
        *b"@@A<@;<>A;ABAB=B?9=:=97:;=<;:7656696:",
        *b"55;:>><=>BABA=?=67877989772337977323/",
        *b"<?>AA??=@5;94570547655414534644/5/686",
        *b";;<9954:330014-32110.2,0/-/-//,1560//",
        *b"6:835/1.15366550.0//4,*0/,2+,,421/-,*",
        *b"1724252.0222.-2-,+--++,/,*-+22-..-(--",
        *b"+2-0-,*0.-,,.,())+-*/---,/2+-++.-.../",
        *b"-0,(-)+,+*.-.,-*('))')%,--.%)-*++++,,",
        *b"-**%)+.*-.,*++,&&&(&((*/-,,%)********",
    ],
    [
        *b"EEFGGHIIKJMNOPONORRSSRSTTUUTSXYW[VZX[",
        *b"FFFHKKLLLJMNLMNPLOJLMKLMJNJMHGKGFHLLJ",
        *b"CFEGFHJKLKLNMKKKHJIHIIFBDDD?BCCEADAFD",
        *b"CFFDEEEEC?CCCD?CA@?@?>9<=?>=<<=;98<:?",
        *b"<?@ECB??@DBCC?A@:9:=9;;:9874:9:<99<=;",
        *b"=@@CBA@>B??;:9887:98965356468695747;>",
        *b"==>;:;=<8768366443431452201.424::9769",
        *b":?;8988;76588762131160/21.3/358742346",
        *b"4<983940444634400///--11.+/,54/000011",
        *b"07142.,101200./+--/,0.//-1402/0//2234",
        *b".11)3*11/.//0..,+*+*)*).//0)+/-,-----",
        *b"/+,'..00.0--...),),*-*,1.-.)*+++++++,",
    ],
];
