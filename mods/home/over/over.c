/* home_over: Home's page over DJI's cameras, on a layer of its own.
 *
 * In DJI's camera view its whole screen, and with it a popup, is small. So this program shows the popup's frames (tg_popup.h) on
 * display layer 6, which is free in that view, and holds the lock of run/display/over.lock meanwhile: core.display then keeps
 * DJI's screen empty. Buttons, drawing and the sign of life stay the popup's. Tried on the goggles, 2026-12-28 (layer6).
 * The room behind Home's buttons can be blurred: behind.h. How often that is drawn follows the picture: not at all while nothing moves.
 *
 * Home starts it when it asks for the view, and it waits for that. DJI's small screen is not to be seen while the view opens and closes
 * (the kernel's log of 2026-12-29: for 1.1 s before our page, for 0.2 to 0.4 s after it). So the page covers it, as it is without the
 * room, all of it opaque:
 *
 *   - as soon as DJI's screen has its place in the view (layer 5), 160 ms or more before it is seen there. The lock follows with the
 *     cameras' first picture, and what Home then draws see-through waits until DJI's screen is clear;
 *   - SIGUSR1: Home wants the view to close. The lock goes once its next page, an opaque one, is shown. The layer goes when DJI's
 *     screen has left the view. dji_arhome begins anew 100 ms after that, at the soonest.
 *   - SIGUSR2: the same for a receiver that starts. It closes the view itself, a moment later, so there is more time. It takes its own
 *     layers 1.5 s after the view has gone, at the soonest (see_through.c, camera_view.h).
 *
 * Else it ends at the latest 20 ms after one of these: Home has ended or asks it to (SIGTERM); the popup is closed; DJI's cameras are
 * off (layer 4); run/display/cameras has gone (a DJI aircraft, another picture). And 200 ms after Home's page has become another file:
 * Home starts it anew. It takes the layer only while it is free, the kernel
 * refuses it otherwise.
 * It calls nothing of DJI's programs. However it ends, the kernel takes layer, memory and lock back; an alarm ends it when a
 * call into the display library hangs.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "behind.h"
#include "canvas.h"
#include "tg_contract.h"
#include "tg_popup.h"
#include "tg_popvideo.h"
#include "times.h"

#ifndef PLANES
#define PLANES "/proc/display/plane"
#define HEAP UI_CANVAS_HEAP
#define RUN TG_PATH_RUN
#endif
#define TIMES RUN "/home/times"
#define BESIDE RUN "/display/room_beside"        /* while it is there the ground is laid here and not by the video service: to measure one against the other */
enum { W = 1920, H = 1080, STRIDE = W * 4, SIZE = STRIDE * H, LAYER = 6, SCREEN = 5, CAMERAS = 4, ACQUIRE_MODE = 6, LOOK_MS = 20, HURRY_MS = 4, BEHIND_MS = 80, SHARP_MS = 3000, HANGS_S = 2, BEGINS_S = 6, CLEAR_MS = 600, OPAQUE_MS = 300, SEEN_MS = 40, LEAVES_MS = 1200, OTHER_MS = 200, BUSY_MS = 2000, SOON_MS = 3000, FRAMES = 2, TORN = 5, FREE_MS = 20, CALM_MS = 60, RESTS_MS = 200, KNOWN = 8 };

/* duss_frame_buffer and the blending, as in mods/pcdisplay/bridge (hwdec.c, dispout.c) */
enum { DESC = 0x330, F_MEM = 0x20, F_FMT = 0x28, F_W = 0x38, F_H = 0x3c, F_STRIDE = 0x40, F_LINES = 0x4c, F_VALID = 0x50, F_PARTS = 0xb0, ARGB8 = 20015 };
#define U32(p, o) (*(uint32_t *)((uint8_t *)(p) + (o)))
typedef struct { const char *name; void *attach, *detach, *rsv; } dev_t_;
typedef int (*pop_cb_t)(void *disp, int8_t layer, void *frame, void *user);
typedef struct __attribute__((packed)) {
    uint8_t enable, global_alpha, pre_blend, pad0;
    uint32_t alpha;
    uint8_t alg, order, pad1[2];
    uint32_t pos;
    int32_t x, y;
} blend_t;

static struct {
    int (*initialize)(dev_t_ *);
    int (*device_open)(const char *, void *, void **);
    int (*device_start)(void *, void *);
    int (*mem_alloc)(void *, void **, uint32_t, uint32_t, uint32_t, uint32_t);
    int (*mem_map)(void *, void **);
    int (*mem_sync)(void *, uint32_t);
    int (*mem_sync_ext)(void *, uint32_t, uint32_t, size_t);     /* from, length. NULL: always all of it */
    int (*display_open)(void *, void **, uint8_t);
    int (*aquire_plane)(void *, uint8_t, int8_t *);
    int (*release_plane)(void *, int8_t);
    int (*register_frame_cycle_callback)(void *, int8_t, pop_cb_t, void *);
    int (*push_frame)(void *, int8_t, void *);
    int (*blending_set)(void *, int8_t, void *);
} F;

/* busy: the display has it. seq: of the page in it, 0: not whole; and the buttons that it was drawn with, each with its ground (behind.h).
 * rows: down to there it was drawn and not brought out yet */
static struct { void *desc, *mem; uint32_t *px; int busy; uint32_t seq, ground[BH_RECTS]; int n; bh_rect rect[BH_RECTS]; int rows; int64_t of; } g_frame[FRAMES];
/* For the video service's log, how old the ground is: the picture given last, and the one that is on the panel now, since when (us) */
static struct { int last; int64_t of, at; } g_on = { .last = -1 };
_Static_assert(BH_RECTS <= 32, "a bit for each button");
/* What the last pages changed, each since the one before it (tg_popup.h) */
static struct { uint32_t seq; tg_popup_rect area; } g_known[KNOWN];
/* The runs of one colour (behind.h) of page `seq` below these buttons. 0: of none */
static struct { bh_page is; uint32_t seq; int n; bh_rect rect[BH_RECTS]; } g_runs;
static struct { unsigned all, parts, ahead, blurs, grounds, syncs; int px, n, area; double blur, soft, draw, sync; } g_drawn;      /* ms of the processor. soft: of `blur`, the looks that blurred */
static bh_t g_behind;
/* The press whose page is on its way. frame: what it is in, -1: not shown yet. seen: when the display gave another picture back, so it shows this
 * one. blur, mix: how long that took, by the clock and not the processor. laid: buttons, for its picture. last, least: us, from one picture that it gave back to the next */
static struct { tm_page is; int64_t found, blur, mix, pushed, seen; int frame, tries, laid; } g_press = { .frame = -1 };
static struct { int64_t last, least; } g_given;
static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_freed;                  /* freed_begins() */
#ifdef __APPLE__                                /* only a test runs there, and it has no other clock for this */
enum { FREED_CLOCK = CLOCK_REALTIME };
#else
enum { FREED_CLOCK = CLOCK_MONOTONIC };         /* the goggles set the time of day while we wait */
#endif
static volatile sig_atomic_t g_stop, g_leave, g_receiver;
static void on_stop(int s) { (void)s; g_stop = 1; }
enum { RECEIVER_MS = 4500 };                    /* LEAVES_MS when a receiver starts: core.display may have to close the view twice (cameras.h) */
static void on_leave(int s) { if (s == SIGUSR2) g_receiver = 1; g_leave = 1; }

/* Home reads it as it comes, for the log. When it does not, a line is lost once the pipe is full: whoever waits there shows no pictures. So a
 * line goes out in one piece, or not at all */
static void never_wait_for_the_log(void) {
    struct stat st;
    const int is = fstat(STDERR_FILENO, &st) == 0 && S_ISFIFO(st.st_mode) ? fcntl(STDERR_FILENO, F_GETFL) : -1;
    if (is >= 0) (void)fcntl(STDERR_FILENO, F_SETFL, is | O_NONBLOCK);
}
static int out(const char *line, int n) { return write(STDERR_FILENO, line, (size_t)n) == n; }
__attribute__((format(printf, 1, 2))) static void say(const char *f, ...) {
    static unsigned lost;
    char line[1024] = "over: ", gone[64];
    enum { FIRST = 6, MOST = sizeof line - FIRST - 1 };
    va_list a;
    va_start(a, f);
    int n = vsnprintf(line + FIRST, MOST, f, a);
    va_end(a);
    n = FIRST + (n < 0 ? 0 : n >= MOST ? MOST - 1 : n);
    line[n++] = '\n';
    if (lost && out(gone, snprintf(gone, sizeof gone, "over: %u lines lost\n", lost))) lost = 0;
    if (!out(line, n)) lost++;
}

/* A layer of the first display. taken: a program has it. on: it shows something. alpha: 0 to 255, -1: each pixel its own, or not known */
typedef struct { int known, taken, on, alpha; } layer_t;
typedef struct { layer_t cameras, screen, ours; } layers_t;

/* "plane 4 - video:" and below it "status : user x, actually y" and "blending : ..., alpha: 255, ..." */
static layers_t look(void) {
    char line[256];
    int first = 0;
    layers_t all = { { .alpha = -1 }, { .alpha = -1 }, { .alpha = -1 } };
    layer_t *l = NULL;
    FILE *f = fopen(PLANES, "re");
    if (!f) return all;
    while (fgets(line, sizeof line, f)) {
        const char *at;
        int n;
        if (!strncmp(line, "VOP ", 4)) { first = !strncmp(line, "VOP 0", 5); l = NULL; }
        else if ((at = strstr(line, "plane ")) && strstr(line, " - ")) l = !first || sscanf(at, "plane %d ", &n) != 1 ? NULL : n == CAMERAS ? &all.cameras : n == SCREEN ? &all.screen : n == LAYER ? &all.ours : NULL;
        else if (l && strstr(line, "status")) {
            l->taken = strstr(line, "user enabled") != NULL;
            l->on = strstr(line, "actually enabled") != NULL;
            l->known = l->on || strstr(line, "actually disabled");
        } else if (l && strstr(line, "blending") && (at = strstr(line, "alpha: "))) sscanf(at, "alpha: %d", &l->alpha);
    }
    fclose(f);
    return all;
}

static int held(const char *path) {
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return 0;
    const int r = flock(fd, LOCK_SH | LOCK_NB) != 0;
    close(fd);
    return r;
}

/* Whatever it does. NULL: go on */
static const char *ends(pid_t home) {
    if (g_stop) return "asked to end";
    if (getppid() != home) return "Home has ended";
    if (!held(RUN "/" TG_FILE_POPUP_LOCK)) return "Home is closed";
    return NULL;
}

/* The view is not for us. begun: its cameras were seen */
static const char *gone(const layers_t *l, int begun) {
    if (!(begun ? l->cameras.on : l->cameras.taken)) return "the cameras are off";
    if (access(RUN "/display/cameras", F_OK) != 0) return "the cameras are not for us any more";
    return NULL;
}

/* Home's page: its file, and what of it is mapped */
static struct { int fd; void *map; size_t len; const tg_popup_hdr *video; size_t video_len; } g_page = { .fd = -1 };

static void page_let_go(void) {
    if (g_page.map) munmap(g_page.map, g_page.len);
    if (g_page.video) munmap((void *)(uintptr_t)g_page.video, g_page.video_len);
    if (g_page.fd >= 0) close(g_page.fd);
    g_page.map = NULL;
    g_page.video = NULL;
    g_page.fd = -1;
}

/* 1: it is still the one that Home shows. Home takes its name away when it closes, and the next page is another file. Then it is let
 * go: its memory is free only when nobody has it any more */
static int page_there(void) {
    struct stat st;
    if (g_page.fd < 0) return 0;
    if (fstat(g_page.fd, &st) == 0 && st.st_nlink > 0 && st.st_size >= (off_t)g_page.len) return 1;
    page_let_go();
    return 0;
}

/* For so long it is not there any more, and Home has not closed: it has made another file, which nobody here has. since: 0 at first */
static int page_is_another(int64_t *since, int64_t now) {
    if (page_there()) *since = 0;
    else if (!*since) *since = now;
    return *since && now - *since >= OTHER_MS;
}

static const tg_popup_hdr *popup(void) {
    struct stat st;
    const int fd = g_page.fd = open(RUN "/" TG_FILE_POPUP, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return NULL;
    void *m = MAP_FAILED;
    if (fstat(fd, &st) == 0 && st.st_size >= (off_t)sizeof(tg_popup_hdr)) m = mmap(NULL, (size_t)st.st_size, PROT_READ, MAP_SHARED, fd, 0);
    if (m == MAP_FAILED) return NULL;
    g_page.map = m;
    g_page.len = (size_t)st.st_size;
    const tg_popup_hdr *h = m;
    if (h->magic == TG_POPUP_MAGIC_VIDEO) {         /* Home has given us what its frames lie in */
        const char *given = getenv(TG_POPVIDEO_ENV);
        h = g_page.video = given ? tg_popvideo_map(atoi(given), h, &g_page.video_len) : NULL;
        return h && h->x >= 0 && h->y >= 0 && h->w <= W - h->x && h->h <= H - h->y ? h : NULL;
    }
    const int good = h->magic == TG_POPUP_MAGIC && h->x >= 0 && h->y >= 0 && h->w > 0 && h->h > 0 && h->w <= W - h->x && h->h <= H - h->y &&
                     st.st_size >= (off_t)(sizeof *h + (size_t)h->w * (size_t)h->h * 4);
    return good ? h : NULL;
}

static int load(void) {
    void *h = dlopen("libduml_hal.so", RTLD_NOW | RTLD_GLOBAL);
    if (!h) { say("no display library: %s", dlerror()); return -1; }
#define L(f, n) if (!(*(void **)&F.f = dlsym(h, n))) { say("no %s", n); return -1; }
    L(initialize, "duss_hal_initialize") L(device_open, "duss_hal_device_open") L(device_start, "duss_hal_device_start")
    L(mem_alloc, "duss_hal_mem_alloc") L(mem_map, "duss_hal_mem_map") L(mem_sync, "duss_hal_mem_sync")
    L(display_open, "duss_hal_display_open") L(aquire_plane, "duss_hal_display_aquire_plane")
    L(release_plane, "duss_hal_display_release_plane") L(push_frame, "duss_hal_display_push_frame")
    L(register_frame_cycle_callback, "duss_hal_display_register_frame_cycle_callback")
    L(blending_set, "duss_hal_display_plane_blending_set")
#undef L
    *(void **)&F.mem_sync_ext = dlsym(h, "duss_hal_mem_sync_ext");
    static dev_t_ devs[3];
    devs[0] = (dev_t_){ "/dev/ion0", dlsym(h, "duss_hal_attach_ion_mem"), dlsym(h, "duss_hal_detach_ion_mem"), NULL };
    devs[1] = (dev_t_){ "/dev/dji_display", dlsym(h, "duss_hal_attach_disp"), dlsym(h, "duss_hal_detach_disp"), NULL };
    if (!devs[0].attach || !devs[0].detach || !devs[1].attach || !devs[1].detach) { say("no display devices"); return -1; }
    const int r = F.initialize(devs);
    if (r) say("display library: %d", r);
    return r ? -1 : 0;
}

static int frames(void) {
    uint32_t zero = 0;
    void *ion = NULL;
    if (ui_canvas_free_bytes(HEAP) < UI_CANVAS_KEEP + (long long)FRAMES * SIZE) { say("too little video memory is free"); return -1; }
    if (F.device_open("/dev/ion0", &zero, &ion) || F.device_start(ion, &zero)) return -1;
    for (int i = 0; i < FRAMES; i++) {
        void *d = calloc(1, DESC), *va = NULL;
        void **mem = d ? (void **)((uint8_t *)d + F_MEM) : NULL;
        if (!d || F.mem_alloc(ion, mem, SIZE, 0x80, 0, 0) || F.mem_map(*mem, &va) || !va) { say("no video memory"); return -1; }
        U32(d, F_FMT) = ARGB8; U32(d, F_W) = W; U32(d, F_H) = H; U32(d, F_STRIDE) = STRIDE;
        U32(d, F_LINES) = H; U32(d, F_VALID) = SIZE; U32(d, F_PARTS) = 1;
        memset(va, 0, SIZE);
        g_frame[i].desc = d; g_frame[i].mem = *mem; g_frame[i].px = va;
    }
    return 0;
}

static int on_pop(void *disp, int8_t layer, void *frame, void *user) {
    (void)disp; (void)layer; (void)user;
    const int64_t now = tm_us();
    pthread_mutex_lock(&g_mu);
    for (int i = 0; i < FRAMES; i++) if (g_frame[i].desc == frame) {
        g_frame[i].busy = 0;
        if (g_on.last >= 0 && g_on.last != i) { g_on.of = g_frame[g_on.last].of; g_on.at = now; }      /* it gives this one back: the last one is there */
        if (g_press.frame >= 0 && g_press.frame != i && !g_press.seen) g_press.seen = now;
    }
    if (g_given.last && now - g_given.last > 3000 && (!g_given.least || now - g_given.last < g_given.least)) g_given.least = now - g_given.last;
    g_given.last = now;
    pthread_cond_signal(&g_freed);
    pthread_mutex_unlock(&g_mu);
    return 0;
}

static int freed_begins(void) {
    pthread_condattr_t how;
    int r = pthread_condattr_init(&how);
#ifndef __APPLE__
    if (!r) r = pthread_condattr_setclock(&how, FREED_CLOCK);
#endif
    return r ? r : pthread_cond_init(&g_freed, &how);
}

/* A picture that the display does not have, or -1. It gives one back once it shows the next one: `ms` at most until then */
static int free_within(int ms) {
    int at = -1, late = !ms;
    struct timespec end;
    clock_gettime(FREED_CLOCK, &end);
    end.tv_nsec += ms * 1000000L;
    if (end.tv_nsec >= 1000000000L) { end.tv_sec++; end.tv_nsec -= 1000000000L; }
    pthread_mutex_lock(&g_mu);
    for (;;) {
        for (int i = 0; i < FRAMES && at < 0; i++) if (!g_frame[i].busy) at = i;
        if (at >= 0 || late) break;
        late = pthread_cond_timedwait(&g_freed, &g_mu, &end) != 0;
    }
    if (at >= 0) g_frame[at].busy = 1;
    pthread_mutex_unlock(&g_mu);
    return at;
}

/* Worth a wait of one of the display's pictures */
static int take_free(void) { return free_within(FREE_MS); }

static void put_back(int i) {
    pthread_mutex_lock(&g_mu);
    g_frame[i].busy = 0;
    pthread_mutex_unlock(&g_mu);
}

static double busy_ms(void) { struct timespec t; clock_gettime(CLOCK_THREAD_CPUTIME_ID, &t); return (double)t.tv_sec * 1e3 + (double)t.tv_nsec / 1e6; }

static tg_popup_rect with(tg_popup_rect a, tg_popup_rect b) {
    if (a.x1 <= a.x0 || a.y1 <= a.y0) return b;
    if (b.x1 <= b.x0 || b.y1 <= b.y0) return a;
    return (tg_popup_rect){ a.x0 < b.x0 ? a.x0 : b.x0, a.y0 < b.y0 ? a.y0 : b.y0, a.x1 > b.x1 ? a.x1 : b.x1, a.y1 > b.y1 ? a.y1 : b.y1 };
}

/* Page `seq` is there: what it changed is noted, if it says so */
static void know(const tg_popup_hdr *h, uint32_t seq) {
    const uint32_t at = seq / 2 % KNOWN;
    if (g_known[at].seq == seq) return;
    const tg_popup_rect a = { h->dx0, h->dy0, h->dx1, h->dy1 };
    g_known[at].seq = tg_popup_end(h, seq) && a.x0 >= 0 && a.y0 >= 0 && a.x1 <= h->w && a.y1 <= h->h ? seq : 0;
    g_known[at].area = a;
}

/* What is new since page `had`. 0: nobody knows */
static int changed(uint32_t had, uint32_t seq, tg_popup_rect *out) {
    const uint32_t steps = (seq - had) / 2;
    *out = (tg_popup_rect){ 0, 0, 0, 0 };
    if (!had || steps >= KNOWN) return 0;
    for (uint32_t n = 0; n < steps; n++) {
        const uint32_t one = seq - 2 * n, at = one / 2 % KNOWN;
        if (g_known[at].seq != one) return 0;
        *out = with(*out, g_known[at].area);
    }
    return 1;
}

static void runs_of(const tg_popup_hdr *h, uint32_t seq) {
    tg_popup_rect area;
    const size_t size = (size_t)g_behind.n * sizeof *g_behind.rect;
    if (h->h != H || g_runs.n != g_behind.n || memcmp(g_runs.rect, g_behind.rect, size) || !changed(g_runs.seq, seq, &area)) area = (tg_popup_rect){ 0, 0, W, H };
    bh_forget(&g_runs.is, area.y0, area.y1);
    g_runs.seq = seq;
    g_runs.n = g_behind.n;
    memcpy(g_runs.rect, g_behind.rect, size);
}

/* Where the page `seq` with its buttons is not what is in picture i. 0: nobody knows, or it is nearly all of it */
static int differs(int i, const tg_popup_hdr *h, uint32_t seq, tg_popup_rect *out) {
    tg_popup_rect all;
    if (h->w != W || h->h != H || !changed(g_frame[i].seq, seq, &all)) return 0;
    for (int n = 0; n < g_frame[i].n || n < g_behind.n; n++) {          /* a button that has come, gone or moved: its old place, and its new one */
        const bh_rect *was = n < g_frame[i].n ? &g_frame[i].rect[n] : NULL, *is = n < g_behind.n ? &g_behind.rect[n] : NULL;
        if (was && is && !memcmp(was, is, sizeof *is)) continue;
        const bh_rect *const each[] = { was, is };
        for (int k = 0; k < 2; k++) if (each[k]) { const bh_part p = bh_seen(each[k]); all = with(all, (tg_popup_rect){ p.x0, p.y0, p.x1, p.y1 }); }
    }
    *out = all;
    return 1;
}

static void copy(uint32_t *to, const uint32_t *from, int x0, int x1) {
    if (x1 > x0) memcpy(to + x0, from + x0, (size_t)(x1 - x0) * 4);
}

/* Which buttons lie in row y, from left to right. How many */
static int in_row(int y, int *out) {
    int n = 0;
    for (int i = 0; i < g_behind.n; i++) {
        const bh_part k = bh_seen(&g_behind.rect[i]);
        if (y < k.y0 || y >= k.y1) continue;
        int at = n++;
        for (; at > 0 && bh_seen(&g_behind.rect[out[at - 1]]).x0 > k.x0; at--) out[at] = out[at - 1];
        out[at] = i;
    }
    return n;
}

/* The page into picture i, with the room below its buttons: all of `area`, and the buttons of `these` (a bit each) all over. Down to which row
 * something was drawn */
static int draw(int i, const tg_popup_hdr *h, tg_popup_rect area, unsigned these) {
    const uint32_t *from = tg_popup_pixels((tg_popup_hdr *)h);
    const int lays = h->w == W, overlap = lays && bh_overlap(&g_behind);        /* a page as wide as the screen: its rows are the screen's */
    int last = 0;
    for (int y = 0; y < h->h; y++) {
        const int in = y >= area.y0 && y < area.y1 && area.x1 > area.x0;
        int here[BH_RECTS];
        const int line = h->y + y, n = lays && (in || these) ? in_row(line, here) : 0;
        unsigned any = 0;
        for (int k = 0; k < n; k++) any |= these & 1u << here[k];
        if (!in && !any) continue;
        uint32_t *to = g_frame[i].px + (size_t)line * W + h->x, row[W];
        const uint32_t *own = from + (size_t)y * h->w;
        last = y + 1;
        if (overlap) {                      /* one lies on another: one after the other in all of the row */
            memcpy(row, own, sizeof row);
            bh_lay(&g_behind, row, line);
            memcpy(to, row, sizeof row);
            continue;
        }
        int x = area.x0;
        for (int k = 0; k < n; k++) {
            const bh_part p = bh_seen(&g_behind.rect[here[k]]);
            const int touched = in && p.x0 < area.x1 && p.x1 > area.x0;
            if (touched) { copy(to, own, x, p.x0); x = p.x1; }
            if (touched || these & 1u << here[k]) bh_button(&g_behind, here[k], line, own, to, &g_runs.is);
        }
        if (in) copy(to, own, x, area.x1);
    }
    return last;
}

/* The buttons in picture i, a bit each, that lie on another ground than the one of now */
static unsigned stale(int i) {
    unsigned all = 0;
    for (int k = 0; k < g_behind.n; k++) if (k >= g_frame[i].n || g_frame[i].ground[k] != g_behind.ground) all |= 1u << k;
    return all;
}
static int as_there(int i, uint32_t seq) {
    return g_frame[i].seq == seq && g_frame[i].n == g_behind.n && !memcmp(g_frame[i].rect, g_behind.rect, (size_t)g_behind.n * sizeof *g_behind.rect);
}

/* Page `seq` into picture i: what of it is not there yet, with the buttons of `these` if they are stale; the others stay so. Home may
 * draw the next page meanwhile. That one says where it is another one, and only there this one may be torn: so the picture counts as `seq`, and what
 * was laid stays good. 1: only a part had to be drawn */
static int fill(int i, const tg_popup_hdr *h, uint32_t seq, unsigned these) {
    tg_popup_rect area = { 0, 0, h->w, h->h };
    know(h, seq);
    const int parts = differs(i, h, seq, &area);
    these = !parts ? ~0u : stale(i) & these;
    if (these && bh_overlap(&g_behind)) these = ~0u;
    const double t = busy_ms();
    runs_of(h, seq);
    const int rows = draw(i, h, area, these);
    g_frame[i].rows = !parts ? H : rows > g_frame[i].rows ? rows : g_frame[i].rows;
    g_drawn.draw += busy_ms() - t;
    int laid = 0;
    for (int k = 0; k < g_behind.n; k++) {
        const bh_part p = bh_seen(&g_behind.rect[k]);
        laid += these >> k & 1 || (p.x0 < area.x1 && p.x1 > area.x0 && p.y0 < area.y1 && p.y1 > area.y0);
        if (these >> k & 1) g_frame[i].ground[k] = g_behind.ground;
    }
    if (g_press.frame < 0) g_press.laid += laid;
    g_frame[i].seq = seq;
    g_frame[i].of = g_behind.n ? g_behind.of : 0;
    g_frame[i].n = g_behind.n;
    memcpy(g_frame[i].rect, g_behind.rect, (size_t)g_behind.n * sizeof *g_behind.rect);
    return parts;
}

/* The popup's newest frame, if it is not `have` or lies on another ground, into a free picture: only what is not in that one already. Which
 * one, -1: none now */
static int next_frame(const tg_popup_hdr *h, uint32_t *have) {
    if (!page_there()) return -1;
    uint32_t seq = tg_popup_begin(h);
    if (!seq || seq == *have) return -1;
    const int i = take_free();
    if (i < 0) return -1;
    for (int n = 0; n < TORN && seq; n++) {         /* Home draws meanwhile: what that changes, or in the next round */
        const int parts = fill(i, h, seq, ~0u);
        if (tg_popup_end(h, seq)) {
            *have = seq;
            g_drawn.all++;
            g_drawn.parts += (unsigned)parts;
            return i;
        }
        seq = tg_popup_begin(h);
    }
    put_back(i);
    return -1;
}

/* Nobody waits: the picture that is not shown becomes as the one that is, so the next press finds only its own change to be drawn. First what the
 * page changed, then the buttons on another ground, one at a time: a press that comes now waits for one of these steps at most */
static void ahead(const tg_popup_hdr *h, uint32_t have) {
    const int i = page_there() ? free_within(0) : -1;
    if (i < 0) return;
    for (int there; tg_popup_begin(h) == have; g_drawn.ahead++) {
        const unsigned old = stale(i);
        if ((there = as_there(i, have)) && !old) break;
        fill(i, h, have, there ? old & -old : 0u);
    }
    put_back(i);
}

/* Home draws a page without the room all over. Looked at where no button lies, too */
static int opaque(int i) {
    static const int at[][2] = { { 0, 0 }, { W - 1, 0 }, { W / 2, H / 2 }, { W / 2, 150 }, { 0, H - 1 }, { W - 1, H - 1 } };
    for (size_t n = 0; n < sizeof at / sizeof *at; n++) if (g_frame[i].px[(size_t)at[n][1] * W + at[n][0]] >> 24 != 255) return 0;
    return 1;
}

static int show(void *disp, int i) {
    const double t = busy_ms();
    const int rows = g_frame[i].rows;               /* from the first row on: nobody has seen it begin elsewhere */
    if (!F.mem_sync_ext || rows == H || rows <= 0 || F.mem_sync_ext(g_frame[i].mem, 1, 0, (size_t)rows * STRIDE)) F.mem_sync(g_frame[i].mem, 1);
    g_frame[i].rows = 0;
    pthread_mutex_lock(&g_mu);
    g_on.last = i;
    pthread_mutex_unlock(&g_mu);
    g_drawn.sync += busy_ms() - t;
    g_drawn.syncs++;
    if (F.push_frame(disp, LAYER, g_frame[i].desc) == 0) return 0;
    put_back(i);
    return -1;
}

static int64_t now_ms(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1000LL + t.tv_nsec / 1000000; }

/* Once each: they are soft, or for a while they are not though Home asks for it */
static void tell_soft(int64_t now) {
    static int64_t first, since;
    static int soft, sharp;
    if (!first) first = now;
    since = g_behind.wanted && !g_behind.n ? (since ? since : now) : 0;
    if (g_behind.n && !soft++) say("soft behind %d buttons after %lld ms", g_behind.n, (long long)(now - first));
    if (since && now - since >= SHARP_MS && !sharp++) say("%d buttons stay sharp: %s", g_behind.wanted, g_behind.why);
}

/* Which picture of the room is on the panel behind the buttons, and since when */
static void seen_told(void) {
    pthread_mutex_lock(&g_mu);
    const int64_t of = g_on.of, at = g_on.at;
    pthread_mutex_unlock(&g_mu);
    if (at) bh_seen_at(&g_behind, of, at);
}

/* A page that was not there the last time: is it one that somebody waits for? */
static void press_found(uint32_t page) {
    static uint32_t looked;
    if (!page || page == looked) return;
    looked = page;
    tm_page is;
    if (!tm_read(TIMES, page, &is)) return;
    pthread_mutex_lock(&g_mu);
    g_press = (__typeof__(g_press)){ .is = is, .found = tm_us(), .frame = -1 };
    pthread_mutex_unlock(&g_mu);
}

/* Picture i is about to be given to the display, with the page `page` in it: the one before may come back at once */
static void press_shows(int i, uint32_t page) {
    pthread_mutex_lock(&g_mu);
    if (g_press.is.page && g_press.frame < 0 && page == g_press.is.page) { g_press.frame = i; g_press.pushed = tm_us(); }
    pthread_mutex_unlock(&g_mu);
}

/* One line for each, once it is seen */
static void press_told(void) {
    pthread_mutex_lock(&g_mu);
    const __typeof__(g_press) p = g_press;
    const int64_t least = g_given.least;
    if (p.seen) g_press = (__typeof__(g_press)){ .frame = -1 };
    pthread_mutex_unlock(&g_mu);
    if (!p.seen) return;
    const double begun = (double)(p.pushed - p.found - p.blur - p.mix) / 1e3;
    say("press: page %u: %.1f ms until Home had it, %.1f until it drew, %.1f drawn, %.1f until found, %.1f blurred, %.1f mixed (%d times), %.1f else, %.1f until seen: %.1f in all; %d px behind %d buttons, front camera; pictures %.1f ms apart at least; %d buttons laid",
        p.is.page, (double)(p.is.read - p.is.pressed) / 1e3, (double)(p.is.draws - p.is.read) / 1e3, (double)(p.is.drawn - p.is.draws) / 1e3, (double)(p.found - p.is.drawn) / 1e3,
        (double)p.blur / 1e3, (double)p.mix / 1e3, p.tries, begun, (double)(p.seen - p.pushed) / 1e3, (double)(p.seen - p.is.pressed) / 1e3, g_behind.n ? g_behind.px : 0, g_behind.n, (double)least / 1e3, p.laid);
}

/* The number of Home's newest page, as its file says: the kernel wakes us up on that */
static uint32_t page_number(void) { return g_page.map ? __atomic_load_n(&((const tg_popup_hdr *)g_page.map)->seq, __ATOMIC_ACQUIRE) : 0; }
/* `ms` at most, or until it is no longer `seen` */
static void page_wait(uint32_t seen, int ms) {
    if (g_page.map) tg_popup_wait(g_page.map, seen, ms);
    else usleep((useconds_t)ms * 1000);
}

static const char OTHER[] = "Home's page is another one";

/* Until something ends it. What. lock: over.lock, not held yet */
static const char *hold(void *disp, const tg_popup_hdr *h, uint32_t have, pid_t home, int lock) {
    enum { COVERS, OVER, LEAVES } is = COVERS;
    const int64_t began = now_ms();
    int failed = 0, clear = 0;
    int64_t looked = 0, fresh = 0, shown_at = 0, layers_at = 0, over_at = 0, left_at = 0, plain_at = 0, lost = 0;     /* plain_at: an opaque page is shown since then */
    layers_t l = { 0 };
    uint32_t raw = 0;
    for (const char *why; ; page_wait(raw, bh_hurries(&g_behind, now_ms()) ? HURRY_MS : LOOK_MS)) {
        raw = page_number();
        alarm(HANGS_S);
        if (now_ms() - layers_at >= LOOK_MS - HURRY_MS / 2) {
            l = look();
            layers_at = now_ms();
        }
        if ((why = ends(home)) || (is != LEAVES && !g_leave && (why = gone(&l, is == OVER)))) return why;
        const int64_t now = now_ms();
        if (g_leave && is != LEAVES) {
            plain_at = is == COVERS ? now - SEEN_MS : 0;
            left_at = now;
            is = LEAVES;
        }
        if (is == LEAVES) {
            if (lock >= 0 && ((plain_at && now - plain_at >= SEEN_MS) || now - left_at >= OPAQUE_MS)) {
                close(lock);                    /* core.display closes the view */
                lock = -1;
            }
            if (lock < 0 && !l.screen.taken) {
                say("covered DJI's small picture until it had gone: %lld ms%s", (long long)(now - left_at), g_receiver ? ", for a receiver" : "");
                return "asked to leave";
            }
            if (now - left_at >= (g_receiver ? RECEIVER_MS : LEAVES_MS)) return "asked to leave, and the view stays";
        } else if (is == COVERS && l.cameras.on) {
            if (flock(lock, LOCK_EX | LOCK_NB)) {           /* somebody may just be looking */
                if (now - began >= BUSY_MS) return "another one holds over.lock";
            } else {
                is = OVER;
                over_at = now;
                say("shown after %lld ms", (long long)(now - began));
            }
        }
        if (is == OVER && !clear) clear = !l.screen.taken || l.screen.alpha == 0 || now - over_at >= CLEAR_MS;
        if (page_is_another(&lost, now) && is != LEAVES) return OTHER;
        if (lost) continue;                                 /* what is shown stays until then, or until Home's lock is free */
        if (h->magic != TG_POPUP_MAGIC) return "Home's frames are somewhere else now";
        const uint32_t page = tg_popup_begin(h);
        press_told();
        seen_told();
        press_found(page);
        if (page != have || now - looked >= BEHIND_MS || bh_newer(&g_behind)) {
            looked = now;
            /* a page is waited for: it lies on the ground of now. But not for long: pages may come one after the other, and the room goes on */
            const int hurries = page != have && now - fresh < BEHIND_MS;
            if (!hurries) fresh = now;
            const double t = busy_ms();
            const int64_t at = tm_us();
            g_behind.beside = access(BESIDE, F_OK) == 0;
            const int other = bh_look(&g_behind, RUN "/display/buttons", RUN "/display/room_small", page, looked, hurries);
            const double took = busy_ms() - t;
            g_drawn.blur += took;
            if (g_press.frame < 0) g_press.blur += tm_us() - at;
            g_drawn.blurs++;
            if (other && g_behind.n) {
                g_drawn.grounds++;
                g_drawn.soft += took;
                g_drawn.px = g_behind.px;
                g_drawn.n = g_behind.n;
                g_drawn.area = 0;
                for (int k = 0; k < g_behind.n; k++) { const bh_part s = bh_seen(&g_behind.rect[k]); g_drawn.area += (s.x1 - s.x0) * (s.y1 - s.y0); }
            }
            if (other) have = 0;                            /* the same frame again */
            if (is == OVER) tell_soft(looked);
        }
        const uint32_t had = have;
        const int64_t at = tm_us();
        const int i = next_frame(h, &have);
        if (i < 0) {
            /* not while the room moves, or pages follow each other: all of it would be done twice */
            if (is == OVER && clear && have && now - shown_at >= CALM_MS && now - g_behind.drawn_at >= RESTS_MS) ahead(h, have);
            continue;
        }
        if (g_press.frame < 0) { g_press.mix += tm_us() - at; g_press.tries++; }
        if (is == OVER && have != page) {                   /* it came just now: its buttons were not looked at. Be it that there were none */
            put_back(i);
            have = had;
            continue;
        }
        const int plain = opaque(i);
        if (!plain && !(is == OVER && clear)) {             /* DJI's screen would be seen through it. Looked at again */
            put_back(i);
            have = had;
            continue;
        }
        press_shows(i, have);
        failed = show(disp, i) ? failed + 1 : 0;
        if (failed) have = 0;
        else shown_at = now_ms();
        if (!failed && is == LEAVES && plain && !plain_at) plain_at = shown_at;
        if (failed > 10) return "the layer takes no picture";
    }
}

/* Until DJI's view is open, for as long as Home wants it: nobody may wear the goggles. The memory for the pictures is taken when the view
 * begins to open, or DJI's own screen goes. NULL: the layer may be taken, and `first` is to be shown */
static const char *await(pid_t home, void **disp, const tg_popup_hdr **h, uint32_t *have, int *first) {
    const int64_t began = now_ms();
    int ready = 0;
    int64_t busy = 0, lost = 0;
    for (const char *why; ; usleep(ready || now_ms() - began < SOON_MS ? LOOK_MS * 500 : LOOK_MS * 2500)) {
        alarm(BEGINS_S);
        if ((why = ends(home))) return why;
        if (g_leave) return "asked to end";
        const layers_t l = look();
        const int open = access(RUN "/display/cameras", F_OK) == 0;
        if (!ready && (open || (l.screen.known && !l.screen.taken))) {
            if (!(*h = popup())) return "Home shows nothing";
            if (frames()) return "no pictures";
            uint32_t zero = 0;
            void *dev = NULL;
            if (F.device_open("/dev/dji_display", &zero, &dev) || F.display_open(dev, disp, 0)) return "the display does not open";
            ready = 1;
        }
        if (ready && page_is_another(&lost, now_ms())) return OTHER;
        if (!open || !(l.cameras.on || (l.cameras.taken && l.screen.taken))) continue;
        if (!l.ours.known || l.ours.taken || l.ours.on) {
            if (!busy) busy = now_ms();
            if (now_ms() - busy >= BUSY_MS) return "layer 6 is in use, or not known";
            continue;
        }
        /* nothing drawn yet, or just now: again */
        if (*first < 0) *first = next_frame(*h, have);
        if (*first < 0) continue;
        if (l.cameras.on || opaque(*first)) return NULL;
        put_back(*first);
        *first = -1;
        *have = 0;
    }
}

int main(void) {
    const pid_t home = getppid();
    never_wait_for_the_log();
    const int stops[] = { SIGINT, SIGTERM, SIGHUP, SIGPIPE };
    for (size_t i = 0; i < sizeof stops / sizeof *stops; i++) signal(stops[i], on_stop);
    signal(SIGUSR1, on_leave);
    signal(SIGUSR2, on_leave);
    signal(SIGALRM, SIG_DFL);
    alarm(BEGINS_S);
    const int lock = open(RUN "/display/over.lock", O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    if (lock < 0) { say("over.lock: %s", strerror(errno)); return 1; }
    const tg_popup_hdr *h = NULL;
    void *disp = NULL;
    uint32_t have = 0;
    int first = -1;
    int r;
    if ((r = freed_begins())) { say("no condition: %s", strerror(r)); return 1; }
    if (load()) return 1;
    const char *why = await(home, &disp, &h, &have, &first);
    if (why) { say("not begun: %s", why); return g_stop || g_leave ? 0 : 1; }
    int8_t ours = LAYER;
    if ((r = F.aquire_plane(disp, ACQUIRE_MODE, &ours))) { say("layer 6 was refused: %d", r); return 1; }
    blend_t b = { .enable = 1, .order = 2 };        /* each pixel its own; the cameras are at 0, DJI's screen at 1 */
    why = "layer 6 does not take the picture";
    if (ours == LAYER && !F.blending_set(disp, ours, &b) && !F.register_frame_cycle_callback(disp, ours, on_pop, NULL) && !show(disp, first))
        why = hold(disp, h, have, home, lock);
    r = F.release_plane(disp, ours);
    say("layer given back (%d): %s", r, why);
    say("pages drawn: %u, %u of them only a part; %u ahead", g_drawn.all, g_drawn.parts, g_drawn.ahead);
    const unsigned looks = g_drawn.blurs ? g_drawn.blurs : 1, all = g_drawn.all ? g_drawn.all : 1, syncs = g_drawn.syncs ? g_drawn.syncs : 1;
    const unsigned grounds = g_drawn.grounds ? g_drawn.grounds : 1;
    say("processor: at the end %d px behind %d buttons, %d of 100 of the screen, front camera; %u blurred, %.2f ms each", g_drawn.px, g_drawn.n, g_drawn.area / (W * H / 100), g_drawn.grounds, g_drawn.soft / grounds);
    say("processor: %u looks behind the buttons %.2f ms each, a page drawn %.2f, brought out %.2f%s", g_drawn.blurs, g_drawn.blur / looks, g_drawn.draw / all, g_drawn.sync / syncs, F.mem_sync_ext ? "" : " (always all of it)");
    _exit(r ? 1 : 0);       /* the memory goes with the program: freeing it here crashes in the display library (lib/ui/ui.c) */
}
