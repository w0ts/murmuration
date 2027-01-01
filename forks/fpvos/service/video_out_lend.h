/*
 * video_out_lend.h: the screen lent to another program, and taken back (fpvos_video_lend(), fpvos_video_take()).
 * Part of video_out.c, which includes it once.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef VIDEO_OUT_LEND_H
#define VIDEO_OUT_LEND_H

#define PANEL_GIVE_MS 3000 /* own_again() of panel_out.c takes 0.1 s, or 1.1 before it gives up */
#define QUIET_MS      300  /* the decoder ends what it has */
#define AGAIN_MS      2000 /* fpvos_video_again() */
#define LEASE_TRIES   2

/* 0: the panel has its own timing, and nothing sets another before panel_take() */
static int panel_give(fpvos_video_out *v) {
    const struct timespec dl = in_ms(PANEL_GIVE_MS);
    pthread_mutex_lock(&v->mu);
    v->panel_give = 1;
    while (!v->panel_given && v->refreshes && pthread_cond_timedwait(&v->big_cv, &v->mu, &dl) == 0) { }
    const int ok = v->panel_given > 0 || (!v->refreshes && !v->panel.h);
    pthread_mutex_unlock(&v->mu);
    return ok ? 0 : -1;
}
static void panel_take(fpvos_video_out *v) {
    pthread_mutex_lock(&v->mu);
    v->panel_give = v->panel_given = 0;
    const unsigned fps = v->refreshes ? v->follow_fps : 0u;
    pthread_mutex_unlock(&v->mu);
    if (fps) (void)fpvos_video_follow(v, fps);
}

/* mu is held */
static int strm_busy_any(const fpvos_video_out *v) {
    int n = 0;
    for (int i = 0; i < N_STRM_BUFS; i++) n += v->strm_busy[i];
    for (int k = 0; k < FPVOS_STRIPS_MAX; k++)
        for (int i = 0; i < N_STRIP_STRM; i++) n += v->strip[k].strm_busy[i];
    return n;
}
/* Nothing is being decoded, or will be: a decoder that begins beside one that decodes takes the goggles down. 0: so it is */
static int decoders_quiet(fpvos_video_out *v) {
    const struct timespec dl = in_ms(QUIET_MS);
    int busy;
    pthread_mutex_lock(&v->mu);
    while ((busy = strm_busy_any(v)) != 0 && !atomic_load(&v->dec_gone) && pthread_cond_timedwait(&v->strm_cv, &v->mu, &dl) == 0) { }
    const int gone = atomic_load(&v->dec_gone);
    pthread_mutex_unlock(&v->mu);
    if (busy && !gone) return -1;
    usleep(50000); /* its input is taken: the last picture may still be on its way */
    return 0;
}

/* What the display had, and what waited for it, goes back. Not while the video starts anew, which takes all buffers. 0: done */
static int plane_give(fpvos_video_out *v) {
    void *back[32 + N_WAITING];
    int n = 0;
    const struct timespec dl = in_ms(AGAIN_MS);
    pthread_mutex_lock(&v->mu);
    while (v->paused && pthread_cond_timedwait(&v->ret_cv, &v->mu, &dl) == 0) { }
    if (v->paused) {
        pthread_mutex_unlock(&v->mu);
        return -1;
    }
    v->working++;
    pthread_mutex_unlock(&v->mu);

    pthread_mutex_lock(&v->plane_mu);
    v->lent = 1;
    if (H.wait_sync) (void)H.wait_sync(v->disp); /* the last one handed over is on the panel */
    if (H.release_plane(v->disp, v->plane) != 0) fprintf(stderr, "video_out: the plane is not released\n");
    pthread_mutex_unlock(&v->plane_mu);

    pthread_mutex_lock(&v->mu);
    for (int i = 0; i < 32; i++) {
        if (v->held[i].fb) back[n++] = v->held[i].fb;
        v->held[i].fb = NULL;
    }
    const int shown = n;
    for (int i = 0; i < v->waiting_n; i++) back[n++] = v->waiting[i].fb;
    v->waiting_n = 0;
    v->ready_n = 0u;
    pthread_mutex_unlock(&v->mu);
    for (int i = 0; i < n; i++) {
        if (i < shown) release_shown(v, back[i]);
        else never_shown(v, back[i]);
    }
    pthread_mutex_lock(&v->mu);
    work_done(v);
    pthread_mutex_unlock(&v->mu);
    return 0;
}

static void lease_drop(fpvos_video_out *v) {
    pthread_mutex_lock(&v->lease_mu);
    gui_hide_end(v->hide_fd);
    v->hide_fd = -1;
    pthread_mutex_unlock(&v->lease_mu);
}
static int lease_have(fpvos_video_out *v) {
    if (!v->leased || v->hide_fd >= 0) return 0;
    int fd = gui_hide_begin();
    for (int i = 0; fd < 0 && i < LEASE_TRIES; i++) { /* whoever looks whether somebody has it, has it for that moment */
        usleep(5000);
        fd = gui_hide_begin();
    }
    if (fd < 0) return -1;
    pthread_mutex_lock(&v->lease_mu);
    v->hide_fd = fd;
    (void)lease_write(v, v->ui_shown, v->keys);
    pthread_mutex_unlock(&v->lease_mu);
    return 0;
}

int fpvos_video_lend(fpvos_video_out *v, int keep_lease) {
    if (!v || !v->disp || v->lent || v->over_plane >= 0) return -1;
    if (decoders_quiet(v) != 0) return -1;
    if (panel_give(v) != 0 || plane_give(v) != 0) {
        panel_take(v);
        return -1;
    }
    if (!keep_lease) lease_drop(v);
    return 0;
}

int fpvos_video_take(fpvos_video_out *v) {
    if (!v || !v->disp) return -1;
    if (!v->lent) return 0;
    if (lease_have(v) != 0) return -1;
    int8_t plane = PLANE_VIDEO0;
    if (H.aquire_plane(v->disp, ACQUIRE_MODE, &plane) != 0) return -1; /* the lease is kept: nobody new begins */
    pthread_mutex_lock(&v->plane_mu);
    v->plane = plane;
    v->lent = 0;
    const int ok = place_at(v, v->at_x, v->at_y) == 0 && H.reg_pop_cb(v->disp, v->plane, on_disp_pop, v) == 0;
    if (!ok) {
        v->lent = 1;
        (void)H.release_plane(v->disp, v->plane);
    }
    pthread_mutex_unlock(&v->plane_mu);
    if (!ok) return -1;
    panel_take(v);
    return 0;
}

#endif
