#include "block.h"

enum { LEFT, RIGHT, GATE, FREQ, VELOCITY, ROWS };
static float rows[ROWS][FRAMES];
static float rate, phase, level;

const char *EXPORT(describe)(void) {
    return "about A plain tone with a soft start and end.\n"
           "inputs 0\n"
           "param gate 0 0 1 on 1 while the note is held\n"
           "param freq 440 20 20000 Hz Pitch\n"
           "param velocity 0.8 0 1 ratio How hard the note is played\n"
           "start far velocity=0.2 A sound to start from: settings, then what it is like\n";
}

float *EXPORT(prepare)(float new_rate) {
    rate = new_rate;
    phase = level = 0;
    return &rows[0][0];
}

// A sine of a phase from 0 to 1, close enough to sound pure.
static float sine(float x) {
    x = x * 2 - 1;
    float y = -4 * x * (1 - (x < 0 ? -x : x));
    return y * (0.775f + 0.225f * (y < 0 ? -y : y));
}

void EXPORT(process)(void) {
    for (int i = 0; i < FRAMES; i++) {
        level += (rows[GATE][i] * rows[VELOCITY][i] - level) * 0.001f;
        phase += rows[FREQ][i] / rate;
        phase -= (int)phase;
        rows[LEFT][i] = rows[RIGHT][i] = sine(phase) * level * 0.5f;
    }
}
