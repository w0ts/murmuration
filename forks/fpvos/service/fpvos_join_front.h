/*
 * fpvos_join_front.h: the receiver and another program on the goggles that shows what it knows (include/fpvos_front.h). Part of fpvos_join.c, which
 * includes it once behind its join_ctx and join_sample(), and has only the calls. A thread of its own, over all links of a session; it does nothing
 * but look for some files until there is such a program.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_JOIN_FRONT_H
#define FPVOS_JOIN_FRONT_H

#define JOIN_FRONT_LOOK_US 50000u
#define JOIN_FRONT_READ    5        /* looks between two at the file */
#define JOIN_FRONT_SET     10       /* and at the settings */
#define JOIN_FRONT_SAY_US  1000000u
#define JOIN_FRONT_NO_US   5000000u /* so long it says why it does not pair */
#define JOIN_FRONT_LOST_US 500000u  /* no picture for so long: that is told at once, as is the next one */

typedef struct {
    pthread_t thr;
    int runs, done;             /* done: __atomic */
    char front[320], readings[320], letters[320];
    join_figures figures;
    uint64_t armed_since, hot_us, said_us;
    uint64_t refused_us;        /* a pairing, 0: none */
    int told;                   /* the files are there */
    int comes;                  /* pictures did, when they were written */
} join_front;

/* The whole file or, on an error, the one before */
static int join_front_store(const char *path, const void *text, size_t n) {
    char next[330];
    snprintf(next, sizeof next, "%s.new", path);
    FILE *f = fopen(next, "we");
    if (!f) return -1;
    const int put = fwrite(text, 1u, n, f) == n;
    if (fclose(f) == 0 && put && rename(next, path) == 0) return 0;
    (void)unlink(next);
    return -1;
}

#include "fpvos_join_screen.h"

static int join_front_say(join_ctx *c, join_front *k, uint64_t now) {
    fpvos_ui_link l;
    char text[FPVOS_READ_TEXT], warn[64] = "";
    uint8_t letters[FPVOS_LETTERS_MOST];
    static const ar8030_osd_parser none;
    ar8030_air_report air = none.air;
    size_t letters_n = 0u;
    double camera_hz, camera_s, screen_hz, screen_s;
    const int64_t ms = (int64_t)(now / 1000u);
    join_sample(c, &k->figures, &l);
    pthread_mutex_lock(&c->rx_mu);
    if (c->rx) { /* none while the next link begins */
        const ar8030_osd_parser *p = fpvos_rx_osd(c->rx);
        air = p->air;
        if (p->screen.count) letters_n = fpvos_letters_text(letters, &p->screen, (int64_t)(c->osd_came_us / 1000u));
    }
    pthread_mutex_unlock(&c->rx_mu);
    fpvos_video_rates(c->vout, &camera_hz, &camera_s, &screen_hz, &screen_s);
    const int linked = l.linked, reports = linked && air.count != 0u, fc = fpvos_ui_armed(c->ui);
    const int own = fpvos_armed(&k->armed_since, reports ? fpvos_low_said(&k->hot_us, air.low_power, air.temp_c, now) : -1, reports ? air.low_setting : -1, now);
    const int armed = fc >= 0 ? fc : own == FPVOS_ARMED_YES ? 1 : own == FPVOS_ARMED_NO ? 0 : FPVOS_READ_NONE;
    const int said = fpvos_fc_said_armed(&c->fc, linked, now);
    const uint32_t say = __atomic_load_n(&c->own_say, __ATOMIC_RELAXED);
    if (say) (void)fpvos_air_text((int)(say >> 16), (int)(say & 0xffffu), warn, sizeof warn);
    if (k->refused_us && now - k->refused_us < JOIN_FRONT_NO_US) snprintf(warn, sizeof warn, "No pairing: armed or unknown");
    fpvos_hud_in in;
    join_hud(&in, c);
    const fpvos_readings r = {
        .linked = linked, .pairing = l.pairing, .channel = l.channel, .mhz = l.mhz,
        .width = linked ? l.width_mhz : FPVOS_READ_NONE, .mcs = linked && l.mcs != -99 ? l.mcs : FPVOS_READ_NONE,
        .quality = linked ? l.quality : FPVOS_READ_NONE, .kbps = linked ? l.kbps : FPVOS_READ_NONE, .fps = linked ? l.fps : FPVOS_READ_NONE,
        .latency = l.latency_ms >= 0 ? l.latency_ms : FPVOS_READ_NONE, .armed = linked ? armed : FPVOS_READ_NONE,
        .fc_armed = said >= 0 ? said : FPVOS_READ_NONE,
        .power = reports && air.power ? air.power : FPVOS_READ_NONE, .air_temp = reports && air.temp_c != AR8030_NO_TEMP ? air.temp_c : FPVOS_READ_NONE,
        .ants = in.ants, .levels = linked ? in.levels : 0u,
        .video_width = (unsigned)l.video_width, .video_height = (unsigned)l.video_height, .video_fps = (unsigned)l.video_fps,
        .last_ms = (int64_t)(l.last_video_us / 1000u), .screen_hz = screen_s >= 1.0 ? screen_hz : 0.0,
        .model = air.model, .warn = warn, .hud = !fpvos_ui_gone(c->ui),
    };
    const size_t n = fpvos_readings_text(text, sizeof text, &r, ms);
    int bad = !n || join_front_store(k->readings, text, n) != 0;
    if (letters_n) bad |= join_front_store(k->letters, letters, letters_n) != 0;
    return bad ? -1 : 0;
}

/* Letters that nobody sends any more are not left on the screen: the last voltage would stand there for good. The next ones bring them back */
static void join_front_osd(join_ctx *c, const fpvos_front *front, uint64_t now) {
    static const ar8030_osd_screen none;
    pthread_mutex_lock(&c->rx_mu);
    if (fpvos_osd_is_old(front, c->osd_us, now)) {
        c->osd_us = 0u;
        fpvos_osd_link_screen(&c->osd, &none);
        fpvos_ui_osd(c->ui, &none);
        printf("join: no OSD data from the air unit: it is off the screen\n");
    }
    pthread_mutex_unlock(&c->rx_mu);
}

/* Another program wants to pair, as the fpvOS UI's button does: the session starts the receiver for it. Not from a picture that may be of one in the
 * air; what is asked for in vain is removed, or it would come true after landing */
static void join_front_pair(join_ctx *c, join_front *k, int may, uint64_t now) {
    char path[320];
    if (g_stop || fpvos_run_file(path, sizeof path, TG_FPVOS_PAIR_FILE) != 0 || access(path, F_OK) != 0) return;
    if (!may) {
        if (unlink(path) == 0) printf("join: no pairing: the air unit is armed, or does not say that it is not\n");
        k->refused_us = now;
        return;
    }
    printf("join: another program asks for pairing\n");
    __atomic_store_n(&c->end, FPVOS_END_SETTING, __ATOMIC_SEQ_CST);
    g_stop = 1;
}

/* Another HUD is chosen. The two need the screen's planes in another way, and DJI's service for one of them stopped: the session starts the receiver
 * anew. Only the flight controller's own word that it is disarmed is enough for that (fpvos_fc_said.h), not the air unit's low power and not a text on
 * the OSD. What was changed while that was not known waits for the next start: no break in the picture on landing */
static void join_front_hud(join_ctx *c, int *was, int may) {
    const int now = fpvos_setting_ui();
    if (now == *was) return;
    *was = now;
    if (now == c->hud_set || g_stop) return;
    printf("join: another HUD is chosen%s\n", may ? "" : ": from the next start, the flight controller does not say disarmed");
    if (!may) return;
    __atomic_store_n(&c->end, FPVOS_END_SETTING, __ATOMIC_SEQ_CST);
    g_stop = 1;
}

static void join_front_gone(join_front *k) {
    (void)unlink(k->readings);
    (void)unlink(k->letters);
    k->told = 0;
}

typedef struct {
    join_ctx *c;
    join_front k;
    join_screen screen;
    uint64_t may_fly_us;        /* fpvos_pair_may() */
    uint64_t noted_us;          /* the same, as the next receiver finds it (fpvos_left_behind.h) */
    char may_fly[320], boot[64];
} join_front_run;

/* A link that is not known to be disarmed: it may be flying */
static void join_front_may_fly(join_front_run *r, uint64_t now) {
    r->may_fly_us = now;
    if (r->noted_us && now - r->noted_us < FPVOS_MAY_FLY_EVERY_US) return;
    r->noted_us = now; /* also when it cannot be written: not with every look */
    if (r->boot[0] && fpvos_may_fly_note(r->may_fly, r->boot, now) == 0) return;
    printf("join: that it may be flying is not noted for the next receiver%s\n", fpvos_may_fly_unknown(r->may_fly) == 0 ? ": it will wait" : "");
}

/* The error correction needs the processor, or there is no link: the panels are plain. As the signal's bars: one or none */
#define JOIN_FRONT_WEAK 25
static int join_front_weak(const join_ctx *c) {
    return !__atomic_load_n(&c->ui_linked, __ATOMIC_RELAXED) || __atomic_load_n(&c->hud_quality, __ATOMIC_RELAXED) <= JOIN_FRONT_WEAK;
}

static void *join_front_worker(void *arg) {
    join_front_run *r = (join_front_run *)arg;
    join_front *k = &r->k;
    int failed = 0, hud = r->c->hud_set;
    fpvos_front front = { 0 };
    join_front_gone(k); /* left by a receiver that crashed */
    for (unsigned i = 0u; !__atomic_load_n(&k->done, __ATOMIC_ACQUIRE); i++) {
        if (i % JOIN_FRONT_READ == 0u) front = fpvos_front_read(k->front);
        const uint64_t now = join_now_us();
        fpvos_video_panel(r->c->vout, fpvos_run_root(), join_front_weak(r->c));
        join_screen_look(r->c, &r->screen); /* and whether it is disarmed */
        fpvos_video_others_keys(r->c->vout, (front.keys ? FPVOS_OTHERS_BARS : 0) | (r->screen.s.has == FPVOS_SCREEN_AWAY ? FPVOS_OTHERS_BACK : 0));
        fpvos_ui_others_keys(r->c->ui, front.keys);
        if (i % JOIN_FRONT_READ == 0u) join_front_osd(r->c, &front, now);
        const int linked = __atomic_load_n(&r->c->ui_linked, __ATOMIC_RELAXED);
        if (linked && !r->screen.disarmed) join_front_may_fly(r, now);
        const int may = fpvos_pair_may(linked, r->screen.disarmed, r->may_fly_us, now);
        __atomic_store_n(&r->c->pair_may, may, __ATOMIC_RELAXED);
        if (front.keys) join_front_pair(r->c, k, may, now);
        /* One that was lost while it was not known is not given up for it, however long ago: only for pairing, after a minute */
        if (i % JOIN_FRONT_SET == 0u) join_front_hud(r->c, &hud, r->screen.disarmed || (!linked && !r->may_fly_us));
        const int hangs = fpvos_ui_hangs(r->c->ui, __atomic_load_n(&r->c->last_video_us, __ATOMIC_RELAXED), now);
        if (hangs == FPVOS_UI_COVERS || (hangs == FPVOS_UI_STILL && !__atomic_load_n(&r->c->ui_linked, __ATOMIC_RELAXED))) join_ui_hung(r->c);
        const uint64_t last = __atomic_load_n(&r->c->last_video_us, __ATOMIC_RELAXED);
        const int comes = last && now < last + JOIN_FRONT_LOST_US;
        if (front.readings && (now - k->said_us >= JOIN_FRONT_SAY_US || comes != k->comes)) {
            k->said_us = now;
            k->comes = comes;
            k->told = 1;
            if (join_front_say(r->c, k, now) != 0 && !failed++) printf("join: the readings cannot be written: %s\n", strerror(errno));
        } else if (!front.readings && k->told) {
            join_front_gone(k);
        }
        usleep(JOIN_FRONT_LOOK_US);
    }
    join_front_gone(k);
    if (r->screen.s.has == FPVOS_SCREEN_OURS) (void)unlink(r->screen.answer); /* else its answer stays true */
    return NULL;
}

/* From the time the video output is open until before it, and the UI, close */
static void join_front_start(join_ctx *c, join_front_run *r) {
    memset(r, 0, sizeof *r);
    r->c = c;
    r->k.figures.latency = -1;
    if (!c->session || join_screen_files(&r->screen) != 0 || fpvos_run_file(r->k.front, sizeof r->k.front, TG_FPVOS_FRONT_FILE) != 0 ||
        fpvos_run_file(r->may_fly, sizeof r->may_fly, TG_FPVOS_MAY_FLY_FILE) != 0 ||
        fpvos_run_file(r->k.readings, sizeof r->k.readings, TG_FPVOS_READINGS_FILE) != 0 ||
        fpvos_run_file(r->k.letters, sizeof r->k.letters, TG_FPVOS_LETTERS_FILE) != 0) return;
    (void)fpvos_boot_read(r->boot, sizeof r->boot); /* without it no note is of this start: then one that is there is not taken for another's */
    r->may_fly_us = r->boot[0] ? fpvos_may_fly_noted(r->may_fly, r->boot, join_now_us()) : join_now_us();
    r->k.runs = pthread_create(&r->k.thr, NULL, join_front_worker, r) == 0;
    if (!r->k.runs) printf("join: no thread for the readings\n");
}
static void join_front_stop(join_front_run *r) {
    if (!r->k.runs) return;
    __atomic_store_n(&r->k.done, 1, __ATOMIC_RELEASE);
    pthread_join(r->k.thr, NULL);
    r->k.runs = 0;
}

#endif /* FPVOS_JOIN_FRONT_H */
