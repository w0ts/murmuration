/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* hook/side_chip.h on a made-up chip: what is written to it and when, and that it always comes home. How the real chip answers is
 * not known from here */
#define TG_SCAN_BESIDE 1
#include "../view/chip_tune.h"
#include <stdio.h>
#include <string.h>
static int fails;
#define CHECK(c) do { if (!(c)) { fails++; printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); } } while (0)

#define COLD
struct side_chip { struct iqp_side q; struct iqp_side_told st; uint32_t i, t, wait, tick; };
static struct side_chip g_sd;
static uint8_t reg[16][128];
static int page, dead_after = -1, wrote, bad, gains, search = 1, looks, early;
static uint32_t out_now, cycles, ticks, w_mode, w_word, w_done, w_value, none;
static uint32_t *at(uint32_t a);
#define REG32(a) (*at(a))
#define RF_BUS(i) 0x1000u
#define RF_BUS_WORD 0x14u
#define RF_BUS_GO 0x1cu
#define RF_BUS_DONE 0x44u
#define RF_BUS_ACK 0x50u
#define DWT_CYCCNT 1u
#define RXDFE_TICKS(i) 2u
#define RXDFE_POWER(i) (3u + (i))
#define SIDE_ANTS_OUT out_now
#define SIDE_FREE search
#define SIDE_LOOKS_ON looks
#define SIDE_CPT 480000u
static uint32_t power[2] = { 0x5001000u, 0x5002000u };
static uint32_t *at(uint32_t a)
{
    if (a == 1u) return &cycles;
    if (a == 2u) return &ticks;
    if (a == 3u || a == 4u) return &power[a - 3u];
    if (a == 0x1010u) return &w_mode;
    if (a == 0x1014u) return &w_word;
    if (a == 0x1018u) { w_value = w_mode == 0x00c00781u ? reg[page][w_word >> 8 & 0x7f] : 0u; return &w_value; }
    if (a == 0x1044u) { w_done = dead_after == 0 ? 0u : 4u; return &w_done; }
    return &none;
}
static int rf_write(uint32_t i, uint32_t w)
{
    static const uint16_t may[] = SIDE_LIST;
    const uint32_t r = w >> 8;
    int ok = r == 0x7cu;
    if (dead_after == 0) return 0;
    if (dead_after > 0) dead_after--;
    for (unsigned k = 0; k < sizeof may / 2; k++) ok |= may[k] == ((unsigned)page << 8 | r);
    if (!ok || i) bad++;
    if (r == 0x7cu) page = w & 15;
    else { reg[page][r] = (uint8_t)w; wrote++; if (!out_now) early++; }
    return 1;
}
static void rf_gain_set(void) { gains++; if (!out_now) early++; }
#define VTASK_DELAY(n) (cycles += (n) * SIDE_CPT)
#include "../hook/side_chip.h"

static uint8_t home[SIDE_REGS + SIDE_GAINS];
static void chip_set(const uint8_t *v)
{
    static const uint16_t l[] = SIDE_LIST;
    for (unsigned k = 0; k < sizeof l / 2; k++) reg[l[k] >> 8][l[k] & 0xff] = v[k];
}
static int chip_is(const uint8_t *v)
{
    static const uint16_t l[] = SIDE_LIST;
    int same = 1;
    for (unsigned k = 0; k < sizeof l / 2; k++) same &= reg[l[k] >> 8][l[k] & 0xff] == v[k];
    return same && page == 0;
}
static void fresh(void)
{
    memset(&g_sd, 0, sizeof g_sd); memset(reg, 0, sizeof reg);
    page = 0; dead_after = -1; wrote = bad = gains = looks = early = 0; search = 1; out_now = 0; w_mode = 0x780u;
    chip_regs_of(5800, home); home[SIDE_REGS] = home[SIDE_REGS + 1] = 0x48;
    chip_set(home);
}
/* pieces of 0.13 ms; the second core takes the wish over a few pieces later */
static void pieces(int n)
{
    static uint32_t late[4];
    for (; n--; ) {
        cycles += SIDE_CPT / 1000u * 133u; ticks = cycles / SIDE_CPT;
        side_step(late[0]);
        memmove(late, late + 1, sizeof late - sizeof *late); late[3] = out_now;
    }
}
static struct iqp_side ask(uint32_t id, int mhz, uint8_t *v)
{
    struct iqp_side q = { .id = id };
    chip_regs_of(mhz, v); v[SIDE_REGS] = v[SIDE_REGS + 1] = 0x48;
    q.n_to = (uint16_t)chip_words(v, q.to); q.n_home = (uint16_t)chip_words(home, q.home);
    return q;
}

int main(void)
{
    uint8_t away[SIDE_REGS + SIDE_GAINS], other[SIDE_REGS + SIDE_GAINS];
    fresh();
    const uint32_t look = SIDE_LOOK;
    struct iqp_side q = { .id = look };
    side_asked(&q, sizeof q); pieces(3);
    CHECK(g_sd.st.id == look && !memcmp(g_sd.st.reg, home, sizeof home) && chip_is(home) && !wrote && !out_now && w_mode == 0x780u);

    /* there: first out of the picture, then the registers; and levels only of the new channel */
    q = ask(7, 5658, away);
    side_asked(&q, sizeof q); pieces(1);
    CHECK(out_now && !wrote);
    pieces(3); CHECK(!wrote);
    pieces(120);
    CHECK(g_sd.st.state == SIDE_THERE && g_sd.st.id == 7 && chip_is(away) && !early);
    CHECK(g_sd.st.n > 3 && g_sd.st.sum[0] == g_sd.st.n * 0x100u && g_sd.st.sum[1] == g_sd.st.n * 0x200u);
    /* the next one, straight from here; a request that comes while it goes changes nothing half-way */
    q = ask(8, 5917, other);
    side_asked(&q, sizeof q); pieces(2);
    struct iqp_side late = ask(9, 5658, away);
    side_asked(&late, sizeof late); pieces(120);
    CHECK(g_sd.st.id == 8 && chip_is(other));
    /* home with the goggles' word, all of it, and only then into the picture */
    q = (struct iqp_side){ 0 };
    side_asked(&q, sizeof q); pieces(120);
    CHECK(g_sd.st.state == SIDE_HOME && chip_is(home) && !out_now && gains == 1 && !early && !bad);

    /* ends in the middle of the way, at every place of it: another command, or the stream's end */
    for (int n = 1; n < 90; n++) {
        fresh(); q = ask(3, 5658, away); side_asked(&q, sizeof q); pieces(n); side_home();
        if (!chip_is(home) || out_now || g_sd.st.state || early || bad) { CHECK(!"home from everywhere"); printf("  after %d pieces\n", n); break; }
    }
    /* the goggles are an older program, or died and began again: a request with nothing behind it */
    fresh(); q = ask(3, 5658, away); side_asked(&q, sizeof q); pieces(120); side_asked(&q, 0); pieces(120);
    CHECK(chip_is(home) && !out_now);
    /* the search was let go */
    fresh(); side_asked(&q, sizeof q); pieces(120); search = 0; pieces(120);
    CHECK(chip_is(home) && !out_now && !gains);

    /* a chip that stops answering at any word: three tries, then its antennas stay out */
    for (int n = 0; n < 60; n++) {
        fresh(); q = ask(3, 5658, away); side_asked(&q, sizeof q); dead_after = n; pieces(400); side_asked(&q, 0); pieces(400);
        if (dead_after == 0 && !(out_now && g_sd.st.state >> 8 == SIDE_LOST)) { CHECK(!"a dead chip stays out"); printf("  after %d words\n", n); break; }
        side_home();        /* and does not hang */
    }
    /* ... and one that answers again is home, and is left alone from then on */
    fresh(); q = ask(3, 5658, away); side_asked(&q, sizeof q); pieces(6); dead_after = 0;
    for (int n = 0; n < 50 && !(g_sd.st.state >> 8); n++) pieces(1);
    dead_after = -1; pieces(120);
    CHECK(chip_is(home) && !out_now && g_sd.st.state == 1u << 8);
    side_asked(&q, sizeof q); pieces(120); CHECK(chip_is(home) && !out_now);

    /* lists with anything else in them */
    fresh(); q = ask(3, 5658, away);
    static const uint8_t tx[SIDE_TXS] = SIDE_TX;
    struct iqp_side w;
    for (int i = 0; i < SIDE_TXS; i++) {
        w = q; w.to[3] = (uint16_t)(tx[i] << 8 | 1); side_asked(&w, sizeof w); CHECK(!g_sd.q.id);
        w = q; w.home[w.n_home - 3] = (uint16_t)(tx[i] << 8 | 1); side_asked(&w, sizeof w); CHECK(!g_sd.q.id);
    }
    w = q; w.to[0] = SIDE_PAGE(3); side_asked(&w, sizeof w); CHECK(!g_sd.q.id);
    w = q; w.n_to = SIDE_WORDS + 1; side_asked(&w, sizeof w); CHECK(!g_sd.q.id);
    w = q; w.n_home = 0; side_asked(&w, sizeof w); CHECK(!g_sd.q.id);
    w = q; w.n_to -= 4; side_asked(&w, sizeof w); CHECK(!g_sd.q.id);          /* another page left open */
    side_asked(&q, sizeof q - 4); CHECK(!g_sd.q.id);
    side_asked(&q, sizeof q); CHECK(g_sd.q.id == 3);
    fresh(); looks = 1; side_asked(&q, sizeof q); pieces(50); CHECK(!out_now && !wrote);

    /* the table: every channel's lists fit and are allowed, the oscillator is where it should be */
    for (int mhz = 5470; mhz <= 5969; mhz++) {
        uint8_t v[SIDE_REGS + SIDE_GAINS] = { 0 }; uint16_t l[SIDE_WORDS];
        CHECK(chip_regs_of(mhz, v) == 0);
        const int n = chip_words(v, l);
        if (n > SIDE_WORDS || !side_allowed(l, (uint32_t)n) || abs(chip_khz(v) - (mhz * 1000 + 500)) > 2) { CHECK(!"table"); printf("  %d MHz: %d words, %d kHz\n", mhz, n, chip_khz(v)); break; }
    }
    CHECK(chip_regs_of(5469, away) < 0 && chip_regs_of(5970, away) < 0);
    printf("%s\n", fails ? "failed" : "ok");
    return fails != 0;
}
