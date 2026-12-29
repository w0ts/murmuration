/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * side_chip.h: chip 0 on another channel while chip 1 keeps the picture (view/side.h). Part of hook.c; the test puts it on a made-up chip.
 *
 * The search is held, so nobody else talks to the chips. First chip 0's antennas leave the combining; then a list of words goes out,
 * up to its next wait with each piece; then the meters are read. It comes home by itself: at the goggles' word, when the stream ends
 * however it ends, with any other command, and when the chip does not answer.
 *
 * From its user: g_sd, rf_write, rf_gain_set, REG32 and the addresses, and
 *   SIDE_ANTS_OUT  for the second core, 1: antennas 0 and 1 are not the picture's
 *   SIDE_FREE      the search is held and the gain is ours
 *   SIDE_LOOKS_ON  the headband's antennas are being looked at
 *   SIDE_CPT       cycles a millisecond
 */
COLD static void side_copy(void *to, const void *from, uint32_t n)      /* no memcpy in this image */
{
    for (n /= 4u; n--; ) ((volatile uint32_t *)to)[n] = ((const uint32_t *)from)[n];
}

/* What chip 0 has in its registers */
COLD static void side_look(void)
{
    static const uint16_t reg[SIDE_REGS + SIDE_GAINS] = SIDE_LIST;
    const uint32_t bus = RF_BUS(0u), mode = REG32(bus + 0x10u);
    uint32_t ok = 1u;
    for (uint32_t i = 0; i < SIDE_REGS + SIDE_GAINS && ok; i++) {
        ok = (uint32_t)rf_write(0u, SIDE_PAGE(reg[i] >> 8));
        REG32(bus + 0x10u) = 0x00c00781u;
        REG32(bus + RF_BUS_ACK) = 4u;
        REG32(bus + RF_BUS_WORD) = 0x8000u | (reg[i] & 0xffu) << 8;
        REG32(bus + RF_BUS_GO) = ((0x52100000u >> 8) << 1) | 1u;
        uint32_t k = 0u;
        while (k < 2000u && !(REG32(bus + RF_BUS_DONE) & 4u)) k++;
        ok &= k < 2000u;
        g_sd.st.reg[i] = (uint8_t)REG32(bus + 0x18u);
        REG32(bus + RF_BUS_ACK) = 4u;
        REG32(bus + 0x10u) = mode;
    }
    if (rf_write(0u, 0x7c00u) && ok) g_sd.st.id = SIDE_LOOK;
}

/* Once a piece. out: this piece was made without chip 0's antennas */
COLD static void side_step(uint32_t out)
{
    struct iqp_side_told *const s = &g_sd.st;
    const uint32_t now = REG32(DWT_CYCCNT), lost = s->state >> 8, to = s->state & 0xffu;
    const uint32_t want = SIDE_FREE && !lost ? g_sd.q.id : 0u;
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
        if (w >= 0xff00u) { g_sd.t = now; g_sd.wait = (w & 0xffu) * (SIDE_CPT >> 3); return; }
        if (!rf_write(0u, w)) {
            if (lost < SIDE_LOST) { s->state = (lost + 1u) << 8 | SIDE_BACK; g_sd.i = 0u; }
            else g_sd.i = ~0u;          /* its antennas stay out of the picture */
            return;
        }
    }
    if (!back) { s->state = SIDE_THERE; s->id = g_sd.q.id; return; }
    if (g_sd.i == ~0u) return;
    s->state = lost << 8;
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
