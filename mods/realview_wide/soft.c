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
 * Home can ask for the tiny picture alone, for what lies behind its buttons: DJI's picture is then shown as it is.
 *
 * Measured on the goggles: small and large together 3.6 ms, the worst 18 ms. Longer than HANGS_MS: never again
 * until the media server starts anew. The memory (9.4 MB) stays ours once it was needed: freeing it while DJI closes its
 * display has not been tried.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "soft.h"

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

enum { W = 1920, H = 1080, CELL = 30, SW = W / CELL, SH = H / CELL, STRIDE = 2048, S_STRIDE = 256, PICTURES = 3, COVERS = 8, CALLS = 16 };
#ifndef HANGS                       /* a busy computer that runs the test is slower than the 2D unit */
#define HANGS 400
#endif
#ifndef LEAVE
#define LEAVE 150
#endif
enum { WORD_MS = 1500, OLD_MS = 250, HANGS_MS = HANGS, LEAVE_MS = LEAVE, REFUSED = 5, TINY_MS = 80 };
/* How far it is spread, in the picture's pixels (one standard deviation) */
static const int SPREAD[] = { 0, 60, 180, 320 }, BEHIND[] = { 0, 25, 40, 60 };
/* the whole room; behind the buttons, when Home names no pixels: more, and a button is of one colour, which nobody takes for soft */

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
static struct picture g_small, g_large[PICTURES];

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;        /* never held while anything of DJI's is called */
static pthread_cond_t g_work = PTHREAD_COND_INITIALIZER, g_rests = PTHREAD_COND_INITIALIZER;
static char g_word[256];
static struct cover g_cover[COVERS];
static struct call g_call[CALLS];
static _Atomic soft_told_fn g_returned, g_shown;                  /* DJI's two, the same for every sink of it (libOmxLiveDispSink.so) */
static enum { NEW, BEGUN, OFF } g_state;                         /* OFF: until the media server starts anew */
enum kind { MEMORY, ROOM, TINY };                                 /* MEMORY: for ROOM, which needs large pictures */
static struct { void *from; enum kind kind; int to, level /* TINY: pixels */; uint32_t seen_w; int32_t x, y; int64_t since; } g_job = { .to = -1 };       /* since 0: the thread rests */
static bool g_have_large;
/* As in mods/home/over/behind.h. seq is odd while it is written */
struct tiny { uint32_t magic, seq; int64_t at; int32_t x, y; uint8_t luma[SH][SW], uv[SH / 2][SW]; };
enum { TINY_MAGIC = 0x31534d52 };
static struct tiny *g_tiny;                                       /* the thread's, there before its first job. NULL: no file */
static bool g_told_tiny, g_told_unheard;                          /* once each time the view is open */
static int64_t g_tiny_at;
static struct { int picture; int64_t at; } g_last = { .picture = -1 };

static int g_refused;

static int64_t now_ms(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1000LL + t.tv_nsec / 1000000; }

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
 * them "over=1\n" while Home is on its own layer, and "px=25\n", how far the tiny one is spread. *buttons: so far, 0: none */
static int wanted(int64_t now, int *buttons, bool *over) {
    char text[96];
    int level = 0, end = 0;
    long long at = 0;
    *buttons = 0;
    *over = false;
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
    const char *far = strstr(text, "\npx=");
    int px = 0;
    if (far) (void)sscanf(far, "\npx=%d", &px);
    *buttons = behind <= 0 || px <= 0 ? BEHIND[within(behind)] : px < CELL / 3 ? CELL / 3 : px > SPREAD[3] ? SPREAD[3] : px;
    return within(level);
}

/* ---- the soft picture ------------------------------------------------------------------------------------------------- */

/* What the processor holds of it goes out, and is read anew: the memory may be cached */
static void sync_small(void) {
#if defined __aarch64__ && defined __linux__
    uint64_t ctr;
    __asm__ volatile("mrs %0, ctr_el0" : "=r"(ctr));
    const uintptr_t line = (uintptr_t)4 << (ctr >> 16 & 15), end = (uintptr_t)g_small.px + S_STRIDE * SH * 3 / 2;
    for (uintptr_t a = (uintptr_t)g_small.px & ~(line - 1); a < end; a += line) __asm__ volatile("dc civac, %0" :: "r"(a) : "memory");
    __asm__ volatile("dsb sy" ::: "memory");
#endif
}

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
    void *m = fd < 0 || ftruncate(fd, sizeof *g_tiny) ? MAP_FAILED : mmap(NULL, sizeof *g_tiny, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    if (m == MAP_FAILED || rename(new, path)) {
        if (g_log) g_log("nothing soft behind the buttons: no file for it (%s)", strerror(errno));
        if (m != MAP_FAILED) munmap(m, sizeof *g_tiny);
        m = NULL;
    }
    if (fd >= 0) close(fd);
    if (!m) return;
    g_tiny = m;
    g_tiny->magic = TINY_MAGIC;
}

static int give_tiny(void *from, uint32_t seen_w, int far, int32_t x, int32_t y) {
    const int r = shrink(from, seen_w, far);
    if (r) return r;
    const uint32_t seq = g_tiny->seq;
    __atomic_store_n(&g_tiny->seq, seq + 1, __ATOMIC_RELAXED);
    __atomic_thread_fence(__ATOMIC_RELEASE);
    for (int n = 0; n < SH; n++) memcpy(g_tiny->luma[n], g_small.px + n * S_STRIDE, SW);
    for (int n = 0; n < SH / 2; n++) memcpy(g_tiny->uv[n], g_small.px + (SH + n) * S_STRIDE, SW);
    g_tiny->x = x;
    g_tiny->y = y;
    g_tiny->at = now_ms();
    __atomic_store_n(&g_tiny->seq, seq + 2, __ATOMIC_RELEASE);
    return 0;
}

static int take(void *ion, struct picture *p, uint32_t w, uint32_t h, uint32_t stride) {
    void *va = NULL;
    /* asked for as not cached */
    if (g_hal->mem_alloc(ion, &p->mem, stride * h * 3 / 2, 0x80, 0, 0) || !p->mem || g_hal->mem_map(p->mem, &va) || !va) return -1;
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
    if (take(ion, &g_small, SW, SH, S_STRIDE)) return "no video memory";
    g_ion = ion;
    begin_tiny();
    return NULL;
}

static const char *begin_large(void) {
    for (int i = 0; i < PICTURES; i++) if (take(g_ion, &g_large[i], W, H, STRIDE)) return "no video memory";
    return NULL;
}

/* With g_mu held */
static void off(const char *why, int r) {
    if (g_state != OFF && g_log) g_log("the room stays sharp: %s (%d)", why, r);
    g_state = OFF;
    g_last.picture = -1;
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
        while (!g_job.since) pthread_cond_wait(&g_work, &g_mu);
        const typeof(g_job) now = g_job;
        pthread_mutex_unlock(&g_mu);
        int r = 0;
        why = NULL;
        if (now.kind == MEMORY) why = begin_large();
        else if (now.kind == TINY) r = give_tiny(now.from, now.seen_w, now.level, now.x, now.y);
        else r = soften(now.from, g_large[now.to].desc, now.seen_w, now.level);
        pthread_mutex_lock(&g_mu);
        failed = r ? failed + 1 : 0;
        if (why) off(why, 0);
        else if (now.kind == MEMORY) g_have_large = true;
        else if (now.kind == ROOM && !r && g_state != OFF) { g_last.picture = now.to; g_last.at = now_ms(); }
        if (now.kind == TINY && !r && !g_told_tiny && g_log) g_log("soft behind Home's buttons (%d px)", now.level);
        if (now.kind == TINY && !r) g_told_tiny = true;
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
static void give_work(void *from, uint32_t seen_w, int level, int64_t now) {
    if (g_job.since) return;
    for (int i = 0; i < PICTURES; i++) {
        if (g_large[i].out || i == g_last.picture) continue;
        g_job.kind = ROOM;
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
    g_job = (typeof(g_job)){ .from = from, .kind = kind, .to = -1, .level = level, .seen_w = seen_w, .x = x, .y = y, .since = now };
    pthread_cond_signal(&g_work);
}

/* ---- for display.c ------------------------------------------------------------------------------------------------------ */

void soft_begin(const struct soft_hal *hal, void (*log)(const char *fmt, ...)) {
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

/* `frame` is a copy, made by the display library. Its number is the one of DJI's picture: soft_instead() */
static int told_shown(void *disp, int8_t plane, void *frame, void *user) {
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

void *soft_instead(void *disp, uint8_t plane, void *frame, uint32_t seen_w, int32_t x, int32_t y) {
    void *shown = frame;
    if (!g_hal) return frame;
    pthread_mutex_lock(&g_mu);
    const int64_t now = now_ms();
    if (g_state == BEGUN && g_job.since && g_job.from && now - g_job.since > HANGS_MS) off("the 2D unit took too long", (int)(now - g_job.since));
    int buttons = 0;
    bool over;
    const bool heard = is_heard(disp, plane);
    const int level = g_state != OFF && heard ? wanted(now, &buttons, &over) : 0;
    if (!heard && g_state != OFF && !g_told_unheard && !is_known(disp, plane) && (wanted(now, &buttons, &over) || buttons)) {
        g_told_unheard = true;
        if (g_log) g_log("the room stays sharp: our part came in while the view was open");
    }
    if (!heard) buttons = 0;
    if ((level || buttons) && g_state == NEW) {
        g_state = BEGUN;
        g_job.since = now;                                      /* begin() */
        if (!start_worker()) off("no thread", 0);
    } else if (level && !g_have_large) give_other(MEMORY, NULL, 0, 0, 0, 0, now);
    else if (level) {
        if (g_last.picture >= 0 && now - g_last.at <= OLD_MS)
            for (int i = 0; i < COVERS && shown == frame; i++) {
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
                shown = c->desc;
            }
        give_work(frame, seen_w, level, now);
    } else if (buttons && !g_job.since && g_tiny && now - g_tiny_at >= TINY_MS) {
        g_tiny_at = now;
        give_other(TINY, frame, seen_w, buttons, x, y, now);
    }
    pthread_mutex_unlock(&g_mu);
    return shown;
}

bool soft_over(void) {
    int buttons;
    bool over;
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
    clock_gettime(CLOCK_REALTIME, &until);
    until.tv_nsec += LEAVE_MS * 1000000L;
    if (until.tv_nsec >= 1000000000L) { until.tv_nsec -= 1000000000L; until.tv_sec++; }
    pthread_mutex_lock(&g_mu);
    /* the first job reads none of the sink's pictures */
    while (g_job.since && g_job.from)
        if (pthread_cond_timedwait(&g_rests, &g_mu, &until)) break;
    if (g_job.since && g_job.from) off("the 2D unit did not come back in time", LEAVE_MS);
    g_last.picture = -1;
    g_told_tiny = g_told_unheard = false;
    for (int i = 0; i < CALLS; i++) if (g_call[i].disp == disp && g_call[i].plane == plane) g_call[i].gone = true;
    pthread_mutex_unlock(&g_mu);
}

void soft_gone(void *disp, uint8_t plane) {
    pthread_mutex_lock(&g_mu);
    for (int i = 0; i < COVERS; i++) {
        struct cover *c = &g_cover[i];
        if (!c->out || c->disp != disp || c->plane != plane) continue;
        c->out = false;
        g_large[c->picture].out--;
    }
    pthread_mutex_unlock(&g_mu);
}
