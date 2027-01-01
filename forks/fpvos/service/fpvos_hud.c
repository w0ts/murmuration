/*
 * fpvos_hud.c — the reception HUD (fpvos_hud.h). After view/hud.c of tinkerglass-mod-analog.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "fpvos_hud.h"

#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <sched.h>
#include <stdio.h>
#include <string.h>
#include <sys/eventfd.h>
#include <sys/file.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <unistd.h>

#include "fpvos_front.h"
#include "g3_analog_hud.h"
#include "tg_contract.h"
#include "tg_fpvos_contract.h"
#include "tg_popup.h"

_Static_assert(FPVOS_HUD_OFF == G3H_SIDE_OFF && FPVOS_HUD_LEFT == G3H_SIDE_LEFT && FPVOS_HUD_RIGHT == G3H_SIDE_RIGHT && FPVOS_HUD_CENTER == G3H_SIDE_CENTER &&
               FPVOS_HUD_BOTTOM == G3H_VPOS_BOTTOM && FPVOS_HUD_MIDDLE == G3H_VPOS_MIDDLE && FPVOS_HUD_TOP == G3H_VPOS_TOP && FPVOS_HUD_SMALL == G3H_SIZE_SMALL &&
               FPVOS_HUD_MEDIUM == G3H_SIZE_MEDIUM && FPVOS_HUD_LARGE == G3H_SIZE_LARGE && FPVOS_HUD_XLARGE == G3H_SIZE_XLARGE, "the renderer's numbers");

#define LOOK_MS 200
#define LOW     10          /* looks, 2 s */

/* As the other mods count them */
static int level_bars(int db) { return db >= -55 ? 4 : db >= -65 ? 3 : db >= -75 ? 2 : db >= -85 ? 1 : 0; }

static void settle(int *shown, int now, int by) { if (now > *shown + by || now < *shown - by) *shown = now; }

/* What is on the screen: levels move it by more than 1 or 2 dB only, the quality by more than 5. `low`: looks without a bar on any antenna,
 * up and down; `weak`: that has lasted */
typedef struct { int db, ant[G3H_ANTS], quality, low, weak; } hud_shown;

static void hud_params(const fpvos_hud_in *in, const fpvos_hud_set *set, hud_shown *shown, g3h_params_t *out) {
    static const int ROW[4] = { G3H_R0, G3H_R1, G3H_A2, G3H_A3 };
    memset(out, 0, sizeof *out); /* its padding too: the renderer compares it */
    out->side = set->side;
    out->vpos = set->vpos;
    out->size = set->size;
    if (in->mhz > 0 && in->mhz < 10000) snprintf(out->channel, sizeof out->channel, "%d", in->mhz);
    else memcpy(out->channel, "--", 3u);
    /* The colour: what gets lost. 80: 1 % of the blocks, 55: 5 %, 20: 20 % */
    settle(&shown->quality, in->quality, 5);
    out->quality = shown->quality >= 70 ? 3 : shown->quality >= 35 ? 2 : 1;

    if (in->ant_div) {
        /* Goggles 3 6-antenna mode: A0/A1 (fold-up paddles), A2/A3 (nose X), H0/H1 (headband). */
        const uint32_t rx_b2 = in->ant_div & 3u;
        const uint32_t tx_cm = (in->ant_div >> 2) & 3u;
        const uint32_t tx_b2 = (in->ant_div >> 4) & 3u;
        out->shown = (1u << G3H_A2) | (1u << G3H_A3) | (1u << G3H_R0) | (1u << G3H_R1) | (1u << G3H_H0) | (1u << G3H_H1);
        if (in->ants & 1u) out->used |= 1u << G3H_H0;
        if (in->ants & 2u) out->used |= 1u << G3H_H1;
        if (in->ants & 4u) out->used |= 1u << ((rx_b2 & 1u) ? G3H_R0 : G3H_A2);
        if (in->ants & 8u) out->used |= 1u << ((rx_b2 & 2u) ? G3H_R1 : G3H_A3);
        if (tx_cm & 1u) out->tx_mask |= 1u << ((tx_b2 & 1u) ? G3H_R0 : G3H_A2);
        if (tx_cm & 2u) out->tx_mask |= 1u << ((tx_b2 & 2u) ? G3H_R1 : G3H_A3);
        if (!(out->cvbs_ok = in->video)) {
            shown->low = shown->weak = 0;
            return;
        }
        int lv[G3H_ANTS];
        lv[G3H_A2] = (int)(in->ant_rssi & 0xffu);
        lv[G3H_A3] = (int)((in->ant_rssi >> 8) & 0xffu);
        lv[G3H_R0] = (int)((in->ant_rssi >> 16) & 0xffu);
        lv[G3H_R1] = (int)((in->ant_rssi >> 24) & 0xffu);
        lv[G3H_H0] = (int)(in->levels & 0xffu);
        lv[G3H_H1] = (int)((in->levels >> 8) & 0xffu);
        /* Fallback to active lane level before first probe populates ant_rssi. */
        if (!lv[(rx_b2 & 1u) ? G3H_R0 : G3H_A2]) lv[(rx_b2 & 1u) ? G3H_R0 : G3H_A2] = (int)((in->levels >> 16) & 0xffu);
        if (!lv[(rx_b2 & 2u) ? G3H_R1 : G3H_A3]) lv[(rx_b2 & 2u) ? G3H_R1 : G3H_A3] = (int)((in->levels >> 24) & 0xffu);
        int best = -128, bars = 0;
        for (int s = 0; s < G3H_ANTS; s++) {
            const int active = (out->used >> s & 1u) != 0u;
            if (!lv[s]) continue;
            settle(&shown->ant[s], lv[s] - 128, 2);
            out->bars[s] = level_bars(shown->ant[s]);
            if (!active) continue;
            if (lv[s] - 128 > best) best = lv[s] - 128;
            if (out->bars[s] > bars) bars = out->bars[s];
        }
        if (best > -128) settle(&shown->db, best, 1);
        out->sig_db = shown->db;
        if (best == -128) return;
        if (!bars) shown->low += shown->low < LOW;
        else shown->low -= shown->low > 0;
        if (shown->low == LOW) shown->weak = 1;
        else if (!shown->low) shown->weak = 0;
        if (shown->weak && out->quality > 2) out->quality = 2;
        return;
    }

    for (int a = 0; a < 4; a++) if (in->ants >> a & 1u) out->used |= 1u << ROW[a];
    out->shown = 1u << G3H_A2 | 1u << G3H_A3 | 1u << G3H_R0 | 1u << G3H_R1;
    if (!(out->cvbs_ok = in->video)) { /* NO SIG: no level, no bars */
        shown->low = shown->weak = 0;
        return;
    }
    int best = -128, bars = 0;
    for (int a = 0; a < 4; a++) {
        const int level = (int)(in->levels >> (8 * a) & 0xffu);
        if (!(in->ants >> a & 1u) || !level) continue;
        settle(&shown->ant[a], level - 128, 2);
        out->bars[ROW[a]] = level_bars(shown->ant[a]);
        if (level - 128 > best) best = level - 128;
        if (out->bars[ROW[a]] > bars) bars = out->bars[ROW[a]];
    }
    if (best > -128) settle(&shown->db, best, 1); /* else as it was: the modem says none for a moment */
    out->sig_db = shown->db;
    if (best == -128) return;
    /* Below the last bar the link still holds, at its slowest rates: amber once it has stayed there. A fading signal crosses it many times */
    if (!bars) shown->low += shown->low < LOW;
    else shown->low -= shown->low > 0;
    if (shown->low == LOW) shown->weak = 1;
    else if (!shown->low) shown->weak = 0;
    if (shown->weak && out->quality > 2) out->quality = 2;
}

/* ---- the goggles' battery ---- */

/* A report comes every 2 s, among up to 100 KB/s of others. Looked at every 2 s; a look without a new one keeps the value, for about 14 s */
#define BATTERY_TAIL (256 * 1024)
#define BATTERY_MISSED 7
typedef struct { int pct, charging, missed; long at; } hud_battery;
#define BATTERY_NONE ((hud_battery){ -1, 0, 0, -1 })

static int battery_read(const char *path, int *soc, int *charging, long *at) {
    FILE *f = path && *path ? fopen(path, "re") : NULL;
    if (!f) return 0;
    static char buf[BATTERY_TAIL + 1];
    size_t got = 0;
    long from = 0;
    if (fseek(f, 0, SEEK_END) == 0) {
        const long n = ftell(f), take = n > BATTERY_TAIL ? BATTERY_TAIL : n;
        from = n - take;
        if (take > 0 && fseek(f, from, SEEK_SET) == 0) got = fread(buf, 1, (size_t)take, f);
    }
    fclose(f);
    for (size_t i = 0; i < got; i++) if (!buf[i]) buf[i] = ' ';
    while (got && buf[got - 1] != '\n') got--; /* a line still being written: 97 could read as 9 */
    buf[got] = 0;
    const char *last = NULL;
    for (const char *q = strstr(buf, "real_soc:"); q; q = strstr(q + 1, "real_soc:")) last = q;
    int v = 0, ch = 0;
    if (!last || sscanf(last, "real_soc:%d", &v) != 1 || v < 0 || v > 100) return 0;
    const char *c = strstr(last, "bat_on_charge:");
    *soc = v;
    *at = from + (last - buf);
    *charging = c && c < last + strcspn(last, "\n") && sscanf(c, "bat_on_charge:%d", &ch) == 1 && ch != 0;
    return 1;
}

static void battery_look(hud_battery *b, const char *path) {
    int pct, charging;
    long at;
    if (battery_read(path, &pct, &charging, &at) && at != b->at) *b = (hud_battery){ pct, charging, 0, at };
    else if (b->missed < BATTERY_MISSED && ++b->missed == BATTERY_MISSED) b->pct = -1, b->charging = 0;
}

static int g_battery; /* atomic */
int fpvos_hud_battery_known(void) { return __atomic_load_n(&g_battery, __ATOMIC_RELAXED); }

/* ---- the frame file: a new one renamed over the old one when the HUD moves or changes its size, else only what changed ---- */

typedef struct { char path[256]; tg_popup_hdr *map; size_t len; } hud_out;

static void unmap(hud_out *o) {
    if (o->map) munmap(o->map, o->len);
    o->map = NULL;
}

/* No new file: old bars must not stay when there is no signal */
static int failed(hud_out *o, const g3h_cache_t *c) {
    if (o->map && !c->last_main.cvbs_ok && (unlink(o->path) == 0 || errno == ENOENT)) unmap(o);
    return -1;
}

/* 1: published, 0: nothing changed, -1: it could not be made. With the HUD off the file goes */
static int hud_publish(hud_out *o, const g3h_cache_t *c) {
    if (!c->main_valid) {
        const int u = unlink(o->path);
        if (u < 0 && errno != ENOENT) return -1; /* the next call tries again */
        const int was = u == 0 || o->map;
        unmap(o);
        return was;
    }
    tg_popup_hdr *m = o->map;
    if (m && m->x == c->main_x && m->y == c->main_y && m->w == c->main_w && m->h == c->main_h)
        return tg_popup_write_card(m, c->main_px, c->main_w, 1);
    char tmp[300];
    snprintf(tmp, sizeof tmp, "%s.new", o->path);
    const size_t len = sizeof(tg_popup_hdr) + (size_t)c->main_w * (size_t)c->main_h * 4u;
    const int fd = open(tmp, O_RDWR | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    if (fd < 0) return failed(o, c);
    /* blocks reserved, not a sparse file: a full run directory fails here, not as SIGBUS on a write to the map */
    m = posix_fallocate(fd, 0, (off_t)len) == 0 ? mmap(NULL, len, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0) : MAP_FAILED;
    close(fd);
    if (m == MAP_FAILED) {
        unlink(tmp);
        return failed(o, c);
    }
    *m = (tg_popup_hdr){ .magic = TG_POPUP_MAGIC, .x = c->main_x, .y = c->main_y, .w = c->main_w, .h = c->main_h };
    tg_popup_write_card(m, c->main_px, c->main_w, 1);
    if (rename(tmp, o->path) < 0) {
        munmap(m, len);
        unlink(tmp);
        return failed(o, c);
    }
    unmap(o);
    o->map = m;
    o->len = len;
    return 1;
}

/* ---- its thread ---- */

static struct {
    pthread_t          th;
    int                on, lock, quit; /* quit: an eventfd */
    char               path[256], front[256];
    fpvos_hud_sample   sample;
    void              *ctx;
    fpvos_hud_settings settings;
} R = { .lock = -1, .quit = -1 };

static int wait_quit(void) { return poll(&(struct pollfd){ R.quit, POLLIN, 0 }, 1, LOOK_MS) > 0; }

/* The card first, then its lock: else another's could be taken away */
static void card_away(hud_out *out, g3h_cache_t *cache) {
    __atomic_store_n(&g_battery, 0, __ATOMIC_RELAXED);
    cache->main_valid = 0;
    (void)hud_publish(out, cache);
    memset(cache, 0, sizeof *cache); /* the next one is drawn whole */
    (void)flock(R.lock, LOCK_UN);
}

static void *run(void *arg) {
    static g3h_cache_t cache; /* 0.9 MB */
    const struct sched_param sp = { 0 };
    (void)arg;
    (void)pthread_setschedparam(pthread_self(), SCHED_OTHER, &sp); /* the receiver's threads come first */
    (void)setpriority(PRIO_PROCESS, 0, 10);
    hud_out out = { .map = NULL };
    snprintf(out.path, sizeof out.path, "%s", R.path);
    fpvos_hud_set set = { 0 };
    hud_shown shown = { 0 };
    hud_battery batt = BATTERY_NONE;
    int ours = 0, told = 0;
    for (unsigned n = 0;; n++) {
        /* A home screen with a strip of its own: there is one card, and one lock for it. When that one is gone or hangs, `front` gets old */
        if (fpvos_front_read(R.front).readings) {
            if (ours) card_away(&out, &cache), printf("hud: the home screen has its own\n");
            ours = told = 0;
            if (wait_quit()) return NULL;
            continue;
        }
        if (!ours) {
            /* core.display shows the card while the lock is held; it goes with this process, also when that crashes. core.display looks at it every
             * 20 ms and has it for a moment then, and a receiver that is just ending may still have it */
            if (flock(R.lock, LOCK_EX | LOCK_NB) < 0) {
                if (!told++) printf("hud: the overlay is taken, trying again\n");
                if (wait_quit()) return NULL;
                continue;
            }
            (void)unlink(out.path); /* one that crashed left it */
            ours = 1;
            n = 0;
        }
        if (n % 5u == 0u) R.settings(&set);
        if (n % 10u == 0u) battery_look(&batt, TG_PATH_BLACKBOX_LOG);
        fpvos_hud_in in = { 0 };
        g3h_params_t p;
        R.sample(&in, R.ctx);
        hud_params(&in, &set, &shown, &p);
        p.batt_pct = batt.pct;
        p.batt_charging = batt.charging;
        g3h_update_cache(&cache, &p);
        const int published = hud_publish(&out, &cache) >= 0; /* else the card may still say --% */
        __atomic_store_n(&g_battery, published && cache.main_valid && batt.pct >= 0, __ATOMIC_RELAXED);
        if (wait_quit()) break;
    }
    card_away(&out, &cache);
    return NULL;
}

void fpvos_hud_start(const char *run_root, fpvos_hud_sample sample, void *ctx, fpvos_hud_settings settings) {
    char lock[256];
    const int n = snprintf(lock, sizeof lock, "%s/%s", run_root, TG_FILE_OVERLAY_LOCK);
    if (R.on || n < 0 || (size_t)n >= sizeof lock) return;
    snprintf(R.path, sizeof R.path, "%s/%s", run_root, TG_FILE_OVERLAY);
    snprintf(R.front, sizeof R.front, "%s/fpvos/" TG_FPVOS_FRONT_FILE, run_root);
    R.lock = open(lock, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    if (R.lock < 0) {
        printf("hud: none: %s: %s\n", lock, strerror(errno));
        return;
    }
    R.sample = sample;
    R.ctx = ctx;
    R.settings = settings;
    R.quit = eventfd(0, EFD_CLOEXEC);
    R.on = R.quit >= 0 && pthread_create(&R.th, NULL, run, NULL) == 0;
    if (!R.on) fpvos_hud_stop(); /* nobody writes: the lock is not to be kept either */
}

void fpvos_hud_leave(void) {
    if (R.on) (void)eventfd_write(R.quit, 1);
}

void fpvos_hud_stop(void) {
    if (R.on) {
        fpvos_hud_leave();
        pthread_join(R.th, NULL);
        R.on = 0;
    }
    if (R.quit >= 0) close(R.quit);
    if (R.lock >= 0) close(R.lock);
    R.quit = R.lock = -1;
}
