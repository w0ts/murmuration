/*
 * soft.c — the front cameras' picture, softened, while Home lies over it.
 *
 * Home says so in a file, again and again (its rust/app/src/room.rs); without that word, or with an old one, the picture is
 * DJI's own. DJI's picture is never written into:
 *
 *   - the 2D unit makes it small (64 x 36), the processor spreads that, the 2D unit makes it large into a picture of ours;
 *   - that is done by a thread of our own while DJI's picture is on its way, and shown instead of the NEXT one. So DJI's
 *     thread never waits. One that is not ready in time: the last soft one again;
 *   - the sink counts its pictures by their address. So ours are pushed under a cover each, and what the display says of a
 *     cover, the sink hears of its own picture;
 *   - the display library keeps two functions for a plane, "returned" and "on the panel", but ONE `user` for both (libduml_hal.so
 *     01.00.1600: +0x1d0, +0x1d8, +0x1e0): the later registration says it for the other one, too, and nothing is forgotten
 *     when the plane changes hands. So `user` is always DJI's sink, never anything of ours. With one of ours for each, all returned
 *     pictures went to the wrong function: DJI got none back, its picture stood still, and the media server aborted when the view
 *     closed (seen twice, read in its memory).
 *
 * Home can ask for a small picture alone (480 x 270, or 960 x 540 for a small radius; not softened), for what lies behind its buttons: DJI's picture is then shown as it
 * is. Home's own program blurs that one (mods/home/over/behind.h). It comes a refresh or more after the picture that it was made of,
 * which is seen when the head turns.
 *
 * So that program asks for more (`wants`): the blurred ground is laid into the cameras' picture itself, in a copy of ours that the 2D unit
 * makes, and pushed in its place (ground.h, "in step"). Then the ground is always of the picture that it lies in. DJI's thread waits up to
 * HOLD_MS for it: so much later the cameras' picture is seen, and only while Home lies over it. Not ready by then: the last one again,
 * whole, never a new picture with an old ground. Too slow on the whole (SLOW_MS), or too often not ready (LATE_MOST): beside the picture
 * again, until the view closes.
 *
 * Measured on the goggles: small and large together 3.6 ms, the worst 18 ms. Longer than HANGS_MS: never again
 * until the media server starts anew. The memory of the large pictures (12.7 MB) is taken only while 64 MB of the
 * video memory stay free besides, as Home's part does (lib/ui/canvas.h): DJI's own programs and the receivers live from it. Once
 * taken it stays ours until the media server starts anew: nothing is given back. duss_hal_mem_free has crashed inside of DJI's library once
 * on 01.00.1600 (lib/ui/ui.c), and here that would take the media server and the picture with it.
 * To be tried on the bench only: while the file "_give" is there, beside Home's word, the large ones are given back GIVE_MS after the view
 * has closed, by our thread: by then the plane is DJI's again and shows none of them. A receiver takes that plane, so it can only start
 * after that. The small ones (1.6 MB) stay.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "soft.h"
#include "ground.h"

#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

enum { W = 1920, H = 1080, CELL = 30, SW = W / CELL, SH = H / CELL, STRIDE = 2048, S_STRIDE = 256, T_CELL = 4, T_FINE = 2, TW = W / T_FINE, TH = H / T_FINE, T_STRIDE = 1024, FINE_PX = 4, PICTURES = 4, COVERS = 8, CALLS = 16 };
#ifndef HANGS                       /* a busy computer that runs the test is slower than the 2D unit */
#define HANGS 400
#endif
#ifndef HEAP                        /* the kernel says there how much video memory is free */
#define HEAP "/sys/kernel/debug/ion/heaps/carveout_heap1"
#endif
#ifndef HOLD
#define HOLD 12
#define SLOW 15
#endif
#ifndef LEAVE
#define LEAVE 150
#endif
enum { WORD_MS = 1500, OLD_MS = 250, HANGS_MS = HANGS, LEAVE_MS = LEAVE, REFUSED = 5, TINY_MS = 80, HURRY_MS = 12, HURRY_FINE_MS = 28, HURRY_MOST = 1000, CACHED = 0x10,
       HOLD_MS = HOLD, SLOW_MS = SLOW, SLOW_OF = 32, KEEP_MS = 60, WANTS_MOST = 2000, GIVE_MS = 300 };       /* KEEP_MS: so long the places of the page before count, too: the next one is not seen yet */
/* HURRY_MS: each picture of a camera that makes 60 in a second. The fine ones hold four times as much: each second one. (45 and 60 until
 * modules-twenty-five: rounded up to whole pictures that was 20 a second, and the ground up to 50 ms old before anything else) */
/* How far it is spread, in the picture's pixels (one standard deviation) */
static const int SPREAD[] = { 0, 60, 180, 320 };                 /* the whole room */

/* duss_frame_buffer and the 2D unit's job, as in Home's player (mods/home/player: hal.h, enlarge.c) */
enum { DESC = 0x330, F_MEM = 0x20, F_FMT = 0x28, F_W = 0x38, F_H = 0x3c, F_STRIDE = 0x40, F_LUMA_H = 0x4c, F_VALID_A = 0x50, F_UV_STRIDE = 0x5c,
       F_UV_OFF = 0x60, F_UV_H = 0x68, F_VALID_B = 0x6c, F_PLANES = 0xb0, F_NUMBER = 0xb4, NV12 = 2 };
/* F_NUMBER: the sink counts its pictures there, and goes by it when one is on the panel */
typedef struct { uint32_t x, y, w, h; } rect;
typedef struct { uint32_t cap; rect crop; uint32_t more[7]; void *frame; } source;
typedef struct {
    uint32_t blending;
    uint8_t software, enable[2], pad;
    source from[2];
    uint32_t cap;
    rect window;
    uint32_t format, rotate, more[9], one, pad2;
    void *out;
    uint32_t result, pad3;
    uint64_t pad4;
} job;
_Static_assert(sizeof(job) == 0xd8 && offsetof(job, from[0].frame) == 0x38 && offsetof(job, window) == 0x7c && offsetof(job, out) == 0xc0 &&
               offsetof(job, result) == 0xc8, "the 2D unit's job");

struct picture { uint8_t desc[DESC] __attribute__((aligned(16))); void *mem; uint8_t *px; int out; };
struct cover { uint8_t desc[DESC] __attribute__((aligned(16))); void *disp, *theirs; int picture; uint8_t plane; bool out; };
/* Which of a plane's two registrations go through ours */
struct call { void *disp; uint8_t plane; bool used, returned, shown, gone; };

static const struct soft_hal *g_hal;
static void (*g_log)(const char *fmt, ...);
static void *g_unit, *g_ion;
static struct picture g_small, g_tiny_px, g_large[PICTURES];

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;        /* never held while anything of DJI's is called */
static pthread_cond_t g_work, g_rests;                          /* rests_begins() */
static char g_word[256];
static struct cover g_cover[COVERS];
static struct call g_call[CALLS];
static _Atomic soft_told_fn g_returned, g_shown;                  /* DJI's two, the same for every sink of it (libOmxLiveDispSink.so) */
static enum { NEW, BEGUN, OFF } g_state;                         /* OFF: until the media server starts anew */
enum kind { MEMORY, ROOM, TINY, STEP };                           /* MEMORY: for ROOM and STEP, which need large pictures. STEP: with the ground laid into it */
static struct { void *from; enum kind kind; int to, level; uint32_t seen_w; int32_t x, y; int64_t since, of; } g_job = { .to = -1 };       /* since 0: the thread rests */
static bool g_have_large, g_little;                               /* little: too little is free. Until the view closes */
static bool g_keep, g_lost;                                       /* until the media server starts anew. keep: they are never given back, somebody may still write or show one. lost: none are taken any more, giving them back failed */
static int64_t g_closed_at;                                      /* the view closed then. 0: it is open, or nothing is to be given back */
#define KEEP_FREE (64LL << 20)
/* As in mods/home/over/behind.h. seq is odd while it is written. hurry is home_over's: until then something moves, and it wants them sooner */
struct tiny {
    uint32_t magic, seq; int64_t at; int32_t x, y, cell, cols; int64_t hurry; uint8_t luma[TH][TW], uv[TH / 2][TW];
    int64_t of;                                                   /* us, CLOCK_MONOTONIC: when DJI's picture came that it is made of */
    int64_t ours, ours_at, before;                                /* home_over's: the `of` behind the buttons on the panel, since when (us), and the one before it */
    int64_t wants, step;                                          /* ms. home_over's: until then it wants the ground in the picture itself. Ours: when one with it was given last */
};
enum { TINY_MAGIC = 0x36534d52 };
static struct tiny *g_tiny;                                       /* the thread's, there before its first job. NULL: no file */
static bool g_told_tiny, g_told_unheard;                          /* once each time the view is open */
static int64_t g_tiny_at;
static bool g_fine;                                               /* the tiny one with smaller cells: up to FINE_PX the others would be softer than that */
static struct { int picture; bool step; int64_t at, of; } g_last = { .picture = -1 };
static struct { g_rect rect[2 * G_BUTTONS]; int n, px; } g_lies;  /* the thread's while it has a job. In the picture, not on the screen */
static g_places g_were, g_are;                                    /* what Home said last, and before that until g_were_until */
static int64_t g_were_until;
static struct { bool never, slow, told; double took, share; int made; unsigned late; int64_t since; } g_step;      /* never: the 2D unit refuses. slow: until the view closes. share: of late ones, lately. since: us, the first picture of this time in step */
#define LATE_MOST 0.33                                           /* each late one is a picture shown twice */
enum { LATE_OF = 64 };

/* For the log: how far the ground behind the buttons is behind the picture around it. Only while the file "_age" is there, beside Home's word */
#ifndef AGE_S
#define AGE_S 10
#endif
enum { STAMPS = 16, SAME_US = 3000 };                             /* the two layers hear of one refresh so far apart at most */
static struct { uint32_t number; int64_t came; bool told, step; } g_stamp[STAMPS];
static struct { bool on, step; int64_t looked, since, came, seen; unsigned stamps, pictures, held; double behind, most, late, latest; } g_age;

static bool g_no_fine;                                            /* the 2D unit has refused one: from then on the others */
static int g_refused;

#ifdef __APPLE__
#define RESTS_CLOCK CLOCK_REALTIME
#else
#define RESTS_CLOCK CLOCK_MONOTONIC
#endif
static int64_t now_ms(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1000LL + t.tv_nsec / 1000000; }

static int64_t now_us(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1000000LL + t.tv_nsec / 1000; }

static void put(void *desc, int at, uint32_t v) { memcpy((uint8_t *)desc + at, &v, sizeof v); }

static void describe(void *desc, void *mem, uint32_t w, uint32_t h, uint32_t stride) {
    memset(desc, 0, DESC);
    memcpy((uint8_t *)desc + F_MEM, &mem, sizeof mem);
    put(desc, F_FMT, NV12);
    put(desc, F_W, w);
    put(desc, F_H, h);
    put(desc, F_LUMA_H, h);
    put(desc, F_STRIDE, stride);
    put(desc, F_UV_STRIDE, stride);
    put(desc, F_UV_OFF, stride * h);
    put(desc, F_VALID_A, stride * h);
    put(desc, F_UV_H, h / 2);
    put(desc, F_VALID_B, stride * h / 2);
    put(desc, F_PLANES, 2);
}

static int within(int level) { return level < 0 ? 0 : level > 3 ? 3 : level; }

/* Home's word: how soft, 0: not at all. "level=2\nat=<CLOCK_MONOTONIC ms>\n", between them "buttons=2\n" for the tiny picture, after
 * them "over=1\n" while Home is on its own layer, and "px=20\n", how far it will blur the tiny one. *buttons: the tiny one is wanted */
static int wanted(int64_t now, bool *buttons, bool *over) {
    char text[96];
    int level = 0, end = 0;
    long long at = 0;
    *buttons = *over = false;
    if (!g_word[0]) return 0;
    const int fd = open(g_word, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return 0;
    const ssize_t n = read(fd, text, sizeof text - 1);
    close(fd);
    if (n <= 0) return 0;
    text[n] = 0;
    if (sscanf(text, "level=%d %n", &level, &end) != 1) return 0;
    int behind = 0, more = 0;
    if (sscanf(text + end, "buttons=%d %n", &behind, &more) != 1) more = 0;
    if (sscanf(text + end + more, "at=%lld", &at) != 1 || at > now || now - at > WORD_MS) return 0;
    *over = strstr(text, "\nover=1\n") != NULL;
    const char *px = strstr(text, "\npx=");
    g_fine = !g_no_fine && px && atoi(px + 4) <= FINE_PX;
    *buttons = behind > 0;
    return within(level);
}

/* ---- the soft picture ------------------------------------------------------------------------------------------------- */

/* What the processor holds of it goes out, and is read anew: the memory may be cached */
static void sync_px(const uint8_t *px, size_t n) {
#if defined __aarch64__ && defined __linux__
    uint64_t ctr;
    __asm__ volatile("mrs %0, ctr_el0" : "=r"(ctr));
    const uintptr_t line = (uintptr_t)4 << (ctr >> 16 & 15), end = (uintptr_t)px + n;
    for (uintptr_t a = (uintptr_t)px & ~(line - 1); a < end; a += line) __asm__ volatile("dc civac, %0" :: "r"(a) : "memory");
    __asm__ volatile("dsb sy" ::: "memory");
#else
    (void)px; (void)n;
#endif
}
static void sync_small(void) { sync_px(g_small.px, S_STRIDE * SH * 3 / 2); }

/* One direction of a w x h field, `step` apart; beyond an edge it goes on as at the edge */
static void spread_line(const float *from, float *to, int n, int step, const float *weight, int reach) {
    for (int i = 0; i < n; i++) {
        float sum = from[i * step] * weight[0];
        for (int d = 1; d <= reach; d++)
            sum += (from[(i - d < 0 ? 0 : i - d) * step] + from[(i + d >= n ? n - 1 : i + d) * step]) * weight[d];
        to[i * step] = sum;
    }
}

/* e to the power of -x, for x from 0 on */
static float fall(float x) {
    if (x > 40) return 0;
    if (x > 1) { const float half = fall(x / 2); return half * half; }
    float sum = 1, part = 1;
    for (int n = 1; n < 10; n++) sum += part *= -x / (float)n;
    return sum;
}

/* px: w x h values, `gap` bytes apart in a row. Of these only the first `seen` columns count */
static void spread(uint8_t *px, int w, int h, int gap, int seen, float cells) {
    float a[SW * SH], b[SW * SH], weight[SW + 1];
    int reach = (int)(cells * 2.5f + 0.5f);
    float all = 0, one = fall(1 / (2 * cells * cells)), w_d = 1;          /* its weights: one to the power of d squared */
    if (reach > SW) reach = SW;
    for (int d = 0; d <= reach; d++) {
        if (d) for (int n = 0; n < 2 * d - 1; n++) w_d *= one;
        weight[d] = w_d;
        all += w_d * (d ? 2 : 1);
    }
    for (int d = 0; d <= reach; d++) weight[d] /= all;
    for (int y = 0; y < h; y++)
        for (int x = 0; x < w; x++) a[y * w + x] = px[y * S_STRIDE + (x < seen ? x : seen - 1) * gap];
    for (int y = 0; y < h; y++) spread_line(a + y * w, b + y * w, w, 1, weight, reach);
    for (int x = 0; x < w; x++) spread_line(b + x, a + x, h, w, weight, reach);
    for (int y = 0; y < h; y++)
        for (int x = 0; x < w; x++) px[y * S_STRIDE + x * gap] = (uint8_t)(a[y * w + x] + 0.5f);
}

static int draw(void *to, uint32_t w, uint32_t h, void *from) {
    job j = { .enable = { 1 }, .from = { { .frame = from } }, .cap = 2, .window = { 0, 0, w, h }, .format = NV12, .one = 1, .out = to };
    __sync_synchronize();
    const int r = g_hal->draw(g_unit, &j);
    __sync_synchronize();
    return r ? r : j.result ? -1000000 - (int)(j.result & 0xffff) : 0;
}

/* DJI's picture small and spread, in g_small. What was written there goes out, or a later look brings it back over the next one */
static int shrink(void *from, uint32_t seen_w, int far) {
    int seen = (int)(seen_w / CELL);
    if (seen < 2) seen = 2;
    if (seen > SW) seen = SW;
    const int r = draw(g_small.desc, SW, SH, from);
    if (r) return r;
    sync_small();
    const float cells = (float)far / CELL;
    spread(g_small.px, SW, SH, 1, seen, cells);
    for (int c = 0; c < 2; c++) spread(g_small.px + S_STRIDE * SH + c, SW / 2, SH / 2, 2, seen / 2, cells / 2);
    sync_small();
    return 0;
}

static int soften(void *from, void *to, uint32_t seen_w, int level) {
    const int r = shrink(from, seen_w, SPREAD[level]);
    if (r) return r;
    return draw(to, W, H, g_small.desc);
}

/* The file is a new one for each media server: a page that still looks at the old one sees it grow old. Without it only the buttons
 * stay as they are */
static void begin_tiny(void) {
    char path[sizeof g_word + 8], new[sizeof path + 4];
    pthread_mutex_lock(&g_mu);
    snprintf(path, sizeof path, "%s_small", g_word);
    pthread_mutex_unlock(&g_mu);
    snprintf(new, sizeof new, "%s.new", path);
    unlink(new);
    const int fd = open(new, O_RDWR | O_CREAT | O_EXCL | O_CLOEXEC, 0644);
    /* its room is reserved: on a full storage this fails, and not the first write to it (SIGBUS) */
    const int none = fd < 0 ? errno : posix_fallocate(fd, 0, sizeof *g_tiny);
    void *m = none ? MAP_FAILED : mmap(NULL, sizeof *g_tiny, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    if (m == MAP_FAILED || rename(new, path)) {
        if (g_log) g_log("nothing soft behind the buttons: no file for it (%s)", strerror(none ? none : errno));
        unlink(new);
        if (m != MAP_FAILED) munmap(m, sizeof *g_tiny);
        m = NULL;
    }
    if (fd >= 0) close(fd);
    if (!m) return;
    g_tiny = m;
    g_tiny->magic = TINY_MAGIC;
}

/* A row of it, `n` bytes with `gap` of them for each column. Of these the first `seen` count, beyond them it goes on as the last one */
static void tiny_row(uint8_t *to, const uint8_t *from, int n, int seen, int gap) {
    memcpy(to, from, (size_t)(seen * gap));
    for (int i = seen * gap; i < n; i++) to[i] = to[i - gap];
}

static int give_tiny(void *from, uint32_t seen_w, int32_t x, int32_t y, bool fine, int64_t of) {
    const int cell = fine ? T_FINE : T_CELL, w = W / cell, h = H / cell, stride = fine ? T_STRIDE : T_STRIDE / 2;
    int seen = (int)(seen_w / (uint32_t)cell) & ~1;
    seen = seen < 2 ? 2 : seen > w ? w : seen;
    describe(g_tiny_px.desc, g_tiny_px.mem, (uint32_t)w, (uint32_t)h, (uint32_t)stride);
    const int r = draw(g_tiny_px.desc, (uint32_t)w, (uint32_t)h, from);
    if (r) return r;
    sync_px(g_tiny_px.px, (size_t)(stride * h * 3 / 2));
    const uint32_t seq = g_tiny->seq;
    __atomic_store_n(&g_tiny->seq, seq + 1, __ATOMIC_RELAXED);
    __atomic_thread_fence(__ATOMIC_RELEASE);
    for (int n = 0; n < h; n++) tiny_row(g_tiny->luma[n], g_tiny_px.px + n * stride, w, seen, 1);
    for (int n = 0; n < h / 2; n++) tiny_row(g_tiny->uv[n], g_tiny_px.px + (h + n) * stride, w, seen / 2, 2);
    g_tiny->cell = cell;
    g_tiny->cols = w;
    g_tiny->x = x;
    g_tiny->y = y;
    g_tiny->of = of;
    g_tiny->at = now_ms();
    __atomic_store_n(&g_tiny->seq, seq + 2, __ATOMIC_RELEASE);
    return 0;
}

/* cached: 0, or CACHED for one that the processor reads much of. sync_px() sees to it */
static int take(void *ion, struct picture *p, uint32_t w, uint32_t h, uint32_t stride, uint32_t cached) {
    void *va = NULL;
    if (g_hal->mem_alloc(ion, &p->mem, stride * h * 3 / 2, 0x80, 0, cached) || !p->mem || g_hal->mem_map(p->mem, &va) || !va) return -1;
    p->px = va;
    describe(p->desc, p->mem, w, h, stride);
    return 0;
}

/* The devices are open already in this process, by DJI: the answer says so, and the handle is good. The display library finds one only by
 * the name that somebody in this process gave it. In dji_media_server the memory is DJI's "rm_ion" (libOmxDuss.so 01.00.1600), and the
 * "ion0" of our own programs is not known: with that one the room stayed sharp (2026-12-29). No other name is tried: if we were the first
 * to open one of DJI's, DJI's own open would be told "open already" and could take that for a failure */
static const char DJIS_MEMORY[] = "/dev/rm_ion";

static const char *begin(void) {
    static const uint64_t zero[2];
    static const uint8_t CONFIG[4] = { 0, 1, 1 };               /* draw returns when it is done */
    void *ion = NULL, *dev = NULL;
    g_hal->device_open(DJIS_MEMORY, zero, &ion);
    if (!ion) return "no memory device";
    if (g_log) g_log("memory for the soft room: %s", DJIS_MEMORY);
    g_hal->device_start(ion, zero);
    g_hal->device_open("/dev/dji_c2d0", zero, &dev);
    if (!dev || g_hal->create(dev, CONFIG, &g_unit) || !g_unit) return "no 2D unit";
    if (take(ion, &g_small, SW, SH, S_STRIDE, 0) || (take(ion, &g_tiny_px, TW, TH, T_STRIDE, CACHED) && take(ion, &g_tiny_px, TW, TH, T_STRIDE, 0))) return "no video memory";
    g_ion = ion;
    begin_tiny();
    return NULL;
}

/* Bytes free in the video memory, -1: not known */
static long long free_bytes(void) {
    char line[256];
    long long n = -1;
    FILE *f = fopen(HEAP, "re");
    if (!f) return -1;
    while (fgets(line, sizeof line, f)) if (sscanf(line, " free size: %lld", &n) == 1) break;
    fclose(f);
    return n;
}

/* Only our thread asks. As delivered there is no such file, and then DJI's mem_free is never called */
static bool may_give(void) {
    char path[sizeof g_word + 8];
    snprintf(path, sizeof path, "%s_give", g_word);
    return g_hal->mem_free && g_word[0] && access(path, F_OK) == 0;
}

/* What there is, out of g_large already */
static int give(struct picture *all) {
    int r = 0;
    for (int i = 0; i < PICTURES; i++) if (all[i].mem && g_hal->mem_free(all[i].mem)) r = -1;
    return r;
}

/* `little`: they are not taken, too little would stay free for the others */
static const char *begin_large(bool *little) {
    const long long is = free_bytes(), all = (long long)PICTURES * STRIDE * H * 3 / 2;
    if ((*little = is < KEEP_FREE + all)) {
        if (g_log) g_log("no large pictures while the view is open: %lld MB of video memory are free", is < 0 ? is : is >> 20);
        return NULL;
    }
    for (int i = 0; i < PICTURES; i++) {
        if (g_large[i].px || !take(g_ion, &g_large[i], W, H, STRIDE, 0)) continue;
        if (may_give()) { (void)give(g_large); memset(g_large, 0, sizeof g_large); }      /* nobody has seen one of them */
        return "no video memory";
    }
    return NULL;
}

/* DJI's picture as it is, and the ground of the buttons laid into it */
static int give_step(void *from, struct picture *to) {
    int r = draw(to->desc, W, H, from);
    if (r) return r;
    describe(g_tiny_px.desc, g_tiny_px.mem, G_COLS, G_ROWS, T_STRIDE / 2);
    if ((r = draw(g_tiny_px.desc, G_COLS, G_ROWS, from))) return r;
    sync_px(g_tiny_px.px, T_STRIDE / 2 * G_ROWS * 3 / 2);
    g_lay(g_lies.rect, g_lies.n, g_lies.px, g_tiny_px.px, T_STRIDE / 2, to->px, to->px + STRIDE * H, STRIDE);
    __sync_synchronize();
    return 0;
}

/* With g_mu held */
static void off(const char *why, int r) {
    if (g_state != OFF && g_log) g_log("the room stays sharp: %s (%d)", why, r);
    g_state = OFF;
    g_last.picture = -1;
}

/* With g_mu held: beside the picture from now on */
static void no_step(const char *why, int r) {
    if (!g_step.never && g_log) g_log("the ground is laid beside the cameras' picture: %s (%d)", why, r);
    g_step.never = true;
}
/* With g_mu held: the same, until the view closes */
static void too_slow(void) {
    if (g_step.slow) return;
    g_step.slow = true;
    if (g_log) g_log("the ground is laid beside the cameras' picture until the view closes: %.1f ms for one with it, %.0f %% late", g_step.took, 100 * g_step.share);
}
/* With g_mu held: picture *to has its ground, or was refused */
static void step_done(int r, const int *to, int64_t of) {
    if (r) { no_step("the 2D unit refuses", r); return; }
    g_last.picture = *to;
    g_last.step = true;
    g_last.at = now_ms();
    g_last.of = of;
    const double took = (double)(now_us() - of) / 1e3;
    g_step.took = g_step.made ? g_step.took + (took - g_step.took) / SLOW_OF : took;
    if (++g_step.made >= SLOW_OF && g_step.took > SLOW_MS) too_slow();
}

/* With g_mu held: whether a sink of a room has its registrations with us */
static bool is_open(void) {
    for (int i = 0; i < CALLS; i++) if (g_call[i].used && !g_call[i].gone && (g_call[i].returned || g_call[i].shown)) return true;
    return false;
}
/* With g_mu held: they go after a while, when no view is open */
static void closed(void) {
    if (is_open()) return;
    g_little = false;
    if (g_have_large && !g_keep && g_hal && g_hal->mem_free) g_closed_at = now_ms();
}

/* With g_mu held: the view is closed for a while. The large pictures go, if the display has none of them */
static void give_back(void) {
    struct picture all[PICTURES];
    g_closed_at = 0;
    if (g_keep || !may_give()) return;
    for (int i = 0; i < PICTURES; i++) if (g_large[i].out) return;          /* the next time */
    memcpy(all, g_large, sizeof all);
    memset(g_large, 0, sizeof g_large);
    g_have_large = false;
    g_last.picture = -1;
    pthread_mutex_unlock(&g_mu);
    const int r = give(all);
    pthread_mutex_lock(&g_mu);
    if (r) { g_lost = true; no_step("its memory cannot be given back", r); }       /* or it would be more with each view */
    else if (g_log) g_log("the large pictures' memory is given back");
}

/* With g_mu held: until there is a job. Meanwhile, once the view has been closed for a while, the memory goes */
static void rest(void) {
    while (!g_job.since) {
        if (!g_closed_at) { pthread_cond_wait(&g_work, &g_mu); continue; }
        const int64_t left = g_closed_at + GIVE_MS - now_ms();
        if (left <= 0) { give_back(); continue; }
        struct timespec until;
        clock_gettime(RESTS_CLOCK, &until);
        until.tv_nsec += left * 1000000L;
        if (until.tv_nsec >= 1000000000L) { until.tv_nsec -= 1000000000L; until.tv_sec++; }
        pthread_cond_timedwait(&g_work, &g_mu, &until);
    }
}

static void *worker(void *arg) {
    const struct sched_param usual = { 0 };
    pthread_setschedparam(pthread_self(), SCHED_OTHER, &usual);          /* DJI's thread, which starts this one, may have a rank */
    const char *why = begin();
    int failed = 0;
    pthread_mutex_lock(&g_mu);
    if (why) off(why, 0);
    else if (g_log) g_log("the room can be soft now");
    g_job.since = 0;
    pthread_cond_broadcast(&g_rests);
    while (g_state != OFF) {
        rest();
        const typeof(g_job) now = g_job;
        pthread_mutex_unlock(&g_mu);
        int r = 0;
        bool little = false;
        why = NULL;
        if (now.kind == MEMORY) why = begin_large(&little);
        else if (now.kind == STEP) r = give_step(now.from, &g_large[now.to]);
        else if (now.kind == TINY) r = give_tiny(now.from, now.seen_w, now.x, now.y, now.level, now.of);
        else r = soften(now.from, g_large[now.to].desc, now.seen_w, now.level);
        pthread_mutex_lock(&g_mu);
        if (r && now.kind == TINY && now.level) {               /* the smaller size may still do: no failure */
            if (!g_no_fine && g_log) g_log("the 2D unit makes no %dx%d picture (%d): %dx%d from now on", TW, TH, r, W / T_CELL, H / T_CELL);
            g_no_fine = true;
        } else if (now.kind == STEP) step_done(r, &now.to, now.of);
        else failed = r ? failed + 1 : 0;
        if (why && !now.level) no_step(why, 0);                 /* the small picture needs none of it */
        else if (why) off(why, 0);
        else if (now.kind == MEMORY) { g_have_large = !little; g_little = little; closed(); }      /* nobody waited for it: the view may be closed again */
        else if (now.kind == ROOM && !r && g_state != OFF) { g_last.picture = now.to; g_last.step = false; g_last.at = now_ms(); }
        if (now.kind == TINY && !r && !g_told_tiny && g_log) g_log("a small picture for behind Home's buttons");
        if (now.kind == TINY && !r) g_told_tiny = true;
        if (r && (now.kind == STEP || now.kind == ROOM)) g_keep = true;        /* refused, or given up by the library: then the unit may still write */
        if (failed >= 5) off("the 2D unit refuses", r);
        g_job.since = 0;
        g_job.to = -1;
        pthread_cond_broadcast(&g_rests);
    }
    pthread_mutex_unlock(&g_mu);
    return arg;
}

static bool start_worker(void) {
    pthread_attr_t a;
    pthread_t t;
    pthread_attr_init(&a);
    pthread_attr_setdetachstate(&a, PTHREAD_CREATE_DETACHED);
    const int r = pthread_create(&t, &a, worker, NULL);
    pthread_attr_destroy(&a);
    return r == 0;
}

/* With g_mu held: `from` becomes the next soft picture, if the thread rests and there is one to draw into */
static void give_work(enum kind kind, void *from, uint32_t seen_w, int level, int64_t now, int64_t of) {
    if (g_job.since) return;
    for (int i = 0; i < PICTURES; i++) {
        if (g_large[i].out || i == g_last.picture) continue;
        g_job.kind = kind;
        g_job.of = of;
        g_job.from = from;
        g_job.to = i;
        g_job.level = level;
        g_job.seen_w = seen_w;
        g_job.since = now;
        pthread_cond_signal(&g_work);
        return;
    }
}

/* With g_mu held: a job that needs none of the large pictures */
static void give_other(enum kind kind, void *from, uint32_t seen_w, int level, int32_t x, int32_t y, int64_t now) {
    if (g_job.since) return;
    g_job = (typeof(g_job)){ .from = from, .kind = kind, .to = -1, .level = level, .seen_w = seen_w, .x = x, .y = y, .since = now, .of = now_us() };
    pthread_cond_signal(&g_work);
}

/* ---- for display.c ------------------------------------------------------------------------------------------------------ */

/* The clock of the day may be set while DJI's thread waits */
static void rests_begins(void) {
    pthread_condattr_t how;
    pthread_condattr_init(&how);
#ifndef __APPLE__
    pthread_condattr_setclock(&how, RESTS_CLOCK);
#endif
    pthread_cond_init(&g_rests, &how);
    pthread_cond_init(&g_work, &how);
    pthread_condattr_destroy(&how);
}

void soft_begin(const struct soft_hal *hal, void (*log)(const char *fmt, ...)) {
    static pthread_once_t once = PTHREAD_ONCE_INIT;
    pthread_once(&once, rests_begins);
    g_hal = hal;
    g_log = log;
}

void soft_word(const char *word) {
    pthread_mutex_lock(&g_mu);
    snprintf(g_word, sizeof g_word, "%s", word ? word : "");
    pthread_mutex_unlock(&g_mu);
}

/* The sink's picture under this cover, or the picture itself. `back`: the display is done with it */
static void *theirs(void *frame, bool back) {
    pthread_mutex_lock(&g_mu);
    for (int i = 0; i < COVERS; i++) {
        struct cover *c = &g_cover[i];
        if (c->desc != frame) continue;
        frame = c->theirs;
        if (back && c->out) {
            c->out = false;
            g_large[c->picture].out--;
        }
        break;
    }
    pthread_mutex_unlock(&g_mu);
    return frame;
}

/* `user` is the sink that is registered now, whoever registered this function: as it is with DJI's own two */
static int told_returned(void *disp, int8_t plane, void *frame, void *user) {
    return atomic_load(&g_returned)(disp, plane, theirs(frame, true), user);
}

/* ---- how old the ground is ---------------------------------------------------------------------------------------------- */

/* With g_mu held: the picture before the one that is on the panel now. By now home_over has said what was on the panel with it */
static void age_ends(void) {
    if (!g_age.seen || !g_tiny) return;
    const int64_t at = __atomic_load_n(&g_tiny->ours_at, __ATOMIC_ACQUIRE);
    const int64_t of = g_age.step ? g_age.came : at <= g_age.seen + SAME_US ? g_tiny->ours : g_tiny->before;
    const bool moves = __atomic_load_n(&g_tiny->hurry, __ATOMIC_RELAXED) > g_age.seen / 1000;      /* at rest the ground is left as it is */
    g_age.pictures++;
    g_age.late += (double)(g_age.seen - g_age.came) / 1e3;
    if (g_age.latest < (double)(g_age.seen - g_age.came) / 1e3) g_age.latest = (double)(g_age.seen - g_age.came) / 1e3;
    if ((moves || g_age.step) && of > 0) {
        const double behind = (double)(g_age.came - of) / 1e3;
        g_age.held++;
        g_age.behind += behind;
        if (behind > g_age.most) g_age.most = behind;
    }
    g_age.seen = 0;
}

/* With g_mu held */
static void age_says(int64_t now) {
    const unsigned all = g_age.pictures ? g_age.pictures : 1, held = g_age.held ? g_age.held : 1;
    if (g_age.pictures && g_log)
        g_log("age: %u pictures in %.1f s; the ground is %.1f ms behind the picture, %.1f at most; a picture is on the panel after %.1f ms, %.1f at most; %u with a ground that moves",
              g_age.pictures, (double)(now - g_age.since) / 1e6, g_age.behind / held, g_age.most, g_age.late / all, g_age.latest, g_age.held);
    g_age.since = now;
    g_age.pictures = g_age.held = 0;
    g_age.behind = g_age.most = g_age.late = g_age.latest = 0;
}

/* With g_mu held: a picture is on its way to the display. `came`: when DJI gave the one that is seen in it */
static void age_goes(const void *frame, int64_t came, bool step) {
    const int64_t now = now_us();
    if (now - g_age.looked >= 1000000) {
        char path[sizeof g_word + 8];
        snprintf(path, sizeof path, "%s_age", g_word);
        const bool on = g_word[0] && access(path, F_OK) == 0;
        if (on && !g_age.on) { g_age = (typeof(g_age)){ .since = now }; memset(g_stamp, 0, sizeof g_stamp); }
        g_age.on = on;
        g_age.looked = now;
    }
    if (!g_age.on) return;
    if (now - g_age.since >= AGE_S * 1000000LL) age_says(now);
    typeof(g_stamp[0]) *s = &g_stamp[g_age.stamps++ % STAMPS];
    memcpy(&s->number, (const uint8_t *)frame + F_NUMBER, sizeof s->number);
    s->came = came;
    s->told = false;
    s->step = step;
}

/* The display has this one on the panel now. It may say so more than once */
static void age_seen(const void *frame) {
    uint32_t number;
    memcpy(&number, (const uint8_t *)frame + F_NUMBER, sizeof number);
    pthread_mutex_lock(&g_mu);
    for (int i = 0; g_age.on && i < STAMPS; i++) {
        if (!g_stamp[i].came || g_stamp[i].told || g_stamp[i].number != number) continue;
        age_ends();
        g_stamp[i].told = true;
        g_age.seen = now_us();
        g_age.came = g_stamp[i].came;
        g_age.step = g_stamp[i].step;
        break;
    }
    pthread_mutex_unlock(&g_mu);
}

/* `frame` is a copy, made by the display library. Its number is the one of DJI's picture: soft_instead() */
static int told_shown(void *disp, int8_t plane, void *frame, void *user) {
    age_seen(frame);
    return atomic_load(&g_shown)(disp, plane, frame, user);
}

/* With g_mu held: the plane's, while it is open; or a new one, instead of the one that is gone for longest */
static struct call *call_for(void *disp, uint8_t plane, bool make) {
    static int next;
    for (int i = 0; i < CALLS; i++) {
        struct call *c = &g_call[i];
        if (c->used && !c->gone && c->disp == disp && c->plane == plane) return c;
    }
    for (int i = 0; make && i < CALLS; i++) {
        struct call *c = &g_call[(next + i) % CALLS];
        if (c->used && !c->gone) continue;
        next = (next + i + 1) % CALLS;
        *c = (struct call){ .disp = disp, .plane = plane, .used = true };
        return c;
    }
    return NULL;
}

/* What is ours stays ours while the view is open: pictures of ours may be with the display */
int soft_register(void *disp, uint8_t plane, bool shown, soft_told_fn fn, void *user, soft_register_fn real) {
    if (!fn) return real(disp, plane, fn, user);                /* the library refuses it */
    soft_told_fn first = NULL;
    pthread_mutex_lock(&g_mu);
    const bool may = g_hal && g_word[0] && g_state != OFF;
    struct call *mine = call_for(disp, plane, may);
    bool *is_ours = !mine ? NULL : shown ? &mine->shown : &mine->returned;
    if (is_ours) {
        *is_ours = (*is_ours || may) && (atomic_compare_exchange_strong(shown ? &g_shown : &g_returned, &first, fn) || first == fn);
    }
    const bool ours = is_ours && *is_ours;
    if (ours) g_closed_at = 0;                                  /* a view opens: what is ours stays */
    pthread_mutex_unlock(&g_mu);
    return real(disp, plane, !ours ? fn : shown ? told_shown : told_returned, user);
}

/* With g_mu held: both registrations of this plane go through ours */
static bool is_heard(void *disp, uint8_t plane) {
    const struct call *c = call_for(disp, plane, false);
    return c && c->returned && c->shown;
}

/* With g_mu held: it was registered while this part was there, be it that the view closes just now */
static bool is_known(const void *disp, uint8_t plane) {
    for (int i = 0; i < CALLS; i++) if (g_call[i].used && g_call[i].disp == disp && g_call[i].plane == plane) return true;
    return false;
}

/* With g_mu held, and g_tiny there: so long after the last small picture the next one is made */
static int tiny_ms(int64_t now) {
    const int64_t left = __atomic_load_n(&g_tiny->hurry, __ATOMIC_RELAXED) - now;
    return left > 0 && left <= HURRY_MOST ? g_fine ? HURRY_FINE_MS : HURRY_MS : TINY_MS;
}

/* With g_mu held: a picture of ours in place of the sink's `frame`. That one, when no cover is free */
static void *cover(void *disp, uint8_t plane, void *frame) {
    for (int i = 0; i < COVERS; i++) {
        struct cover *c = &g_cover[i];
        if (c->out) continue;
        const struct picture *p = &g_large[g_last.picture];
        describe(c->desc, p->mem, W, H, STRIDE);
        memcpy(c->desc + F_NUMBER, (const uint8_t *)frame + F_NUMBER, sizeof(uint32_t));
        c->disp = disp;
        c->plane = plane;
        c->theirs = frame;
        c->picture = g_last.picture;
        c->out = true;
        g_large[c->picture].out++;
        return c->desc;
    }
    return frame;
}

/* With g_mu held: where the buttons are, as Home says (run/display/buttons, beside its word). How many */
static int places(int64_t now) {
    char path[sizeof g_word + 8], text[2048];
    const char *end = strrchr(g_word, '/');
    snprintf(path, sizeof path, "%.*sbuttons", end ? (int)(end - g_word) + 1 : 0, g_word);
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return 0;
    const ssize_t n = read(fd, text, sizeof text - 1);
    close(fd);
    text[n > 0 ? n : 0] = 0;
    g_places is;
    if (!g_parse(text, now, &is)) return 0;
    if (is.n != g_are.n || memcmp(is.rect, g_are.rect, (size_t)is.n * sizeof *is.rect)) {
        g_were = g_are;
        g_were_until = now + KEEP_MS;
    }
    g_are = is;
    return is.n;
}

/* With g_mu held: home_over wants the ground in the picture, the picture reaches to all edges of the screen, and nothing speaks against it */
static bool in_step(uint32_t seen_w, int32_t x, int32_t y, int64_t now) {
    if (!g_tiny || g_step.never || g_step.slow || g_little) return false;
    const int64_t left = __atomic_load_n(&g_tiny->wants, __ATOMIC_RELAXED) - now;
    if (left <= 0 || left > WANTS_MOST) return false;
    if (seen_w >= W && x <= 0 && y <= 0 && x >= -2 && y >= -2) return places(now) > 0;
    if (!g_step.told && g_log) g_log("the ground is laid beside the cameras' picture: it is %u px wide, at %d,%d", seen_w, x, y);
    g_step.told = true;
    return false;
}

/* With g_mu held: the thread lays the ground into DJI's picture, and DJI's thread waits for that. `came`: when it came, or when the one came
 * that is seen instead of it */
static void *step(void *disp, uint8_t plane, void *frame, uint32_t seen_w, int32_t x, int32_t y, int64_t now, int64_t *came) {
    if (!g_step.since) g_step.since = *came;
    if (!g_job.since) {
        const g_places *const all[] = { &g_are, &g_were };
        g_lies.n = 0;
        g_lies.px = g_are.px;
        for (int k = 0; k < (now < g_were_until ? 2 : 1); k++) for (int i = 0; i < all[k]->n; i++) {
            g_rect b = all[k]->rect[i];
            b.x -= x;
            b.y -= y;
            g_lies.rect[g_lies.n++] = b;
        }
        give_work(STEP, frame, seen_w, 0, now, *came);
    }
    struct timespec until;
    clock_gettime(RESTS_CLOCK, &until);
    until.tv_nsec += HOLD_MS * 1000000L;
    if (until.tv_nsec >= 1000000000L) { until.tv_nsec -= 1000000000L; until.tv_sec++; }
    while (g_job.since && g_state == BEGUN) if (pthread_cond_timedwait(&g_rests, &g_mu, &until)) break;
    if (!is_heard(disp, plane)) return frame;                   /* the view closed meanwhile: nobody would give a cover back */
    if (g_state != BEGUN || g_last.picture < 0 || !g_last.step || g_last.of < g_step.since || now_ms() - g_last.at > OLD_MS) return frame;
    void *shown = cover(disp, plane, frame);
    if (shown == frame) return frame;
    const bool late = g_last.of != *came;
    g_step.late += late;
    g_step.share += (late - g_step.share) / LATE_OF;
    if (g_step.share > LATE_MOST) too_slow();
    *came = g_last.of;
    __atomic_store_n(&g_tiny->step, now_ms(), __ATOMIC_RELEASE);
    if (!g_step.told && g_log) g_log("the ground of Home's buttons is laid into the cameras' picture");
    g_step.told = true;
    return shown;
}

void *soft_instead(void *disp, uint8_t plane, void *frame, uint32_t seen_w, int32_t x, int32_t y) {
    void *shown = frame;
    if (!g_hal) return frame;
    int64_t came = now_us();
    pthread_mutex_lock(&g_mu);
    const int64_t now = now_ms();
    if (g_state == BEGUN && g_job.since && g_job.from && now - g_job.since > HANGS_MS) off("the 2D unit took too long", (int)(now - g_job.since));
    bool buttons = false, over, in = false;
    const bool heard = is_heard(disp, plane);
    const int level = g_state != OFF && heard ? wanted(now, &buttons, &over) : 0;
    if (!heard && g_state != OFF && !g_told_unheard && !is_known(disp, plane) && (wanted(now, &buttons, &over) || buttons)) {
        g_told_unheard = true;
        if (g_log) g_log("the room stays sharp: our part came in while the view was open");
    }
    if (!heard) buttons = false;
    if ((level || buttons) && g_state == NEW) {
        g_state = BEGUN;
        g_job.since = now;                                      /* begin() */
        if (!start_worker()) off("no thread", 0);
    } else if (level && !g_have_large) { if (!g_little && !g_lost) give_other(MEMORY, NULL, 0, level, 0, 0, now); }
    else if (level) {
        if (g_last.picture >= 0 && !g_last.step && now - g_last.at <= OLD_MS) shown = cover(disp, plane, frame);
        give_work(ROOM, frame, seen_w, level, now, came);
    } else if (buttons && (in = in_step(seen_w, x, y, now))) {
        if (g_have_large) shown = step(disp, plane, frame, seen_w, x, y, now, &came);
        else give_other(MEMORY, NULL, 0, 0, 0, 0, now);
    } else if (buttons && !g_job.since && g_tiny && now - g_tiny_at >= tiny_ms(now)) {
        g_tiny_at = now;
        give_other(TINY, frame, seen_w, g_fine, x, y, now);
    }
    if (!in) g_step.since = 0;                                  /* in step again: none from before is shown */
    if (heard) age_goes(frame, came, shown != frame && !level);
    pthread_mutex_unlock(&g_mu);
    return shown;
}

bool soft_over(void) {
    bool buttons, over;
    pthread_mutex_lock(&g_mu);
    (void)wanted(now_ms(), &buttons, &over);
    pthread_mutex_unlock(&g_mu);
    return over;
}

void soft_refused(void *shown) {
    theirs(shown, true);
    pthread_mutex_lock(&g_mu);
    if (++g_refused >= REFUSED) off("the display refuses its picture", g_refused);
    pthread_mutex_unlock(&g_mu);
}

void soft_leave(void *disp, uint8_t plane) {
    struct timespec until;
    clock_gettime(RESTS_CLOCK, &until);
    until.tv_nsec += LEAVE_MS * 1000000L;
    if (until.tv_nsec >= 1000000000L) { until.tv_nsec -= 1000000000L; until.tv_sec++; }
    pthread_mutex_lock(&g_mu);
    /* the first job reads none of the sink's pictures */
    while (g_job.since && g_job.from)
        if (pthread_cond_timedwait(&g_rests, &g_mu, &until)) break;
    if (g_job.since && g_job.from) off("the 2D unit did not come back in time", LEAVE_MS);
    if (g_age.on) age_says(now_us());
    g_last.picture = -1;
    g_told_tiny = g_told_unheard = false;
    if (g_step.made && g_log) g_log("in step: %d pictures with their ground, %.1f ms for the last ones, %u times the one before again", g_step.made, g_step.took, g_step.late);
    g_step = (typeof(g_step)){ .never = g_step.never };
    g_are.n = g_were.n = 0;
    for (int i = 0; i < CALLS; i++) if (g_call[i].disp == disp && g_call[i].plane == plane) g_call[i].gone = true;
    pthread_mutex_unlock(&g_mu);
}

void soft_gone(void *disp, uint8_t plane, bool released) {
    pthread_mutex_lock(&g_mu);
    if (!released) g_keep = true;                               /* the panel may still show one of them */
    for (int i = 0; i < COVERS; i++) {
        struct cover *c = &g_cover[i];
        if (!c->out || c->disp != disp || c->plane != plane) continue;
        c->out = false;
        g_large[c->picture].out--;
    }
    closed();
    if (g_closed_at) pthread_cond_signal(&g_work);
    pthread_mutex_unlock(&g_mu);
}
