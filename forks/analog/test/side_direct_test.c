/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* view/side_direct.h on two made-up radio chips behind a made-up hook. How the real ones answer is not known from here */
#include <stdint.h>
#include <stdio.h>
static int side_write(const uint32_t (*p)[2], unsigned n);
static int side_read(uint32_t at, uint32_t *v);
static void side_sleep(unsigned us);
static int64_t side_clock(void);
#include "../view/side_direct.h"
static int fails;
#define CHECK(c) do { if (!(c)) { fails++; printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); } } while (0)

static uint8_t reg[2][16][128];
static int page[2], bad, dead = -1, calls, die_at, tx_on, other, sender[2], stopped;
static uint32_t br, mode[2], word[2], done[2];
static double us;

static int allowed(int pg, uint32_t r)
{
    static const uint16_t may[] = SIDE_LIST;
    if (r == 0x7c) return 1;
    for (unsigned k = 0; k < sizeof may / 2; k++) if (may[k] == ((unsigned)pg << 8 | r)) return 1;
    return 0;
}
static void put(int c, const uint8_t *v)
{
    static const uint16_t l[] = SIDE_LIST;
    for (unsigned k = 0; k < sizeof l / 2; k++) reg[c][l[k] >> 8][l[k] & 0xff] = v[k];
}
static int has(int c, const uint8_t *v)
{
    static const uint16_t l[] = SIDE_LIST;
    int same = page[c] == 0;
    for (unsigned k = 0; k < sizeof l / 2; k++) same &= reg[c][l[k] >> 8][l[k] & 0xff] == v[k];
    return same;
}
static void side_sleep(unsigned t) { us += t; }
static int64_t side_clock(void) { return (int64_t)(us / 1000); }
static int bursts;                  /* Wi-Fi on 5790: 2 ms of every 102 */
static int side_write(const uint32_t (*p)[2], unsigned n)
{
    us += 350;
    if (die_at && ++calls >= die_at) return -1;             /* the whole radio is gone */
    for (unsigned i = 0; i < n; i++) {
        const uint32_t a = p[i][0], v = p[i][1];
        if (a == TG_SEARCH_BR) { if (v != TG_SEARCH_STOCK && v != TG_SEARCH_HOLD_WORD) bad++; br = v; continue; }
        if (a < DIRECT_BUS(0) || a >= DIRECT_BUS(2)) { bad++; continue; }
        const int c = a >= DIRECT_BUS(1);
        const uint32_t o = a - DIRECT_BUS(c);
        if (br != TG_SEARCH_HOLD_WORD) bad++;               /* DJI's own core uses the bus */
        if (o == 0x10) mode[c] = v; else if (o == 0x14) word[c] = v; else if (o == 0x50) done[c] &= ~v;
        else if (o != 0x1c) bad++;
        else if ((v & 1) && c != dead) {
            const uint32_t r = word[c] >> 8 & 0x7f;
            if (word[c] & 0x8000u) { if (mode[c] != 0x00c00781u) bad++; done[c] |= 4u; continue; }
            if (mode[c] != 0x780u || !allowed(page[c], r)) bad++;
            if (r == 0x7c) page[c] = word[c] & 15; else reg[c][page[c]][r] = (uint8_t)word[c];
            done[c] |= 2u;
        }
    }
    return 0;
}
static double level_of(int a)
{
    uint8_t v[20];
    const int c = a / 2;
    static const uint16_t l[] = SIDE_LIST;
    for (int k = 0; k < 20; k++) v[k] = reg[c][l[k] >> 8][l[k] & 0xff];
    int k = 0;
    while (k < 43 && side_gain(45 - 2 * k) != v[SIDE_REGS + (a & 1)]) k++;
    const double gain = pow(10, (45 - 2 * k - 10) / 20.0);
    double x = 40 * gain;
    for (int i = 0; i < 2; i++) if (sender[i] && abs(chip_khz(v) - sender[i] * 1000 - 500) < 8000) x += 3000 * gain;
    if (bursts && abs(chip_khz(v) - 5790500) < 8000 && fmod(us / 1000, 102.4) < 2) x += 1000 * gain;
    return x > 2047 ? 2047 : x;
}
static int side_read(uint32_t a, uint32_t *v)
{
    us += 350; *v = 0;
    if (die_at && ++calls >= die_at) return -1;
    if (a == TG_SEARCH_BR) *v = br;
    else if (a == TG_TUNE_CUR_NF || a == TG_TUNE_SCAN_BW) *v = 0x40000u | (DIRECT_MHZ - 3186u);
    for (uint32_t i = 0; i < 4; i++) {
        if (a == TG_RXDFE_TICKS_BASE + 0x1000u * i) *v = (uint32_t)(us / 1000);
        if (a == TG_RXDFE_POWER_BASE + 0x1000u * i) *v = 0x3000000u | (uint32_t)(level_of((int)i) * level_of((int)i));
    }
    for (int c = 0; c < 2; c++) {
        if (a == DIRECT_BUS(c) + 0x10u) *v = mode[c];
        if (a == DIRECT_BUS(c) + 0x44u) *v = done[c];
        if (a == DIRECT_BUS(c) + 0x18u) *v = reg[c][page[c]][word[c] >> 8 & 0x7f];
    }
    return 0;
}
static uint8_t home[2][20];
static void fresh(void)
{
    memset(reg, 0, sizeof reg); memset(page, 0, sizeof page); memset(done, 0, sizeof done);
    bad = calls = die_at = tx_on = other = stopped = 0; dead = -1; bursts = 0; br = TG_SEARCH_STOCK; mode[0] = mode[1] = 0x780u; sender[0] = sender[1] = 0;
    for (int c = 0; c < 2; c++) {
        chip_regs_of(DIRECT_MHZ, home[c]); chip_pll_set(home[c], chip_pll(home[c]) + 40u * (uint32_t)(c + 1));      /* each a little off */
        home[c][SIDE_REGS] = home[c][SIDE_REGS + 1] = side_gain(SIDE_DB);
        put(c, home[c]);
    }
}
static double got[64];
static direct_heard all[64];
static int count, stop_after;
static void heard(void *who, int i, const direct_heard *h) { (void)who; all[i] = *h; got[i] = h->mid; if (++count == stop_after) stopped = 1; }

int main(void)
{
    static const uint16_t at[] = { 5658, 5669, 5685, 5695, 5705, 5725, 5732, 5740, 5752, 5760, 5769, 5780, 5790, 5800, 5806, 5820, 5828, 5843, 5860, 5880, 5905, 5917, 5945 };
    enum { N = sizeof at / 2 };
    side_direct d;
    for (int scanners = 1; scanners <= 2; scanners++) {
        fresh(); sender[0] = 5732; sender[1] = 5917; count = stop_after = 0; memset(got, 0, sizeof got);
        CHECK(direct_begin(&d) == 0);
        if (d.why) printf("  %s\n", d.why);
        const double t = us;
        CHECK(direct_sweep(&d, at, N, scanners, 0, &stopped, heard, NULL) == 0 && count == N);
        printf("%d at once: %.0f ms for %d channels, with 0.35 ms a call\n", scanners, (us - t) / 1000, N);
        for (int i = 0; i < N; i++) {
            const int near = abs(at[i] - 5732) < 8 || abs(at[i] - 5917) < 8;
            if (near ? fabs(got[i] - 3040) > 60 : fabs(got[i] - 40) > 3) { CHECK(!"level"); printf("  %d MHz: %.0f\n", at[i], got[i]); }
        }
        CHECK(direct_end(&d) == 0 && br == TG_SEARCH_STOCK && has(0, home[0]) && has(1, home[1]) && !bad && mode[0] == 0x780u && mode[1] == 0x780u);
        /* told to stop in the middle */
        count = 0; stop_after = 5; CHECK(direct_begin(&d) == 0 && direct_sweep(&d, at, N, scanners, 0, &stopped, heard, NULL) == 1 && count < 8);
        CHECK(direct_end(&d) == 0 && br == TG_SEARCH_STOCK && has(0, home[0]) && has(1, home[1]) && !bad);
        /* one chip falls silent on the way: the other goes home, the search is let go */
        for (int c = 0; c < 2; c++) {
            fresh(); count = stop_after = 0;
            CHECK(direct_begin(&d) == 0); dead = c;
            CHECK(direct_sweep(&d, at, N, scanners, 0, &stopped, heard, NULL) == -1 && d.why && !d.on);
            CHECK(br == TG_SEARCH_STOCK && has(!c, home[!c]) && !bad);
        }
        /* the radio is gone after any call: it ends, and says so */
        for (int n = 1; n < 1500; n += 7) {
            fresh(); count = stop_after = 0; die_at = n;
            if (direct_begin(&d) == 0 && direct_sweep(&d, at, N, scanners, 0, &stopped, heard, NULL) == 0 && direct_end(&d) == 0 && calls >= die_at) CHECK(!"a radio that is gone goes unnoticed");
            if (bad) { CHECK(!"writes"); break; }
        }
    }
    /* longer visits: a burst is caught, and does not move the middle; a loud channel and a quiet one have a whole visit each; a stop does not wait */
    for (int scanners = 1; scanners <= 2; scanners++) {
        fresh(); bursts = 1; sender[0] = 5917; count = stop_after = 0;
        CHECK(direct_begin(&d) == 0);
        const double t = us;
        CHECK(direct_sweep(&d, at, N, scanners, 110, &stopped, heard, NULL) == 0 && count == N);
        printf("%d at once, 110 ms on each: %.0f ms\n", scanners, (us - t) / 1000);
        for (int i = 0; i < N; i++) {
            const int wifi = abs(at[i] - 5790) < 8, loud = abs(at[i] - 5917) < 8;
            const direct_heard *const h = &all[i];
            const int good = h->least <= h->mid && h->mid <= h->most && h->n >= (loud || scanners == 2 ? 30 : 70) &&
                             fabs(h->mid - (loud ? 3040 : 40)) < 60 && (wifi ? h->most > 900 : h->most < h->mid + 60);
            if (!good) { CHECK(!"a long visit"); printf("  %d MHz: %.0f, %.0f to %.0f of %d\n", at[i], h->mid, h->least, h->most, h->n); }
        }
        CHECK(direct_end(&d) == 0 && !d.sends && d.quiet == 3 && !bad);        /* before, at the round, after */
        fresh(); count = 0; stop_after = 3;
        CHECK(direct_begin(&d) == 0);
        const double s = us;
        CHECK(direct_sweep(&d, at, N, scanners, 110, &stopped, heard, NULL) == 1 && count < 6 && us - s < 500000);
        CHECK(direct_end(&d) == 0);
    }
    /* nothing is written to a chip that is not as expected */
#define REFUSED(...) do { fresh(); static uint8_t was[2][16][128]; __VA_ARGS__; memcpy(was, reg, sizeof was); CHECK(direct_begin(&d) == -1 && d.why && !d.on && br == TG_SEARCH_STOCK && !bad && !memcmp(was, reg, sizeof was)); } while (0)
    static const uint8_t tx[SIDE_TXS] = SIDE_TX;
    for (int c = 0; c < 2; c++) for (int i = 0; i < SIDE_TXS; i++) {
        REFUSED(reg[c][0][tx[i]] = 1);
        CHECK(!d.sends);                    /* nothing was written: DJI's search goes on */
        /* it comes on between two rounds: no channel is tuned any more, the chips go home */
        fresh(); count = stop_after = 0;
        CHECK(direct_begin(&d) == 0 && direct_sweep(&d, at, N, 1, 0, &stopped, heard, NULL) == 0 && count == N);
        reg[c][0][tx[i]] = 1;
        CHECK(direct_sweep(&d, at, N, 1, 0, &stopped, heard, NULL) == -1 && count == N && d.why && strstr(d.why, "transmitter") && !d.on);
        CHECK(br == TG_SEARCH_STOCK && has(0, home[0]) && has(1, home[1]) && !bad && d.sends);
        /* or after the last channel */
        fresh(); count = stop_after = 0;
        CHECK(direct_begin(&d) == 0 && direct_sweep(&d, at, N, 1, 0, &stopped, heard, NULL) == 0 && !d.sends);
        reg[c][0][tx[i]] = 1;
        CHECK(direct_end(&d) == -1 && d.sends && br == TG_SEARCH_STOCK && has(0, home[0]) && has(1, home[1]) && !bad);
    }
    REFUSED(reg[0][1][0x46] ^= 1);
    REFUSED(reg[1][0][0x07] ^= 1);
    REFUSED(dead = 0);
    REFUSED(dead = 1);
    printf("%s\n", fails ? "failed" : "ok");
    return fails != 0;
}
