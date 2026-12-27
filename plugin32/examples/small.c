/* A VST2 plugin that makes everything half as loud, for the tests of rustcut. It knows nothing of ../../src/plugins/vst2_api.rs:
 * both are written down on their own from the numbers of github.com/RustAudio/vst-rs (MIT), so a mistake in one of them shows. */
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

struct plugin;
typedef intptr_t (*callback)(struct plugin *, int32_t, int32_t, intptr_t, void *, float);

struct plugin {
    int32_t magic;
    intptr_t (*dispatcher)(struct plugin *, int32_t, int32_t, intptr_t, void *, float);
    void (*process_old)(struct plugin *, float **, float **, int32_t);
    void (*set_parameter)(struct plugin *, int32_t, float);
    float (*get_parameter)(struct plugin *, int32_t);
    int32_t programs, parameters, inputs, outputs, flags;
    intptr_t reserved_1, reserved_2;
    int32_t initial_delay, real_qualities, off_qualities;
    float io_ratio;
    void *object, *user;
    int32_t unique_id, version;
    void (*process)(struct plugin *, float **, float **, int32_t);
    void (*process_double)(struct plugin *, double **, double **, int32_t);
    char future[56];
};

static float gain = 0.5f;

static void set(struct plugin *p, int32_t i, float v) { if (i == 0) gain = v; }
static float get(struct plugin *p, int32_t i) { return i == 0 ? gain : 0.0f; }

static intptr_t answer(struct plugin *p, int32_t what, int32_t i, intptr_t v, void *to, float o) {
    switch (what) {
    case 1: free(p); return 1;                   /* close */
    case 8: strcpy(to, "Gain"); return 1;        /* name of a value */
    case 26: return i == 0;                      /* can it be automated */
    case 35: return 1;                           /* an effect */
    case 45: strcpy(to, SMALL_NAME); return 1;   /* its name */
    case 47: strcpy(to, "rustcut"); return 1;    /* its maker */
    case 58: return 2400;                        /* version of the interface */
    }
    return 0;
}

static void process(struct plugin *p, float **in, float **out, int32_t n) {
    for (int c = 0; c < 2; c++)
        for (int32_t i = 0; i < n; i++) out[c][i] = in[c][i] * gain;
}

__declspec(dllexport) struct plugin *VSTPluginMain(callback host) {
    if (host(NULL, 1, 0, 0, NULL, 0.0f) < 2400) return NULL;
    struct plugin *p = calloc(1, sizeof *p);
    p->magic = 'V' << 24 | 's' << 16 | 't' << 8 | 'P';
    p->dispatcher = answer;
    p->set_parameter = set;
    p->get_parameter = get;
    p->programs = p->parameters = 1;
    p->inputs = p->outputs = 2;
    p->flags = 1 << 4; /* it has `process` */
    p->io_ratio = 1.0f;
    p->unique_id = 'S' << 24 | 'm' << 16 | 'a' << 8 | 'l';
    p->version = 1;
    p->process = process;
    return p;
}
