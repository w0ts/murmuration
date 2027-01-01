/*
 * video_out_soft.h: the picture softened behind a panel of the home screen (panel_blur.h), as in the other receivers. Part of video_out.c, which
 * includes it once.
 *
 * The thread that enlarges pictures does it: it lays the softened rows over the picture that it makes anyway, and once that one is on its way the 2D
 * engine makes a small copy of it for the next ones. A picture that needs no enlarging goes through that thread only while a panel is open. Without a
 * request from the home screen there is no memory for it, no call of the engine, and pictures go the way they went.
 *
 * Not over strips (the engine has enough to do), in the fpvOS UI's box, or where the picture does not fill the panel: the panel is plain there.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef VIDEO_OUT_SOFT_H
#define VIDEO_OUT_SOFT_H

#define N_TRIES       10     /* pictures: the 2D engine failed while it also worked for the blur, and gets so many more without it */
#ifndef SOFT_MOST
#define SOFT_MOST(us, gap) ((void)(us), (uint32_t)((gap) * 3u / 4u)) /* a picture that took more of the time until the next is late */
#endif
#ifndef SOFT_ROUND
#define SOFT_ROUND(gap) (gap) /* and one that kept this thread for longer than that, its small copy included, held up the next */
#endif
#define SMALL_W       240
#define SMALL_H       136
#define SMALL_STRIDE  256
#define HALF_W        480    /* the small copy for a small radius, and on the way to the other, should one step be too much for the 2D engine */
#define HALF_H        272
#define HALF_STRIDE   512
#ifndef STUCK_US
#define STUCK_US      100000 /* the 2D engine does not answer. An enlarged picture is small without it: that waits longer */
#endif

static void picture_ready(fpvos_video_out *v, void *fb, uint64_t pts, uint64_t now);
static void *make_frame(fpvos_video_out *v, int w, int h, int stride, uint32_t size);
static void *make_shown(fpvos_video_out *v, int w, int h);
static int start_helper(fpvos_video_out *v, void *(*run)(void *));
static void *enlarge_worker(void *arg);

static int soft_fits(const fpvos_video_out *v) { return v->show_w == PANEL_W && v->show_h == PANEL_H && !v->strips_n; }

/* The 2D engine writes and reads memory, not the processor's caches: nothing of these rows stays in them */
static void from_memory(const uint8_t *p, int stride, int w, int rows) {
#if defined(__linux__) && defined(__aarch64__)
    for (int r = 0; r < rows; r++, p += stride)
        for (uintptr_t at = (uintptr_t)p & ~63ul; at < (uintptr_t)p + (size_t)w; at += 64) __asm__ volatile("dc civac, %0" :: "r"(at));
    __asm__ volatile("dsb sy");
#else
    (void)p; (void)stride; (void)w; (void)rows;
#endif
}

static uint8_t *soft_va(fpvos_video_out *v, const void *desc) {
    uint8_t *va = NULL;
    pthread_mutex_lock(&v->mu);
    for (int i = 0; i < v->buf_n; i++) if (v->buf[i].desc == desc) va = v->buf[i].va;
    pthread_mutex_unlock(&v->mu);
    return va;
}

static int soft_draw(fpvos_video_out *v, void *to, int w, int h, void *from) {
    __atomic_store_n(&v->draw_since, mono_us(), __ATOMIC_RELAXED);
    const int r = fpvos_enlarge_draw(&v->enlarge, to, from, w, h);
    __atomic_store_n(&v->draw_since, 0u, __ATOMIC_RELAXED);
    return r;
}

/* A small copy of the picture, from which the next ones are softened. 0: it is there */
static int soft_copy(fpvos_video_out *v, void *from) {
    const uint64_t t = mono_us();
    const int fine = !PB.step, w = fine ? HALF_W : SMALL_W, h = fine ? HALF_H : SMALL_H, stride = fine ? HALF_STRIDE : SMALL_STRIDE;
    uint8_t *y = fine ? v->half_va : v->small_va, *uv = y + stride * h;
    if (!(fine ? v->fine_works : v->small_ways)) { /* a colour that no picture has: does it write at all? */
        memset(y, 1, (size_t)(stride * h * 3 / 2));
        from_memory(y, stride, w, h + h / 2);
    }
    int r = 0;
    if (fine) r = soft_draw(v, v->half, HALF_W, HALF_H, from);
    else if (v->small_ways != 2) r = soft_draw(v, v->small, SMALL_W, SMALL_H, from);
    if (!fine && !v->small_ways) v->small_ways = r ? 2 : 1;
    if (!fine && v->small_ways == 2) {
        r = soft_draw(v, v->half, HALF_W, HALF_H, from);
        if (!r) r = soft_draw(v, v->small, SMALL_W, SMALL_H, v->half);
    }
    pb_cost((uint32_t)(mono_us() - t));
    if (r) return r;
    from_memory(y, stride, w, h + h / 2);
    const uint8_t *last = uv + (h / 2 - 1) * stride;
    int written = 0;
    for (int i = 0; i < w; i++) written |= last[i] != 1;
    if (!written) return -2;
    if (fine) v->fine_works = 1;
    pb_nv12(y, uv, stride, w, h, PANEL_W, PANEL_H);
    return 0;
}

/* The softened rows over a picture that the engine has just written. Only the panel's edges share a cache line with it */
static void soft_rows(uint8_t *y, int stride) {
    const pb_soft_t *s = PB.now;
    uint8_t *const part[2] = { y + s->y * stride + s->x, y + (PANEL_H + s->y / 2) * stride + s->x };
    const int edge = s->w > 2 * PB_CORNER ? PB_CORNER : s->w;
    for (int k = 0; k < 2; k++) {
        from_memory(part[k], stride, edge, s->h >> k);
        from_memory(part[k] + s->w - edge, stride, edge, s->h >> k);
    }
    for (int r = 0; r < PANEL_H; r += 12) pb_rows(y, y + PANEL_H * stride, stride, r, r + 12);
    for (int k = 0; k < 2; k++) from_memory(part[k], stride, s->w, s->h >> k);
}

/* mu is held */
static void soft_ends(fpvos_video_out *v, const char *why, int r) {
    if (v->soft < 0) return;
    v->soft = -1;
    fprintf(stderr, "video_out: panel blur: %s (%d), plain panels until the receiver starts again\n", why, r);
}

/* ---- in the thread that enlarges ---- */

/* A picture begins. 1: a panel is open, and it is to be softened */
static int soft_begin(fpvos_video_out *v, int soft, uint64_t now) {
    const uint64_t since = now - v->came;
    v->came = now;
    if (since < 100000u) v->gap = v->gap ? (v->gap * 15u + since) / 16u : since;
    if (!soft || !pb_begin(PANEL_W, PANEL_H)) return 0;
    if (!v->ahead) { /* 3 ms of a core in each picture's way to the display: ahead of ordinary threads, behind the one that empties the radio (2) */
        const struct sched_param sp = { .sched_priority = 1 };
        if (pthread_setschedparam(pthread_self(), SCHED_FIFO, &sp) != 0) (void)setpriority(PRIO_PROCESS, 0, -10);
        v->ahead = 1;
    }
    return 1;
}

/* mu is held. The picture is drawn, or `failed`. 1: it is not to be shown: newer ones have been without this thread, or the blur may be to blame
 * for the failure, and large pictures are tried without it first */
static int soft_drops(fpvos_video_out *v, int soft, int large, int failed) {
    if (v->stuck) return 1;
    if (!failed) return 0;
    if (soft) {
        soft_ends(v, "the 2D engine fails", failed);
        v->tries = N_TRIES;
    }
    return large && v->tries > 0 && v->tries-- > 0;
}

/* The picture is on its way: the small copy costs it nothing. `from` is still ours, or with the display until the next one, which only this thread brings */
static void soft_end(fpvos_video_out *v, int panel, int copied, void *from, uint64_t t0) {
    const uint32_t us = (uint32_t)(mono_us() - t0), most = SOFT_MOST(us, v->gap), late = us > most ? us - most : 0u;
    if (!panel) {
        if (v->gap) pb_plain(late); /* so many are late without us */
        return;
    }
    const uint32_t cost = __atomic_load_n(&PB.cost, __ATOMIC_RELAXED);
    const int small = PB.copies ? soft_copy(v, from) : -1;
    __atomic_store_n(&PB.cost, cost, __ATOMIC_RELAXED);
    if (((copied && PB.now) || PB.copies) && v->gap && mono_us() - t0 > SOFT_ROUND(v->gap)) pb_slow();
    const int none = PB.copies && small;
    pb_end(small == 0, us, late);
    if (!none) return;
    pthread_mutex_lock(&v->mu);
    soft_ends(v, "the 2D engine makes no small copy", small);
    v->tries = N_TRIES; /* and what it fails next may still come from that */
    pthread_mutex_unlock(&v->mu);
}

/* ---- in the decoder's ---- */

/* mu is held. A picture that needs no enlarging has to go through the thread all the same: a panel is open, or one before it is still there */
static int soft_wants(const fpvos_video_out *v) {
    return v->soft && (v->todo || v->soft_busy || (v->soft > 0 && soft_fits(v) && __atomic_load_n(&PB.live, __ATOMIC_ACQUIRE)));
}
/* mu is held. 1: the 2D engine does not answer since a panel was softened: pictures go past the thread, as they are */
static int soft_stuck(fpvos_video_out *v, uint64_t now) {
    const uint64_t draws = __atomic_load_n(&v->draw_since, __ATOMIC_RELAXED);
    if (!v->stuck && v->soft > 0 && draws && now > draws + (v->big ? 5u : 1u) * STUCK_US) {
        v->stuck = v->moves = 1;
        soft_ends(v, "the 2D engine does not answer", 0);
    }
    return v->stuck;
}

/* ---- the home screen's panel ---- */
static fpvos_video_out *g_soft_of; /* there is one at a time */
static int panel_weak(void) { return __atomic_load_n(&g_soft_of->weak, __ATOMIC_RELAXED); }
static void panel_say(const char *line) { printf("%s\n", line); }

/* soft_mu is held. The pictures it is laid over, where nothing is enlarged. 0: they are there */
static int soft_buffers(fpvos_video_out *v) {
    for (int i = 0; i < N_BIG_BUFS; i++) {
        if (v->big_frame[i]) continue;
        void *f = make_shown(v, PANEL_W, PANEL_H);
        if (!f) return -1;
        __atomic_store_n(&v->big_frame[i], f, __ATOMIC_RELEASE);
    }
    return 0;
}

static void *soft_small(fpvos_video_out *v, int w, int h, int stride, uint8_t **va) {
    void *f = make_frame(v, w, h, stride, (uint32_t)align_up(stride * h * 3 / 2, (int)sysconf(_SC_PAGESIZE)));
    if (!f) return NULL;
    U32(f, FRM_VALID_A) = (uint32_t)(stride * h);
    U32(f, FRM_VALID_B) = (uint32_t)(stride * h / 2);
    *va = soft_va(v, f);
    return f;
}

/* Memory, engine and thread for it, on the first request. 0: there is */
static int soft_open(fpvos_video_out *v) {
    if (!v->small) v->small = soft_small(v, SMALL_W, SMALL_H, SMALL_STRIDE, &v->small_va);
    if (!v->half) v->half = soft_small(v, HALF_W, HALF_H, HALF_STRIDE, &v->half_va);
    if (!v->small || !v->half) return -1;
    if (!v->engine) v->engine = fpvos_enlarge_open(&v->enlarge, g_hal_lib, 0) == 0;
    if (!v->engine || v->engine_failed || soft_buffers(v) != 0) return -1;
    if (!v->engine_runs && start_helper(v, enlarge_worker) != 0) return -1;
    v->engine_runs = 1;
    return 0;
}

static void panel_open(fpvos_video_out *v, const char *run_root, int weak) {
    __atomic_store_n(&v->weak, weak, __ATOMIC_RELAXED);
    if (!soft_fits(v)) return;
    if (!v->panels) {
        char file[200];
        if ((size_t)snprintf(file, sizeof file, "%s/" PB_FILE, run_root) >= sizeof file) return;
        v->panels = 1;
        g_soft_of = v;
        pb_start(file, panel_weak, panel_say);
    }
    if (weak || PB.runs) return;
    pthread_mutex_lock(&v->mu);
    const int soft = v->soft;
    pthread_mutex_unlock(&v->mu);
    if (soft || access(PB.file, F_OK) != 0) return;
    const int r = soft_open(v);
    pthread_mutex_lock(&v->mu);
    if (r) soft_ends(v, "no memory, or no 2D engine", r);
    else v->soft = 1;
    pthread_mutex_unlock(&v->mu);
    if (!r) pb_look();
}

void fpvos_video_panel(fpvos_video_out *v, const char *run_root, int weak) {
    if (!v || pthread_mutex_trylock(&v->soft_mu) != 0) return; /* the video starts anew: the next call is soon */
    panel_open(v, run_root, weak);
    pthread_mutex_unlock(&v->soft_mu);
}

#endif /* VIDEO_OUT_SOFT_H */
