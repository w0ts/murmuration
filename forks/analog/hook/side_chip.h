/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * side_chip.h: chip 0 on another channel while chip 1 keeps the picture (view/side.h). Part of hook.c; the test puts it on a made-up chip.
 *
 * The search is held, so nobody else talks to the chips. First chip 0's antennas leave the combining; then a list of words goes out,
 * up to its next wait with each piece; then the meters are read. It comes home by itself: at the goggles' word, when the stream ends
 * however it ends, with any other command, and when the chip does not answer.
 *
 * From its user: g_sd, rf_write, rf_go, rf_gain_set, REG32 and the addresses, and
 *   SIDE_ANTS_OUT  for the second core, 1: antennas 0 and 1 are not the picture's
 *   SIDE_FREE      the search is held and the gain is ours
 *   SIDE_LOOKS_ON  the headband's antennas are being looked at
 *   SIDE_CPT       cycles a millisecond
 *
 * Nothing is sent: side.h, SIDE_TX. Before the first way, after each one and at home both chips' transmitter registers are looked at.
 */
COLD static void side_copy(void *to, const void *from, uint32_t n)      /* no memcpy in this image */
{
    for (n /= 4u; n--; ) ((volatile uint32_t *)to)[n] = ((const uint32_t *)from)[n];
}

/* A register in the page that is open, and SIDE_READ. 0: no answer. i: an antenna of the chip */
#define SIDE_READ 0x100u
COLD static uint32_t side_read(uint32_t i, uint32_t reg)
{
    const uint32_t set = RF_BUS(i) + 0x10u, mode = REG32(set);
    REG32(set) = 0x00c00781u;
    const uint32_t v = rf_go(i, 0x8000u | reg << 8, 4u);
    REG32(set) = mode;
    return v;
}

/* A word of a list for chip 0 */
COLD static int side_word(uint32_t w)
{
    const uint32_t reg = w >> 8;
    if (reg == 0x46u || reg == 0x40u) {         /* page 1's. A read that was lost shows the one before it, and that passes in neither place */
        const uint32_t a = side_read(0u, 0x46u), b = side_read(0u, 0x40u);
        if ((a & 0x1f0u) != (SIDE_READ | 0x80u) || b - (SIDE_READ | 1u) >= 0x0fu) return 0;
    }
    for (uint32_t n = reg == 0x7cu ? SIDE_AGAIN : 1u; n--; ) if (!rf_write(0u, w)) return 0;
    return 1;
}

/* The transmitters' registers of antenna i's chip. 0: all are 0; 1: one is not; 2: not known. The mark before each: another page, or a
 * read that was lost, does not pass for a 0 */
static const uint8_t side_tx[SIDE_TXS] = SIDE_TX;
COLD static uint32_t side_sends(uint32_t i)
{
    uint32_t on = 0u;
    if (side_read(i, 0x7cu) != SIDE_READ) return 2u;
    for (uint32_t k = 0; k < SIDE_TXS; k++) {
        if (side_read(i, SIDE_MARK) != (SIDE_READ | SIDE_MARK_IS)) return 2u;
        const uint32_t v = side_read(i, side_tx[k]);
        if (!v || v == (SIDE_READ | SIDE_MARK_IS)) return 2u;
        on |= v & 0xffu;
    }
    return on != 0u;
}

/* Both chips. 1: at rest. Else what was not 0 is set to 0, and it stays noted: no scan until the radio is loaded again */
COLD static uint32_t side_rest(void)
{
    uint32_t was = 0u, q;
    for (uint32_t i = 0; i < 4u; i += 2u) {
        for (uint32_t n = 0; (q = side_sends(i)) && n < 3u; n++) {
            if (q == 2u) { (void)rf_write(i, SIDE_PAGE(0)); continue; }
            was |= SIDE_TX_SET;
            for (uint32_t k = 0; k < SIDE_TXS; k++) (void)rf_write(i, (uint32_t)side_tx[k] << 8);
        }
        if (q) was |= SIDE_TX_DOUBT;
    }
    g_sd.st.state |= was;
    return !was;
}

/* What chip 0 has in its registers. Nothing was written yet: the transmitters are looked at first */
COLD static void side_look(void)
{
    uint32_t ok = side_rest();
    for (uint32_t i = 0; i < SIDE_REGS + SIDE_GAINS && ok; i++) {
        ok = (uint32_t)rf_write(0u, SIDE_PAGE(side_list[i] >> 8));
        const uint32_t v = side_read(0u, side_list[i] & 0xffu);
        ok &= v >> 8;
        g_sd.st.reg[i] = (uint8_t)v;
    }
    if (side_word(SIDE_PAGE(0)) && ok) g_sd.st.id = SIDE_LOOK;
}

/* Once a piece. out: this piece was made without chip 0's antennas */
COLD static void side_step(uint32_t out)
{
    struct iqp_side_told *const s = &g_sd.st;
    const uint32_t now = REG32(DWT_CYCCNT), bad = s->state & ~0xffu, to = s->state & 0xffu;
    const uint32_t want = SIDE_FREE && !bad ? g_sd.q.id : 0u;
    if (to == SIDE_HOME) {
        if (!want || SIDE_LOOKS_ON) return;
        if (want == SIDE_LOOK) { if (s->id != want) side_look(); return; }
        SIDE_ANTS_OUT = 1u;
        s->state++;
        return;
    }
    if (to == SIDE_MUTE && want && !out) return;
    if (to == SIDE_MUTE || to == SIDE_THERE || (to == SIDE_GOES && !want)) {
        if (want && want == s->id) {
            const uint32_t tick = REG32(RXDFE_TICKS(0u));
            if (tick == g_sd.tick) return;
            g_sd.tick = tick;
            for (uint32_t a = 0; a < 2u; a++) s->sum[a] += (REG32(RXDFE_POWER(a)) & 0xffffffu) >> 4;
            s->n++;
            return;
        }
        s->state = (s->state & ~0xffu) | (want ? SIDE_GOES : SIDE_BACK);
        s->id = g_sd.i = g_sd.wait = s->sum[0] = s->sum[1] = s->n = 0u;
        return;
    }
    if (now - g_sd.t < g_sd.wait) return;
    g_sd.wait = 0u;
    const uint32_t back = to == SIDE_BACK;
    while (g_sd.i < (back ? g_sd.q.n_home : g_sd.q.n_to)) {
        const uint32_t w = (back ? g_sd.q.home : g_sd.q.to)[g_sd.i++];
        if (w >= 0xff00u) {
            /* at once, not after it: whatever was switched on is on for some 0.6 ms. At each one: when the viewer hangs no other may come */
            if (!side_rest() && !back) { s->state = (s->state & ~0xffu) | SIDE_BACK; g_sd.i = 0u; return; }
            g_sd.t = now; g_sd.wait = (w & 0xffu) * (SIDE_CPT >> 3);
            return;
        }
        if (!side_word(w)) {
            if (SIDE_LOSSES(bad) < SIDE_LOST) { s->state = (bad + 0x100u) | SIDE_BACK; g_sd.i = 0u; }
            else { g_sd.i = ~0u; s->state |= SIDE_TX_DOUBT; }       /* its antennas stay out of the picture, and nobody looks at its transmitters any more */
            return;
        }
    }
    if (g_sd.i == ~0u) return;
    if (!back) { s->state = SIDE_THERE; s->id = g_sd.q.id; return; }
    s->state &= ~0xffu;
    if (SIDE_FREE) rf_gain_set();
    SIDE_ANTS_OUT = 0u;
}

/* What stands behind a request for the stream, n bytes */
COLD static void side_asked(const void *p, uint32_t n)
{
    const struct iqp_side *const q = p;
    const uint32_t to = g_sd.st.state & 0xffu;
    if (n < sizeof *q || !q->id) g_sd.q.id = 0u;                /* the way home stays known */
    else if (q->id == SIDE_LOOK) g_sd.q.id = to ? 0u : SIDE_LOOK;
    else if (!side_allowed(q->to, q->n_to) || !side_allowed(q->home, q->n_home)) g_sd.q.id = 0u;
    else if (to != SIDE_GOES && to != SIDE_BACK) side_copy(&g_sd.q, q, sizeof *q);      /* not a list that is being written */
}

/* Now, and only then go on */
COLD static void side_home(void)
{
    g_sd.q.id = 0u;
    for (uint32_t i = 0; (g_sd.st.state & 0xffu) && g_sd.i != ~0u && i < 200u; i++) { side_step(1u); if (g_sd.wait) VTASK_DELAY(1); }
}
