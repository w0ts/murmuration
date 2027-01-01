/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * side_scan.h: listening on the other channels while the picture runs (side.h, TG_SCAN_BESIDE).
 *
 * Only while Home's channel panel is open: Home writes run/radio/beside, one line `at=<CLOCK_MONOTONIC in ms>`, again every half
 * second, and removes it when the panel closes. With a line `disarmed=1`: this drone is surely disarmed. An old word counts for nothing: Home that hangs or was killed ends the scan.
 * When it may listen at all is side_guard.h's: the picture comes first. The levels go to run/radio/levels as in a scan, with
 * `live analog` and, while it rests, `say ...`. When it cannot scan at all: only `say No scan: ...`.
 *
 * Two threads. The radio's own asks and is told, once a request (34 ms): side_ask, side_told, no lock and no waiting. A thread of
 * ordinary priority does the rest every 100 ms: side_turn.
 */
#ifndef TG_ANALOG_SIDE_SCAN_H
#define TG_ANALOG_SIDE_SCAN_H
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include "chip_tune.h"
#include "side_guard.h"
#include "../visits.h"

#define SIDE_FILE     "beside"      /* in run/radio/ */
#define SIDE_OLD_MS   1500          /* Home's word */
#define SIDE_DISARMED_MS 600        /* the "disarmed" in it: Home writes one each 400, out of a word of Backpack's that is younger than a second (beside.rs) */
#define SIDE_ARMED    "beside.armed" /* in run/radio/, with the panel closed too: Backpack says "armed" */
#define SIDE_ARMED_MS 5000          /* Home writes it each second */
#define SIDE_NEAR_MHZ 10            /* channels nearer to the picture's are left out: a guess, to be measured */
#define SIDE_MAX      64
#define SIDE_SAY_MS   200           /* what was heard, for Home, which looks four times a second */
#define SIDE_GO_MS    1000          /* the word to listen, which the other thread gives every 100 ms */
#define SIDE_SETTLES  10             /* requests; at most four are under way */
#define SIDE_NO_ANTENNAS "Antennas not on All four"      /* the setting: only then two antennas can be left out on the radio */
#define SIDE_LOUD     900.0         /* of 2047: that channel is listened to with less gain the next time */
#define SIDE_DB       11            /* the table's step next to the search's gain (scan.c, 10) */
#define SIDE_DB_LOUD  (-19)
#define SIDE_LOUD_BIT 0x100u

/* fpvOS's table of the gain registers, 2 dB a step from +45 dB (include/fpvos_l1c_lite.h, MIT) */
static inline uint8_t side_gain(int db)
{
    static const uint8_t lut[44] = { 0x16, 0x15, 0x14, 0x13, 0x12, 0x11, 0x10, 0x0f, 0x0e, 0x0d, 0x0c, 0x0b, 0x0a, 0x09, 0x08, 0x07, 0x06, 0x28, 0x27, 0x26,
        0x48, 0x47, 0x46, 0x45, 0x44, 0x43, 0x6b, 0x6a, 0x69, 0x68, 0x67, 0x66, 0x8b, 0x8a, 0x89, 0x88, 0x87, 0x86, 0x85, 0x84, 0x83, 0x82, 0x81, 0x80 };
    return lut[(45 - db) / 2];
}

/* What the chip has on a channel we know, against what it should have: 0 and how far its synthesizer is off, or -1: not what we
 * expect, nothing may be written. odd: what differs, for the log; with 0: what differs and is good all the same (chip_near) */
static inline int side_know(const uint8_t *have, int mhz, int32_t *off, char *odd, size_t cap)
{
    static const uint16_t reg[SIDE_REGS + SIDE_GAINS] = SIDE_LIST;
    uint8_t v[SIDE_REGS + SIDE_GAINS];
    size_t n = 0;
#define ODD(...) do { const int k_ = snprintf(odd + n, cap - n, __VA_ARGS__); if (k_ > 0 && n + (size_t)k_ < cap) n += (size_t)k_; else odd[n] = 0; } while (0)
    odd[0] = 0;
    if (chip_regs_of(mhz, v) < 0) { ODD(" at %d MHz: outside the band", mhz); return -1; }
#define DIFFER(good) do { for (int i = 0; i < SIDE_REGS; i++) { \
        if ((i >= CHIP_PLL && i < CHIP_PLL + 4) || have[i] == v[i] || chip_near(i, mhz, have[i], v[i]) != (good)) continue; \
        if (!n) ODD(" at %d MHz: ", mhz); else ODD("; "); \
        ODD("page %d reg %02x has %02x, expected %02x", reg[i] >> 8, reg[i] & 0xff, have[i], v[i]); } } while (0)
    DIFFER(0);
    if (abs(chip_khz(have) - chip_khz(v)) > 200) {
        if (!n) ODD(" at %d MHz: ", mhz); else ODD("; ");
        ODD("synthesizer %d kHz, expected %d", chip_khz(have), chip_khz(v));
    }
    if (n) return -1;
    DIFFER(1);
#undef DIFFER
#undef ODD
    *off = (int32_t)(chip_pll(have) - chip_pll(v));
    return 0;
}

/* A word of Home's that is no older than `most` */
static inline int side_young(const char *text, int64_t now, int most)
{
    long long at;
    char end;
    return text && sscanf(text, "at=%lld%c", &at, &end) == 2 && end == '\n' && at <= now + 100 && now - at <= most;
}
/* The panel is open */
static inline int side_word(const char *text, int64_t now) { return side_young(text, now, SIDE_OLD_MS); }
/* and that this drone is surely disarmed, by its Backpack: nothing else counts. Not known is not disarmed */
static inline int side_disarmed(const char *text, int64_t now) { return side_young(text, now, SIDE_DISARMED_MS) && strstr(text, "\ndisarmed=1\n"); }
/* Of SIDE_ARMED. 0: disarmed, or not known */
static inline int side_armed(const char *text, int64_t now) { return side_young(text, now, SIDE_ARMED_MS); }

/* ---- the scan ---- */
typedef struct {
    int mhz, n;                         /* the picture's channel; the others */
    int16_t at[SIDE_MAX];
    /* atomic, between the threads */
    int64_t go;                         /* side_turn's: listen; when it was said, in ms. 0: not now */
    int away;                           /* the radio's last word: antennas 0 and 1 are not the picture's */
    int state;                          /* 0: chip 0's registers are not known, 1: they are, -1: never again (why), -2: and the two antennas are off */
    int dbm[SIDE_MAX];                  /* 0: not heard yet. The middle one of the last three visits, of which each is a mean: a burst in it looks weaker than it is */
    int64_t when[SIDE_MAX], clock;      /* when it was heard last, and what time it is, by side_ask's clock */
    int now;                            /* MHz, where it listens */
    int sent;                           /* a transmitter's register was not 0: 1, and is now; 2, and is not known to be. `state` is below 0 then */
    int gone;                           /* chip 0 was sent away: 1, and was seen there: 2; 0: not since it was seen at home as it was before */
    int anew;                           /* it is not known to be as before, or a transmitter was not at rest: the radio is to be loaded again before another picture */
    int us;                             /* the longest that one piece of the stream waited for a chip */
    /* the radio thread's */
    uint8_t home[SIDE_REGS + SIDE_GAINS];
    int32_t off;
    uint8_t loud[SIDE_MAX];
    int past[SIDE_MAX][2];              /* the last two visits, 0: none */
    int next, asked;
    const char *why;
    char odd[800];                      /* with it: which registers */
    char note[800];                     /* which registers differ, and it scans all the same; there before state is 1 */
    int64_t heard;                      /* when it was last at another channel, ms; 0: not yet */
    const char *no;                     /* set before the first request: it cannot scan in this picture, for the panel */
} side_scan;

/* all: in the order to listen in (scan_order.h). Those within 2 MHz of an earlier one are heard there */
static inline void side_begin(side_scan *s, int mhz, const uint16_t *all, int n)
{
    memset(s, 0, sizeof *s);
    s->mhz = mhz;
    for (int i = 0; i < n && s->n < SIDE_MAX; i++) {
        int same = 0;
        for (int k = 0; k < s->n; k++) same |= abs(all[i] - s->at[k]) <= 2;
        if (!same && abs(all[i] - mhz) >= SIDE_NEAR_MHZ && all[i] >= CHIP_MHZ_MIN && all[i] <= CHIP_MHZ_MAX) s->at[s->n++] = (int16_t)all[i];
    }
}
static inline void side_never(side_scan *s, const char *why) { s->why = why; __atomic_store_n(&s->state, -1, __ATOMIC_RELEASE); }
static inline void side_anew(side_scan *s) { __atomic_store_n(&s->anew, 1, __ATOMIC_RELEASE); }

/* What goes behind the next request. 1: chip 0 is away or on its way, the headband's antennas are not to be looked at */
static inline int side_ask(side_scan *s, struct iqp_side *q, int64_t now)
{
    const int64_t go = __atomic_load_n(&s->go, __ATOMIC_ACQUIRE);
    __atomic_store_n(&s->clock, now, __ATOMIC_RELEASE);
    const int state = __atomic_load_n(&s->state, __ATOMIC_ACQUIRE);
    memset(q, 0, sizeof *q);
    const int goes = go && now - go <= SIDE_GO_MS;
    if (state < 0 || s->no || !s->n || (!goes && !s->gone)) { s->asked = 0; return 0; }
    if (!state || !goes) {              /* before the first way, and each time it is home again */
        if (++s->asked > 100) { if (state) side_anew(s); side_never(s, "the radio chip cannot be read"); return 0; }
        q->id = SIDE_LOOK;
        return 1;
    }
    s->asked = 0;
    uint8_t v[SIDE_REGS + SIDE_GAINS];
    const int i = s->next;
    s->next = (i + 1) % s->n;
    if (chip_regs_of(s->at[i], v) < 0) return 0;
    chip_own(v, s->at[i], s->home, s->mhz);
    chip_pll_set(v, chip_pll(v) + (uint32_t)s->off);
    v[SIDE_REGS] = v[SIDE_REGS + 1] = side_gain(s->loud[i] ? SIDE_DB_LOUD : SIDE_DB);
    __atomic_store_n(&s->gone, 1, __ATOMIC_RELEASE);
    q->n_to = (uint16_t)chip_words(v, q->to);
    q->n_home = (uint16_t)chip_words(s->home, q->home);
    q->id = (uint32_t)i + 1u + (s->loud[i] ? SIDE_LOUD_BIT : 0u);
    __atomic_store_n(&s->now, s->at[i], __ATOMIC_RELAXED);
    return 1;
}

static inline void side_visit(side_scan *s, uint32_t i, int dbm)
{
    int *const past = s->past[i];
    const int64_t now = __atomic_load_n(&s->clock, __ATOMIC_RELAXED);
    if (now - __atomic_load_n(&s->when[i], __ATOMIC_RELAXED) > VISITS_MS) past[0] = past[1] = 0;       /* from before a long rest */
    const int is = past[1] ? visits_middle(dbm, past[0], past[1]) : dbm;
    past[1] = past[0]; past[0] = dbm;
    __atomic_store_n(&s->dbm[i], is, __ATOMIC_RELAXED);
    __atomic_store_n(&s->when[i], now, __ATOMIC_RELAXED);
}

/* Home again: does chip 0 have what it had before the first way? A word that got lost shows only here. Not its two gain registers: the
 * picture's own gain has moved them since. What is said before it was seen away is from the first look, unless it never went */
static inline void side_same(side_scan *s, const struct iqp_side_told *t)
{
    size_t n = 0;
    if ((t->state & 0xffu) != SIDE_HOME || t->id != SIDE_LOOK) { __atomic_store_n(&s->gone, 2, __ATOMIC_RELEASE); return; }
    if (s->gone != 2 && s->asked <= SIDE_SETTLES) return;
    s->odd[0] = 0;
    for (int i = 0; i < SIDE_REGS; i++) {
        if (t->reg[i] == s->home[i] || n >= sizeof s->odd) continue;
        n += (size_t)snprintf(s->odd + n, sizeof s->odd - n, "%s page %d reg %02x has %02x, had %02x", n ? ";" : ":", side_list[i] >> 8, side_list[i] & 0xff, t->reg[i], s->home[i]);
    }
    if (!n) { __atomic_store_n(&s->gone, 0, __ATOMIC_RELEASE); return; }
    side_anew(s);
    side_never(s, "the radio chip did not come home as it was");
}

/* What stood at the end of an answer */
static inline void side_told(side_scan *s, const struct iqp_side_told *t)
{
    const int state = __atomic_load_n(&s->state, __ATOMIC_ACQUIRE);
    const uint32_t lost = SIDE_LOSSES(t->state);
    __atomic_store_n(&s->away, (t->state & 0xffu) != SIDE_HOME, __ATOMIC_RELEASE);
    if (t->state & (SIDE_TX_SET | SIDE_TX_DOUBT)) {      /* also on the way home, and when it has ended for another reason */
        if (state >= 0) side_never(s, "the transmitters' registers were not at rest");
        __atomic_store_n(&s->sent, t->state & SIDE_TX_DOUBT ? 2 : 1, __ATOMIC_RELEASE);
        side_anew(s);
    }
    if (state == -2) return;
    if (lost) side_anew(s);
    if (lost >= SIDE_LOST) {            /* also later: the way home can fail when the scan has long ended */
        s->why = "the radio chip does not answer, two antennas are off";
        __atomic_store_n(&s->state, -2, __ATOMIC_RELEASE);
        return;
    }
    if (__atomic_load_n(&s->state, __ATOMIC_ACQUIRE) < 0) return;
    if (lost) { side_never(s, "the radio chip did not answer"); return; }
    if (!state) {
        if (t->id != SIDE_LOOK) return;
        memcpy(s->home, t->reg, sizeof s->home);
        if (side_know(s->home, s->mhz, &s->off, s->odd, sizeof s->odd) < 0) { side_never(s, "the radio chip has other values than expected"); return; }
        memcpy(s->note, s->odd, sizeof s->note);
        s->odd[0] = 0;
        __atomic_store_n(&s->state, 1, __ATOMIC_RELEASE);
        return;
    }
    if (s->gone) side_same(s, t);
    const uint32_t i = (t->id & 0xffu) - 1u;
    if (!t->id || t->id == SIDE_LOOK || i >= (uint32_t)s->n || t->n < 3u) return;
    const int loud = (t->id & SIDE_LOUD_BIT) != 0;
    const uint32_t most = t->sum[0] > t->sum[1] ? t->sum[0] : t->sum[1];
    /* the meter: the samples' mean I * I + Q * Q of a millisecond, taken for 12 bits as the peaks are: to be measured */
    const double level = sqrt(16.0 * most / t->n), db = 20.0 * log10((level < 1 ? 1 : level) / 2047.0) - (loud ? SIDE_DB_LOUD : SIDE_DB) - 30;
    const int dbm = db < -120 ? -120 : db > -1 ? -1 : (int)lrint(db);
    if (!loud) s->loud[i] = level > SIDE_LOUD;
    else if (level < SIDE_LOUD / 100) s->loud[i] = 0;
    if (loud || level <= SIDE_LOUD) side_visit(s, i, dbm);      /* too loud: its next turn tells */
}

/* The file for Home. rests: side_guard_step's. open: the panel; without it only what was heard stays. pic_db: the picture's own level; 0: none */
static inline void side_text(const side_scan *s, int open, int rests, int pic_db, int video, char *o, size_t cap)
{
    const int state = __atomic_load_n(&s->state, __ATOMIC_ACQUIRE);
    size_t n = 0;
#define SAY(...) do { const int k_ = snprintf(o + n, cap - n, __VA_ARGS__); if (k_ > 0 && n + (size_t)k_ < cap) n += (size_t)k_; else o[n] = 0; } while (0)
    o[0] = 0;
    if (open && state != -2 && (s->no || state < 0)) SAY("say No scan: %s\n", s->no ? s->no : "radio error");
    else if (open) {
        SAY("live analog\n");
        if (state == -2) SAY("say Two antennas off. Restart Analog\n");
        else if (side_guard_says(rests)) {
            int any = 0;
            for (int i = 0; i < s->n; i++) any |= __atomic_load_n(&s->dbm[i], __ATOMIC_RELAXED);
            SAY("say %s: %s\n", any ? "Scan paused" : "No scan", side_guard_says(rests));
        }
        if (state > 0 && rests == SIDE_RUNS && s->now) SAY("now %d\n", __atomic_load_n(&s->now, __ATOMIC_RELAXED));
    }
    if (pic_db < 0) SAY("%d %d %d\n", s->mhz, pic_db < -120 ? -120 : pic_db, video != 0);
    for (int i = 0; i < s->n; i++) {
        const int d = __atomic_load_n(&s->dbm[i], __ATOMIC_RELAXED);
        const int64_t age = __atomic_load_n(&s->clock, __ATOMIC_RELAXED) - __atomic_load_n(&s->when[i], __ATOMIC_RELAXED);
        if (d) SAY("%d %d 0 %d\n", s->at[i], d, age < 0 ? 0 : age > VISITS_OLDEST ? VISITS_OLDEST : (int)age);      /* no least and greatest: see dbm */
    }
    if (s->heard) SAY("by analog %lld\n", (long long)s->heard); else SAY("by analog\n");
#undef SAY
}
#endif
