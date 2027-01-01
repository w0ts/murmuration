/*
 * fpvos_soft_test.c: the picture softened behind a panel of the home screen (video_out.c with panel_blur.h), while pictures go on
 * coming. The display, the decoder and the 2D engine are the test's own. No picture may be lost, given twice or shown out of order,
 * and nothing of ours may happen without a request, with a weak signal, or once the engine fails, lies or hangs.
 *
 * cc -O1 -g -std=gnu11 -Iinclude -Iservice -I<tinkerglass>/device/sdk -o t test/fpvos_soft_test.c -lm -ldl -lpthread
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
/* The rules are tested, not this computer's speed */
static unsigned e_most = 1000000;
#define PB_DRAW_US e_most
static unsigned e_stale = 1000000;
#define PB_STALE_US e_stale
/* It is tried again after a while: not within a test */
#define PB_REST_US 100000000u
#define PB_REST_MOST 100000000u
static int e_late;              /* each picture is late by a little */
#define SOFT_MOST(us, gap) ((void)(gap), __atomic_load_n(&e_late, __ATOMIC_RELAXED) ? (us) - 1u : (us))
static int e_rounds;            /* a round may be too long */
#define SOFT_ROUND(gap) (e_rounds ? (gap) : UINT32_MAX)
/* `v` is the test's own */
#include <stdlib.h>
static void t_free(void *p);
#define free t_free
#include "../service/video_out.c"
#undef free
#undef NDEBUG
#include <assert.h>

int panel_out_open(panel_out *p, void *hal, void *disp) { (void)hal; (void)disp; p->guard = -1; return 0; }
int panel_out_align(panel_out *p, int h, int v, double at, double *refresh) { (void)p; (void)h; (void)v; (void)at; *refresh = 0; return -1; }
int panel_out_is_ours(const panel_out *p) { (void)p; return 1; }
void panel_out_again(panel_out *p) { (void)p; }
int panel_out_restore(panel_out *p) { (void)p; return 0; }
int panel_out_reset(void *hal, void *disp) { (void)hal; (void)disp; return 0; }

/* ---- memory: its address is the picture's first plane ---- */
static uint8_t *mem_of(void *fb) { return PTR(fb, FRM_MEM); }
static int f_alloc(void *ion, void **mem, uint32_t size, uint32_t a, uint32_t b, uint32_t c) { (void)ion; (void)a; (void)b; (void)c; return (*mem = calloc(1, size)) ? 0 : -1; }
static int f_map(void *mem, void **va) { *va = mem; return 0; }

/* ---- the engine: the nearest pixel ---- */
static atomic_int e_fail_n;     /* so many draws fail, then no more */
static atomic_int e_fails, e_lies, e_hangs, e_one_step, e_draws, e_small_us, e_fine;
static atomic_uint e_early;     /* small copies made before their picture went to the display */
static void *_Atomic e_large;   /* the picture that was enlarged last: the display gets that one */
static int shown_first(void *from);
static int scale(void *to, int w, int h, void *from) {
    const int fw = (int)U32(from, FRM_W), fh = (int)U32(from, FRM_H), fs = (int)U32(from, FRM_STRIDE), ts = (int)U32(to, FRM_STRIDE);
    atomic_fetch_add(&e_draws, 1);
    if (w <= HALF_W && !shown_first(from)) atomic_fetch_add(&e_early, 1);
    while (atomic_load(&e_hangs)) usleep(1000);
    if (atomic_load(&e_fail_n) > 0 && atomic_fetch_sub(&e_fail_n, 1) > 0) return -6;
    if (atomic_load(&e_fails) || (atomic_load(&e_one_step) && w * 4 < fw)) return -5;
    if (atomic_load(&e_lies) && w <= HALF_W) return 0;
    if (w == HALF_W) atomic_fetch_add(&e_fine, 1);
    if (w == SMALL_W) usleep((useconds_t)atomic_load(&e_small_us));
    for (int p = 0; p < 2; p++) {
        const uint8_t *a = mem_of(from) + (p ? fs * fh : 0);
        uint8_t *b = mem_of(to) + (p ? ts * (int)U32(to, FRM_H) : 0);
        for (int r = 0; r < h >> p; r++) for (int c = 0; c < w; c++) b[r * ts + c] = a[(r * fh / h) * fs + (p ? c * fw / w / 2 * 2 + (c & 1) : c * fw / w)];
    }
    return 0;
}
int fpvos_enlarge_open(fpvos_enlarge *e, void *hal, int width) { (void)hal; (void)width; memset(e, 0, sizeof *e); return 0; }
static void *_Atomic d_back;    /* what the display gave back last: the panel may still be reading it */
static atomic_uint d_back_at;   /* so many pushes before that */
static atomic_uint d_pushes, e_tears; /* and it was drawn into before the display had another one, with others free for longer */
int fpvos_enlarge_draw(fpvos_enlarge *e, void *to, void *from, int w, int h) {
    (void)e;
    if (w <= HALF_W) return scale(to, w, h, from);
    atomic_store(&e_large, from);
    const int soon = to == atomic_load(&d_back) && atomic_load(&d_pushes) == atomic_load(&d_back_at), r = scale(to, w, h, from);
    if (r) return r;            /* (tries that fail go round all of them, with nothing shown in between) */
    if (soon) atomic_fetch_add(&e_tears, 1);
    return 0;
}
int fpvos_enlarge_scaled(fpvos_enlarge *e, void *to, void *from, int w, int h) {
    const int r = fpvos_enlarge_draw(e, to, from, w, h);
    e->n += !r;
    return r;
}

/* pictures in strips only, and there are none here */
int fpvos_enlarge_rows(fpvos_enlarge *e, void *to, void *from, int w, int from_y, int rows, int to_y) {
    (void)e; (void)to; (void)from; (void)w; (void)from_y; (void)rows; (void)to_y;
    return -1;
}

/* ---- the display: it holds two (more: as if they waited for their refresh) and gives back the oldest; what it is given is looked at ---- */
static pthread_mutex_t d_mu = PTHREAD_MUTEX_INITIALIZER;
#define MOST 5
static void *d_has[MOST];
static int d_holds = 2;
static atomic_uint d_large;
static uint64_t d_last;
static atomic_uint d_shown, d_soft, d_order, d_bad;
static atomic_int d_blends, d_slow;
static fpvos_video_out v;
static void t_free(void *p) { if (p != &v) free(p); }
static int shown_first(void *from) {
    int is = from == atomic_load(&e_large) || from == v.half || v.follow;     /* (follow: it waits for its refresh) */
    pthread_mutex_lock(&d_mu);
    for (int i = 0; i < d_holds; i++) is |= d_has[i] == from;
    pthread_mutex_unlock(&d_mu);
    return is;
}
#define DARK  40                /* left half of every picture, and the other */
#define LIGHT 200
static int f_push(void *d, int8_t p, void *fb) {
    const uint8_t *y = mem_of(fb);
    const int s = (int)U32(fb, FRM_STRIDE), w = (int)U32(fb, FRM_W), h = (int)U32(fb, FRM_H);
    if (atomic_exchange(&d_slow, 0)) usleep(700000);
    unsigned is_soft = 0;
    if (w == 1920) atomic_fetch_add(&d_large, 1);
    if (w == 1920) {
        const uint8_t *row = y + h / 2 * s;
        const int soft = row[955] > DARK + 15 && row[964] < LIGHT - 15;
        is_soft = (unsigned)soft;
        /* outside of the panel nothing ever changes: above it, beside it, and at its round corner */
        if (y[10 * s + 950] != DARK || y[10 * s + 970] != LIGHT || row[20] != DARK || row[1900] != LIGHT || y[36 * s + 36] != DARK) atomic_fetch_add(&d_bad, 1);
        if (!soft && (row[955] != DARK || row[964] != LIGHT)) atomic_fetch_add(&d_bad, 1);
    }
    pthread_mutex_lock(&d_mu);
    const uint64_t pts = U64(fb, FRM_PTS);
    if (fb == v.frame[0] || w == 1920) { if (pts && pts < d_last) atomic_fetch_add(&d_order, 1); if (pts) d_last = pts; }
    void *const old = d_has[0];
    for (int i = 0; i + 1 < d_holds; i++) d_has[i] = d_has[i + 1];
    d_has[d_holds - 1] = fb;
    pthread_mutex_unlock(&d_mu);
    pthread_mutex_lock(&d_mu);                                  /* both at once, or neither */
    atomic_fetch_add(&d_soft, is_soft);
    atomic_fetch_add(&d_shown, 1);
    pthread_mutex_unlock(&d_mu);
    atomic_store(&d_back_at, atomic_fetch_add(&d_pushes, 1) + 1u);
    atomic_store(&d_back, v.big ? old : NULL);
    if (old) on_disp_pop(d, p, old, &v);
    return 0;
}
static int f_blend(void *d, int8_t p, void *c) { (void)d; (void)p; (void)c; atomic_fetch_add(&d_blends, 1); return 0; }

/* ---- the decoder ---- */
#define N N_FRAME_BUFS
static atomic_int g_free[N], g_quit, g_every = 8000;
static atomic_uint g_twice;
int video_dec_give(video_dec *d, int which, int idx) {
    (void)d;
    assert(which == 0 && idx < N);
    if (atomic_exchange(&g_free[idx], 1)) atomic_fetch_add(&g_twice, 1);
    return 0;
}
const char *const g_video_dec_names[VIDEO_DEC_MAX];
int video_dec_here(void) { return 0; }
int video_dec_symbols(void *hal, void *vcodec) { (void)hal; (void)vcodec; return 0; }
video_dec *video_dec_start(const video_dec_calls *c, void *user, int decoders) { (void)c; (void)user; (void)decoders; return NULL; }
int video_dec_submit(video_dec *d, int which, int idx, uint32_t len, uint64_t pts) { (void)d; (void)which; (void)idx; (void)len; (void)pts; return -1; }
int video_dec_open(video_dec *d, int which, int hevc, int w, int h, int stride, void **frames, int nframes, void **strms, int nstrm) { (void)d; (void)which; (void)hevc; (void)w; (void)h; (void)stride; (void)frames; (void)nframes; (void)strms; (void)nstrm; return -1; }
int video_dec_stop(video_dec *d) { (void)d; return 0; }
static void *decoder(void *arg) {
    (void)arg;
    for (int i = 0; !atomic_load(&g_quit); i = (i + 1) % N) {
        usleep((useconds_t)atomic_load(&g_every));
        if (!atomic_exchange(&g_free[i], 0)) continue;
        U32(v.frame[i], FRM_VALID_A) = U32(v.frame[i], FRM_VALID_B) = 1;
        U64(v.frame[i], FRM_PTS) = mono_us();
        whole_frame(&v, v.frame[i]);
    }
    return NULL;
}

/* ---- the home screen ---- */
static char g_root[] = "/tmp/fpvos_soft_XXXXXX";
static atomic_int h_asks, h_weak, h_px;
static void *home(void *arg) {
    (void)arg;
    char path[200], tmp[220];
    snprintf(path, sizeof path, "%s/radio/behind", g_root);
    snprintf(tmp, sizeof tmp, "%s.new", path);
    while (!atomic_load(&g_quit)) {
        if (atomic_load(&h_asks)) {
            FILE *f = fopen(tmp, "w");
            assert(f);
            fprintf(f, "level=2\npx=%d\nx=34\ny=34\nw=1800\nh=1012\nr=28\nat=%lld\n", atomic_load(&h_px), (long long)(mono_us() / 1000u));
            fclose(f);
            assert(rename(tmp, path) == 0);
        } else (void)unlink(path);
        fpvos_video_panel(&v, g_root, atomic_load(&h_weak));
        usleep(50000);
    }
    return NULL;
}

static void counted(unsigned *shown, unsigned *soft) {
    pthread_mutex_lock(&d_mu);
    *shown = atomic_load(&d_shown); *soft = atomic_load(&d_soft);
    pthread_mutex_unlock(&d_mu);
}
static unsigned plain;          /* so many of them were not */
/* Of the next pictures, after a while to settle */
static unsigned softened(unsigned n) {
    usleep(400000);
    unsigned was, soft, shown, now;
    counted(&was, &soft);
    for (int i = 0; i < 1000 && atomic_load(&d_shown) < was + n; i++) usleep(10000);
    assert(atomic_load(&d_shown) >= was + n);
    counted(&shown, &now);
    plain = shown - was - (now - soft);
    return now - soft;
}

static int run(const char *what, int w, int h) {
    v = (fpvos_video_out){ .plane = PLANE_VIDEO0, .w = w, .h = h, .stride = align_up(w, 256), .big = w == 1280, .show_w = PANEL_W, .show_h = PANEL_H, .engine = w == 1280, .engine_runs = w == 1280, .big_limit = UINT32_MAX, .hide_fd = -1 };
    v.disp = &v; v.ion = &v; v.panel.guard = -1;
    PB.tired = 0; PB.live = 0; PB.file[0] = 0;
    pthread_mutex_init(&v.mu, NULL); pthread_mutex_init(&v.lease_mu, NULL); pthread_mutex_init(&v.plane_mu, NULL); pthread_mutex_init(&v.soft_mu, NULL);
    pthread_cond_init(&v.strm_cv, NULL); pthread_cond_init(&v.ret_cv, NULL); pthread_cond_init(&v.big_cv, NULL);
    for (int i = 0; i < N; i++) {
        assert((v.frame[i] = make_frame(&v, w, h, v.stride, (uint32_t)(v.stride * h * 3 / 2))));
        uint8_t *va = mem_of(v.frame[i]);
        memset(va, 128, (size_t)(v.stride * h * 3 / 2));
        for (int r = 0; r < h; r++) { memset(va + r * v.stride, DARK, (size_t)w / 2); memset(va + r * v.stride + w / 2, LIGHT, (size_t)w / 2); }
        atomic_store(&g_free[i], 1);
    }
    for (int i = 0; v.big && i < N_BIG_BUFS; i++) assert((v.big_frame[i] = make_shown(&v, PANEL_W, PANEL_H)));
    memset(d_has, 0, sizeof d_has); d_last = 0;
    d_holds = !strcmp(what, "locked") ? MOST : 2;
    v.follow = d_holds > 2;
    atomic_store(&g_quit, 0); atomic_store(&h_asks, 0); atomic_store(&h_weak, 0);
    atomic_store(&e_draws, 0); atomic_store(&e_fails, 0); atomic_store(&e_lies, 0); atomic_store(&e_hangs, 0);
    atomic_store(&e_one_step, !strcmp(what, "two steps")); atomic_store(&e_fine, 0);
    const int fine = strstr(what, "fine") != NULL, lies = strstr(what, "lies") != NULL;
    atomic_store(&h_px, fine ? PB_FINE - 1 : 30);
    pthread_t dec, ret, hom;
    assert(!v.big || start_helper(&v, enlarge_worker) == 0);
    assert(pthread_create(&ret, NULL, return_worker, &v) == 0 && pthread_create(&dec, NULL, decoder, NULL) == 0 && pthread_create(&hom, NULL, home, NULL) == 0);
    const int runs_before = PB.runs;

    assert(softened(20) == 0 && !v.small && (v.big || !atomic_load(&e_draws)) && !runs_before);        /* nobody asks */
    atomic_store(&h_weak, 1); atomic_store(&h_asks, 1);
    assert(softened(20) == 0 && !v.small);                      /* a weak signal, or not known */
    if (lies) atomic_store(&e_lies, 1);
    if (!strcmp(what, "hangs")) atomic_store(&e_hangs, 1);
    if (!strcmp(what, "720p hangs") || !strcmp(what, "720p fails once")) {      /* the picture is large again, and only the panel plain */
        atomic_store(&h_weak, 0);
        assert(softened(40) > 30);
        const int blends = atomic_load(&d_blends), once = !strcmp(what, "720p fails once");
        if (once) atomic_store(&e_fail_n, 3);
        else {
            atomic_store(&e_hangs, 1);
            usleep(700000);
            const unsigned large = atomic_load(&d_large);
            assert(softened(40) == 0 && v.stuck && atomic_load(&d_large) == large && atomic_load(&d_blends) == blends + 1);
            atomic_store(&e_hangs, 0);
        }
        assert(softened(10) == 0);
        const unsigned large = atomic_load(&d_large), shown = atomic_load(&d_shown);
        assert(softened(40) == 0 && v.soft == -1 && !v.stuck && atomic_load(&d_blends) == blends + (once ? 0 : 2));
        assert(atomic_load(&d_large) - large + 2 >= atomic_load(&d_shown) - shown);
        goto ends;
    }
    const int slow = !strcmp(what, "slow small copy");
    if (slow || !strcmp(what, "too slow small copy")) {         /* made when its picture has gone: only the next one can be late by it */
        e_most = 20000;
        e_rounds = 1;
        atomic_store(&g_every, 60000);
        usleep(3000000);                                        /* v.gap, an average, has seen it */
        atomic_store(&e_small_us, slow ? 30000 : 90000);
        atomic_store(&h_weak, 0);
        if (!slow) for (int i = 0; i < 2000 && !PB.off; i++) usleep(10000);      /* again and again late, twice */
        const unsigned n = softened(20);
        assert(slow ? n > 15 && softened(20) > 15 && !PB.eco : softened(20) == 0 && PB.off);
        atomic_store(&e_small_us, 0);
        atomic_store(&g_every, 8000);
        e_rounds = 0;
        e_most = 1000000;
        goto ends;
    }
    if (!strcmp(what, "never in time small copy")) {            /* its softened picture is always an old one, so that none is laid over a picture */
        e_most = 1000000;
        e_rounds = 1;
        e_stale = 1;
        atomic_store(&g_every, 60000);
        usleep(3000000);
        atomic_store(&e_small_us, 90000);
        atomic_store(&h_weak, 0);
        assert(softened(40) == 0);
        for (int i = 0; i < 2000 && !PB.off; i++) usleep(10000);
        assert(softened(20) == 0 && PB.off);
        e_stale = 1000000;
        atomic_store(&e_small_us, 0);
        atomic_store(&g_every, 8000);
        e_rounds = 0;
        goto ends;
    }
    if (strstr(what, "late")) {                                 /* cheaper first, and then plain for a while */
        if (v.big) {                                            /* so many are late by themselves: no reason to give way */
            __atomic_store_n(&e_late, 1, __ATOMIC_RELAXED);
            for (int i = 0; i < 2000 && !__atomic_load_n(&PB.usual, __ATOMIC_RELAXED); i++) usleep(10000);
            assert(PB.usual);
            __atomic_store_n(&e_late, 0, __ATOMIC_RELAXED);
        }
        atomic_store(&h_weak, 0);
        assert(softened(40) > 30 && !PB.eco);
        __atomic_store_n(&e_late, 1, __ATOMIC_RELAXED);
        for (int i = 0; i < 2000 && !PB.off; i++) usleep(10000);
        assert(softened(40) == 0 && PB.eco && PB.off);
        __atomic_store_n(&e_late, 0, __ATOMIC_RELAXED);
        assert(softened(40) == 0 && v.soft == 1);
        atomic_store(&h_asks, 0);
        assert(softened(40) == 0);
        atomic_store(&h_asks, 1);
        assert(softened(40) == 0);
        const int draws = atomic_load(&e_draws);
        assert(softened(40) == 0 && (v.big || atomic_load(&e_draws) == draws));                        /* and nothing is made for it */
        goto ends;
    }
    if (!strcmp(what, "locked")) {
        atomic_store(&h_weak, 0);
        (void)softened(10);
        assert(softened(60) >= 60 && !plain && v.big_frame[N_BIG_BUFS - 1]);              /* never soft and plain in turn */
        goto ends;
    }
    atomic_store(&h_weak, 0);
    const unsigned soft = softened(40);
    if (lies) assert(soft == 0 && v.soft == -1);
    else if (!strcmp(what, "hangs")) { assert(soft == 0 && v.soft == -1 && v.stuck); atomic_store(&e_hangs, 0); assert(softened(40) == 0); }
    else {
        assert(soft > 30);
        assert(fine ? atomic_load(&e_fine) > 0 && !v.small_ways : v.small_ways > 0);        /* a small radius: the finer copy, and only that */
        atomic_store(&h_weak, 1);
        assert(softened(40) == 0);                              /* weak: plain, though the panel is open */
        atomic_store(&h_weak, 0);
        assert(softened(10) == 0);                              /* not at once again */
        usleep(PB_CALM_US);
        assert(softened(40) == 0);                              /* nor behind this panel */
        atomic_store(&h_asks, 0);
        usleep(200000);
        atomic_store(&h_asks, 1);
        assert(softened(40) > 30);
        atomic_store(&h_asks, 0);
        const int draws = atomic_load(&e_draws);
        assert(softened(40) == 0 && (v.big || atomic_load(&e_draws) < draws + 60));
        const int still = atomic_load(&e_draws);
        assert(softened(40) == 0 && (v.big || atomic_load(&e_draws) == still));                        /* closed: the engine rests */
        atomic_store(&h_asks, 1);
        assert(softened(40) > 30);
        atomic_store(&h_asks, 0);
        assert(softened(40) == 0);
        atomic_store(&h_asks, 1);
        assert(softened(40) >= 40 && !plain);                             /* with every picture, though not each of them is copied small */
        const int blends = atomic_load(&d_blends);
        atomic_store(&d_slow, 1);                               /* the display is: the engine is not blamed for it */
        assert(softened(40) > 30 && !v.stuck && v.soft == 1 && !atomic_load(&d_slow) && atomic_load(&d_blends) == blends);
        atomic_store(&e_fails, 1);                              /* pictures go on as they come from the decoder */
        assert(softened(40) == 0 && v.soft == -1 && atomic_load(&d_blends) == blends + v.big);
    }
ends:
    atomic_store(&g_quit, 1);
    pthread_join(dec, NULL); pthread_join(hom, NULL);
    char path[200];
    snprintf(path, sizeof path, "%s/radio/behind", g_root);
    (void)unlink(path);
    for (int busy = 1; busy;) {                                 /* the last picture is through */
        usleep(50000);
        pthread_mutex_lock(&v.mu);
        busy = !v.stuck && (v.todo || v.soft_busy);
        pthread_mutex_unlock(&v.mu);
    }
    if (atomic_load(&e_tears)) fprintf(stderr, "%s: %u pictures drawn into a buffer that had only just come back\n", what, atomic_load(&e_tears));
    int with = 0;
    for (int i = 0; i < N; i++) with += atomic_load(&g_free[i]);
    assert(with >= N - d_holds && !atomic_load(&g_twice) && !atomic_load(&d_order) && !atomic_load(&d_bad) && !atomic_load(&e_tears) && !atomic_load(&e_early));  /* but for what the display holds */
    v.ret_started = 1; v.ret_thread = ret;
    pthread_mutex_lock(&v.plane_mu);
    v.disp = NULL;
    pthread_mutex_unlock(&v.plane_mu);
    fpvos_video_close(&v);
    assert(!v.helpers && !PB.runs);
    /* the receiver leaves them to the end of its program */
    for (int i = 0; i < v.buf_n; i++) { free(v.buf[i].va); free(v.buf[i].desc); }
    printf("fpvos_soft: %s: ok\n", what);
    return 0;
}

int main(void) {
    assert(mkdtemp(g_root));
    char dir[200];
    snprintf(dir, sizeof dir, "%s/radio", g_root);
    assert(mkdir(dir, 0755) == 0);
    H.loaded = 1;
    H.push_frame = f_push; H.blending_set = f_blend; H.mem_alloc = f_alloc; H.mem_map = f_map;
    run("1080p", 1920, 1080);
    run("720p", 1280, 720);
    run("two steps", 1920, 1080);
    run("lies", 1920, 1080);
    run("fine", 1920, 1080);
    run("fine lies", 1920, 1080);
    run("hangs", 1920, 1080);
    run("720p hangs", 1280, 720);
    run("720p fails once", 1280, 720);
    run("locked", 1920, 1080);
    run("slow small copy", 1280, 720);
    run("too slow small copy", 1280, 720);
    run("never in time small copy", 1920, 1080);
    run("late", 1920, 1080);
    run("720p late", 1280, 720);
    assert(rmdir(dir) == 0 && rmdir(g_root) == 0);
    puts("fpvos_soft: ok");
    return 0;
}
