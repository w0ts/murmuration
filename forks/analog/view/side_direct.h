/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * side_direct.h: the levels of all channels with no receiver on (side.h, TG_SCAN_DIRECT). DJI's search tunes once and is held; from then
 * on the chips are tuned directly, over the hook as it is: it reads and writes words of memory for us.
 *
 * Both chips' buses get their words at the same time. 1: all four antennas on one channel; 2: each chip on one of its own.
 *
 * Nothing is sent: chip 1 also carries the transmitter, and its oscillator does move with 1 and 2; but the registers that switch the
 * transmitter on are only read, and unless they are 0 nothing is written at all. Whatever goes wrong, the first channel's
 * registers are written back and the search is let go; then the search for channels goes on through DJI's, as ever.
 *
 * Needs from its user: side_write(pairs, n) and side_read(address, &value), 0 or -1, side_sleep(us), side_clock() in ms.
 */
#ifndef TG_ANALOG_SIDE_DIRECT_H
#define TG_ANALOG_SIDE_DIRECT_H
#include "side_scan.h"
#include "../gen/tg_analog_contract.h"

#define DIRECT_MHZ    5800          /* where DJI's search tunes to first */
#define DIRECT_LOOKS  4             /* at the meters of a channel, each longer than their millisecond for all four */
#define DIRECT_MOST   256           /* in a long visit */
#define DIRECT_BUS(c)     (0x52008800u + 0x800u * (uint32_t)(c))
#define DIRECT_CONTROL(c) (((0x52100000u + 0x1000u * (uint32_t)(c)) >> 8) << 1)

typedef struct {
    int on;                             /* the search is held, the chips are ours */
    uint32_t mode[2];
    uint8_t home[2][SIDE_REGS + SIDE_GAINS];
    int32_t off[2];
    const char *why;                    /* it does not go this way */
    int quiet;                          /* so often every transmitter register was read and was at rest */
    int sends;                          /* once one was not, or could not be read: this radio is not to be used any further */
} side_direct;

/* What a visit heard, like a peak of the samples at the search's 10 dB, full scale 2047: the middle one of n looks, the least, the greatest */
typedef struct { double mid, least, most; int n; } direct_heard;

static inline int direct_no(side_direct *d, const char *why) { d->why = why; return -1; }

/* The same place in both chips' lists. mask: which chips */
static int direct_word(const side_direct *d, const uint16_t w[2], int mask)
{
    uint32_t p[8][2];
    unsigned n = 0;
    (void)d;
    for (int c = 0; c < 2; c++) if (mask >> c & 1) {
        const uint32_t b = DIRECT_BUS(c);
        p[n][0] = b + 0x50u; p[n++][1] = 2u;
        p[n][0] = b + 0x14u; p[n++][1] = w[c];
        p[n][0] = b + 0x1cu; p[n++][1] = DIRECT_CONTROL(c) | 1u;
    }
    return side_write(p, n);            /* takes longer than the bus needs for a word */
}

static int direct_done(int c, uint32_t bit)
{
    uint32_t v = 0;
    for (int i = 0; i < 10; i++) if (side_read(DIRECT_BUS(c) + 0x44u, &v) < 0) return -1; else if (v & bit) return 0;
    return -1;
}

/* Both chips to v. Not one word of a list that is not allowed */
static int direct_go(const side_direct *d, const uint8_t v[2][SIDE_REGS + SIDE_GAINS], int mask)
{
    uint16_t w[2][SIDE_WORDS];
    const int n = chip_words(v[0], w[0]);
    if (chip_words(v[1], w[1]) != n) return -1;
    for (int c = 0; c < 2; c++) if (!side_allowed(w[c], (uint32_t)n)) return -1;
    for (int i = 0; i < n; i++) {
        if (w[0][i] >= 0xff00u) { side_sleep((w[0][i] & 0xffu) * 125u); continue; }     /* the same places in both */
        if (direct_word(d, (const uint16_t[2]){ w[0][i], w[1][i] }, mask) < 0) return -1;
        if (!i || i == n - 2) for (int c = 0; c < 2; c++) if (mask >> c & 1 && direct_done(c, 2u) < 0) return -1;
    }
    return 0;
}

/* One register, in the page that is open. The bus writes again afterwards */
static int direct_reg(const side_direct *d, int c, uint32_t reg, uint8_t *v)
{
    const uint32_t b = DIRECT_BUS(c);
    const uint32_t ask[][2] = { { b + 0x10u, 0x00c00781u }, { b + 0x50u, 4u }, { b + 0x14u, 0x8000u | reg << 8 }, { b + 0x1cu, DIRECT_CONTROL(c) | 1u } };
    const uint32_t end[][2] = { { b + 0x50u, 4u }, { b + 0x10u, d->mode[c] } };
    uint32_t got = 0;
    const int ok = side_write(ask, 4) == 0 && direct_done(c, 4u) == 0 && side_read(b + 0x18u, &got) == 0;
    *v = (uint8_t)got;
    return side_write(end, 2) == 0 && ok ? 0 : -1;
}

static int direct_regs(const side_direct *d, int c, uint8_t v[SIDE_REGS + SIDE_GAINS])
{
    static const uint16_t reg[SIDE_REGS + SIDE_GAINS] = SIDE_LIST;
    int page = -1;
    for (int i = 0; i <= SIDE_REGS + SIDE_GAINS; i++) {
        const int p = i < SIDE_REGS + SIDE_GAINS ? reg[i] >> 8 : 0;
        if (p != page && direct_word(d, (const uint16_t[2]){ (uint16_t)SIDE_PAGE(p), (uint16_t)SIDE_PAGE(p) }, 1 << c) < 0) return -1;
        page = p;
        if (i < SIDE_REGS + SIDE_GAINS && direct_reg(d, c, reg[i] & 0xffu, &v[i]) < 0) return -1;
    }
    return 0;
}

/* No transmitter is on, in either chip: only read, page 0 is open. 0: every one of the registers was read and is at rest */
static int direct_quiet(side_direct *d)
{
    static const uint8_t tx[SIDE_TXS] = SIDE_TX;
    for (int c = 0; c < 2; c++) for (int i = 0; i < SIDE_TXS; i++) {
        uint8_t v = 0xff;
        if (direct_reg(d, c, tx[i], &v) < 0 || v) { d->sends = d->on; return -1; }      /* nothing written yet: DJI's search can go on */
    }
    d->quiet++;
    return 0;
}

/* The chips as DJI's search left them, and the search let go. -1: not sure of it */
static int direct_end(side_direct *d)
{
    int ok = 1;
    if (!d->on) return 0;
    if (direct_go(d, (const uint8_t (*)[SIDE_REGS + SIDE_GAINS])d->home, 3) < 0)
        for (int c = 0; c < 2; c++) ok &= direct_go(d, (const uint8_t (*)[SIDE_REGS + SIDE_GAINS])d->home, 1 << c) == 0;      /* the one that answers */
    for (int c = 0; c < 2 && ok; c++) {
        uint8_t v[SIDE_REGS + SIDE_GAINS];
        ok = direct_regs(d, c, v) == 0 && !memcmp(v, d->home[c], sizeof v);
    }
    if (ok && direct_quiet(d) < 0) { ok = 0; d->why = "the transmitter is not known to be off"; }        /* and after the last channel */
    const uint32_t let[1][2] = { { TG_SEARCH_BR, TG_SEARCH_STOCK } };
    ok &= side_write(let, 1) == 0;
    d->on = 0;
    if (ok) fprintf(stderr, "scan: the transmitter registers were at rest before, during and after, read %d times\n", d->quiet);
    return ok ? 0 : -1;
}

/* After DJI's search has tuned to DIRECT_MHZ, with the search's gain. 0, or -1 and why */
static int direct_begin(side_direct *d)
{
    uint32_t br = 0, cur = 0, scan = 0, t[2] = { 0, 0 };
    memset(d, 0, sizeof *d);
    side_sleep(800000);                 /* a window prepared before the change has closed by then (hook.c, WIN_PREPARED) */
    if (side_read(TG_SEARCH_BR, &br) < 0 || side_read(TG_TUNE_CUR_NF, &cur) < 0 || side_read(TG_TUNE_SCAN_BW, &scan) < 0) return direct_no(d, "the radio does not answer");
    if (br != TG_SEARCH_STOCK || (cur & 0xffffu) != DIRECT_MHZ - 3186u || ((cur ^ scan) & 0xffffffu)) return direct_no(d, "the search is not where it was sent");
    /* a window is open: the meters run. Held between two, they would stand still */
    for (int i = 0, runs = 0; runs < 3; i++) {
        if (i == 60) return direct_no(d, "the receivers do not run");
        if (side_read(TG_RXDFE_TICKS_BASE, &t[0]) < 0) return direct_no(d, "the radio does not answer");
        side_sleep(2000);
        if (side_read(TG_RXDFE_TICKS_BASE, &t[1]) < 0) return direct_no(d, "the radio does not answer");
        runs = t[0] != t[1] ? runs + 1 : 0;
    }
    const uint32_t hold[1][2] = { { TG_SEARCH_BR, TG_SEARCH_HOLD_WORD } }, let[1][2] = { { TG_SEARCH_BR, TG_SEARCH_STOCK } };
    if (side_write(hold, 1) < 0) return direct_no(d, "the radio does not answer");
    side_sleep(40000);
    const char *why = NULL;
    for (int i = 0; i < 4 && !why; i++) {
        if (side_read(TG_RXDFE_TICKS_BASE + 0x1000u * (uint32_t)i, &t[0]) < 0) why = "the radio does not answer";
        side_sleep(3000);
        if (side_read(TG_RXDFE_TICKS_BASE + 0x1000u * (uint32_t)i, &t[1]) < 0 || t[0] == t[1]) why = "the receivers do not stay on";
    }
    for (int c = 0; c < 2 && !why; c++) {
        char odd[800] = "";
        if (side_read(DIRECT_BUS(c) + 0x10u, &d->mode[c]) < 0 || direct_regs(d, c, d->home[c]) < 0) why = "a radio chip cannot be read";
        else if (side_know(d->home[c], DIRECT_MHZ, &d->off[c], odd, sizeof odd) < 0) why = "a radio chip has other values than expected";
        if (odd[0]) fprintf(stderr, "scan: radio chip %d%s\n", c, odd);
    }
    if (!why && direct_quiet(d) < 0) why = "the transmitter is not known to be off";
    if (why) { (void)side_write(let, 1); return direct_no(d, why); }
    d->on = 1;
    return 0;
}

static int direct_by_level(const void *a, const void *b)
{
    const double x = *(const double *)a, y = *(const double *)b;
    return (x > y) - (x < y);
}

/* What the visit has heard so far: each look's loudest antenna, of chip c, or of both when they are together on the channel */
typedef struct { double look[2][DIRECT_MOST]; int n; } direct_looks;

/* DIRECT_LOOKS more looks, and then on until `ms` have passed. db: the gain it is taken at */
static int direct_listen(direct_looks *l, int mask, int together, int db, int ms, const volatile int *stop)
{
    const double by = pow(10, (10 - db) / 20.0);
    const int64_t from = side_clock();
    for (int k = 0; l->n < DIRECT_MOST && (k < DIRECT_LOOKS || (!*stop && side_clock() - from < ms)); k++) {
        double most[2] = { 0 };
        for (int a = 0; a < 4; a++) {
            uint32_t v;
            const int c = together ? 0 : a / 2;
            if (!(mask >> a / 2 & 1)) continue;
            if (side_read(TG_RXDFE_POWER_BASE + 0x1000u * (uint32_t)a, &v) < 0) return -1;
            if ((v & 0xffffffu) > most[c]) most[c] = v & 0xffffffu;
        }
        for (int c = 0; c < 2; c++) l->look[c][l->n] = sqrt(most[c]) * by;
        l->n++;
        while (ms && !*stop && side_clock() - from < (int64_t)k * ms / DIRECT_MOST) side_sleep(200);       /* spread over the whole time, however quick a call is */
    }
    return 0;
}

static direct_heard direct_says(direct_looks *l, int c)
{
    qsort(l->look[c], (size_t)l->n, sizeof l->look[c][0], direct_by_level);
    return (direct_heard){ l->look[c][l->n / 2], l->look[c][0], l->look[c][l->n - 1], l->n };
}

/* loud: bit c, chip c has less gain now. In turns look by look when the two have different ones */
static int direct_rest(direct_looks l[2], int mask, int loud, int together, int ms, const volatile int *stop)
{
    if (together || !loud || loud == mask)
        return !loud && !ms ? 0 : direct_listen(&l[loud != 0], mask, together, loud ? SIDE_DB_LOUD : SIDE_DB, ms, stop);
    const int64_t from = side_clock();
    const int c = loud >> 1;            /* the loud one */
    do {
        if (direct_listen(&l[1], 1 << c, 0, SIDE_DB_LOUD, 0, stop) < 0) return -1;
        if (ms && direct_listen(&l[0], mask & ~(1 << c), 0, SIDE_DB, 0, stop) < 0) return -1;
        while (!*stop && side_clock() - from < (int64_t)l[1].n * ms / DIRECT_MOST) side_sleep(200);
    } while (!*stop && l[1].n < DIRECT_MOST && side_clock() - from < ms);
    return 0;
}

/* The channels at[0..n) once, if no transmitter is on, `ms` on each or more. heard: each as soon as it is known. 0; 1: told to stop; -1: it broke,
 * the chips are DJI's again */
static int direct_sweep(side_direct *d, const uint16_t *at, int n, int scanners, int ms, const volatile int *stop, void (*heard)(void *, int, const direct_heard *), void *who)
{
    static direct_looks l[2];                               /* with the usual gain, and with less */
    const int step = scanners == 2 ? (n + 1) / 2 : n;       /* the two are half the band apart */
    const char *why = "the transmitter is not known to be off";
    if (direct_quiet(d) < 0) goto broke;
    why = "a radio chip did not take a channel";
    for (int i = 0; i < step; i++) {
        const int ch[2] = { i, scanners == 2 ? i + step : i }, mask = ch[1] < n ? 3 : 1;
        uint8_t v[2][SIDE_REGS + SIDE_GAINS];
        if (*stop) return 1;
        for (int c = 0; c < 2; c++) {
            if (chip_regs_of(at[mask >> c & 1 ? ch[c] : i], v[c]) < 0) goto broke;
            chip_own(v[c], at[mask >> c & 1 ? ch[c] : i], d->home[c], DIRECT_MHZ);
            chip_pll_set(v[c], chip_pll(v[c]) + (uint32_t)d->off[c]);
            v[c][SIDE_REGS] = v[c][SIDE_REGS + 1] = side_gain(SIDE_DB);
        }
        if (direct_go(d, (const uint8_t (*)[SIDE_REGS + SIDE_GAINS])v, mask) < 0) goto broke;
        l[0].n = l[1].n = 0;
        if (direct_listen(&l[0], mask, scanners != 2, SIDE_DB, 0, stop) < 0) goto broke;
        direct_looks first = l[0];
        const int loud = (direct_says(&first, 0).mid > SIDE_LOUD) | (scanners == 2 && mask >> 1 && direct_says(&first, 1).mid > SIDE_LOUD) << 1;
        if (loud) {                     /* once more with less gain, where it is needed */
            uint16_t w[2] = { (uint16_t)(0x2500u | side_gain(SIDE_DB_LOUD)), (uint16_t)(0x2500u | side_gain(SIDE_DB_LOUD)) };
            const int which = scanners == 2 ? loud : mask;
            if (direct_word(d, w, which) < 0) goto broke;
            w[0] = w[1] = (uint16_t)(0x2d00u | side_gain(SIDE_DB_LOUD));
            if (direct_word(d, w, which) < 0) goto broke;
            side_sleep(2000);
        }
        /* the rest of the visit, each chip with the gain it has now; both at once when they listen to two channels */
        if (direct_rest(l, mask, loud, scanners != 2, ms, stop) < 0) goto broke;
        if (*stop && ms) return 1;      /* cut short: not a whole visit */
        for (int c = 0; c < (scanners == 2 && mask >> 1 ? 2 : 1); c++) { const direct_heard h = direct_says(&l[loud >> c & 1], c); heard(who, ch[c], &h); }
    }
    return 0;
broke:
    d->why = why;
    (void)direct_end(d);
    return -1;
}
#endif
