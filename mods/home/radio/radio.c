/*
 * radio.c — see radio.h.
 *
 *   chosen -> STOPPING   "none" is written; wait until every receiver has let go
 *          -> STARTING   the choice is written; wait until that receiver holds the radio
 *          -> UP         until it lets go (then OFF) or something else is chosen. Crashed, with its firmware still on the
 *                        radio: STARTING again, when the home screen allows it (again)
 *
 * A receiver that does not let go in time ends in FAILED with nothing started: two programs on one radio is what must
 * never happen. FAILED asks for nothing; the next choice starts from STOPPING again.
 *
 * What cannot be written (storage full) is owed and tried again in each round: "none" in FAILED, "up" in UP.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include "radio.h"

#include <sys/file.h>
#include <sys/stat.h>

/* Where each receiver mod keeps, under /data/tinkerglass, its lock, its note that its firmware is on the radio, and "an aircraft is armed".
 * Each of them changes the channel with the radio it has (radio_obey.h, RADIO_DO_CHANGE). */
static const struct { const char *source, *dir, *lock; } RX[] = {
    { "analog",    "data/analog",       "service.lock" },
    { "raven",     "run/twotoz_analog", "view.lock" },
    { "fpvos",     "run/fpvos",         "view.lock" },
    { "open_ofdm", "run/open_ofdm",     "view.lock" },
};
#define NRX ((int)(sizeof RX / sizeof *RX))

static int rx_file(const radio_switch *r, int i, const char *name, char *out, size_t cap) {
    return snprintf(out, cap, "%s/%s/%s", r->root, RX[i].dir, name) < (int)cap ? 0 : -1;
}

static int rx_index(const char *source) {
    for (int i = 0; i < NRX; i++) if (!strcmp(RX[i].source, source)) return i;
    return -1;
}

/* Held by a process, or in a state we cannot tell: both mean "not free" */
static int lock_held(const char *path) {
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return errno != ENOENT;
    const int held = flock(fd, LOCK_SH | LOCK_NB) != 0;
    close(fd);
    return held;
}

static int rx_locked(const radio_switch *r, int i) {
    char p[400];
    return rx_file(r, i, RX[i].lock, p, sizeof p) != 0 || lock_held(p);
}

/* A receiver that was killed leaves this boot's id: DJI's firmware is not back yet */
static int rx_marked(const radio_switch *r, int i) {
    char p[400], mark[64];
    if (rx_file(r, i, "radio", p, sizeof p) != 0) return 1;
    if (radio_read(p, mark, sizeof mark) < 0) return errno != ENOENT;
    mark[strcspn(mark, "\n")] = 0;
    return !strcmp(mark, r->boot);
}

const char *radio_holder(const radio_switch *r) {
    for (int i = 0; i < NRX; i++) if (rx_locked(r, i)) return RX[i].source;
    for (int i = 0; i < NRX; i++) if (rx_marked(r, i)) return RX[i].source;
    return NULL;
}

int radio_armed(const radio_switch *r) {
    char p[400];
    if (snprintf(p, sizeof p, "%s/" RADIO_FLYING_FILE, r->root) < (int)sizeof p && access(p, F_OK) == 0) return 1;
    for (int i = 0; i < NRX; i++)
        if (rx_file(r, i, "flying", p, sizeof p) == 0 && access(p, F_OK) == 0) return 1;
    return 0;
}

static void path_of(const radio_switch *r, const char *name, char *out, size_t cap) { snprintf(out, cap, "%s/%s", r->root, name); }

/* What an earlier start left behind says nothing about the next one */
static void forget_end(const radio_switch *r) {
    char p[400];
    path_of(r, RADIO_LEFT_FILE, p, sizeof p);
    (void)unlink(p);
    path_of(r, RADIO_WHY_FILE, p, sizeof p);
    (void)unlink(p);
}

/* The receiver says why it cannot start or go on, for this very request */
static int told(radio_switch *r) {
    char p[400], text[200], seq[16], source[24];
    path_of(r, RADIO_WHY_FILE, p, sizeof p);
    if (radio_read(p, text, sizeof text) <= 0 || !radio_field(text, "seq", seq, sizeof seq) || strtoul(seq, NULL, 10) != r->seq) return 0;
    if (!radio_field(text, "source", source, sizeof source) || strcmp(source, r->next.source) != 0) return 0;
    return radio_field(text, "why", r->told, sizeof r->told) && r->told[0];
}

static int said_left(const radio_switch *r) {
    char p[400], by[24];
    path_of(r, RADIO_LEFT_FILE, p, sizeof p);
    if (radio_read(p, by, sizeof by) <= 0) return 0;
    by[strcspn(by, "\n")] = 0;
    return !strcmp(by, r->next.source);
}

static void enter(radio_switch *r, radio_phase phase, int64_t now) {
    r->phase = phase;
    r->since = now;
    r->why = NULL;
}

static int want(radio_switch *r, const radio_want *w) {
    radio_want numbered = *w;
    numbered.seq = r->seq + 1;
    if (radio_want_store(r->want, r->boot, &numbered) != 0) return -1;
    r->seq = numbered.seq;
    r->named = rx_index(w->source) >= 0;
    return 0;
}

/* One that is not known to have run may still come up: calm from the moment that it is not wanted any more */
static int want_none(radio_switch *r, int64_t now) {
    const radio_want none = { .source = RADIO_NONE };
    const int may_come = r->named && !r->next.up;
    if (want(r, &none) != 0) return -1;
    if (may_come) r->calm = now + RADIO_CALM_MS;
    return 0;
}

static radio_phase fail(radio_switch *r, const char *why, int64_t now) {
    enter(r, RADIO_FAILED, now);
    r->why = want_none(r, now) == 0 ? why : "Storage error";
    return r->phase;
}

/* There is a file, from this power-on perhaps, but it is not whole */
static int damaged(const radio_switch *r) {
    char text[512], b[64];
    if (radio_read(r->want, text, sizeof text) < 0) return errno != ENOENT;
    return !radio_field(text, "boot", b, sizeof b) || !strcmp(b, r->boot);
}

int radio_init(radio_switch *r, const char *root, const char *boot_path, int64_t now) {
    const radio_switch fresh = { .next = { .source = RADIO_NONE } };
    *r = fresh;
    if (snprintf(r->root, sizeof r->root, "%s", root) >= (int)sizeof r->root) return -1;
    if (snprintf(r->want, sizeof r->want, "%s/" RADIO_WANT_FILE, root) >= (int)sizeof r->want) return -1;
    char dir[sizeof r->want];
    snprintf(dir, sizeof dir, "%.*s", (int)(strrchr(r->want, '/') - r->want), r->want);
    if (mkdir(dir, 0771) != 0 && errno != EEXIST) return -1;
    radio_boot_id(boot_path, r->boot, sizeof r->boot);
    if (!r->boot[0]) return -1;
    enter(r, RADIO_OFF, now);
    /* The home screen may have been started again while a receiver runs: that one goes on */
    const radio_want w = radio_want_load(r->want, r->boot);
    r->seq = w.seq;
    const int i = rx_index(w.source);
    if (i < 0) {
        if (w.seq || damaged(r)) r->calm = now + RADIO_CALM_MS;           /* one from the home screen before may still come up */
        if (now / 100 > w.seq) r->seq = (unsigned)(now / 100);    /* since power-on. The file may be gone: no number twice */
        return 0;
    }
    r->next = w;
    r->named = 1;
    enter(r, w.up ? RADIO_UP : RADIO_STARTING, now);        /* ended while no home screen was there: the next step sees it */
    return 0;
}

/* It has the radio already and keeps it: from its scan to a channel, or to another channel */
static int stays(const radio_switch *r, const char *source) {
    if (strcmp(r->next.source, source) != 0 || !strcmp(r->next.channel, RADIO_PROBE)) return 0;    /* a look ends by itself */
    if (!strcmp(r->next.channel, RADIO_SCAN)) return r->phase == RADIO_UP || r->phase == RADIO_STARTING;
    const int i = rx_index(source);
    return i >= 0 && strcmp(source, RADIO_NONE) != 0 && r->phase == RADIO_UP && rx_locked(r, i);
}

/* Our own request that stands is a scan or a look for an aircraft: nobody flies with it. Every "armed" is about a DJI aircraft, and
 * giving the radio back is what helps that one */
static int listens(const radio_switch *r) { return r->named && (!strcmp(r->next.channel, RADIO_SCAN) || !strcmp(r->next.channel, RADIO_PROBE)); }

/* First everybody lets go, then w */
static radio_error switch_to(radio_switch *r, const radio_want *w, int64_t now) {
    if (want_none(r, now) != 0) return RADIO_WRITE;
    r->next = *w;
    enter(r, RADIO_STOPPING, now);
    return RADIO_OK;
}

radio_error radio_let_go(radio_switch *r, int64_t now) {
    const radio_want none = { .source = RADIO_NONE };
    return switch_to(r, &none, now);
}

radio_error radio_choose(radio_switch *r, const char *source, const char *channel, int mhz, int64_t now) {
    if (strcmp(source, RADIO_NONE) != 0 && rx_index(source) < 0) return RADIO_UNKNOWN;
    if (radio_armed(r) && (strcmp(source, RADIO_NONE) != 0 || !listens(r))) return RADIO_ARMED;
    radio_want w = { .mhz = mhz };
    if (snprintf(w.source, sizeof w.source, "%s", source) >= (int)sizeof w.source ||
        snprintf(w.channel, sizeof w.channel, "%s", channel) >= (int)sizeof w.channel ||
        strchr(w.channel, '\n')) return RADIO_UNKNOWN;
    r->stayed = stays(r, source);
    if (r->stayed) {
        forget_end(r);
        if (want(r, &w) != 0) return RADIO_WRITE;
        r->next = w;
        enter(r, RADIO_STARTING, now);
        return RADIO_OK;
    }
    return switch_to(r, &w, now);
}

int radio_runs(const radio_switch *r) { return r->phase == RADIO_UP && rx_locked(r, rx_index(r->next.source)); }

void radio_moved(radio_switch *r, const char *channel, int mhz) {
    radio_want w = r->next;
    if (snprintf(w.channel, sizeof w.channel, "%s", channel) >= (int)sizeof w.channel || strchr(w.channel, '\n')) return;
    w.mhz = mhz;
    r->next = w;
}

/* A request that could not be taken back would start its receiver whenever DJI's UI starts again. When it runs by now,
 * somebody may fly with it: it stays, unless a DJI aircraft waits for the radio. One that gave up does not count as running */
static radio_phase step_failed(radio_switch *r, int64_t now) {
    if (!r->named) return r->phase;
    if (rx_locked(r, rx_index(r->next.source)) && !told(r) && !radio_armed(r)) enter(r, RADIO_UP, now);
    else (void)want_none(r, now);                                /* else again in the next round */
    return r->phase;
}

/* The same request, now served. Not written: a restart of the home screen or of DJI's UI finds it as "starting" */
static void say_up(radio_switch *r) {
    radio_want served = r->next;
    served.seq = r->seq;
    served.up = 1;
    if (radio_want_store(r->want, r->boot, &served) == 0) r->next = served;
}

static radio_phase step_stopping(radio_switch *r, int64_t now) {
    if (radio_holder(r)) {
        return now - r->since < RADIO_STOP_MS ? r->phase
             : fail(r, "Receiver not stopped. Restart the goggles", now);
    }
    if (now < r->calm) return r->phase;
    if (!strcmp(r->next.source, RADIO_NONE)) { enter(r, RADIO_OFF, now); return r->phase; }
    if (radio_armed(r)) return fail(r, "Drone armed", now);
    forget_end(r);
    if (want(r, &r->next) != 0) return fail(r, "Storage error", now);
    enter(r, RADIO_STARTING, now);
    return r->phase;
}

/* It crashed and its firmware is still on the radio: the same request with a new number, and no "none" in between. Without
 * the note DJI's firmware is back, and the radio is DJI's until the user chooses */
static int asked_again(radio_switch *r, int mine, int64_t now) {
    if (!r->again || r->left || !rx_marked(r, mine) || radio_armed(r)) return 0;
    radio_want w = r->next;
    w.up = 0;
    if (want(r, &w) != 0) return 0;
    r->next = w;
    forget_end(r);
    enter(r, RADIO_STARTING, now);
    return 1;
}

radio_phase radio_step(radio_switch *r, int64_t now) {
    const int mine = rx_index(r->next.source);
    switch (r->phase) {
    case RADIO_STOPPING:
        return step_stopping(r, now);
    case RADIO_STARTING:
        if (rx_locked(r, mine)) {
            say_up(r);
            enter(r, RADIO_UP, now);
        }
        else if (radio_armed(r)) return fail(r, "Drone armed", now);
        else if (told(r)) return fail(r, r->told, now);
        else if (now - r->since >= RADIO_START_MS) return fail(r, "Receiver not started", now);
        return r->phase;
    case RADIO_UP:
    {
        /* With a reason it has given up, and only puts DJI's firmware back before it lets go of its lock */
        const int gave_up = told(r);
        if (!gave_up && rx_locked(r, mine)) {
            if (!r->next.up) say_up(r);
            return r->phase;
        }
        /* It ended by itself */
        r->left = said_left(r);
        if (!gave_up && asked_again(r, mine, now)) return r->phase;
        if (want_none(r, now) != 0) return fail(r, "Storage error", now);
        enter(r, RADIO_OFF, now);
        r->why = gave_up ? r->told : NULL;
        return r->phase;
    }
    case RADIO_FAILED:
        return step_failed(r, now);
    default:
        return r->phase;
    }
}
