/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* view/scan.c as in the second build (side.h, TG_SIDE_BUILD), over a radio whose memory cannot be read: what the setting scan_direct
 * changes, and that a search ends well either way. The way over the chips itself: side_direct_test.c */
#include "../view/scan.c"
#if !TG_SCAN_DIRECT || !TG_SCAN_BESIDE
#error "this is not the second build"
#endif

static int fails, g_words, g_tunes;
#define CHECK(c) do { if (!(c)) { fails++; printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); } } while (0)

int radio_words(const uint32_t (*pairs)[2], unsigned n) { (void)pairs; (void)n; g_words++; return -1; }
int radio_word(uint32_t addr, uint32_t *v) { (void)addr; *v = 0; g_words++; return -1; }
int radio_open(void) { return 0; }
void radio_close(void) {}
void radio_gain(int db) { (void)db; }
void radio_gain_again(int db) { (void)db; }
int radio_tune(int mhz) { (void)mhz; g_tunes++; return 0; }
static int g_left;
int radio_start(int antennas, uint32_t flags) { (void)antennas; (void)flags; g_left = 40; return 0; }
void radio_stop(void) {}
radio_frame_t *radio_next(int ms)
{
    static radio_frame_t f;
    (void)ms;
    if (!g_left--) return NULL;
    f.u.h.n = 1; f.u.h.peak = 50; f.gain = SCAN_GAIN;
    return &f;
}
void radio_done(void) {}
void fm_cvbs_init(fm_cvbs_demod_t *d, uint32_t rate, int m) { (void)d; (void)rate; (void)m; }
int fm_cvbs_skip(fm_cvbs_demod_t *d, uint32_t n) { (void)d; (void)n; return 0; }
int fm_cvbs_process_phase8(fm_cvbs_demod_t *d, const uint8_t *p, uint32_t n) { (void)d; (void)p; (void)n; return 0; }

int main(int argc, char **argv)
{
    static const volatile int stop = 0;
    if (argc != 2) return 2;
    CHECK(g_scan_direct == 0);                              /* off, until the program says otherwise */
    CHECK(scan(argv[1], 1, &stop) == 0 && !g_words);
    const int as_ever = g_tunes;
    g_tunes = 0; g_scan_direct = 1;
    CHECK(scan(argv[1], 1, &stop) == 0 && g_words > 0);     /* asked, no answer: DJI's search does it, all channels */
    CHECK(g_tunes == as_ever + 1);
    const int asked = g_words;
    CHECK(scan(argv[1], 1, &stop) == 0 && g_words == asked);     /* and it is not asked again in this run */
    /* a transmitter's register was not at rest: no level counts, and the radio is to be loaded again */
    g_direct.sends = 1;
    CHECK(scan(argv[1], 1, &stop) == -2 && scan_doubts());
    g_direct.sends = 0;
    CHECK(!scan_doubts());
    /* the chips tuned directly: the same order, each place of a shared one at once; two at a time stay half the band apart */
    analog_spec_t st;
    double lin[SPEC_MAX];
    live_direct_t l = { .st = &st, .lin = lin, .home = 1, .gone = 1, .longer = 1 };
    spec_build_table(&st, 1);
    live_channels(&l, 1);
    CHECK(l.n == 33 && l.mhz[0] == 5865 && l.mhz[1] == 5845 && l.mhz[8] == 5733 && l.mhz[32] == 5917);
    live_heard(&l, 1, &(direct_heard){ 100, 50, 400, 80 });
    int known = 0;
    for (int i = 0; i < st.count; i++) known += st.valid[i] && abs(st.freq[i] - 5845) <= 2;
    CHECK(known == 3 && st.freq[st.cursor] == 5845);
    for (int i = 0; i < st.count; i++) {        /* 6 dB down, 12 up, at all its places */
        visits_now is = { 0 };
        CHECK(visits_say(&g_visits[i], st.ts_ms, &is) == !!st.valid[i]);
        CHECK(!st.valid[i] || (is.typical == st.dbm[i] && is.least == is.typical - 6 && is.most == is.typical + 12 && !is.age));
    }
    live_channels(&l, 0);
    CHECK(l.n == 34 && l.mhz[0] == 5645 && l.mhz[33] == 5945);
    printf(fails ? "scan_switch: FAILED\n" : "scan_switch: ok\n");
    return fails != 0;
}
