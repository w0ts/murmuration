/*
 * fpvos_lend_test.c: the screen lent to a program that plays a recording, and taken again (video_out.c), while pictures go on coming.
 * The display, the decoder's part and the panel are the test's own: a plane that belongs to one at a time, over it the GUI lease with a
 * stand-in for core.display. At every moment each of the decoder's buffers is somewhere: none may be lost, none given twice.
 *
 * cc -O1 -g -std=gnu11 -Iinclude -Iservice -I<tinkerglass>/device/sdk -o t test/fpvos_lend_test.c service/fpvos_enlarge.c -lm -ldl -lpthread
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "../service/video_out.c"
#undef NDEBUG
#include <assert.h>

/* ---- the panel ---- */
static atomic_int g_timing, g_restore_fails, g_restores;       /* 1: a timing of ours */
int panel_out_open(panel_out *p, void *hal, void *disp) { (void)hal; (void)disp; p->guard = -1; return 0; }
int panel_out_align(panel_out *p, int h, int v, double at, double *refresh) {
    p->h = h; p->v = v;
    atomic_store(&g_timing, 1);
    (void)at;
    *refresh = (double)mono_us();
    return 0;
}
int panel_out_is_ours(const panel_out *p) { (void)p; return 1; }
void panel_out_again(panel_out *p) { (void)p; }
int panel_out_restore(panel_out *p) {
    if (atomic_load(&g_restore_fails)) return -1;
    atomic_fetch_add(&g_restores, 1);
    p->h = p->v = 0;
    atomic_store(&g_timing, 0);
    return 0;
}
int panel_out_reset(void *hal, void *disp) { (void)hal; (void)disp; return 0; }

/* ---- the display: it holds two pictures and gives back the older ---- */
static pthread_mutex_t d_mu = PTHREAD_MUTEX_INITIALIZER;
static int d_owner;                                             /* of the plane: 0 none, 1 us, 2 the player */
static void *d_has[2];
static disp_pop_cb d_pop;
static void *d_user;
static atomic_uint d_shown, d_wrong;
static int f_acquire(void *d, uint8_t m, int8_t *p) {
    (void)d; (void)m; (void)p;
    pthread_mutex_lock(&d_mu);
    const int r = d_owner ? -16 : 0;
    if (!r) d_owner = 1;
    pthread_mutex_unlock(&d_mu);
    return r;
}
static int f_release(void *d, int8_t p) {
    (void)d; (void)p;
    pthread_mutex_lock(&d_mu);
    if (d_owner != 1) atomic_fetch_add(&d_wrong, 1);
    d_owner = 0;
    d_has[0] = d_has[1] = NULL;                                 /* and never says so */
    d_pop = NULL;
    pthread_mutex_unlock(&d_mu);
    return 0;
}
static int f_pop(void *d, int8_t p, disp_pop_cb cb, void *u) { (void)d; (void)p; d_pop = cb; d_user = u; return 0; }
static int f_push(void *d, int8_t p, void *fb) {
    pthread_mutex_lock(&d_mu);
    if (d_owner != 1) atomic_fetch_add(&d_wrong, 1);
    void *const old = d_has[0];
    const disp_pop_cb cb = d_pop;
    d_has[0] = d_has[1];
    d_has[1] = fb;
    pthread_mutex_unlock(&d_mu);
    atomic_fetch_add(&d_shown, 1);
    if (old && cb) cb(d, p, old, d_user);
    return 0;
}
static int f_blend(void *d, int8_t p, void *c) { (void)d; (void)p; (void)c; return 0; }
static int f_sync(void *d) { (void)d; usleep(2000); return 0; }

/* ---- the decoder: a picture into every buffer that it is given ---- */
#define N N_FRAME_BUFS
static uint8_t g_desc[N][FRM_DESC_SZ];
static atomic_int g_free[N];                                    /* the decoder has it */
static atomic_uint g_twice;
static atomic_int g_quit;
static int f_decstrm(void *v, void *req) {
    (void)v;
    void *fb = ((void **)req)[0];
    for (int i = 0; i < N; i++) if (fb == g_desc[i] && atomic_exchange(&g_free[i], 1)) atomic_fetch_add(&g_twice, 1);
    return 0;
}
static void *decoder(void *arg) {
    fpvos_video_out *v = arg;
    for (int i = 0; !atomic_load(&g_quit); i = (i + 1) % N) {
        usleep(500);
        if (!atomic_exchange(&g_free[i], 0)) continue;
        U32(g_desc[i], FRM_VALID_A) = U32(g_desc[i], FRM_VALID_B) = 1;
        U64(g_desc[i], FRM_PTS) = mono_us();
        cb_frame_full(v, g_desc[i]);
    }
    return NULL;
}
static int with_decoder(void) { int n = 0; for (int i = 0; i < N; i++) n += atomic_load(&g_free[i]); return n; }

/* ---- core.display ---- */
static char g_hide[200], g_hidden[200];
static void *display(void *arg) {
    (void)arg;
    while (!atomic_load(&g_quit)) {
        const int fd = open(g_hide, O_RDONLY | O_CLOEXEC);
        const int held = fd >= 0 && flock(fd, LOCK_SH | LOCK_NB) != 0;
        if (fd >= 0) close(fd);
        const int ack = held ? open(g_hidden, O_WRONLY | O_CREAT | O_CLOEXEC, 0644) : -1;
        if (ack >= 0) close(ack);
        if (!held) (void)unlink(g_hidden);
        usleep(2000);
    }
    return NULL;
}
static int lease_free(void) {
    const int fd = open(g_hide, O_RDWR | O_CREAT, 0644), r = flock(fd, LOCK_EX | LOCK_NB);
    close(fd);
    return r == 0;
}
static int player(int on) {
    pthread_mutex_lock(&d_mu);
    const int ok = !on || !d_owner;
    if (ok) d_owner = on ? 2 : 0;
    pthread_mutex_unlock(&d_mu);
    return ok;
}
static void shows(void) {
    const unsigned n = atomic_load(&d_shown);
    for (int i = 0; i < 200 && atomic_load(&d_shown) < n + 20; i++) usleep(10000);
    assert(atomic_load(&d_shown) >= n + 20);
}

/* What five good seconds of pictures bring about (fpvos_panel.h, with a test of its own) */
#define FPS 90                                                  /* a rate that the panel can follow */
static void lock_wanted(fpvos_video_out *v) {
    pthread_mutex_lock(&v->mu);
    assert(v->follow);
    v->pace.at = (double)mono_us();
    v->pace.want = 1;
    pthread_mutex_unlock(&v->mu);
    for (int i = 0; i < 200 && !atomic_load(&g_timing); i++) usleep(10000);
    assert(atomic_load(&g_timing));
}

int main(void) {
    char root[] = "/tmp/fpvos_lend_XXXXXX", cmd[300];
    assert(mkdtemp(root) && setenv("TG_RUN_ROOT", root, 1) == 0);
    snprintf(g_hide, sizeof g_hide, "%s/" TG_FILE_GUI_HIDE, root);
    snprintf(g_hidden, sizeof g_hidden, "%s/" TG_FILE_GUI_HIDDEN, root);
    snprintf(cmd, sizeof cmd, "mkdir -p '%s/display'", root);
    assert(system(cmd) == 0);
    H.loaded = 1;
    H.aquire_plane = f_acquire; H.release_plane = f_release; H.reg_pop_cb = f_pop; H.push_frame = f_push; H.blending_set = f_blend;
    H.wait_sync = f_sync; H.decstrm = f_decstrm;
    pthread_t disp, dec, ret;
    assert(pthread_create(&disp, NULL, display, NULL) == 0);

    static fpvos_video_out v = { .plane = PLANE_VIDEO0, .w = 1920, .h = 1080, .stride = 2048, .panel_known = 1, .ui_shown = 1 };
    v.disp = &v; v.panel.guard = -1;
    pthread_mutex_init(&v.mu, NULL); pthread_mutex_init(&v.lease_mu, NULL); pthread_mutex_init(&v.plane_mu, NULL);
    pthread_cond_init(&v.strm_cv, NULL); pthread_cond_init(&v.ret_cv, NULL); pthread_cond_init(&v.big_cv, NULL);
    v.hide_fd = gui_hide_begin(255, 0);
    assert(v.hide_fd >= 0 && f_acquire(NULL, 6, &v.plane) == 0 && f_pop(NULL, 0, on_disp_pop, &v) == 0);
    for (int i = 0; i < N; i++) atomic_store(&g_free[i], 1);
    v.refreshes = 1;
    assert(start_helper(&v, refresh_worker) == 0 && pthread_create(&ret, NULL, return_worker, &v) == 0 && pthread_create(&dec, NULL, decoder, &v) == 0);
    assert(fpvos_video_follow(&v, FPS) == 0);
    shows();
    lock_wanted(&v);

    for (int round = 0; round < 25; round++) {
        assert(fpvos_video_lend(&v) == 0 && fpvos_video_lend(&v) == 0);
        assert(player(1) && lease_free() && !atomic_load(&g_timing));
        const unsigned n = atomic_load(&d_shown);
        fpvos_video_show_ui(&v, round & 1);                     /* the control thread goes on saying that */
        usleep(20000);
        assert(atomic_load(&d_shown) == n && !atomic_load(&g_timing));
        int most = 0;                                           /* all of them come back; some are on their way at any moment */
        for (int i = 0; i < 2000 && most < N; i++) { const int now = with_decoder(); if (now > most) most = now; usleep(300); }
        assert(most == N);
        assert(fpvos_video_take(&v) != 0);                      /* the player still has the plane; now we have the lease */
        assert(!lease_free());
        if (round % 5 == 0) assert(fpvos_video_lend(&v) == 0 && lease_free());      /* the next recording already */
        player(0);
        assert(fpvos_video_take(&v) == 0 && fpvos_video_take(&v) == 0);
        shows();
        if (round % 3 == 0) lock_wanted(&v);
    }
    lock_wanted(&v);                                            /* the panel follows the camera again */

    atomic_store(&g_restore_fails, 1);                          /* the panel keeps our timing: nothing is lent */
    assert(fpvos_video_lend(&v) != 0 && !player(1) && !lease_free());
    shows();
    atomic_store(&g_restore_fails, 0);
    assert(fpvos_video_lend(&v) == 0 && player(1));             /* and the end while it is lent */
    atomic_store(&g_quit, 1);
    pthread_join(dec, NULL);
    pthread_join(disp, NULL);
    v.ret_started = 1; v.ret_thread = ret; v.disp = NULL; v.vdec = &v;
    fpvos_video_close(&v);
    assert(!atomic_load(&d_wrong) && !atomic_load(&g_twice) && d_owner == 2);
    snprintf(cmd, sizeof cmd, "rm -rf '%s'", root);
    assert(system(cmd) == 0);
    printf("fpvos_lend: ok, %u pictures shown\n", atomic_load(&d_shown));
    return 0;
}
