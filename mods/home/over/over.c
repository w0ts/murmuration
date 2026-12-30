/* home_over: Home's page over DJI's cameras, on a layer of its own.
 *
 * In DJI's camera view its whole screen, and with it a popup, is small. So this program shows the popup's frames (tg_popup.h) on
 * display layer 6, which is free in that view, and holds the lock of run/display/over.lock meanwhile: core.display then keeps
 * DJI's screen empty. Buttons, drawing and the sign of life stay the popup's. Tried on the goggles, 2026-12-28 (layer6).
 * The room behind Home's buttons can be soft: behind.h.
 *
 * Home starts it when it asks for the view, and it waits for that. DJI's small screen is not to be seen while the view opens and closes
 * (the kernel's log of 2026-12-29: for 1.1 s before our page, for 0.2 to 0.4 s after it). So the page covers it, as it is without the
 * room, all of it opaque:
 *
 *   - as soon as DJI's screen has its place in the view (layer 5), 160 ms or more before it is seen there. The lock follows with the
 *     cameras' first picture, and what Home then draws see-through waits until DJI's screen is clear;
 *   - SIGUSR1: Home wants the view to close. The lock goes once its next page, an opaque one, is shown. The layer goes when DJI's
 *     screen has left the view. dji_arhome begins anew 100 ms after that, at the soonest.
 *
 * Else it ends at the latest 20 ms after one of these: Home has ended or asks it to (SIGTERM); the popup is closed; DJI's cameras are
 * off (layer 4); run/display/cameras has gone (a DJI aircraft, another picture). It takes the layer only while it is free, the kernel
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

#ifndef PLANES
#define PLANES "/proc/display/plane"
#define HEAP UI_CANVAS_HEAP
#define RUN TG_PATH_RUN
#endif
enum { W = 1920, H = 1080, STRIDE = W * 4, SIZE = STRIDE * H, LAYER = 6, SCREEN = 5, CAMERAS = 4, ACQUIRE_MODE = 6, LOOK_MS = 20, BEHIND_MS = 80, SHARP_MS = 3000, HANGS_S = 2, BEGINS_S = 6, CLEAR_MS = 600, OPAQUE_MS = 300, SEEN_MS = 40, LEAVES_MS = 1200, BUSY_MS = 2000, SOON_MS = 3000, FRAMES = 2, TORN = 5 };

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
    int (*display_open)(void *, void **, uint8_t);
    int (*aquire_plane)(void *, uint8_t, int8_t *);
    int (*release_plane)(void *, int8_t);
    int (*register_frame_cycle_callback)(void *, int8_t, pop_cb_t, void *);
    int (*push_frame)(void *, int8_t, void *);
    int (*blending_set)(void *, int8_t, void *);
} F;

static struct { void *desc, *mem; uint32_t *px; int busy; } g_frame[FRAMES];     /* busy: the display has it */
static bh_t g_behind;
static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static volatile sig_atomic_t g_stop, g_leave;
static void on_stop(int s) { (void)s; g_stop = 1; }
static void on_leave(int s) { (void)s; g_leave = 1; }

/* Home's output, which is the log */
__attribute__((format(printf, 1, 2))) static void say(const char *f, ...) {
    va_list a;
    va_start(a, f);
    fputs("over: ", stderr);
    vfprintf(stderr, f, a);
    fputc('\n', stderr);
    va_end(a);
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

static const tg_popup_hdr *popup(void) {
    struct stat st;
    const int fd = open(RUN "/" TG_FILE_POPUP, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return NULL;
    void *m = MAP_FAILED;
    if (fstat(fd, &st) == 0 && st.st_size >= (off_t)sizeof(tg_popup_hdr)) m = mmap(NULL, (size_t)st.st_size, PROT_READ, MAP_SHARED, fd, 0);
    close(fd);
    if (m == MAP_FAILED) return NULL;
    const tg_popup_hdr *h = m;
    if (h->magic == TG_POPUP_MAGIC_VIDEO) {         /* Home has given us what its frames lie in */
        const char *fd = getenv(TG_POPVIDEO_ENV);
        size_t len;
        h = fd ? tg_popvideo_map(atoi(fd), h, &len) : NULL;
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
    pthread_mutex_lock(&g_mu);
    for (int i = 0; i < FRAMES; i++) if (g_frame[i].desc == frame) g_frame[i].busy = 0;
    pthread_mutex_unlock(&g_mu);
    return 0;
}

static int take_free(void) {
    int at = -1;
    pthread_mutex_lock(&g_mu);
    for (int i = 0; i < FRAMES && at < 0; i++) if (!g_frame[i].busy) at = i;
    if (at >= 0) g_frame[at].busy = 1;
    pthread_mutex_unlock(&g_mu);
    return at;
}

static void put_back(int i) {
    pthread_mutex_lock(&g_mu);
    g_frame[i].busy = 0;
    pthread_mutex_unlock(&g_mu);
}

/* The popup's newest frame, if it is not `have`, into a free picture. Which one, -1: none now. Each picture is copied whole
 * (5 ms measured): it may be two frames old. */
static int next_frame(const tg_popup_hdr *h, uint32_t *have) {
    uint32_t seq = tg_popup_begin(h);
    if (!seq || seq == *have) return -1;
    const int i = take_free();
    if (i < 0) return -1;
    for (int n = 0; n < TORN; n++) {                /* Home draws meanwhile: again, or in the next round */
        const uint32_t *from = tg_popup_pixels((tg_popup_hdr *)h);
        for (int y = 0; y < h->h; y++) {
            uint32_t row[W];
            uint32_t *to = g_frame[i].px + (size_t)(h->y + y) * W + h->x;
            memcpy(row, from + (size_t)y * h->w, (size_t)h->w * 4);
            if (h->w == W) bh_lay(&g_behind, row, h->y + y);
            memcpy(to, row, (size_t)h->w * 4);
        }
        if (tg_popup_end(h, seq)) { *have = seq; return i; }
        usleep(2000);
        if (!(seq = tg_popup_begin(h))) break;
    }
    put_back(i);
    return -1;
}

/* Home draws a page without the room all over. Looked at where no button lies, too */
static int opaque(int i) {
    static const int at[][2] = { { 0, 0 }, { W - 1, 0 }, { W / 2, H / 2 }, { W / 2, 150 }, { 0, H - 1 }, { W - 1, H - 1 } };
    for (size_t n = 0; n < sizeof at / sizeof *at; n++) if (g_frame[i].px[(size_t)at[n][1] * W + at[n][0]] >> 24 != 255) return 0;
    return 1;
}

static int show(void *disp, int i) {
    F.mem_sync(g_frame[i].mem, 1);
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

/* Until something ends it. What. lock: over.lock, not held yet */
static const char *hold(void *disp, const tg_popup_hdr *h, uint32_t have, pid_t home, int lock) {
    enum { COVERS, OVER, LEAVES } is = COVERS;
    const int64_t began = now_ms();
    int failed = 0, clear = 0;
    int64_t looked = 0, over_at = 0, left_at = 0, plain_at = 0;     /* plain_at: an opaque page is shown since then */
    for (const char *why; ; usleep(LOOK_MS * 1000)) {
        alarm(HANGS_S);
        const layers_t l = look();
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
            if (lock < 0 && !l.screen.taken) return "asked to leave";
            if (now - left_at >= LEAVES_MS) return "asked to leave, and the view stays";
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
        if (h->magic != TG_POPUP_MAGIC) return "Home's frames are somewhere else now";
        if (tg_popup_begin(h) != have || now - looked >= BEHIND_MS) {
            looked = now;
            if (bh_look(&g_behind, RUN "/display/buttons", RUN "/display/room_small", looked)) have = 0;     /* the same frame again */
            if (is == OVER) tell_soft(looked);
        }
        const uint32_t had = have;
        const int i = next_frame(h, &have);
        if (i < 0) continue;
        const int plain = opaque(i);
        if (!plain && !(is == OVER && clear)) {             /* DJI's screen would be seen through it. Looked at again */
            put_back(i);
            have = had;
            continue;
        }
        failed = show(disp, i) ? failed + 1 : 0;
        if (failed) have = 0;
        else if (is == LEAVES && plain && !plain_at) plain_at = now_ms();
        if (failed > 10) return "the layer takes no picture";
    }
}

/* Until DJI's view is open, for as long as Home wants it: nobody may wear the goggles. The memory for the pictures is taken when the view
 * begins to open, or DJI's own screen goes. NULL: the layer may be taken, and `first` is to be shown */
static const char *await(pid_t home, void **disp, const tg_popup_hdr **h, uint32_t *have, int *first) {
    const int64_t began = now_ms();
    int ready = 0;
    int64_t busy = 0;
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
    const int stops[] = { SIGINT, SIGTERM, SIGHUP, SIGPIPE };
    for (size_t i = 0; i < sizeof stops / sizeof *stops; i++) signal(stops[i], on_stop);
    signal(SIGUSR1, on_leave);
    signal(SIGALRM, SIG_DFL);
    alarm(BEGINS_S);
    const int lock = open(RUN "/display/over.lock", O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    if (lock < 0) { say("over.lock: %s", strerror(errno)); return 1; }
    const tg_popup_hdr *h = NULL;
    void *disp = NULL;
    uint32_t have = 0;
    int first = -1;
    if (load()) return 1;
    const char *why = await(home, &disp, &h, &have, &first);
    if (why) { say("not begun: %s", why); return g_stop || g_leave ? 0 : 1; }
    int8_t ours = LAYER;
    int r;
    if ((r = F.aquire_plane(disp, ACQUIRE_MODE, &ours))) { say("layer 6 was refused: %d", r); return 1; }
    blend_t b = { .enable = 1, .order = 2 };        /* each pixel its own; the cameras are at 0, DJI's screen at 1 */
    why = "layer 6 does not take the picture";
    if (ours == LAYER && !F.blending_set(disp, ours, &b) && !F.register_frame_cycle_callback(disp, ours, on_pop, NULL) && !show(disp, first))
        why = hold(disp, h, have, home, lock);
    r = F.release_plane(disp, ours);
    say("layer given back (%d): %s", r, why);
    _exit(r ? 1 : 0);       /* the memory goes with the program: freeing it here crashes in the display library (lib/ui/ui.c) */
}
