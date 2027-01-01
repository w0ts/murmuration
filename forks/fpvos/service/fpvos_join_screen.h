/*
 * fpvos_join_screen.h: the receiver gives the screen to another program for a while and goes on receiving (include/fpvos_screen.h). Part of
 * fpvos_join.c, which includes it once behind its join_ctx; fpvos_join_front.h has the thread.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_JOIN_SCREEN_H
#define FPVOS_JOIN_SCREEN_H

typedef struct {
    char away[320], lend[320], answer[320], recording[320];
    fpvos_screen s;
    char said[24];          /* what `answer` says; "?": not known */
    fpvos_armed_seen seen;
    int disarmed;
} join_screen;

static int join_screen_files(join_screen *k) {
    memcpy(k->said, "?", 2u);
    return fpvos_run_file(k->away, sizeof k->away, TG_FPVOS_AWAY_FILE) != 0 || fpvos_run_file(k->lend, sizeof k->lend, TG_FPVOS_LEND_FILE) != 0 ||
           fpvos_run_file(k->answer, sizeof k->answer, TG_FPVOS_SCREEN_FILE) != 0 ||
           fpvos_run_file(k->recording, sizeof k->recording, TG_FPVOS_RECORDING_FILE) != 0 ? -1 : 0;
}

/* The number in the file of who asks: empty if there is none */
static void join_screen_number(const char *path, char out[12]) {
    char text[16];
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    const ssize_t n = fd >= 0 ? read(fd, text, sizeof text - 1u) : 0;
    if (fd >= 0) close(fd);
    text[n > 0 ? n : 0] = 0;
    if (sscanf(text, " %11[0-9]", out) != 1) out[0] = 0;
}

/* Tried again with the next look if it cannot be written: who asked waits meanwhile */
static void join_screen_say(join_screen *k) {
    char word[24] = "", number[12];
    const char *is = fpvos_screen_word(&k->s);
    if (is) {
        join_screen_number(is[0] == 'a' || (is[0] == 'k' && k->s.no_away) ? k->away : k->lend, number);
        snprintf(word, sizeof word, number[0] ? "%s %s" : "%s%s", is, number);
    }
    if (!strcmp(k->said, word)) return;
    const int ok = word[0] ? join_front_store(k->answer, word, strlen(word)) == 0 : unlink(k->answer) == 0 || errno == ENOENT;
    if (ok) snprintf(k->said, sizeof k->said, "%s", word);
}

/* Known to be disarmed by its flight controller, the same test as for its channel: it is not to fly unseen. While the link is lost there is no picture to miss, and it stays
 * as it was; one that comes back, or another one, has to say it anew */
static int join_screen_disarmed(join_ctx *c, join_screen *k) {
    if (!__atomic_load_n(&c->ui_linked, __ATOMIC_RELAXED)) return k->disarmed;
    pthread_mutex_lock(&c->s_mu);
    const uint32_t links = c->link.links;
    pthread_mutex_unlock(&c->s_mu);
    return join_disarmed(c, &k->seen, links);
}

/* From now on no picture goes to the decoder. 0: and it has none of ours in hand; -1: not now, the video starts anew or the decoder hangs */
static int join_screen_hold(join_ctx *c) {
    struct timespec dl;
    clock_gettime(CLOCK_REALTIME, &dl);
    dl.tv_sec++;
    pthread_mutex_lock(&c->au_mu);
    const int free = !c->again;
    if (free) {
        c->lent = 1;
        c->auq_head = c->auq_tail + (c->au_busy ? 1u : 0u);
        while (c->au_busy && pthread_cond_timedwait(&c->au_cv, &c->au_mu, &dl) == 0) { }
        if (c->au_busy) c->lent = 0;
    }
    const int ok = free && c->lent;
    pthread_mutex_unlock(&c->au_mu);
    return ok ? 0 : -1;
}
static void join_screen_feed(join_ctx *c) {
    pthread_mutex_lock(&c->au_mu);
    c->lent = 0;
    c->au_wait_key = join_now_us(); /* what the decoder had is long gone */
    pthread_cond_broadcast(&c->au_cv); /* the video may have to start anew */
    pthread_mutex_unlock(&c->au_mu);
    join_on_damage(c);
}

/* 0: done, or it will not be: `ok`. -1: again with the next look */
static int join_screen_to(join_ctx *c, int to, int *ok) {
    if (to == FPVOS_SCREEN_OURS) {
        *ok = fpvos_video_take(c->vout) == 0;
        if (*ok) join_screen_feed(c);
        return 0;
    }
    if (join_screen_hold(c) != 0) return -1;
    *ok = fpvos_video_lend(c->vout, to == FPVOS_SCREEN_AWAY) == 0;
    if (!*ok) join_screen_feed(c);
    return 0;
}

static void join_screen_look(join_ctx *c, join_screen *k) {
    static const char *const what[] = { "is ours again", "is DJI's for its camera view, the link goes on", "is lent, the link goes on" };
    fpvos_screen_in in = { .away = fpvos_lock_held(k->away), .lend = fpvos_lock_held(k->lend) };
    k->disarmed = join_screen_disarmed(c, k); /* at every look: it has to be so for a while */
    in.disarmed = k->disarmed;
    if (in.away || in.lend) in.busy = !fpvos_ui_gone(c->ui) || access(k->recording, F_OK) == 0;
    const int to = fpvos_screen_step(&k->s, &in);
    if (to == FPVOS_SCREEN_OURS) join_screen_say(k); /* who has it is to know at once */
    if (to != k->s.has) {
        int ok = 0;
        if (join_screen_to(c, to, &ok) != 0) return;
        if (ok || to != FPVOS_SCREEN_OURS) printf("join: the screen %s\n", ok ? what[to] : "stays ours");
        fpvos_screen_done(&k->s, to, ok);
    }
    join_screen_say(k);
}

/* DJI's camera view is closed for a receiver that starts (preload/camera_view.c): a tap may be 8 s on its way, closing takes 1 s and its end 1.5 s
 * more. One that is still open then stays open */
#ifndef JOIN_VIEW_MS /* tests have their own */
#define JOIN_VIEW_MS 14000
#endif

/* Before the receiver opens the screen and the decoder, and before it takes the radio. The one before this one may have given them away; another
 * program is let finish. DJI's camera view that does not close ends the receiver, and with it the session: it would keep the radio with no picture */
static void join_screen_wait(join_ctx *c) {
    join_screen k = { 0 };
    int told = 0;
    uint64_t view_us = 0u;
    if (!c->session || join_screen_files(&k) != 0) return;
    while (!g_stop) {
        k.s.has = fpvos_lock_held(k.away) ? FPVOS_SCREEN_AWAY : fpvos_lock_held(k.lend) ? FPVOS_SCREEN_LENT : FPVOS_SCREEN_OURS;
        /* DJI's UI is not seen from here on. A lent screen is another program's, its lease, too */
        if (k.s.has == FPVOS_SCREEN_LENT) fpvos_video_lease_end(); /* taken while it was away */
        else (void)fpvos_video_lease(k.s.has == FPVOS_SCREEN_AWAY ? FPVOS_OTHERS_BACK : 0);
        join_screen_say(&k);
        if (k.s.has == FPVOS_SCREEN_OURS) return;
        const uint64_t now = join_now_us();
        if (k.s.has != FPVOS_SCREEN_AWAY) view_us = 0u;
        else if (!view_us) view_us = now;
        else if (now - view_us >= JOIN_VIEW_MS * 1000u) {
            printf("join: DJI's camera view does not close: no picture\n");
            join_stop_link(c, FPVOS_END_VIEW);
            k.s.has = FPVOS_SCREEN_OURS; /* no answer stays behind */
            join_screen_say(&k);
            return;
        }
        if (!told++) printf("join: another program has the screen: waiting for it\n"), fflush(stdout);
        usleep(100000);
    }
}

#endif /* FPVOS_JOIN_SCREEN_H */
