/*
 * out_goggles.c: the goggles' decoder, and its pictures on the VIDEO0 plane: as they are, without a copy, or enlarged (enlarge.h). DJI's libraries call
 * back from threads of their own: those only note what came and wake the player, which does the rest.
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "enlarge.h"
#include "hal.h"
#include "out.h"
#include "screen.h"

enum { PANEL_W = 1920, PANEL_H = 1080 };
enum { FREE /* the decoder has it */, READY, TAKEN /* the player has it */, ON_SCREEN, BACK /* to be given to the decoder again */ };     /* an enlarged one: FREE, or ON_SCREEN */

static struct {
    const hal *h;
    int wake, n;
    void *dev, *disp, *ion, *vdec;
    int8_t plane;
    int has_plane;
    vdec_pool pool;
    int large, w, h_shown;                /* enlarged ones, after the decoder's n; 0: as they are. How large it is shown */
    fit small;                      /* how large it is stored */
    void *frame[PICTURES_MAX + LARGE], *strm[INPUTS], *strm_at[INPUTS];
    uint32_t valid;                 /* bytes of brightness in a picture */
    /* under mu: */
    pthread_mutex_t mu;
    int busy[INPUTS], state[PICTURES_MAX + LARGE];
    uint32_t order[PICTURES_MAX + LARGE], next_order;       /* which was ready first, which was shown first */
    int errors;
} o = { .mu = PTHREAD_MUTEX_INITIALIZER };

static int g_pictures = PICTURES;
void out_take_pictures(int n) { g_pictures = n; }

int out_pictures(void) {
    if (o.n) return o.n;
    const char *s = getenv("PLAYER_PICTURES");
    const int n = s ? atoi(s) : g_pictures;
    return n < PICTURES_MIN || n > PICTURES_MAX ? PICTURES : n;
}
int out_keeps(void) { return out_pictures() > PICTURES_ITS ? out_pictures() - PICTURES_ITS : 1; }

static void wake(void) { if (write(o.wake, "x", 1) < 0) return; }      /* full: it is awake */

static int frame_of(const void *desc) {
    for (int i = 0; i < o.n + LARGE; i++) if (o.frame[i] == desc) return i;
    return -1;
}

static int unused(int i) { return i < o.n ? BACK : FREE; }

/* ---- from DJI's threads ---- */

static int on_empty(void *user, void *desc) {
    (void)user;
    pthread_mutex_lock(&o.mu);
    for (int i = 0; i < INPUTS; i++) if (o.strm[i] == desc) o.busy[i] = 0;
    pthread_mutex_unlock(&o.mu);
    wake();
    return 0;
}

static int on_start(void *user, void *desc) { (void)user; (void)desc; return 0; }

static int on_picture(void *user, void *desc) {
    (void)user;
    const int i = frame_of(desc), whole = U32(desc, FRM_VALID_A) && U32(desc, FRM_VALID_B);
    if (i < 0) return 0;
    if (!whole) { U32(desc, FRM_VALID_A) = o.valid; U32(desc, FRM_VALID_B) = o.valid / 2; }     /* damaged: the decoder leaves the sizes out */
    pthread_mutex_lock(&o.mu);
    o.state[i] = whole || U64(desc, FRM_PTS) ? READY : BACK;            /* without a number: an empty one comes back */
    o.order[i] = o.next_order++;
    pthread_mutex_unlock(&o.mu);
    wake();
    return 0;
}

static int on_error(void *user, int code) {
    (void)user; (void)code;
    pthread_mutex_lock(&o.mu);
    o.errors++;
    pthread_mutex_unlock(&o.mu);
    return 0;
}

/* The display is done with this one, and with all it was given before: it does not tell of those it left out */
static int on_shown(void *inst, int8_t plane, void *fb, void *user) {
    (void)inst; (void)plane; (void)user;
    const int me = fb ? frame_of(fb) : -1;
    if (me < 0) return 0;
    pthread_mutex_lock(&o.mu);
    for (int i = 0; i < o.n + LARGE && o.state[me] == ON_SCREEN; i++)
        if (i != me && o.state[i] == ON_SCREEN && (int32_t)(o.order[i] - o.order[me]) < 0) o.state[i] = unused(i);
    if (o.state[me] == ON_SCREEN) o.state[me] = unused(me);
    pthread_mutex_unlock(&o.mu);
    wake();
    return 0;
}

/* ---- opening ---- */

static int align(int v, int to) { return (v + to - 1) / to * to; }

static int step(int r, const char *what) {
    if (r != 0) fprintf(stderr, "player: %s: %d\n", what, r);
    return r == 0;
}

static int in_the_middle(int w, int h) {
    disp_blend b = { .enable = 1, .glb_alpha_en = 1, .glb_alpha_val = 255, .hoffset = (PANEL_W - w) / 2 & ~1, .voffset = (PANEL_H - h) / 2 & ~1 };
    return step(o.h->blending_set(o.disp, o.plane, &b), "blending");
}

static int open_plane(int w, int h) {
    uint32_t zero = 0;
    o.plane = PLANE_VIDEO0;
    if (!step(o.h->device_open("/dev/dji_display", &zero, &o.dev), "display") || !step(o.h->display_open(o.dev, &o.disp, 0), "display_open")) return 0;
    o.has_plane = step(o.h->aquire_plane(o.disp, ACQUIRE_MODE, &o.plane), "plane 4");
    if (o.has_plane && o.plane != PLANE_VIDEO0) { fprintf(stderr, "player: got plane %d\n", o.plane); return 0; }
    return o.has_plane && in_the_middle(w, h) && step(o.h->on_shown(o.disp, o.plane, on_shown, NULL), "callback");
}

static void *memory(void *desc, int at, uint32_t size) {
    void *va = NULL;
    void **mem = &PTR(desc, at);
    return o.h->mem_alloc(o.ion, mem, size, 0x80, 0, 0) == 0 && o.h->mem_map(*mem, &va) == 0 ? va : NULL;
}

static int make_inputs(int w, int h) {
    for (int i = 0; i < INPUTS; i++) {
        void *s = o.strm[i] = calloc(1, STRM_DESC_SZ);
        if (!s || !(o.strm_at[i] = memory(s, STRM_MEM, INPUT_BYTES))) return 0;
        U32(s, STRM_W) = (uint32_t)w;
        U32(s, STRM_H) = (uint32_t)h;
    }
    return 1;
}

static int stride_of(int w) { return align(align(w, 16), STRIDE_ALIGN); }

/* The memory is for all that the decoder writes: with 1080 lines it writes 1088 */
static int bytes_of(int coded_w, int coded_h) {
    const int page = (int)sysconf(_SC_PAGESIZE);
    return align(stride_of(coded_w) * align(coded_h, 16) * 3 / 2 + page, page);
}

/* w, h: what is shown of it */
static void *make_picture(int w, int h, int stride, int size) {
    void *f = calloc(1, FRM_DESC_SZ);
    if (!f || !memory(f, FRM_MEM, (uint32_t)size)) return NULL;
    U32(f, FRM_FMT) = PIXFMT_NV12;
    U32(f, FRM_W) = (uint32_t)w;
    U32(f, FRM_H) = U32(f, FRM_LUMA_H) = (uint32_t)h;
    U32(f, FRM_STRIDE) = U32(f, FRM_UV_STRIDE) = (uint32_t)stride;
    U32(f, FRM_UV_OFF) = (uint32_t)(stride * h);
    U32(f, FRM_UV_H) = (uint32_t)(h / 2);
    U32(f, FRM_PLANES) = 2;
    return f;
}

static void *make_large(void) {
    void *f = make_picture(o.w, o.h_shown, stride_of(o.w), bytes_of(o.w, o.h_shown));
    if (!f) return NULL;
    U32(f, FRM_VALID_A) = (uint32_t)(stride_of(o.w) * o.h_shown);
    U32(f, FRM_VALID_B) = U32(f, FRM_VALID_A) / 2;
    return f;
}

/* It goes on with so many: the enlarged ones come after the last of them */
static void only(int n) {
    fprintf(stderr, "player: only %d pictures\n", n);
    memmove(o.frame + n, o.frame + o.n, LARGE * sizeof o.frame[0]);
    o.n = n;
}

/* First what it cannot do without. Those over PICTURES make it smoother backwards: as many as there is memory for */
static int make_pictures(const source *s) {
    const int stride = stride_of(s->coded_w), size = bytes_of(s->coded_w, s->coded_h);
    o.valid = (uint32_t)(stride * s->h);
    for (int i = 0; i < o.n && i < PICTURES; i++) if (!(o.frame[i] = make_picture(s->w, s->h, stride, size))) return 0;
    for (int i = o.n; i < o.n + o.large; i++) if (!(o.frame[i] = make_large())) return 0;
    for (int i = PICTURES; i < o.n; i++) if (!(o.frame[i] = make_picture(s->w, s->h, stride, size))) only(i);
    return 1;
}

static fit shown_as(const source *s) {
    const char *no = getenv("PLAYER_ENLARGE");          /* 0: for trying */
    return no && !strcmp(no, "0") ? (fit){ s->w, s->h } : enlarge_fit(s->w, s->h, s->wide, s->high);
}
static int is_larger(fit f, const source *s) { return f.w != s->w || f.h != s->h; }

int out_needs_kb(const source *s) {
    const fit f = shown_as(s);
    return (int)(((int64_t)out_pictures() * bytes_of(s->coded_w, s->coded_h) + (is_larger(f, s) ? LARGE * bytes_of(f.w, f.h) : 0) + INPUTS * INPUT_BYTES) / 1024);
}

static int give_frame(int i) {
    void *f = o.frame[i], *req[2] = { f, NULL };
    pthread_mutex_lock(&o.mu);
    o.state[i] = FREE;                      /* before: it may come back at once */
    pthread_mutex_unlock(&o.mu);
    U32(f, FRM_VALID_A) = U32(f, FRM_VALID_B) = 0;
    U64(f, FRM_PTS) = 0;
    return o.h->decstrm(o.vdec, req);
}

static int start_decoder(const source *s) {
    vdec_start_cfg sc = { .pool = &o.pool, .stride_align = STRIDE_ALIGN, .no_reorder = !s->reorders };
    o.pool = (vdec_pool){ o.frame, o.strm, (uint32_t)o.n, INPUTS };
    while (!step(o.h->device_start(o.vdec, &sc), "decoder start")) {
        if (o.n <= PICTURES) return 0;
        only(PICTURES);                                     /* perhaps it does not take so many */
        o.pool.nframes = PICTURES;
    }
    for (int i = 0; i < o.n; i++) if (!step(give_frame(i), "a picture for the decoder")) return 0;
    return 1;
}

static int open_decoder(const source *s) {
    uint32_t zero = 0;
    vdec_open_cfg oc = { .codec = s->codec == SOURCE_H265, .one = 1, .strm_empty = on_empty, .frame_start = on_start, .frame_full = on_picture, .error = on_error };
    return step(o.h->device_open("/dev/ion0", &zero, &o.ion), "ion") && step(o.h->device_start(o.ion, &zero), "ion start") &&
           step(o.h->device_open("/dev/vdec0", &oc, &o.vdec), "decoder");
}

int out_open(const source *s, int wake_fd, const char **why) {
    o.wake = wake_fd;
    o.n = out_pictures();
    if (screen_take(why) != 0) return -1;
    *why = "The goggles' decoder cannot be used";
    if (!(o.h = hal_load())) return -1;
    *why = "Another program shows a picture";
    const fit f = shown_as(s);
    o.large = is_larger(f, s) && enlarge_open() ? LARGE : 0;
    o.w = o.large ? f.w : s->w;
    o.h_shown = o.large ? f.h : s->h;
    o.small = (fit){ s->w, s->h };
    if (!open_plane(o.w, o.h_shown)) return -1;
    *why = "The decoder is in use";
    if (!open_decoder(s)) return -1;
    *why = "Not enough memory for the pictures";
    if (!make_inputs(s->w, s->h) || !make_pictures(s)) return -1;
    *why = "The decoder does not start";
    return start_decoder(s) ? 0 : -1;
}

/* ---- the player's side ---- */

int out_room(void) {
    int free_ = 0;
    pthread_mutex_lock(&o.mu);
    for (int i = 0; i < INPUTS; i++) free_ |= !o.busy[i];
    pthread_mutex_unlock(&o.mu);
    return free_;
}

int out_give(const uint8_t *data, size_t len, uint32_t number) {
    int i = 0;
    if (!len || len > INPUT_BYTES) return -1;
    pthread_mutex_lock(&o.mu);
    while (i < INPUTS && o.busy[i]) i++;
    if (i < INPUTS) o.busy[i] = 1;
    pthread_mutex_unlock(&o.mu);
    if (i == INPUTS) return -1;
    void *s = o.strm[i], *req[2] = { NULL, s };
    memcpy(o.strm_at[i], data, len);
    U32(s, STRM_LEN) = (uint32_t)len;
    U64(s, STRM_PTS) = number;
    if (step(o.h->decstrm(o.vdec, req), "an encoded picture")) return 0;
    (void)on_empty(NULL, s);
    return -1;
}

static int first_that_is(int state) {
    int at = -1;
    pthread_mutex_lock(&o.mu);
    for (int i = 0; i < o.n; i++) if (o.state[i] == state && (at < 0 || (int32_t)(o.order[i] - o.order[at]) < 0)) at = i;
    pthread_mutex_unlock(&o.mu);
    return at;
}

static void set_state(int i, int state) {
    pthread_mutex_lock(&o.mu);
    o.state[i] = state;
    if (state == ON_SCREEN) o.order[i] = o.next_order++;
    pthread_mutex_unlock(&o.mu);
}

static int free_large(void) {
    int at = -1;
    pthread_mutex_lock(&o.mu);
    for (int i = o.n; i < o.n + o.large && at < 0; i++) if (o.state[i] == FREE) at = i;
    pthread_mutex_unlock(&o.mu);
    return at;
}

int out_ready(uint32_t *number) {
    for (int i; (i = first_that_is(BACK)) >= 0;) (void)step(give_frame(i), "a picture for the decoder");
    if (o.large && free_large() < 0) return -1;             /* until the screen gives one back */
    const int i = first_that_is(READY);
    if (i < 0) return -1;
    set_state(i, TAKEN);
    *number = (uint32_t)U64(o.frame[i], FRM_PTS);
    return i;
}

void out_drop(int i) { set_state(i, unused(i)); wake(); }

static void push(int i) {
    set_state(i, ON_SCREEN);
    if (!step(o.h->push_frame(o.disp, o.plane, o.frame[i]), "a picture for the screen")) out_drop(i);
}

void out_show(int i) {
    const int to = o.large ? free_large() : i;
    if (to == i) { push(i); return; }
    if (to < 0) { out_drop(i); return; }                    /* the screen has them all: it would have left this one out */
    if (!enlarge_picture(o.frame[to], o.frame[i], o.w, o.h_shown)) {
        o.large = 0;                                        /* from here on as they are */
        (void)in_the_middle(o.small.w, o.small.h);
        push(i);
        return;
    }
    U64(o.frame[to], FRM_PTS) = U64(o.frame[i], FRM_PTS);
    out_drop(i);
    push(to);
}

/* The memory and the decoder stay as they are until the process ends, a moment later: the driver may still use them */
void out_close(void) {
    if (o.has_plane) (void)step(o.h->release_plane(o.disp, o.plane), "release");
    if (o.disp) (void)step(o.h->display_close(o.dev, &o.disp), "display_close");
    if (o.dev) (void)step(o.h->device_close(o.dev), "display close");
    o.has_plane = 0;
    o.disp = o.dev = NULL;
    screen_give_back();
    if (o.errors) fprintf(stderr, "player: the decoder complained %d times\n", o.errors);
}
