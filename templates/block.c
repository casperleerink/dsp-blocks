#include "block.h"

static struct {
    float output[2][FRAMES];
    float bright[FRAMES];
    float soften;
    // Of its one voice.
    float gate[FRAMES], freq[FRAMES], velocity[FRAMES];
} rows;
static float rate, phase, level;

const char *describe(void) {
    return "about A plain tone with a soft start and end.\n"
           "param bright a-rate 0.3 0 1 ratio How strong its overtone is\n"
           "param soften k-rate 0.02 0.001 2 s How long it takes to start and end\n"
           "voices 1\n"
           "param gate a-rate 0 0 1 on 1 while the note is held\n"
           "param freq a-rate 440 5 20000 Hz Pitch\n"
           "param velocity a-rate 0.8 0 1 ratio How hard it is played\n"
           "step 1\n"
           "start dark bright=0.1: A sound to start from: its settings, then what it is like\n";
}

int reset(void) {
    phase = level = 0;
    return 1;
}

void *prepare(float new_rate) {
    rate = new_rate;
    reset();
    return &rows;
}

// A sine of a phase in turns, close enough to sound pure.
static float sine(float x) {
    x = (x - (int)x) * 2 - 1;
    float y = -4 * x * (1 - (x < 0 ? -x : x));
    return y * (0.775f + 0.225f * (y < 0 ? -y : y));
}

int process_frames(int frames) {
    float soften = 1 / (1 + rows.soften * rate);
    for (int i = 0; i < frames; i++) {
        level += (rows.gate[i] * rows.velocity[i] - level) * soften;
        phase += rows.freq[i] / rate;
        phase -= (int)phase;
        float sound = sine(phase) + rows.bright[i] * sine(2 * phase);
        rows.output[0][i] = rows.output[1][i] = 0.4f * level * sound;
    }
    return level > 1e-6f;
}

int process(void) { return process_frames(FRAMES); }
