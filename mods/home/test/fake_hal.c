/* DJI's two libraries, made up: a decoder with a thread of its own that needs a free picture for each encoded one, and a display
 * with 100 refreshes a second that shows the newest picture and says nothing of those it left out. Every breach of what is known
 * of the real ones ends the program. FAKE_LOG: what was shown. FAKE_REFUSES: this function fails. FAKE_REFS: pictures the decoder keeps.
 * FAKE_LINES: what is cut off at the bottom counted too.
 * FAKE_ROOM: so many pieces of memory there are. FAKE_MOST: with more pictures the decoder does not start.
 * FAKE_HANGS: the plane is never given back.
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "hal.h"

enum { MANY = 32 };
#define MUST(x) do { if (!(x)) { fprintf(stderr, "fake: broken: %s\n", #x); abort(); } } while (0)

static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
static vdec_open_cfg cfg;
static vdec_pool *pool;
static void *frames[MANY], *strms[MANY], *queue[MANY], *on_panel;
static int nframes, nstrms, nqueue, plane_taken, stops;
static shown_cb shown;
static FILE *list;
static __thread int in_callback;

static int refuses(const char *f) { const char *s = getenv("FAKE_REFUSES"); return s && !strcmp(s, f) ? -1 : 0; }
static int has(void **l, int n, const void *p) { for (int i = 0; i < n; i++) if (l[i] == p) return 1; return 0; }
static size_t last_memory;
static void *shift(void **l, int *n) { void *p = l[0]; memmove(l, l + 1, (size_t)--*n * sizeof *l); return p; }

static void *decoder(void *a) {
    const int refs = getenv("FAKE_REFS") ? atoi(getenv("FAKE_REFS")) : 1;
    for (;; usleep(4000)) {
        pthread_mutex_lock(&mu);
        void *s = nstrms && nframes > refs - 1 ? shift(strms, &nstrms) : NULL, *f = s ? shift(frames, &nframes) : NULL;
        pthread_mutex_unlock(&mu);
        if (!s) continue;
        const uint8_t *d = *(uint8_t **)PTR(s, STRM_MEM);
        MUST(U32(s, STRM_LEN) > 4 && !d[0] && !d[1] && !d[2] && d[3] == 1);
        MUST(U64(f, FRM_PTS) == 0 && U32(f, FRM_VALID_A) == 0);
        U64(f, FRM_PTS) = U64(s, STRM_PTS);
        if (getenv("FAKE_LINES")) MUST(last_memory >= U32(f, FRM_STRIDE) * (size_t)atoi(getenv("FAKE_LINES")) * 3 / 2);     /* the decoder writes that many */
        const int damaged = U64(s, STRM_PTS) % 17 == 0;
        U32(f, FRM_VALID_A) = damaged ? 0 : 1;
        U32(f, FRM_VALID_B) = damaged ? 0 : 1;
        in_callback = 1;
        cfg.strm_empty(cfg.user[0], s);
        cfg.frame_full(cfg.user[0], f);
        in_callback = 0;
    }
    return a;
}

static void *display(void *a) {
    for (;; usleep(10000)) {
        pthread_mutex_lock(&mu);
        void *old = on_panel, *now = nqueue ? queue[nqueue - 1] : NULL;
        if (now) { on_panel = now; nqueue = 0; if (list) { fprintf(list, "%llu\n", (unsigned long long)U64(now, FRM_PTS)); fflush(list); } }
        const shown_cb cb = shown;
        pthread_mutex_unlock(&mu);
        in_callback = 1;
        if (now && old && cb) cb(NULL, PLANE_VIDEO0, old, NULL);
        in_callback = 0;
    }
    return a;
}

int duss_hal_initialize(hal_dev *t) { MUST(!strcmp(t[0].name, "/dev/vdec0") && t[0].attach && t[2].detach && !t[3].name); return refuses("initialize"); }
int duss_hal_device_open(const char *name, void *c, void **h) {
    pthread_t t;
    *h = (void *)name;
    if (refuses(name)) return -1;
    if (!strcmp(name, "/dev/vdec0")) { memcpy(&cfg, c, sizeof cfg); MUST(cfg.one == 1 && cfg.frame_full); }
    if (!strcmp(name, "/dev/dji_display")) { const char *p = getenv("FAKE_LOG"); list = p ? fopen(p, "w") : NULL; pthread_create(&t, NULL, display, NULL); }
    return 0;
}
int duss_hal_device_start(void *h, void *c) {
    pthread_t t;
    if (strcmp(h, "/dev/vdec0")) return 0;
    pool = ((vdec_start_cfg *)c)->pool;
    MUST(pool->nframes >= 4 && pool->nstrm == 4);
    if (getenv("FAKE_MOST") && pool->nframes > (uint32_t)atoi(getenv("FAKE_MOST"))) return -1;
    pthread_create(&t, NULL, decoder, NULL);
    return refuses("start");
}
int duss_hal_device_close(void *h) { MUST(!strcmp(h, "/dev/dji_display") && !plane_taken); stops++; return 0; }
int duss_hal_mem_alloc(void *ion, void **mem, uint32_t size, uint32_t al, uint32_t a, uint32_t b) {
    (void)a; (void)b;
    static int pieces;
    MUST(ion && al == 0x80);
    if (getenv("FAKE_ROOM") && ++pieces > atoi(getenv("FAKE_ROOM"))) return -1;
    void **m = malloc(sizeof *m);
    *m = malloc(size);
    *mem = m;
    last_memory = size;                     /* the pictures come after the inputs */
    return refuses("mem_alloc");
}
int duss_hal_mem_map(void *mem, void **va) { *va = *(void **)mem; return 0; }
int fake_decstrm(void *v, void *req) {
    void **r = req;
    MUST(v && !in_callback && !r[0] != !r[1]);
    pthread_mutex_lock(&mu);
    if (r[0]) { MUST(!has(frames, nframes, r[0]) && !has(queue, nqueue, r[0]) && r[0] != on_panel && has(pool->frames, (int)pool->nframes, r[0])); frames[nframes++] = r[0]; }
    else { MUST(!has(strms, nstrms, r[1]) && nstrms < 4); strms[nstrms++] = r[1]; }
    pthread_mutex_unlock(&mu);
    return 0;
}
int duss_hal_display_open(void *dev, void **d, uint8_t vop) { MUST(dev && !vop); *d = "display"; return refuses("display_open"); }
int duss_hal_display_close(void *dev, void **d) { MUST(dev && *d && !plane_taken); return 0; }
int duss_hal_display_aquire_plane(void *d, uint8_t mode, int8_t *p) { MUST(d && mode == 6 && *p == 4); if (refuses("plane")) return -1; plane_taken = 1; return 0; }
int duss_hal_display_release_plane(void *d, int8_t p) { MUST(d && p == 4 && plane_taken); while (getenv("FAKE_HANGS")) sleep(1); plane_taken = 0; return 0; }
int duss_hal_display_register_frame_cycle_callback(void *d, int8_t p, shown_cb cb, void *u) { MUST(d && p == 4 && !u); shown = cb; return 0; }
static int left, top;
int duss_hal_display_plane_blending_set(void *d, int8_t p, void *c) { const disp_blend *b = c; MUST(d && p == 4 && b->enable); left = b->hoffset; top = b->voffset; return 0; }
int duss_hal_display_push_frame(void *d, int8_t p, void *f) {
    MUST(d && p == 4 && plane_taken && !in_callback);
    MUST(left == ((1920 - (int)U32(f, FRM_W)) / 2 & ~1) && top == ((1080 - (int)U32(f, FRM_H)) / 2 & ~1));
    pthread_mutex_lock(&mu);
    MUST(nqueue < 6 && !has(frames, nframes, f) && !has(queue, nqueue, f) && f != on_panel && U32(f, FRM_VALID_A));
    queue[nqueue++] = f;
    pthread_mutex_unlock(&mu);
    return 0;
}
/* The 2D engine writes all of `out`. FAKE_2D: it fails after so many; less than 0: it does not come back */
int duss_hal_2d_device_open(void *c, void **dev) { *dev = "2d"; return !c || refuses("/dev/dji_c2d"); }
int duss_hal_2d_create_instance(void *dev, const uint8_t *c, void **inst) { MUST(dev && !c[0] && c[1] == 1 && c[2] == 1); *inst = "one"; return 0; }
int duss_hal_2d_draw(void *inst, void *job) {
    static int n;
    const int last = getenv("FAKE_2D") ? atoi(getenv("FAKE_2D")) : 1 << 30;
    void *from = PTR(job, 0x38), *to = PTR(job, 0xc0);
    const uint32_t w = U32(job, 0x84), h = U32(job, 0x88), stride = U32(to, FRM_STRIDE);
    MUST(inst && !in_callback && U32(job, 0) == 0 && U32(job, 4) == 0x100 && U32(job, 8) == 0 && U32(job, 0x78) == 2 && U32(job, 0x8c) == 2 && U32(job, 0xb8) == 1);
    MUST(!U32(job, 0x7c) && !U32(job, 0x80) && w == U32(to, FRM_W) && h == U32(to, FRM_H) && !(w % 16) && !(h % 2) && w >= U32(from, FRM_W));
    pthread_mutex_lock(&mu);
    MUST(!has(frames, nframes, from) && !has(queue, nqueue, to) && to != on_panel);
    pthread_mutex_unlock(&mu);
    memset(*(void **)PTR(to, FRM_MEM), 1, stride * (size_t)h * 3 / 2);
    if (!n++) fprintf(stderr, "fake: 2D %ux%u\n", w, h);
    if (last < 0 && n > -last) for (;;) sleep(1);
    usleep(2400);
    return last >= 0 && n > last ? -5 : 0;
}
#define UNUSED(n) int n(void) { return 0; }
UNUSED(duss_hal_attach_ion_mem) UNUSED(duss_hal_detach_ion_mem) UNUSED(duss_hal_attach_disp) UNUSED(duss_hal_detach_disp)
