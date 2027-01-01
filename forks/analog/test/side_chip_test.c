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
static uint8_t chips[2][16][128];
static int pages[2];
static int dead_after = -1, wrote, bad, gains, search = 1, looks, early;
static uint32_t out_now, cycles, ticks, w_mode, w_word, w_done, w_value, none;
static uint32_t *at(uint32_t a);
/* what goes wrong: from transfer lose_at on (words and reads together) `lose` of them are lost on the way to chip 0, though the bus says done;
 * after transfer close_at its page 0 is open */
static int transfers, lose_at, lose, close_at, tx_wrote, tx_now, tx_most, longest, one_go;
/* more of it: the same on the way to chip 1; it closes again every so many transfers, or another page opens; one bit of a word is wrong; the bus
 * is silent so many words after a transmitter's register was written */
static int transfers1, lose1_at, lose1, every, goes_to, words, flip_at, flip, silent_after = -1;
static int passes(int c)
{
    one_go++;
    if (c) { transfers1++; return !lose1_at || transfers1 < lose1_at || transfers1 >= lose1_at + lose1; }
    transfers++;
    return !lose_at || transfers < lose_at || transfers >= lose_at + lose;
}
static void closes(int c)
{
    if (c || !close_at || transfers < close_at) return;
    if (transfers == close_at || (every && (transfers - close_at) % every == 0)) pages[0] = goes_to;
}
static int is_tx(uint32_t r) { return r == 0x08 || r == 0x10 || r == 0x38 || r == 0x40; }
static int tx_on(void) { int n = 0; static const uint8_t t[SIDE_TXS] = SIDE_TX; for (int c = 0; c < 2; c++) for (int i = 0; i < SIDE_TXS; i++) n += chips[c][0][t[i]] != 0; return n; }
#define REG32(a) (*at(a))
#define RF_BUS(i) (0x1000u + 0x800u * ((i) >> 1))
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
    if (a == 0x1810u) return &w_mode;
    if (a == 0x1814u) return &w_word;
    if (a == 0x1018u || a == 0x1818u) {
        static uint32_t value[2];
        const int c = a == 0x1818u;
        const uint32_t r = w_word >> 8 & 0x7f;
        if (!(w_word & 0x8000u) || w_mode != 0x00c00781u) bad++;
        if (passes(c)) value[c] = r == 0x7cu ? (uint32_t)pages[c] : chips[c][pages[c]][r];
        closes(c); w_value = value[c];
        return &w_value;
    }
    if (a == 0x1044u || a == 0x1844u) { w_done = dead_after == 0 ? 0u : 4u; return &w_done; }
    return &none;
}
static int faults;                  /* a list that goes astray is no error of the test then */
static int rf_write(uint32_t i, uint32_t w)
{
    static const uint16_t may[] = SIDE_LIST;
    const int c = (int)(i >> 1);
    if (!c && ++words == flip_at) w ^= 1u << flip;
    if (w & 0x8000u) return 1;
    const uint32_t r = w >> 8 & 0x7fu;
    int ok = r == 0x7cu || (is_tx(r) && !(w & 0xffu) && pages[c] == 0);
    if (dead_after == 0) return 0;
    if (dead_after > 0) dead_after--;
    if (!c) for (unsigned k = 0; k < sizeof may / 2; k++) ok |= may[k] == ((unsigned)pages[0] << 8 | r);
    if (!passes(c)) return 1;
    if (!ok && !faults) bad++;
    if (r == 0x7cu) pages[c] = w & 15;
    else {
        if (is_tx(r) && !pages[c] && (w & 0xffu)) { tx_wrote++; if (silent_after >= 0) dead_after = silent_after; tx_now = (int)(cycles / (SIDE_CPT / 1000u)); }
        chips[c][pages[c]][r] = (uint8_t)w;
        if (!c) { wrote++; if (!out_now) early++; }
    }
    closes(c);
    return 1;
}
static uint32_t rf_go(uint32_t i, uint32_t w, uint32_t done)
{
    if (done == 2u) return (uint32_t)rf_write(i, w) << 8;
    *at(RF_BUS(i) + RF_BUS_WORD) = w;
    return *at(RF_BUS(i) + RF_BUS_DONE) & done ? 0x100u | *at(RF_BUS(i) + 0x18u) : 0u;
}
static void rf_gain_set(void) { gains++; if (!out_now) early++; }
#define VTASK_DELAY(n) (cycles += (n) * SIDE_CPT)
#include "../hook/side_chip.h"

static uint8_t home[SIDE_REGS + SIDE_GAINS];
static void chip_set(const uint8_t *v)
{
    static const uint16_t l[] = SIDE_LIST;
    for (unsigned k = 0; k < sizeof l / 2; k++) chips[0][l[k] >> 8][l[k] & 0xff] = v[k];
}
static int chip_is(const uint8_t *v)
{
    static const uint16_t l[] = SIDE_LIST;
    int same = 1;
    for (unsigned k = 0; k < sizeof l / 2; k++) same &= chips[0][l[k] >> 8][l[k] & 0xff] == v[k];
    return same && pages[0] == 0;
}
static void fresh(void)
{
    memset(&g_sd, 0, sizeof g_sd); memset(chips, 0, sizeof chips);
    pages[0] = pages[1] = 0; transfers = lose_at = lose = close_at = tx_wrote = tx_most = longest = faults = transfers1 = lose1_at = lose1 = every = goes_to = words = flip_at = flip = 0; silent_after = -1; dead_after = -1; wrote = bad = gains = looks = early = 0; search = 1; out_now = 0; w_mode = 0x780u;
    chip_regs_of(5800, home); home[SIDE_REGS] = home[SIDE_REGS + 1] = 0x48;
    chip_set(home); chips[1][0][0] = 0x1f; chips[1][0][1] = 0xdd;
}
/* pieces of 0.13 ms; the second core takes the wish over a few pieces later */
static void pieces(int n)
{
    static uint32_t late[4];
    for (; n--; ) {
        cycles += SIDE_CPT / 1000u * 133u; ticks = cycles / SIDE_CPT;
        one_go = 0; side_step(late[0]); if (one_go > longest) longest = one_go;
        if (tx_on()) { const int on = (int)(cycles / (SIDE_CPT / 1000u)) - tx_now; if (on > tx_most) tx_most = on; }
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

/* One opening of the panel: look, two channels, home; then what was seen, 0 when all looks well */
static uint32_t whole(void)
{
    uint8_t v[SIDE_REGS + SIDE_GAINS];
    struct iqp_side q = { .id = SIDE_LOOK };
    side_asked(&q, sizeof q); pieces(3);
    if (g_sd.st.id == SIDE_LOOK && !memcmp(g_sd.st.reg, home, sizeof home)) {      /* side_know refuses others */
        q = ask(1, 5658, v); side_asked(&q, sizeof q); pieces(120);
        q = ask(2, 5917, v); side_asked(&q, sizeof q); pieces(120);
    }
    q = (struct iqp_side){ 0 }; side_asked(&q, sizeof q); pieces(200);
    return g_sd.st.state;
}

static void transmitters(void)
{
    static const uint8_t tx[SIDE_TXS] = SIDE_TX;
    fresh(); CHECK(whole() == SIDE_HOME && !bad && !tx_wrote && chip_is(home));
    const int all = transfers;
    printf("no fault: %d transfers to chip 0 for a look, two channels and home; at most %d to both chips in one piece\n", all, longest);
    /* one that is on before anything was written: 0 again, nothing else was written, and it stays off */
    for (int c = 0; c < 2; c++) for (int i = 0; i < SIDE_TXS; i++) {
        fresh(); chips[c][0][tx[i]] = 7;
        CHECK(whole() == (SIDE_TX_SET | SIDE_HOME) && !tx_on() && !wrote == !!c && !out_now && chip_is(home));
        CHECK(whole() == (SIDE_TX_SET | SIDE_HOME) && !out_now);
        /* and one that comes on at another channel */
        uint8_t v[SIDE_REGS + SIDE_GAINS]; struct iqp_side q = ask(1, 5658, v);
        fresh(); side_asked(&q, sizeof q); pieces(120); CHECK(g_sd.st.state == SIDE_THERE);
        chips[c][0][tx[i]] = 7; q = ask(2, 5917, v); side_asked(&q, sizeof q); pieces(240);
        CHECK(g_sd.st.state == (SIDE_TX_SET | SIDE_HOME) && !tx_on() && chip_is(home) && !out_now && !g_sd.st.id);
    }
    /* chip 1 has another page open and does not leave it: not known */
    fresh(); chips[1][0][1] = 0; CHECK(whole() == (SIDE_TX_DOUBT | SIDE_HOME) && !wrote && !out_now);

    /* one, two, three ... transfers in a row lost, at every place */
    for (int n = 1; n <= 8; n++) {
        int hit = 0, on = 0, unseen = 0, most = 0, off = 0, out = 0, other = 0;
        for (int k = 1; k <= all; k++) {
            fresh(); faults = 1; lose_at = k; lose = n;
            const uint32_t s = whole();
            hit += tx_wrote > 0; on += tx_on() > 0; unseen += tx_wrote && !(s & (SIDE_TX_SET | SIDE_TX_DOUBT)); off += s != SIDE_HOME; out += out_now != 0;
            other += s == SIDE_HOME && !chip_is(home);
            if (tx_most > most) most = tx_most;
        }
        printf("%d lost in a row, at each of %d places: transmitter register written %d, still on %d, not noticed %d, on for %d us at most; scan ended %d, antennas left out %d, chip not as before and not noticed %d\n", n, all, hit, on, unseen, most, off, out, other);
        CHECK(!on && !unseen); if (n <= 3) CHECK(!hit);
    }
    /* page 0 opens by itself after any transfer */
    int hit = 0, on = 0, unseen = 0, most = 0, other = 0;
    for (int k = 1; k <= all; k++) {
        fresh(); faults = 1; close_at = k;
        const uint32_t s = whole();
        hit += tx_wrote > 0; on += tx_on() > 0; unseen += tx_wrote && !(s & (SIDE_TX_SET | SIDE_TX_DOUBT)); other += s == SIDE_HOME && !chip_is(home);
        if (tx_most > most) most = tx_most;
    }
    printf("the page closes after a transfer, each of %d: transmitter register written %d, still on %d, not noticed %d, on for %d us at most; chip not as before and not noticed %d\n", all, hit, on, unseen, most, other);
    CHECK(!on && !unseen);
    /* both: it closes there, and any one later transfer is lost */
    int pairs = 0; hit = on = unseen = most = 0;
    for (int k = 1; k <= all; k++) for (int l = k + 1; l <= k + 80; l++) {
        fresh(); faults = 1; close_at = k; lose_at = l; lose = 1; pairs++;
        const uint32_t s = whole();
        hit += tx_wrote > 0; on += tx_on() > 0; unseen += tx_wrote && !(s & (SIDE_TX_SET | SIDE_TX_DOUBT));
        if (tx_most > most) most = tx_most;
    }
    printf("it closes, and one of the next 80 is lost, %d pairs: transmitter register written %d, still on %d, not noticed %d, on for %d us at most\n", pairs, hit, on, unseen, most);
    CHECK(!on && !unseen);
}

/* All faults, one after the other, with a look, one visit and home. cut: the stream ends after so many pieces, or with `hangs` nobody
 * asks and nobody steps any more */
static struct { int n, hit, on, unseen, most, wrong, unlooked, astray; } sum;
/* 0: chip 0 is as before; 1: a register of the lists is not, 2: another one. Not its two gain registers, they are the picture's */
static int differs(void)
{
    static const uint16_t l[] = SIDE_LIST;
    static uint8_t was[2][16][128];
    int d = 0;
    memcpy(was, chips, sizeof was); memset(chips, 0, sizeof chips); chip_set(home); chips[1][0][0] = 0x1f; chips[1][0][1] = 0xdd;
    for (int p = 0; p < 16; p++) for (int r = 0; r < 128; r++) {
        int at = SIDE_REGS + SIDE_GAINS;
        for (int k = 0; k < SIDE_REGS + SIDE_GAINS; k++) if (l[k] == (p << 8 | r)) at = k;
        if (was[0][p][r] != chips[0][p][r] && (at < SIDE_REGS || at == SIDE_REGS + SIDE_GAINS)) d |= at < SIDE_REGS ? 1 : 2;
    }
    memcpy(chips, was, sizeof was);
    return d;
}
static uint32_t visit(int cut, int hangs)
{
    uint8_t v[SIDE_REGS + SIDE_GAINS];
    struct iqp_side q = { .id = SIDE_LOOK };
    faults = 1;
    side_asked(&q, sizeof q); pieces(3);
    q = ask(7, 5658, v); side_asked(&q, sizeof q); pieces(cut < 0 ? 200 : cut);
    if (cut < 0) { q = (struct iqp_side){ 0 }; side_asked(&q, sizeof q); pieces(200); }
    else if (!hangs) side_home();
    const uint32_t s = g_sd.st.state;
    sum.n++; sum.hit += tx_wrote > 0; sum.on += tx_on() > 0; sum.unseen += !hangs && tx_wrote && !(s & (SIDE_TX_SET | SIDE_TX_DOUBT));
    if (tx_most > sum.most) sum.most = tx_most;
    const int d = cut < 0 && s == SIDE_HOME ? differs() : 0;
    if (d) {          /* a quiet loss: the second look shows it (side_scan.h, side_same) */
        sum.wrong++;
        q = (struct iqp_side){ .id = SIDE_LOOK }; side_asked(&q, sizeof q); pieces(3);
        const int same = g_sd.st.id == SIDE_LOOK && !memcmp(g_sd.st.reg, home, SIDE_REGS) && !(g_sd.st.state & ~0xffu);
        sum.unlooked += same && d & 1; sum.astray += same && d == 2;
    }
    return s;
}
/* may_on: still on is no error, only where the bus itself is silent. may_miss: so many that the second look does not see, only where the same fault
 * comes back at the same place of it: the word went to page 0, and that page is what the look reads, too */
static void told(const char *what, int may_on, int may_miss)
{
    printf("%s, %d cases: transmitter register written %d, still on %d, not noticed %d, on for %d us at most; chip quietly not as before %d, the second look misses %d, and %d words in registers that nobody looks at\n",
           what, sum.n, sum.hit, sum.on, sum.unseen, sum.most, sum.wrong, sum.unlooked, sum.astray);
    CHECK(sum.n && (may_on || !sum.on) && !sum.unseen && sum.unlooked <= may_miss);
    memset(&sum, 0, sizeof sum);
}
static void all_faults(void)
{
    static const uint8_t tx[SIDE_TXS] = SIDE_TX;
    fresh(); visit(-1, 0); faults = 0;
    const int all = transfers, all1 = transfers1, sent = words;
    /* the second look with nothing wrong is the first one again */
    struct iqp_side q = { .id = SIDE_LOOK };
    CHECK(!g_sd.st.id); side_asked(&q, sizeof q); pieces(3); CHECK(g_sd.st.id == SIDE_LOOK && !memcmp(g_sd.st.reg, home, SIDE_REGS) && !bad);
    memset(&sum, 0, sizeof sum);
    for (int k = 1; k <= all; k++) { fresh(); lose_at = k; lose = 1; visit(-1, 0); }
    told("one transfer lost", 0, 0);
    for (int m = 2; m <= 12; m++) for (int k = 1; k <= all; k++) { fresh(); close_at = k; every = m; visit(-1, 0); }
    told("the page closes, again every 2nd to 12th transfer", 0, 21);
    for (int p = 1; p < 16; p++) for (int k = 1; k <= all; k++) { fresh(); close_at = k; goes_to = p; visit(-1, 0); }
    told("another page opens, 1 to 15", 0, 0);
    for (int k = 1; k <= sent; k++) for (int b = 0; b < 16; b++) { fresh(); flip_at = k; flip = b; visit(-1, 0); }
    told("one bit of one word wrong", 0, 0);
    for (int k = 1; k <= all; k++) for (int c = 0; c < 200; c++) { fresh(); close_at = k; visit(c, 0); }
    told("the page closes, and the stream ends after 0 to 199 pieces", 0, 0);
    for (int k = 1; k <= all; k++) for (int c = 0; c < 200; c++) { fresh(); close_at = k; visit(c, 1); }
    told("the page closes, and the viewer hangs after 0 to 199 pieces", 0, 0);
    for (int m = 1; m <= 6; m++) for (int k = 1; k <= all1; k++) { fresh(); lose1_at = k; lose1 = m; visit(-1, 0); }
    told("1 to 6 in a row lost on chip 1", 0, 0);
    for (int k = 1; k <= all; k++) for (int d = 0; d < 6; d++) { fresh(); close_at = k; silent_after = d; visit(-1, 0); }
    told("the page closes, the bus is silent 0 to 5 words after that write", 1, 0);
    for (int i = 0; i < SIDE_TXS; i++) for (int m = 1; m <= 9; m++) for (int k = 1; k <= all1; k++) {
        fresh(); lose1_at = k; lose1 = m; chips[1][0][tx[i]] = 7;
        const uint32_t s = visit(-1, 0);
        CHECK(s & (SIDE_TX_SET | SIDE_TX_DOUBT) && (!tx_on() || s & SIDE_TX_DOUBT));
    }
    told("chip 1 on before, 1 to 9 of its transfers lost", 1, 0);
}

int main(void)
{
    transmitters();
    all_faults();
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
        if (dead_after == 0 && !(out_now && SIDE_LOSSES(g_sd.st.state) == SIDE_LOST && g_sd.st.state & SIDE_TX_DOUBT)) { CHECK(!"a dead chip stays out"); printf("  after %d words\n", n); break; }
        side_home();        /* and does not hang */
    }
    /* ... and one that answers again is home, and is left alone from then on */
    fresh(); q = ask(3, 5658, away); side_asked(&q, sizeof q); pieces(6); dead_after = 0;
    for (int n = 0; n < 50 && !SIDE_LOSSES(g_sd.st.state); n++) pieces(1);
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
    w = q; w.n_to--; side_asked(&w, sizeof w); CHECK(!g_sd.q.id);              /* no wait at the end: nobody would look at the transmitters */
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
