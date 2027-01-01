/*
 * duml_stub.c — a stand-in for DJI's libduml_hal.so and libduml_vcodec.so (with -DVCODEC), as far as service/video_out.c and video_dec.c use them:
 * memory that can be handed to another process, decoders that paint a picture in the colour their input ends with, a display with a refresh, and the
 * 2D engine. It ends the process at what is known to take the goggles down: decoders in two processes at a time.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#define _GNU_SOURCE
#include <fcntl.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/mman.h>
#include <unistd.h>

#include "video_hal.h"

typedef struct { int (*decstrm)(void *, void **); } any_dev;

#ifdef VCODEC
int duss_hal_vdec_decstrm(void *h, void **req) { return ((any_dev *)h)->decstrm(h, req); }
int duss_hal_attach_vdec(void) { return 0; }
int duss_hal_detach_vdec(void) { return 0; }
#else

typedef struct { int fd; uint32_t size; uint8_t *va; } mem_t;

#define Q 64
typedef struct {
    any_dev dev;
    vdec_open_cfg_t cfg;
    void *strm[Q], *frame[Q];
    unsigned sn, fn;
    pthread_mutex_t mu;
    pthread_cond_t cv;
} dec_t;

static uint8_t *va_of(void *frame) { return ((mem_t *)PTR(frame, FRM_MEM))->va; }

int duss_hal_attach_ion_mem(void) { return 0; }
int duss_hal_detach_ion_mem(void) { return 0; }
int duss_hal_attach_disp(void) { return 0; }
int duss_hal_detach_disp(void) { return 0; }
static char g_names[8][32];
int duss_hal_initialize(hal_dev_t *d) {
    for (int i = 0; d[i].name; i++) snprintf(g_names[i], sizeof g_names[i], "%s", d[i].name);
    return 0;
}

/* ---- memory ---- */
int duss_hal_mem_alloc(void *ion, void **mem, uint32_t size, uint32_t align, uint32_t a, uint32_t b) {
    (void)ion; (void)align; (void)a; (void)b;
    mem_t *m = calloc(1, sizeof *m);
    m->fd = memfd_create("ion", MFD_CLOEXEC);
    m->size = size;
    if (m->fd < 0 || ftruncate(m->fd, size) != 0) return -1;
    m->va = mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_SHARED, m->fd, 0);
    *mem = m;
    return 0;
}
int duss_hal_mem_map(void *mem, void **va) { *va = ((mem_t *)mem)->va; return 0; }
int duss_hal_mem_get_fd(void *mem, int *fd) { *fd = ((mem_t *)mem)->fd; return 0; }
int duss_hal_mem_import_fd(void *ion, void **mem, int fd) {
    (void)ion;
    mem_t *m = calloc(1, sizeof *m);
    m->fd = fd;
    m->size = (uint32_t)lseek(fd, 0, SEEK_END);
    m->va = mmap(NULL, m->size, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    *mem = m;
    return m->va == MAP_FAILED;
}

/* ---- decoders ---- */
static void *decode(void *arg) {
    dec_t *d = arg;
    for (;;) {
        pthread_mutex_lock(&d->mu);
        while (!d->sn || !d->fn) pthread_cond_wait(&d->cv, &d->mu);
        void *s = d->strm[0], *f = d->frame[0];
        memmove(d->strm, d->strm + 1, --d->sn * sizeof s);
        memmove(d->frame, d->frame + 1, --d->fn * sizeof f);
        pthread_mutex_unlock(&d->mu);
        const uint8_t *in = ((mem_t *)PTR(s, STRM_MEM))->va, colour = in[U32(s, STRM_LEN) - 1u];
        if (colour == 255u) _exit(3); /* a crash */
        const size_t luma = (size_t)U32(f, FRM_STRIDE) * U32(f, FRM_H);
        if (luma > ((mem_t *)PTR(f, FRM_MEM))->size) abort();
        memset(va_of(f), colour, luma);
        U32(f, FRM_VALID_A) = (uint32_t)luma;
        U32(f, FRM_VALID_B) = (uint32_t)(luma / 2u);
        U64(f, FRM_PTS) = U64(s, STRM_PTS);
        int (*cb)(void *, void *);
        memcpy(&cb, &d->cfg.strm_empty_cb, sizeof cb);
        cb(d->cfg.user[0], s);
        memcpy(&cb, &d->cfg.frame_full_cb, sizeof cb);
        cb(d->cfg.user[0], f);
    }
    return NULL;
}
static int dec_strm(void *h, void **req) {
    dec_t *d = h;
    pthread_mutex_lock(&d->mu);
    for (unsigned i = 0; req[0] && i < d->fn; i++)
        if (d->frame[i] == req[0]) abort(); /* given twice */
    if (req[0]) d->frame[d->fn++] = req[0];
    if (req[1]) d->strm[d->sn++] = req[1];
    if (d->fn > Q / 2 || d->sn > Q / 2) abort();
    pthread_cond_signal(&d->cv);
    pthread_mutex_unlock(&d->mu);
    return 0;
}

static any_dev g_other;
int duss_hal_device_open(const char *name, void *cfg, void **h) {
    int known = 0;
    for (int i = 0; i < 8; i++) known |= !strcmp(g_names[i], name);
    if (!known) return -1;
    *h = &g_other;
    if (strncmp(name, "/dev/vdec", 9) != 0) return 0;
    static int lock = -1; /* until this process ends */
    if (lock < 0) lock = open(getenv("STUB_LOCK"), O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    if (flock(lock, LOCK_EX | LOCK_NB) != 0) {
        fprintf(stderr, "duml_stub: decoders in two processes at a time\n");
        (void)!write(open(getenv("STUB_BAD"), O_WRONLY | O_CREAT, 0644), "x", 1);
        return -1;
    }
    dec_t *d = calloc(1, sizeof *d);
    d->dev.decstrm = dec_strm;
    memcpy(&d->cfg, cfg, sizeof d->cfg);
    pthread_mutex_init(&d->mu, NULL);
    pthread_cond_init(&d->cv, NULL);
    *h = d;
    return 0;
}
int duss_hal_device_start(void *h, void *cfg) {
    (void)cfg;
    pthread_t t;
    return h == &g_other ? 0 : pthread_create(&t, NULL, decode, h);
}
int duss_hal_device_stop(void *h, void *cfg) { (void)h; (void)cfg; return 0; }
int duss_hal_device_close(void *h) { (void)h; return 0; }

/* ---- the display: 100 refreshes a second ---- */
static struct {
    pthread_mutex_t mu;
    pthread_cond_t cv;
    void *next[8], *on, *was; /* was: given back at the last refresh. The panel may still be reading it */
    unsigned n, frames;
    int run, colour, was_colour;
    int32_t x, y, on_x, on_y;
    int (*pop)(void *, int8_t, void *, void *);
    void *user;
    int torn;
} D = { .mu = PTHREAD_MUTEX_INITIALIZER, .cv = PTHREAD_COND_INITIALIZER };

static int row(void *f, uint32_t y) { return va_of(f)[(size_t)y * U32(f, FRM_STRIDE)]; }

static void *refresh(void *arg) {
    (void)arg;
    pthread_mutex_lock(&D.mu);
    while (D.run) {
        pthread_mutex_unlock(&D.mu);
        usleep(10000);
        pthread_mutex_lock(&D.mu);
        void *back[9];
        unsigned n = 0;
        if (D.on && row(D.on, 0) != D.colour) D.torn++; /* written to while it was shown */
        if (D.was && row(D.was, 0) != D.was_colour) D.torn++; /* or too soon after */
        D.was = NULL;
        if (D.n) {
            if (D.on) back[n++] = D.was = D.on, D.was_colour = D.colour;
            for (unsigned i = 0; i + 1u < D.n; i++) back[n++] = D.next[i];
            D.on = D.next[D.n - 1u];
            D.colour = row(D.on, 0);
            D.on_x = D.x, D.on_y = D.y;
            D.n = 0;
            D.frames++;
        }
        pthread_cond_broadcast(&D.cv);
        pthread_mutex_unlock(&D.mu);
        for (unsigned i = 0; i < n; i++) D.pop(NULL, 4, back[i], D.user);
        pthread_mutex_lock(&D.mu);
    }
    pthread_mutex_unlock(&D.mu);
    return NULL;
}
static pthread_t g_refresh;
int duss_hal_display_open(void *dev, void **disp, uint8_t vop) {
    (void)dev; (void)vop;
    *disp = &D;
    D.run = 1;
    return pthread_create(&g_refresh, NULL, refresh, NULL);
}
int duss_hal_display_close(void *dev, void **disp) {
    (void)dev; (void)disp;
    pthread_mutex_lock(&D.mu);
    D.run = 0;
    pthread_mutex_unlock(&D.mu);
    return pthread_join(g_refresh, NULL);
}
/* The plane belongs to one at a time: 1 the program under test, 2 another. wrong: used by who does not have it */
static int g_owner, g_wrong;
int duss_hal_display_aquire_plane(void *disp, uint8_t mode, int8_t *plane) {
    (void)disp; (void)mode;
    if (*plane != 4) return 0;
    pthread_mutex_lock(&D.mu);
    const int r = g_owner ? -16 : 0;
    if (!r) g_owner = 1;
    pthread_mutex_unlock(&D.mu);
    return r;
}
int duss_hal_display_release_plane(void *disp, int8_t plane) {
    (void)disp;
    if (plane != 4) return 0;
    pthread_mutex_lock(&D.mu);
    g_wrong += g_owner != 1;
    g_owner = 0;
    D.n = 0;
    D.on = D.was = NULL; /* it does not say that it gives them back */
    pthread_mutex_unlock(&D.mu);
    return 0;
}
int stub_player(int on) { /* the other program. 0: it cannot */
    pthread_mutex_lock(&D.mu);
    const int ok = g_owner == (on ? 0 : 2);
    if (ok) g_owner = on ? 2 : 0;
    pthread_mutex_unlock(&D.mu);
    return ok;
}
int stub_wrong(void) { return g_wrong; }
int duss_hal_display_register_frame_cycle_callback(void *disp, int8_t plane, int (*cb)(void *, int8_t, void *, void *), void *user) {
    (void)disp;
    if (plane == 6) return 0;
    D.pop = cb;
    D.user = user;
    return 0;
}
static unsigned g_over; /* pictures on the layer over the video (plane 6) */
unsigned stub_over(void) { return g_over; }

int duss_hal_display_push_frame(void *disp, int8_t plane, void *fb) {
    (void)disp;
    if (plane == 6) { g_over++; return 0; }
    pthread_mutex_lock(&D.mu);
    g_wrong += g_owner != 1;
    const int full = D.n == 8u;
    if (!full) D.next[D.n++] = fb;
    pthread_mutex_unlock(&D.mu);
    return full;
}
int duss_hal_display_plane_blending_set(void *disp, int8_t plane, void *cfg) {
    (void)disp;
    if (plane == 6) return 0;
    pthread_mutex_lock(&D.mu);
    g_wrong += g_owner != 1;
    memcpy(&D.x, (uint8_t *)cfg + 16, 4);
    memcpy(&D.y, (uint8_t *)cfg + 20, 4);
    pthread_mutex_unlock(&D.mu);
    return 0;
}
int duss_hal_display_wait_sync_signal(void *disp) {
    (void)disp;
    pthread_mutex_lock(&D.mu);
    if (D.run) pthread_cond_wait(&D.cv, &D.mu);
    pthread_mutex_unlock(&D.mu);
    return 0;
}

/* ---- the 2D engine: the block's places as in service/fpvos_enlarge.c ---- */
int duss_hal_2d_device_open(void *cfg, void **dev) { (void)cfg; *dev = &g_other; return 0; }
int duss_hal_2d_create_instance(void *dev, const uint8_t *cfg, void **inst) { (void)dev; (void)cfg; *inst = &g_other; return 0; }
int duss_hal_2d_draw(void *inst, void *p) {
    (void)inst;
    void *from = PTR(p, 0x38), *to = PTR(p, 0xc0);
    const uint32_t cropped = U32(p, 0x08) & 4u, from_y = cropped ? U32(p, 0x10) : 0u, to_y = U32(p, 0x80), w = U32(p, 0x84), h = U32(p, 0x88);
    const uint32_t have = cropped ? U32(p, 0x18) : U32(from, FRM_H);
    if (to_y + h > U32(to, FRM_H) || w > U32(to, FRM_W) || from_y + have > U32(from, FRM_H)) abort();
    for (uint32_t y = 0; y < h; y++) memset(va_of(to) + (size_t)(to_y + y) * U32(to, FRM_STRIDE), row(from, from_y + y * have / h), w);
    for (uint32_t y = 0; y < h / 2; y++) memset(va_of(to) + (size_t)(U32(to, FRM_H) + to_y / 2 + y) * U32(to, FRM_STRIDE), 128, w);
    return 0;
}

/* ---- for the test ---- */
/* What is on the panel: its size and place, the colours of its first and last row. Returns the pictures shown so far */
unsigned stub_shown(int *w, int *h, int *x, int *y, int *top, int *bottom, int *torn) {
    pthread_mutex_lock(&D.mu);
    const unsigned n = D.frames;
    if (D.on) {
        *w = (int)U32(D.on, FRM_W), *h = (int)U32(D.on, FRM_H);
        *top = row(D.on, 0), *bottom = row(D.on, (uint32_t)*h - 1u);
    }
    *x = D.on_x, *y = D.on_y, *torn = D.torn;
    pthread_mutex_unlock(&D.mu);
    return n;
}
#endif
