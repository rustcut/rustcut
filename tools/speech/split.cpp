// Takes a song apart into voice, drums, bass and the rest: Stem Fission v1-Small by Meta (MIT, code and weights), with the audio
// encoder PupuM2D (MIT). Only its sums are here, written for ggml after the code of its authors. src/audio/split.rs is the other side.
//
//   rustcut-speech split ENCODER SEPARATOR THREADS LENGTH [no-gpu]  < sound > parts
//
// The sound is stereo, 44100 samples a second, 32 bit floating point, without a header. Out come as many frames of eight: voice,
// drums, bass and rest, left and right each. They come while it works. What it says about itself goes to the errors, a line each:
//
//   on NAME                   where it runs: a graphics card, or CPU
//   done SHARE                how far it is, 0 to 1. For that it has to know LENGTH, the frames that will come
//
// SPDX-License-Identifier: GPL-3.0-only
#include "ggml-alloc.h"
#include "ggml-backend.h"
#include "ggml.h"
#include <algorithm>
#include <cmath>
#include <complex>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <map>
#include <string>
#include <vector>

namespace {
typedef ggml_tensor * T;
typedef std::complex<float> C;
typedef std::vector<float> Floats;

const double PI = 3.14159265358979323846;
const int RATE = 44100, CHUNK = 8 * RATE, FFT = 2048, HOP = 441, BINS = FFT / 2 + 1, FRAMES = CHUNK / HOP + 1;
const int FADE = CHUNK / 10;
const int STEMS = 4, FINE_HEADS = 4, HEAD = 64;
const int STRIDES[8] = { 1, 2, 4, 8, 8, 4, 2, 1 };
// the encoder hears 24000 samples a second
const int E_LENGTH = CHUNK / 147 * 80, E_FFT = 1024, E_HOP = 240, MELS = 128, PATCHES = 8, STEPS = E_LENGTH / E_HOP / 4;
// of each patch it tells 128 numbers, and that for every layer
const int TOLD = 128, WIDTH = PATCHES * TOLD, KNOWN = CHUNK / HOP;
// How wide and deep the two are stands in their files: tools/split.py makes a small one to compare the sums
int DIM, HEADS, BANDS, FINE, E_DIM, E_DEPTH, E_HEADS, LAYERS;

[[noreturn]] void fail(const std::string & what) {
    fprintf(stderr, "%s\n", what.c_str());
    fflush(stderr);
    _Exit(1); // some drivers of graphics cards crash while they tidy up
}

struct Fourier {
    int n;
    std::vector<C> turn;
    std::vector<int> from;
    explicit Fourier(int n) : n(n), turn(n / 2), from(n) {
        for (int i = 0; i < n / 2; i++) turn[i] = C((float) cos(2 * PI * i / n), (float) -sin(2 * PI * i / n));
        for (int i = 1; i < n; i++) from[i] = from[i / 2] / 2 + (i & 1 ? n / 2 : 0);
    }
    void run(std::vector<C> & x) const {
        for (int i = 0; i < n; i++) if (i < from[i]) std::swap(x[i], x[from[i]]);
        for (int half = 1; half < n; half *= 2)
            for (int at = 0; at < n; at += 2 * half)
                for (int i = 0; i < half; i++) {
                    const C w = turn[(size_t) i * (n / 2 / half)], b = x[at + half + i];
                    // the product by hand: that of the library asks for infinities first
                    const C r(b.real() * w.real() - b.imag() * w.imag(), b.real() * w.imag() + b.imag() * w.real());
                    x[at + half + i] = x[at + i] - r;
                    x[at + i] += r;
                }
    }
};
Floats hann(int n) {
    Floats w(n);
    for (int i = 0; i < n; i++) w[i] = (float) (0.5 - 0.5 * cos(2 * PI * i / n));
    return w;
}
// a place beyond the ends, seen in mirrors that stand there
int64_t mirrored(int64_t i, int64_t n) {
    if (n < 2) return 0;
    const int64_t round = 2 * (n - 1);
    i = ((i % round) + round) % round;
    return i < n ? i : round - i;
}

// A file that PyTorch has written is a zip with a pickle, a list of steps for a machine. It is only read as far as names, places
// and sizes stand in it. rustcut has looked at its sum, so it is known to the byte.
struct File {
    struct Table {
        std::vector<int64_t> sides;
        int64_t at;
    };
    FILE * f;
    std::map<std::string, Table> tables;

    std::vector<uint8_t> bytes(int64_t at, size_t n) const {
        std::vector<uint8_t> out(n);
        if (fseek(f, (long) at, SEEK_SET) != 0 || fread(out.data(), 1, n, f) != n) fail("the model can not be read");
        return out;
    }
    static uint64_t number(const uint8_t * p, int n) {
        uint64_t v = 0;
        while (n-- > 0) v = v << 8 | p[n];
        return v;
    }
    explicit File(FILE * file) : f(file) {
        if (!f || fseek(f, 0, SEEK_END) != 0) fail("the model can not be read");
        const int64_t size = ftell(f);
        const int64_t tail = std::min<int64_t>(size, 1 << 16);
        const std::vector<uint8_t> end = bytes(size - tail, tail);
        int64_t e = tail - 22;
        while (e >= 0 && number(&end[e], 4) != 0x06054b50) e--;
        if (e < 0) fail("the model can not be read");
        const std::vector<uint8_t> list = bytes(number(&end[e + 16], 4), number(&end[e + 12], 4));
        std::map<std::string, int64_t> places;
        std::vector<uint8_t> steps;
        for (size_t at = 0; at + 46 <= list.size() && number(&list[at], 4) == 0x02014b50;) {
            const int name = number(&list[at + 28], 2), more = number(&list[at + 30], 2) + number(&list[at + 32], 2);
            const int64_t head = number(&list[at + 42], 4);
            const std::vector<uint8_t> h = bytes(head, 30);
            const int64_t data = head + 30 + number(&h[26], 2) + number(&h[28], 2);
            const std::string path(list.begin() + at + 46, list.begin() + at + 46 + name);
            const size_t cut = path.find('/');
            if (path.substr(cut + 1) == "data.pkl") steps = bytes(data, number(&list[at + 24], 4));
            if (path.compare(cut + 1, 5, "data/") == 0) places[path.substr(cut + 6)] = data;
            at += 46 + name + more;
        }
        read(steps, places);
    }
    void read(const std::vector<uint8_t> & s, const std::map<std::string, int64_t> & places) {
        std::string name, source;
        std::vector<int64_t> n;
        for (size_t at = 2; at < s.size();) {
            const uint8_t code = s[at++];
            const size_t left = s.size() - at;
            if (code == 'X' && left >= 4) {
                const size_t k = number(&s[at], 4);
                if (k > left - 4) break;
                const std::string word(s.begin() + at + 4, s.begin() + at + 4 + k);
                at += 4 + k;
                if (places.count(word)) source = word, n.clear();
                else if (word.find('.') != std::string::npos || word.find('_') != std::string::npos) name = word;
            } else if (code == 'K' || code == 'M' || code == 'J') {
                const int k = code == 'K' ? 1 : code == 'M' ? 2 : 4;
                if (left < (size_t) k) break;
                n.push_back(number(&s[at], k));
                at += k;
            } else if (code == 'R' && !source.empty() && n.size() >= 2) {
                // how many numbers, where it begins in them, its sides, its steps
                const size_t sides = (n.size() - 2) / 2;
                tables[name] = { std::vector<int64_t>(n.begin() + 2, n.begin() + 2 + sides), places.at(source) + 4 * n[1] };
                source.clear();
            } else if (code == 'q' || code == 'h') at += 1;
            else if (code == 'r' || code == 'j') at += 4;
            else if (code == 'c')
                for (int line = 0; line < 2; line++) while (at < s.size() && s[at++] != '\n') {}
        }
    }
    Floats floats(const Table & t) const {
        int64_t n = 1;
        for (int64_t s : t.sides) n *= s;
        const std::vector<uint8_t> b = bytes(t.at, n * 4);
        Floats out(n);
        memcpy(out.data(), b.data(), b.size());
        return out;
    }
};

struct Model {
    std::vector<ggml_backend_t> where; // the processor is the last
    ggml_backend_sched_t sched = nullptr;
    ggml_context * weights = nullptr, * c = nullptr;
    ggml_cgraph * graph = nullptr;
    std::map<std::string, T> w;
    struct Given {
        T t;
        const void * data;
    };
    std::vector<Given> given;
    std::vector<Floats> kept; // lists of numbers for the graph that is being built
    std::vector<std::vector<int32_t>> places;
    static const int NODES = 32768;
    // How far all of it is before and after this graph. A piece can take a minute, so it is told within one too
    double from = 0, to = 0;
    int seen = 0;

    void load(const File & encoder, const File & separator) {
        const auto side = [](const File & f, const char * name, int i) {
            const auto t = f.tables.find(name);
            if (t == f.tables.end() || (int) t->second.sides.size() <= i) fail("this is another model");
            return (int) t->second.sides[i];
        };
        E_DIM = side(encoder, "norm.weight", 0), E_HEADS = E_DIM / HEAD;
        LAYERS = side(separator, "adapters.0.layer_weight", 0), E_DEPTH = LAYERS - 1;
        DIM = side(separator, "encoder.norm_out.weight", 0), HEADS = DIM / HEAD;
        FINE = side(separator, "encoder.norm_in.weight", 0), BANDS = side(separator, "encoder.attention.queries", 1);
        ggml_init_params p = { 2048 * ggml_tensor_overhead(), nullptr, true };
        weights = ggml_init(p);
        struct One {
            T t;
            const File * f;
            const File::Table * table;
            bool turned;
        };
        std::vector<One> all;
        for (const File * f : { &encoder, &separator })
            for (const auto & [name, t] : f->tables) {
                const auto & s = t.sides;
                // folds that go along time keep their channels together: [channels, 1, kernel] is laid down as kernel x channels
                const bool along = s.size() == 3 && s[1] == 1 && name.find("conv.weight") != std::string::npos;
                const bool patches = name == "patch_embedding.weight";
                const bool sum = s.size() == 2 && !patches && name.find("weight") != std::string::npos && name.find("layer_weight") == std::string::npos && s[1] % 32 == 0;
                int64_t ne[4] = { 1, 1, 1, 1 };
                if (along) ne[0] = s[0], ne[1] = s[2];
                else if (patches) ne[0] = s[2] * s[3], ne[1] = s[0];
                else for (size_t i = 0; i < s.size(); i++) ne[i] = s[s.size() - 1 - i];
                const bool mask = s.size() == 3 && name.find("attention.bias") != std::string::npos;
                T x = ggml_new_tensor(weights, sum ? GGML_TYPE_Q8_0 : mask ? GGML_TYPE_F16 : GGML_TYPE_F32, 4, ne);
                w[(f == &encoder ? "e." : "s.") + name] = x;
                all.push_back({ x, f, &t, along });
            }
        if (!ggml_backend_alloc_ctx_tensors(weights, where[0])) fail("there is not enough memory for the model");
        for (const One & o : all) {
            Floats v = o.f->floats(*o.table);
            if (o.turned) {
                const int64_t ch = o.t->ne[0], k = o.t->ne[1];
                Floats u(v.size());
                for (int64_t i = 0; i < ch; i++) for (int64_t j = 0; j < k; j++) u[j * ch + i] = v[i * k + j];
                v.swap(u);
            }
            if (o.t->type == GGML_TYPE_F32) {
                ggml_backend_tensor_set(o.t, v.data(), 0, ggml_nbytes(o.t));
            } else {
                std::vector<uint8_t> small(ggml_nbytes(o.t));
                ggml_quantize_chunk(o.t->type, v.data(), small.data(), 0, ggml_nrows(o.t), o.t->ne[0], nullptr);
                ggml_backend_tensor_set(o.t, small.data(), 0, small.size());
            }
        }
    }

    void begin() {
        if (c) ggml_free(c);
        given.clear();
        kept.clear();
        places.clear();
        ggml_init_params p = { NODES * ggml_tensor_overhead() + ggml_graph_overhead_custom(NODES, false), nullptr, true };
        c = ggml_init(p);
        graph = ggml_new_graph_custom(c, NODES, false);
    }
    T give(ggml_type type, const void * data, int64_t a, int64_t b = 1, int64_t d = 1) {
        T t = ggml_new_tensor_3d(c, type, a, b, d);
        ggml_set_input(t);
        given.push_back({ t, data });
        return t;
    }
    T out(T t) {
        ggml_set_output(t);
        ggml_build_forward_expand(graph, t);
        return t;
    }
    void run() {
        ggml_backend_sched_reset(sched);
        if (!ggml_backend_sched_alloc_graph(sched, graph)) fail("there is not enough memory");
        seen = 0;
        ggml_backend_sched_set_eval_callback(sched, [](ggml_tensor *, bool ask, void * me) {
            Model & m = *(Model *) me;
            const int all = ggml_graph_n_nodes(m.graph), every = all / 16 + 1;
            if (ask) return ++m.seen % every == 0;
            fprintf(stderr, "done %.4f\n", m.from + (m.to - m.from) * m.seen / all);
            fflush(stderr);
            return true;
        }, this);
        for (const Given & g : given) if (g.t->buffer) ggml_backend_tensor_set(g.t, g.data, 0, ggml_nbytes(g.t));
        if (ggml_backend_sched_graph_compute(sched, graph) != GGML_STATUS_SUCCESS) fail("the model failed");
    }

    T at(const std::string & name) const {
        const auto i = w.find(name);
        if (i == w.end()) fail("the model has no " + name);
        return i->second;
    }
    T linear(T x, const std::string & n) {
        x = ggml_mul_mat(c, at(n + ".weight"), x);
        return w.count(n + ".bias") ? ggml_add(c, x, at(n + ".bias")) : x;
    }
    T norm(T x, const std::string & n) { return ggml_add(c, ggml_mul(c, ggml_norm(c, x, 1e-5f), at(n + ".weight")), at(n + ".bias")); }
    T rms(T x, const std::string & n, float eps = 1e-24f) { return ggml_mul(c, ggml_rms_norm(c, x, eps), at(n + ".weight")); }
    // one of several that lie behind each other in the first side, as [width, heads, ...]
    T part(T x, int64_t width, int64_t heads, int64_t i, int64_t of) {
        const size_t f = sizeof(float);
        const bool mixed = of < 0; // key and value of a head lie next to each other
        const size_t step = mixed ? -of * width * f : width * f;
        return ggml_view_4d(c, x, width, heads, x->ne[1], x->ne[2], step, x->nb[1], x->nb[2], (mixed ? i * width : i * width * heads) * f);
    }
    T attend(T q, T k, T v, T mask) {
        const auto turned = [&](T t) { return ggml_permute(c, t, 0, 2, 1, 3); };
        return ggml_flash_attn_ext(c, q, turned(k), turned(v), mask, 1.0f / sqrtf((float) k->ne[0]), 0, 0);
    }
    // in pieces along the third side, or the widest layers would take more than a small card has
    template <class F> T pieces(T x, int64_t most, F f) {
        const int64_t n = x->ne[2], half = (n + 1) / 2;
        if (n <= most) return f(x);
        const auto cut = [&](int64_t from, int64_t many) { return ggml_view_3d(c, x, x->ne[0], x->ne[1], many, x->nb[1], x->nb[2], from * x->nb[2]); };
        T a = pieces(cut(0, half), most, f), b = pieces(cut(half, n - half), most, f);
        return ggml_concat(c, a, b, 2);
    }
    T numbers(int n, int over = 1, int round = 1 << 30) { // 0, 1, 2 ... each `over` times, from the start again after `round`
        places.emplace_back(n);
        for (int i = 0; i < n; i++) places.back()[i] = i / over % round;
        return give(GGML_TYPE_I32, places.back().data(), n);
    }
};

// What the encoder makes of a piece, summed up for each of the nine places where the separator takes it.
struct Encoder {
    Model & m;
    Fourier fourier{ E_FFT };
    Floats window = hann(E_FFT), filters, patches, pooled;
    std::vector<Floats> by, add; // the weights of the layers, and what is added
    Floats kernel;
    static const int WIDE = 12, K = 2 * WIDE + 147;

    explicit Encoder(Model & m, const File & separator) : m(m), filters((E_FFT / 2 + 1) * MELS), patches(STEPS * PATCHES * 64), pooled((size_t) LAYERS * STEPS * WIDTH) {
        // the scale of Slaney: even up to 1000 Hz, then in equal ratios
        const auto mel = [](double f) { return f < 1000 ? f * 3 / 200 : 15 + log(f / 1000) * 27 / log(6.4); };
        const auto hz = [](double m) { return m < 15 ? m * 200 / 3 : 1000 * exp((m - 15) * log(6.4) / 27); };
        const auto edge = [&](int i) { return hz(mel(12000) * i / (MELS + 1)); };
        for (int i = 0; i < MELS; i++)
            for (int k = 0; k <= E_FFT / 2; k++) {
                const double f = 12000.0 * k / (E_FFT / 2), a = edge(i), b = edge(i + 1), d = edge(i + 2);
                filters[i * (E_FFT / 2 + 1) + k] = (float) (std::max(0.0, std::min((f - a) / (b - a), (d - f) / (d - b))) * 2 / (d - a));
            }
        for (int i = 0; i < 9; i++) {
            const std::string n = "adapters." + std::to_string(i);
            by.push_back(separator.floats(separator.tables.at(n + ".layer_weight")));
            add.push_back(separator.floats(separator.tables.at(n + ".layer_bias")));
        }
        // 44100 to 24000, with the filter the model has learned with (torchaudio)
        const double base = 80 * 0.99;
        kernel.resize(80 * K);
        for (int o = 0; o < 80; o++)
            for (int k = 0; k < K; k++) {
                const double t = std::clamp(((double) (k - WIDE) / 147 - o / 80.0) * base, -6.0, 6.0);
                const double w = cos(t * PI / 12), x = t * PI;
                kernel[o * K + k] = (float) ((x == 0 ? 1 : sin(x) / x) * w * w * base / 147);
            }
    }

    void look(const Floats & sound) { // stereo
        std::vector<float> mono(CHUNK + 2 * K, 0.0f), low(E_LENGTH);
        for (int i = 0; i < CHUNK; i++) mono[WIDE + i] = (sound[2 * i] + sound[2 * i + 1]) / 2;
        for (int i = 0; i < E_LENGTH; i++) {
            const float * k = &kernel[i % 80 * K], * x = &mono[i / 80 * 147];
            float s = 0;
            for (int j = 0; j < K; j++) s += k[j] * x[j];
            low[i] = s;
        }
        std::vector<C> x(E_FFT);
        Floats power(E_FFT / 2 + 1);
        for (int t = 0; t < STEPS * 4; t++) {
            for (int i = 0; i < E_FFT; i++) x[i] = low[mirrored((int64_t) t * E_HOP + i - (E_FFT - E_HOP) / 2, E_LENGTH)] * window[i];
            fourier.run(x);
            for (int k = 0; k <= E_FFT / 2; k++) power[k] = sqrtf(std::norm(x[k]) + 1e-9f);
            for (int i = 0; i < MELS; i++) {
                float s = 0;
                for (int k = 0; k <= E_FFT / 2; k++) s += power[k] * filters[i * (E_FFT / 2 + 1) + k];
                patches[((t / 4) * PATCHES + i / 16) * 64 + t % 4 * 16 + i % 16] = (logf(std::max(s, 1e-5f)) + 4.089994845986366f) / 2.0242277159094813f;
            }
        }
    }

    T block(T x, const std::string & n, T step, T patch, T step_by, T patch_by) {
        ggml_context * c = m.c;
        T h = m.linear(m.norm(x, n + "attention_norm"), n + "qkv");
        // half of each head knows when, the other how high
        const auto turned = [&](T t) {
            const auto half = [&](int i) { return ggml_view_3d(c, t, HEAD / 2, E_HEADS, t->ne[2], t->nb[1], t->nb[2], i * HEAD / 2 * sizeof(float)); };
            const auto rope = [&](T t, T at, T by) { return ggml_rope_ext(c, t, at, by, HEAD / 2, GGML_ROPE_TYPE_NORMAL, 0, 1.0f, 1.0f, 0, 1, 0, 0); };
            return ggml_concat(c, rope(half(0), step, step_by), rope(half(1), patch, patch_by), 0);
        };
        T q = turned(m.part(h, HEAD, E_HEADS, 0, 3)), k = turned(m.part(h, HEAD, E_HEADS, 1, 3));
        T a = m.attend(ggml_permute(c, q, 0, 2, 1, 3), k, m.part(h, HEAD, E_HEADS, 2, 3), nullptr);
        x = ggml_add(c, x, m.linear(ggml_reshape_2d(c, a, E_DIM, x->ne[1]), n + "attention_out"));
        h = m.linear(m.norm(x, n + "feed_forward_norm"), n + "feed_forward_in");
        return ggml_add(c, x, m.linear(ggml_swiglu(c, h), n + "feed_forward_out"));
    }

    std::vector<Floats> run(const Floats & sound) {
        look(sound);
        m.begin();
        ggml_context * c = m.c;
        const int tokens = STEPS * PATCHES;
        T x = m.give(GGML_TYPE_F32, patches.data(), 64, tokens);
        x = m.norm(ggml_add(c, ggml_mul_mat(c, m.at("e.patch_embedding.weight"), x), m.at("e.patch_embedding.bias")), "e.patch_norm");
        // Places go from -1 to 1, at 1 to 112 turns. Only how far two are apart counts, so they may begin at 0
        const auto by = [&](int n) {
            m.kept.emplace_back(16);
            for (int i = 0; i < 16; i++) m.kept.back()[i] = (float) ((n - 1) / (2 * PI * pow(112, i / 15.0)));
            return m.give(GGML_TYPE_F32, m.kept.back().data(), 16);
        };
        m.kept.reserve(2);
        T step = m.numbers(tokens, PATCHES), patch = m.numbers(tokens, 1, PATCHES), step_by = by(STEPS), patch_by = by(PATCHES);
        std::vector<T> all;
        const auto pool = [&](T x) { all.push_back(m.out(ggml_cont(c, ggml_mean(c, ggml_reshape_3d(c, x, E_DIM / TOLD, TOLD, tokens))))); };
        pool(x);
        for (int i = 0; i < E_DEPTH; i++) {
            x = block(x, "e.blocks." + std::to_string(i) + ".", step, patch, step_by, patch_by);
            if (i == E_DEPTH - 1) x = m.norm(x, "e.norm");
            pool(x);
        }
        m.run();
        for (int l = 0; l < LAYERS; l++) ggml_backend_tensor_get(all[l], &pooled[(size_t) l * STEPS * WIDTH], 0, STEPS * WIDTH * sizeof(float));
        return take();
    }

    std::vector<Floats> take() const {
        std::vector<Floats> out(9);
        for (int a = 0; a < 9; a++) out[a].assign((size_t) KNOWN * WIDTH, 0.0f);
        Floats v(WIDTH);
        for (int t = 0; t < KNOWN; t++) {
            const float at = std::clamp(((float) (t * 240.0 - 479.5) / 960), 0.0f, STEPS - 1.0f);
            const int left = (int) at, right = std::min(left + 1, STEPS - 1);
            for (int l = 0; l < LAYERS; l++) {
                const float * p = &pooled[((size_t) l * STEPS + left) * WIDTH], * q = &pooled[((size_t) l * STEPS + right) * WIDTH];
                float mean = 0, var = 0;
                for (int i = 0; i < WIDTH; i++) v[i] = p[i] + (q[i] - p[i]) * (at - left), mean += v[i];
                mean /= WIDTH;
                for (int i = 0; i < WIDTH; i++) v[i] -= mean, var += v[i] * v[i];
                const float k = 1 / sqrtf(var / WIDTH + 1e-5f);
                for (int a = 0; a < 9; a++) {
                    const int stride = a ? STRIDES[a - 1] : 1;
                    if (t % stride) continue;
                    float * o = &out[a][(size_t) t / stride * WIDTH];
                    const float * w = &by[a][(size_t) l * WIDTH];
                    for (int i = 0; i < WIDTH; i++) o[i] += v[i] * k * w[i];
                }
            }
            for (int a = 0; a < 9; a++) {
                const int stride = a ? STRIDES[a - 1] : 1;
                if (t % stride == 0) for (int i = 0; i < WIDTH; i++) out[a][(size_t) t / stride * WIDTH + i] += add[a][i];
            }
        }
        return out;
    }
};

struct Separator {
    Model & m;
    Fourier fourier{ FFT };
    Floats window = hann(FFT);

    // a fold along the second side, each channel for itself. x is [channels, length, more]
    T along(T x, const std::string & n, int stride) {
        ggml_context * c = m.c;
        T k = m.at(n + ".weight");
        const int size = (int) k->ne[1];
        k = ggml_permute(c, ggml_reshape_4d(c, k, x->ne[0], 1, size, 1), 3, 2, 0, 1);
        T h = ggml_permute(c, ggml_reshape_4d(c, x, x->ne[0], x->ne[1], 1, x->ne[2]), 2, 0, 1, 3);
        h = ggml_permute(c, ggml_conv_2d_dw_direct(c, k, h, stride, 1, size / 2, 0, 1, 1), 1, 2, 0, 3);
        return ggml_add(c, ggml_reshape_3d(c, h, h->ne[0], h->ne[1], h->ne[3]), m.at(n + ".bias"));
    }
    // a fold of 3 x 3 over [bands, frames, channels] that has one frame more at both ends
    T fold(T x, const std::string & n) {
        T b = m.at(n + ".bias");
        return ggml_add(m.c, ggml_conv_2d_direct(m.c, m.at(n + ".weight"), x, 1, 1, 1, 0, 1, 1), ggml_reshape_3d(m.c, b, 1, 1, b->ne[0]));
    }
    // between [channels, bands, frames] and [bands, frames, channels]
    T channels_last(T x) { return ggml_cont(m.c, ggml_permute(m.c, x, 2, 0, 1, 3)); }
    T channels_first(T x) { return ggml_cont(m.c, ggml_permute(m.c, x, 1, 2, 0, 3)); }

    // x is [DIM, length, batch]
    T block(T x, const std::string & n, T places, bool time) {
        ggml_context * c = m.c;
        const int64_t length = x->ne[1], batch = x->ne[2];
        T h = m.rms(x, n + "attention.norm");
        T qkv = m.linear(h, n + "attention.qkv");
        const auto rope = [&](T t) { return ggml_rope_ext(c, t, places, nullptr, HEAD, GGML_ROPE_TYPE_NORMAL, 0, 10000.0f, 1.0f, 0, 1, 0, 0); };
        T q = rope(m.part(qkv, HEAD, HEADS, 0, 3)), k = rope(m.part(qkv, HEAD, HEADS, 1, 3)), v = m.part(qkv, HEAD, HEADS, 2, 3);
        T a = m.attend(ggml_permute(c, q, 0, 2, 1, 3), k, v, nullptr);
        a = ggml_add(c, a, ggml_mul(c, v, ggml_reshape_4d(c, m.at(n + "attention.value_gain"), 1, HEADS, 1, 1)));
        a = ggml_mul(c, a, ggml_reshape_4d(c, ggml_sigmoid(c, m.linear(h, n + "attention.gate")), 1, HEADS, length, batch));
        x = ggml_add(c, x, m.linear(ggml_reshape_3d(c, a, DIM, length, batch), n + "attention.out"));
        if (time) {
            h = m.linear(m.rms(x, n + "conv.norm_in"), n + "conv.proj_in");
            const auto half = [&](int i) { return ggml_cont(c, ggml_view_3d(c, h, DIM, length, batch, h->nb[1], h->nb[2], i * DIM * sizeof(float))); };
            h = along(ggml_mul(c, half(0), ggml_sigmoid(c, half(1))), n + "conv.conv", 1);
            x = ggml_add(c, x, m.linear(ggml_silu(c, m.rms(h, n + "conv.norm_out")), n + "conv.proj_out"));
        }
        // the one without erf is a table on the processor, nobody can tell them apart
        h = ggml_gelu(c, m.linear(m.rms(x, n + "feed_forward.0"), n + "feed_forward.1"));
        return m.rms(ggml_add(c, x, m.linear(h, n + "feed_forward.3")), n + "norm");
    }
    // numbers that were learned ask along the frequencies. x is [FINE, keys, frames]
    T spectral(T x, const std::string & n) {
        ggml_context * c = m.c;
        const float eps = 1e-6f;
        const int width = FINE / FINE_HEADS;
        T q = m.at(n + "queries"), mask = m.at(n + "bias");
        const int64_t asks = q->ne[1], frames = x->ne[2];
        T kv = m.linear(m.rms(x, n + "norm", eps), n + "key_value");
        T many = ggml_repeat_4d(c, q, width, asks, FINE_HEADS, frames);
        T a = m.attend(many, m.part(kv, width, FINE_HEADS, 0, -2), m.part(kv, width, FINE_HEADS, 1, -2), mask);
        x = m.linear(ggml_reshape_3d(c, a, FINE, asks, frames), n + "out");
        T h = m.linear(m.rms(x, n + "feed_forward_norm", eps), n + "feed_forward_in");
        return ggml_add(c, x, m.linear(ggml_swiglu_swapped(c, h), n + "feed_forward_out"));
    }

    T adapter(const Floats & known, int i, int64_t frames) {
        ggml_context * c = m.c;
        const std::string n = "s.adapters." + std::to_string(i) + ".";
        T x = m.give(GGML_TYPE_F32, known.data(), WIDTH, i ? (KNOWN - 1) / STRIDES[i - 1] + 1 : KNOWN);
        x = along(m.linear(ggml_gelu_erf(c, m.linear(x, n + "proj_in")), n + "proj_out"), n + "conv", 1);
        return ggml_reshape_3d(c, ggml_pad(c, x, 0, (int) (frames - x->ne[1]), 0, 0), DIM, 1, frames);
    }

    // `spectrum` is [BINS, FRAMES, 4]: left and right, real and imaginary. The masks are [BINS, FRAMES, 16]
    void masks(const Floats & spectrum, const std::vector<Floats> & known, Floats & out) {
        m.begin();
        ggml_context * c = m.c;
        const auto frames = [&](T x, int64_t from, int64_t to, int side) {
            return ggml_view_3d(c, x, x->ne[0], side == 1 ? to - from : x->ne[1], side == 1 ? x->ne[2] : to - from, x->nb[1], x->nb[2], from * x->nb[side]);
        };
        const int64_t slice = 48;

        T in = ggml_pad_ext(c, m.give(GGML_TYPE_F32, spectrum.data(), BINS, FRAMES, 4), 0, 0, 1, 1, 0, 0, 0, 0);
        std::vector<T> parts;
        for (int64_t a = 0; a < FRAMES; a += slice) {
            const int64_t b = std::min<int64_t>(a + slice, FRAMES);
            T h = channels_first(fold(ggml_cont(c, frames(in, a, b + 2, 1)), "s.encoder.conv_in"));
            parts.push_back(spectral(m.rms(h, "s.encoder.norm_in", 1e-6f), "s.encoder.attention."));
        }
        while (parts.size() > 1) {
            std::vector<T> half;
            for (size_t i = 0; i < parts.size(); i += 2) half.push_back(i + 1 < parts.size() ? ggml_concat(c, parts[i], parts[i + 1], 2) : parts[i]);
            parts.swap(half);
        }
        T x = ggml_pad_ext(c, channels_last(parts[0]), 0, 0, 1, 1, 0, 0, 0, 0);
        x = m.rms(channels_first(fold(x, "s.encoder.conv_out")), "s.encoder.norm_out", 1e-6f); // [DIM, BANDS, frames]

        x = ggml_add(c, x, adapter(known[0], 0, FRAMES));
        T bands = m.numbers(BANDS);
        std::vector<T> skips;
        int stride = 1;
        const auto across = [&](T x) { return ggml_cont(c, ggml_permute(c, x, 0, 2, 1, 3)); };
        for (int i = 0; i < 8; i++) {
            T t = nullptr; // [DIM, frames, BANDS]
            if (STRIDES[i] > stride) {
                const std::string n = "s.downsample." + std::to_string(skips.size()) + ".";
                skips.push_back(x);
                t = ggml_silu(c, m.rms(m.linear(along(across(x), n + "conv", 2), n + "proj"), n + "norm"));
            } else if (STRIDES[i] < stride) {
                T skip = skips.back();
                skips.pop_back();
                T h = across(x);
                const int64_t n = h->ne[1];
                const auto cut = [&](int64_t from, int64_t many) { return ggml_cont(c, ggml_view_3d(c, h, DIM, many, BANDS, h->nb[1], h->nb[2], from * h->nb[1])); };
                T next = ggml_concat(c, cut(1, n - 1), cut(n - 1, 1), 1);
                const auto flat = [&](T x) { return ggml_reshape_4d(c, x, DIM, 1, n, BANDS); };
                T both = ggml_concat(c, flat(h), flat(ggml_scale(c, ggml_add(c, h, next), 0.5f)), 1);
                both = ggml_reshape_3d(c, both, DIM, 2 * n, BANDS);
                both = ggml_cont(c, ggml_view_3d(c, both, DIM, skip->ne[2], BANDS, both->nb[1], both->nb[2], 0));
                t = ggml_add(c, both, m.linear(across(skip), "s.upsample." + std::to_string(skips.size()) + ".proj"));
            } else {
                t = across(x);
            }
            stride = STRIDES[i];
            const std::string n = "s.layers." + std::to_string(i) + ".";
            const int64_t many = t->ne[1], most = 24000;
            T times = m.numbers((int) many);
            x = across(m.pieces(t, most / many, [&](T x) { return block(x, n + "time.", times, true); }));
            x = m.pieces(x, most / BANDS, [&](T x) { return block(x, n + "band.", bands, false); });
            x = ggml_add(c, x, adapter(known[i + 1], i + 1, many));
        }

        x = ggml_pad_ext(c, channels_last(x), 0, 0, 1, 1, 0, 0, 0, 0);
        x = channels_first(fold(x, "s.decoder.conv_in")); // [FINE, BANDS, frames]
        std::vector<std::pair<int64_t, T>> ready;
        for (int64_t a = 0; a < FRAMES; a += slice) {
            const int64_t b = std::min<int64_t>(a + slice, FRAMES), from = std::max<int64_t>(a - 1, 0), to = std::min<int64_t>(b + 1, FRAMES);
            T h = channels_last(spectral(ggml_cont(c, frames(x, from, to, 2)), "s.decoder.attention."));
            if (a == 0 || b == FRAMES) h = ggml_pad_ext(c, h, 0, 0, a == 0, b == FRAMES, 0, 0, 0, 0);
            ready.emplace_back(a, m.out(fold(h, "s.decoder.conv_out")));
        }
        m.run();
        Floats one;
        for (const auto & [a, t] : ready) {
            one.resize(ggml_nelements(t));
            ggml_backend_tensor_get(t, one.data(), 0, ggml_nbytes(t));
            const size_t n = BINS * t->ne[1];
            for (int i = 0; i < 4 * STEMS; i++) memcpy(&out[((size_t) i * FRAMES + a) * BINS], &one[i * n], n * sizeof(float));
        }
    }

    // stereo in, for each part stereo out
    void run(const Floats & sound, const std::vector<Floats> & known, std::vector<Floats> & out) {
        const size_t plane = (size_t) BINS * FRAMES;
        Floats spectrum(4 * plane), mask(4 * STEMS * plane);
        std::vector<C> x(FFT);
        for (int t = 0; t < FRAMES; t++) {
            for (int i = 0; i < FFT; i++) {
                const int64_t at = mirrored((int64_t) t * HOP + i - FFT / 2, CHUNK);
                x[i] = C(sound[2 * at], sound[2 * at + 1]) * window[i];
            }
            fourier.run(x);
            // both sides went through at once, as the two halves of a number
            for (int k = 0; k < BINS; k++) {
                const C a = x[k], b = std::conj(x[(FFT - k) % FFT]), l = (a + b) * 0.5f, r = C((a - b).imag(), -(a - b).real()) * 0.5f;
                const size_t at = (size_t) t * BINS + k;
                spectrum[at] = l.real(), spectrum[plane + at] = l.imag(), spectrum[2 * plane + at] = r.real(), spectrum[3 * plane + at] = r.imag();
            }
        }
        masks(spectrum, known, mask);
        Floats weight(CHUNK + FFT, 0.0f), all(2 * (CHUNK + FFT));
        for (int t = 0; t < FRAMES; t++) for (int i = 0; i < FFT; i++) weight[t * HOP + i] += window[i] * window[i];
        for (int s = 0; s < STEMS; s++) {
            std::fill(all.begin(), all.end(), 0.0f);
            for (int t = 0; t < FRAMES; t++) {
                for (int k = 0; k < BINS; k++) {
                    const size_t at = (size_t) t * BINS + k;
                    const auto side = [&](int ch) {
                        const C of(spectrum[2 * ch * plane + at], spectrum[(2 * ch + 1) * plane + at]);
                        C v = C(mask[(2 * s + ch) * plane + at], mask[(2 * (STEMS + s) + ch) * plane + at]) * of;
                        return k == 0 || k == BINS - 1 ? C(v.real(), 0) : v;
                    };
                    const C l = side(0), r = side(1);
                    // backwards is forwards with everything mirrored
                    x[k] = std::conj(l + C(0, 1) * r);
                    if (k > 0 && k < BINS - 1) x[FFT - k] = std::conj(std::conj(l) + C(0, 1) * std::conj(r));
                }
                fourier.run(x);
                for (int i = 0; i < FFT; i++) {
                    const float w = window[i] / FFT;
                    all[2 * (t * HOP + i)] += x[i].real() * w;
                    all[2 * (t * HOP + i) + 1] -= x[i].imag() * w;
                }
            }
            out[s].resize(2 * CHUNK);
            for (int i = 0; i < CHUNK; i++) for (int ch = 0; ch < 2; ch++) out[s][2 * i + ch] = all[2 * (i + FFT / 2) + ch] / weight[i + FFT / 2];
        }
    }
};

// The sound as it comes in, and what lies beyond its ends as in a mirror.
struct Input {
    std::deque<float> x;
    int64_t base = 0, n = 0; // frames
    bool over = false;
    void until(int64_t to) {
        float block[8192];
        while (!over && n < to) {
            size_t got = 0, one;
            while (got < 8192 && (one = fread(block + got, sizeof(float), 8192 - got, stdin)) > 0) got += one;
            over = got < 8192;
            x.insert(x.end(), block, block + got / 2 * 2);
            n += got / 2;
        }
    }
    Floats piece(int64_t from) {
        until(from + CHUNK);
        // the end is mirrored by less than a piece
        const int64_t keep = std::min(from, n) - 2 * CHUNK;
        if (keep > base) x.erase(x.begin(), x.begin() + 2 * (keep - base)), base = keep;
        Floats out(2 * CHUNK);
        for (int i = 0; i < CHUNK; i++) {
            const int64_t at = (over ? mirrored(from + i, n) : std::abs(from + i)) - base;
            for (int ch = 0; ch < 2; ch++) out[2 * i + ch] = x[2 * at + ch];
        }
        return out;
    }
};
} // namespace

int split(FILE * encoder, FILE * separator, int threads, int64_t length, bool gpu) {
    Model m;
    ggml_backend_load_all();
    const char * on = "CPU";
    for (size_t i = 0; gpu && i < ggml_backend_dev_count(); i++) {
        ggml_backend_dev_t d = ggml_backend_dev_get(i);
        const auto type = ggml_backend_dev_type(d);
        if (type != GGML_BACKEND_DEVICE_TYPE_GPU && type != GGML_BACKEND_DEVICE_TYPE_IGPU) continue;
        ggml_backend_t b = ggml_backend_dev_init(d, nullptr);
        if (!b) continue;
        on = ggml_backend_dev_description(d);
        m.where.push_back(b);
        break;
    }
    ggml_backend_t cpu = ggml_backend_init_by_type(GGML_BACKEND_DEVICE_TYPE_CPU, nullptr);
    if (!cpu) fail("the processor is not known");
    auto set = (ggml_backend_set_n_threads_t) ggml_backend_reg_get_proc_address(ggml_backend_dev_backend_reg(ggml_backend_get_device(cpu)), "ggml_backend_set_n_threads");
    if (set) set(cpu, threads);
    m.where.push_back(cpu);
    m.sched = ggml_backend_sched_new(m.where.data(), nullptr, (int) m.where.size(), Model::NODES, false, true);
    fprintf(stderr, "on %s\n", on);
    fflush(stderr);

    const File e(encoder), s(separator);
    m.load(e, s);
    Encoder hear(m, s);
    Separator part{ m };
    // the model knows them as drums, bass, rest, voice
    const int ORDER[STEMS] = { 3, 0, 1, 2 };
    // Its authors look at every moment in two pieces. On a processor most have to do with one: two thirds of the time, and about
    // 0.1 dB worse
    const int step = m.where.size() > 1 ? CHUNK / 2 : CHUNK * 3 / 4;
    const double pieces = std::max<double>(1, (double) ((length + CHUNK - 1) / step));
    int piece = 0;
    Input in;
    std::vector<Floats> made(STEMS);
    Floats sum((size_t) 8 * CHUNK, 0.0f), weight(CHUNK, 0.0f);
    // the first begins before the sound does
    for (int64_t from = step - CHUNK; in.until(from + CHUNK), from < in.n; from += step) {
        const Floats sound = in.piece(from);
        // the encoder is a fifth of it
        m.from = std::min(1.0, piece / pieces), m.to = std::min(1.0, (piece + 0.2) / pieces);
        const std::vector<Floats> known = hear.run(sound);
        m.from = m.to, m.to = std::min(1.0, ++piece / pieces);
        part.run(sound, known, made);
        for (int i = 0; i < CHUNK; i++) {
            const float w = std::min({ 1.0f, (float) i / (FADE - 1), (float) (CHUNK - 1 - i) / (FADE - 1) });
            weight[i] += w;
            for (int k = 0; k < STEMS; k++) for (int ch = 0; ch < 2; ch++) sum[8 * i + 2 * k + ch] += w * made[ORDER[k]][2 * i + ch];
        }
        const int a = (int) std::clamp<int64_t>(-from, 0, step), b = (int) std::clamp<int64_t>(in.n - from, a, step);
        for (int i = a; i < b; i++) for (int k = 0; k < 8; k++) sum[8 * i + k] /= weight[i];
        if (fwrite(&sum[8 * a], 8 * sizeof(float), b - a, stdout) != (size_t) (b - a)) fail("nobody listens any more");
        fflush(stdout);
        std::move(sum.begin() + 8 * step, sum.end(), sum.begin());
        std::fill(sum.end() - 8 * step, sum.end(), 0.0f);
        std::move(weight.begin() + step, weight.end(), weight.begin());
        std::fill(weight.end() - step, weight.end(), 0.0f);
    }
    _Exit(0);
}
