// The contract of a block, and what one written in C includes. A block is one .wasm that imports
// nothing and exports its `memory` and these functions. WebAssembly has no libm or malloc: bring
// your own.
#define FRAMES 128
#define EXPORT(name) __attribute__((export_name(#name)))

// What it is, as text. Each line starts with one of these words, and a host skips any other:
//
//   about WHAT IT DOES
//   inputs COUNT
//       The stereo sounds that go in. Without this line none do.
//   output NAME WHAT IT IS
//       Another stereo sound that comes out, next to the one of every block: a drum apart from its
//       room, or only the echoes.
//   control NAME RATE MIN MAX UNIT WHAT IT IS
//       A value that comes out, such as an envelope or a meter, to move a setting of another block
//       with. RATE is that of a param. Its host keeps it from MIN to MAX.
//   param NAME RATE DEFAULT MIN MAX UNIT WHAT IT DOES
//       A setting. RATE is `a-rate` for a value per sample, or `k-rate` for one per call of
//       `process`. All before the last are one word.
//   hears NAME INPUT
//       After the line of a param of the whole block: unless it is at its default, it listens to this
//       input, where 1 is the first. So a host can say that a sound is missing.
//   samples WHAT THEY ARE
//       It plays recordings that its host gives it before it starts: see `samples`.
//   voices COUNT
//       How many notes it hears at once. The params after this line are of each voice. The host
//       plays two of them itself: `gate` is 1 while a note is held, and `onset` gets another number
//       at the first sample of each new note, also where it touches the last one. A note sets the
//       others, of which `freq` is its pitch. An instrument with one voice gets a copy per note,
//       new or after a `reset`.
//   step COUNT
//       It can also make fewer than FRAMES samples at a time, any multiple of this, by
//       `process_frames`. A power of 2, from 1 to 64. Without this line a host that wants fewer has to
//       wait for the rest, so the sound comes later.
//   start NAME SETTING=VALUE SETTING=VALUE: WHAT IT IS LIKE
//       Settings that make a sound to start from. A VALUE is a number, and the first colon with a
//       space after it ends them.
EXPORT(describe) const char *describe(void);

// A recording of one note. What a block makes of them is its own choice: those with another `freq` or
// `velocity` can be the zones and layers of an instrument, and those with the same of both are takes
// of one note, to play in turn. A wavetable is one whose waves are each `rate / freq` frames long.
struct sample {
    const float *sides[2]; // Left and right, of `frames` floats each. Of a mono one both are the same.
    int frames;
    float rate;            // Frames per second, which can differ from the rate of the block.
    float freq;            // Its pitch in Hz, or 440 if nobody said.
    float velocity;        // How hard it was played, from 0 to 1, or 0.8 if nobody said.
    float loops[2];        // The frames between which it can go round, also parts of one. Both 0: it cannot.
};

// Only with a `samples` line. Called once, before `prepare`. Gives a place for so many bytes, or 0 if
// there is none. Its host fills it before `prepare`, with `count` of `struct sample`, at least 1, and
// then all that their `sides` point to. Each copy of a block has its own, and they stay after a `reset`.
EXPORT(samples) void *samples(int count, int bytes);

// Memory for so many bytes, which are 0, for good. It is 0 if there is no more.
static inline void *room(int bytes) {
    int page = __builtin_wasm_memory_grow(0, (bytes + 65535u) / 65536);
    return page < 0 ? 0 : (void *)(page * 65536u);
}

// Resets it, for so many samples per second. Gives the floats it shares with its host, which stay in
// one place: left and right of the output, each other `output` and `control` in the order of their
// lines, left and right of each input, each param, and then the params of the first voice, of the
// second, and so on. All are rows of FRAMES floats, but at `k-rate` it is one float. The block writes
// only what comes out. The rest is its host's, which may write a value once and count on it to stay.
EXPORT(prepare) void *prepare(float rate);

// Leave this out if it is 0. After `prepare`: how many samples later a sound comes out than it went in,
// the same for all outputs.
EXPORT(latency) int latency(void);

// Leave this out if it cannot. Goes back to how `prepare` left it, without taking memory, so an
// instrument can play one note after another with no new copy of it. The rows stay as they are. Gives
// 1, or 0 if it cannot after all.
EXPORT(reset) int reset(void);

// Makes the next FRAMES samples, all finite numbers. Gives 0 once nothing can be heard after them
// unless a sound goes in or a note begins, so its host can stop. Else, or if it cannot know, 1.
EXPORT(process) int process(void);

// Only with a `step` line: the same for the next `frames` samples, at most FRAMES. They are the first of
// each row, which all stay where they are. The two can take turns.
EXPORT(process_frames) int process_frames(int frames);
