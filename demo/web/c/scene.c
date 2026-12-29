/* scene.h: a map of heights, and for each column of the picture a walk along the ground away from the eye.
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include "scene.h"

#include <math.h>
#include <string.h>

enum { N = 512, ROOM = SCENE_LOOKS, LOOKS };
#define METRES 2.0f                 /* between two points of the map, which begins anew at its edge */
#define FAR 620.0f
#define LAKE 9.0f

typedef struct { float r, g, b; } rgb;
typedef struct {
    rgb top, low, sun, meadow, wood, rock, snow, lake;
    float sun_x, sun_y;             /* its direction, as an angle around, and up */
} look_t;

static const look_t LOOK[LOOKS] = {
    { { 58, 66, 104 }, { 240, 158, 98 }, { 255, 206, 140 }, { 132, 112, 58 }, { 58, 62, 44 }, { 122, 96, 84 }, { 236, 206, 190 }, { 150, 112, 104 }, 0.6f, 0.10f },
    { { 62, 122, 190 }, { 186, 214, 230 }, { 255, 246, 220 }, { 104, 140, 62 }, { 40, 78, 44 }, { 122, 118, 110 }, { 240, 244, 250 }, { 74, 120, 148 }, 2.2f, 0.55f },
    { { 38, 34, 74 }, { 214, 120, 140 }, { 255, 170, 150 }, { 84, 78, 88 }, { 38, 42, 62 }, { 96, 80, 104 }, { 214, 190, 214 }, { 110, 82, 122 }, 4.1f, 0.07f },
    { { 96, 140, 184 }, { 206, 218, 220 }, { 255, 246, 226 }, { 122, 142, 78 }, { 58, 84, 50 }, { 130, 126, 114 }, { 238, 240, 242 }, { 96, 134, 150 }, 1.2f, 0.60f },
};

static float g_high[N * N], g_grain[N * N];
static uint32_t g_painted[LOOKS][N * N], *g_ground;
static int g_made, g_is_painted[LOOKS], g_each = 1;

void scene_spare(int is) { g_each = is ? 2 : 1; }

static float mix(float a, float b, float f) { return a + (b - a) * f; }
static rgb blend(rgb a, rgb b, float f) { return (rgb){ mix(a.r, b.r, f), mix(a.g, b.g, f), mix(a.b, b.b, f) }; }
static float within(float x) { return x < 0 ? 0 : x > 1 ? 1 : x; }
static float step(float a, float b, float x) { x = within((x - a) / (b - a)); return x * x * (3 - 2 * x); }
static uint32_t packed(rgb c) {
    const int r = (int)c.r, g = (int)c.g, b = (int)c.b;
    return (uint32_t)(r > 255 ? 255 : r) << 16 | (uint32_t)(g > 255 ? 255 : g) << 8 | (uint32_t)(b > 255 ? 255 : b);
}

static float dice(int x, int y, int seed) {
    uint32_t n = (uint32_t)x * 374761393u + (uint32_t)y * 668265263u + (uint32_t)seed * 2246822519u;
    n = (n ^ n >> 13) * 1274126177u;
    return (float)((n ^ n >> 16) & 0xffff) / 65535.0f;
}

/* `cells` along the map: it fits to itself at the edges */
static float noise(int px, int py, int cells, int seed) {
    const float x = (float)px * (float)cells / N, y = (float)py * (float)cells / N;
    const int i = (int)x, j = (int)y, i1 = (i + 1) % cells, j1 = (j + 1) % cells;
    const float fx = step(0, 1, x - (float)i), fy = step(0, 1, y - (float)j);
    return mix(mix(dice(i, j, seed), dice(i1, j, seed), fx), mix(dice(i, j1, seed), dice(i1, j1, seed), fx), fy);
}

static void make(void) {
    for (int y = 0; y < N; y++)
        for (int x = 0; x < N; x++) {
            float h = 0, part = 1;
            for (int i = 0, cells = 5; i < 6; i++, cells *= 2, part *= 0.46f) {
                const float n = noise(x, y, cells, i);
                h += part * (i < 3 ? 1 - fabsf(2 * n - 1) : n);          /* the large ones have ridges */
            }
            h = within((h - 0.45f) / 1.35f);
            g_high[y * N + x] = 92 * h * h;
            g_grain[y * N + x] = noise(x, y, 128, 9) * 0.6f + dice(x, y, 11) * 0.4f;
        }
    g_made = 1;
}

/* The ground's colours, with the light of that sky on them */
static void paint(int which) {
    const look_t *l = &LOOK[which];
    const float up = 0.35f + l->sun_y, sx = cosf(l->sun_x), sy = sinf(l->sun_x);
    for (int y = 0; y < N; y++)
        for (int x = 0; x < N; x++) {
            const int i = y * N + x;
            const float h = g_high[i], dx = g_high[y * N + (x + 1) % N] - h, dy = g_high[(y + 1) % N * N + x] - h, grain = g_grain[i];
            const float steep = sqrtf(dx * dx + dy * dy) / METRES, light = within((up * METRES - dx * sx - dy * sy) / sqrtf(dx * dx + dy * dy + METRES * METRES) / (up + 0.35f));
            rgb c = blend(l->meadow, l->wood, step(0.42f, 0.62f, grain + 0.25f * noise(x, y, 24, 5) - 0.1f));
            c = blend(c, l->rock, step(0.55f, 0.95f, steep + 0.2f * grain));
            c = blend(c, l->snow, step(50, 64, h + 12 * grain) * step(1.3f, 0.7f, steep));
            const float shade = (0.42f + 0.75f * light) * (0.86f + 0.28f * grain);
            g_ground[i] = packed((rgb){ c.r * shade, c.g * shade, c.b * shade });
        }
    g_is_painted[which] = 1;
}

static float high(float x, float y) {
    const float u = x / METRES, v = y / METRES, fu = floorf(u), fv = floorf(v), a = u - fu, b = v - fv;
    const int i = (int)fu & (N - 1), j = (int)fv & (N - 1), i1 = (i + 1) & (N - 1), j1 = (j + 1) & (N - 1);
    return mix(mix(g_high[j * N + i], g_high[j * N + i1], a), mix(g_high[j1 * N + i], g_high[j1 * N + i1], a), b);
}

static uint32_t between(uint32_t a, uint32_t b, uint32_t f) {
    const uint32_t rb = ((a & 0xff00ff) * (256 - f) + (b & 0xff00ff) * f) >> 8 & 0xff00ff, g = ((a & 0xff00) * (256 - f) + (b & 0xff00) * f) >> 8 & 0xff00;
    return rb | g;
}

static uint32_t colour(float x, float y) {
    const float u = x / METRES, v = y / METRES, fu = floorf(u), fv = floorf(v);
    const uint32_t a = (uint32_t)((u - fu) * 256), b = (uint32_t)((v - fv) * 256);
    const int i = (int)fu & (N - 1), j = (int)fv & (N - 1), i1 = (i + 1) & (N - 1), j1 = (j + 1) & (N - 1);
    return between(between(g_ground[j * N + i], g_ground[j * N + i1], a), between(g_ground[j1 * N + i], g_ground[j1 * N + i1], a), b);
}

typedef struct { float x, y, z, way, roll, down; } eye_t;          /* metres, and angles; down: of the picture's height */

static void see(int which, eye_t e, uint32_t *out, int w, int h) {
    enum { SKY = 256, STEPS = 420 };
    if (!g_made) make();
    g_ground = g_painted[which];
    if (!g_is_painted[which]) paint(which);
    const look_t *l = &LOOK[which];
    const float wide = 1.15f, tall = (float)w / 2 / wide;           /* half the width at one metre, and pixels for a metre there */
    uint32_t sky[SKY];
    for (int i = 0; i < SKY; i++) sky[i] = packed(blend(l->low, l->top, powf((float)i / SKY, 0.6f)));
    const uint32_t haze = packed(l->low), lake = packed(blend(l->lake, l->low, 0.35f));
    float far[STEPS], fog[STEPS];
    int steps = 0;
    for (float z = 1.5f; z < FAR && steps < STEPS; z += 0.3f + z * 0.0095f) { far[steps] = z; fog[steps++] = 256 * powf(z / FAR, 1.6f); }

    for (int col = 0; col < w; col += g_each) {
        const float side = ((float)col + 0.5f - (float)w / 2) / tall;
        const float dx = cosf(e.way) - sinf(e.way) * side, dy = sinf(e.way) + cosf(e.way) * side;
        const float horizon = (float)h * (0.5f - e.down) + ((float)col - (float)w / 2) * e.roll;
        /* the sun stands where it is, whichever way one looks */
        float turn = l->sun_x - e.way - atanf(side);
        turn -= 6.2831853f * floorf(turn / 6.2831853f + 0.5f);
        int below = h;                                              /* what lies under this line is drawn */
        for (int i = 0; i < steps && below > 0; i++) {
            const float x = e.x + dx * far[i], y = e.y + dy * far[i], ground = high(x, y);
            const int wet = ground < LAKE;
            const int top = (int)(horizon + (e.z - (wet ? LAKE : ground)) * tall / far[i]);
            if (top >= below) continue;
            uint32_t c = lake;
            if (!wet) c = colour(x, y);
            else {                                                  /* small waves, and the sun on them */
                const float wave = sinf(x * 0.9f + (float)i) * sinf(y * 1.1f), shine = within(1 - fabsf(turn) * 2.2f);
                c = between(c, packed(l->sun), (uint32_t)(within(shine * (0.45f + 0.35f * wave)) * 255));
            }
            c = between(c, haze, (uint32_t)fog[i]);
            for (int row = top < 0 ? 0 : top; row < below; row++) out[row * w + col] = c;
            below = top;
        }
        for (int row = 0; row < below; row++) {
            const float up = (horizon - (float)row) / (float)h;
            const int at = (int)(up * SKY);
            const float du = up * 1.1f - l->sun_y, off = turn * turn + du * du;
            const uint32_t c = sky[at < 0 ? 0 : at >= SKY ? SKY - 1 : at];
            out[row * w + col] = off < 0.0022f ? packed(l->sun) : off < 0.6f ? between(c, packed(l->sun), (uint32_t)(150 / (1 + off * 26))) : c;
        }
        if (g_each == 2 && col + 1 < w)
            for (int row = 0; row < h; row++) out[row * w + col + 1] = out[row * w + col];
    }
}

#define ROUND 6.2831853f

/* The way of the flight: a round with bends in it. Its middle is another one for each look */
static void way(int look, float turn, float *x, float *y) {
    const float r = 190 + 46 * sinf(turn * 3) + 22 * sinf(turn * 5 + 1);
    *x = (float)(look * 331) + r * cosf(turn);
    *y = (float)(look * 173) + r * sinf(turn);
}

static float above(int look, float turn) {
    float sum = 0, most = 0;                                        /* as a pilot does it: up in time, and down again slowly */
    for (int i = -4; i <= 6; i++) {
        float x, y;
        way(look, turn + (float)i * 0.035f, &x, &y);
        const float h = high(x, y) < LAKE ? LAKE : high(x, y);
        sum += h;
        most = h > most ? h : most;
    }
    return 0.5f * most + 0.5f * sum / 11 + 11 + 5 * sinf(turn * 2);
}

void scene_flight(int look, int64_t ms, uint32_t *out, int w, int h) {
    if (!g_made) make();
    look = (look % SCENE_LOOKS + SCENE_LOOKS) % SCENE_LOOKS;
    const float turn = ROUND * (float)((ms % SCENE_LOOP_MS + SCENE_LOOP_MS) % SCENE_LOOP_MS) / SCENE_LOOP_MS, ahead = 0.07f;
    float x, y, x1, y1, x2, y2;
    way(look, turn, &x, &y);
    way(look, turn + ahead, &x1, &y1);
    way(look, turn + 2 * ahead, &x2, &y2);
    const float to = atan2f(y1 - y, x1 - x);
    float bend = atan2f(y2 - y1, x2 - x1) - to;
    bend -= ROUND * floorf(bend / ROUND + 0.5f);
    const float z = above(look, turn), climb = (above(look, turn + ahead) - z) / hypotf(x1 - x, y1 - y);
    see(look, (eye_t){ x, y, z, to, within(fabsf(bend) * 1.6f) * (bend < 0 ? 0.55f : -0.55f), 0.09f - within(climb + 0.3f) * 0.25f + 0.075f }, out, w, h);
}

void scene_room(int64_t ms, uint32_t *out, int w, int h) {
    if (!g_made) make();
    const float t = ROUND * (float)(ms % 48000) / 48000, x = 406, y = 163;
    const float ground = high(x, y) < LAKE ? LAKE : high(x, y);
    see(ROOM, (eye_t){ x, y, ground + 1.8f, 4.71f + 0.035f * sinf(t * 5) + 0.02f * sinf(t * 11), 0.010f * sinf(t * 7), 0.02f + 0.008f * sinf(t * 9) }, out, w, h);
}
