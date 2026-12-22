// What a block written in C includes. WebAssembly has no libm or malloc: bring your own.
#define FRAMES 128
#define EXPORT(name) __attribute__((export_name(#name))) name

// Text, one line each: `about`, `inputs`, and `param name default min max unit what it does`.
const char *EXPORT(describe)(void);
// Resets the block. Returns the rows of FRAMES floats the host fills and reads: left and right of
// each input, left and right of the output, then one row per param in the order of `describe`.
float *EXPORT(prepare)(float rate);
// Makes the next FRAMES samples.
void EXPORT(process)(void);
