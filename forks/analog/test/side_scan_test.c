/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* view/side_scan.h: what is asked for, when it rests, what Home reads */
#include "../view/side_scan.h"
#include "../view/scan_order.h"
#include "../bands.h"
static int fails;
#define CHECK(c) do { if (!(c)) { fails++; printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); } } while (0)
#define NOW 50000
static side_scan s;
static struct iqp_side q;
static void known(void)
{
    static const uint16_t all[] = { 5658, 5669, 5732, 5733, 5790, 5800, 5806, 5880, 5917 };
    struct iqp_side_told t = { .id = SIDE_LOOK };
    side_begin(&s, 5800, all, 9);
    chip_regs_of(5800, t.reg); chip_pll_set(t.reg, chip_pll(t.reg) + 100u); t.reg[SIDE_REGS] = t.reg[SIDE_REGS + 1] = 0x44;
    s.go = NOW;
    CHECK(side_ask(&s, &q, NOW) && q.id == SIDE_LOOK);
    side_told(&s, &t);
}
/* DJI's own values in chip 0, read on a Goggles 3 with fw 01.00.1600 on 2026-12-30 (bench/regs), at each channel + 0.5 MHz */
static const struct { int mhz; uint8_t v[SIDE_REGS]; } REAL[] = {
    { 5685, { 0x1f, 0xdd, 0x86, 0x08, 0x2d, 0x28, 0xc4, 0xdf, 0x0b, 0x64, 0x0b, 0x64, 0x04, 0x14, 0x02, 0x14, 0x69, 0x29 } },
    { 5658, { 0x1f, 0xdd, 0x88, 0x09, 0x2c, 0x68, 0x27, 0x55, 0x13, 0x64, 0x13, 0x64, 0x04, 0x24, 0x02, 0x24, 0x69, 0x29 } },
    { 5732, { 0x1f, 0xdd, 0x85, 0x08, 0x2e, 0x1c, 0xb1, 0x2d, 0x03, 0x64, 0x03, 0x64, 0x04, 0x14, 0x02, 0x14, 0x68, 0x28 } },
    { 5769, { 0x1f, 0xdd, 0x85, 0x07, 0x2e, 0x78, 0x76, 0x19, 0x03, 0x64, 0x03, 0x64, 0x04, 0x04, 0x02, 0x04, 0x67, 0x27 } },
    { 5800, { 0x1f, 0xdd, 0x85, 0x07, 0x2f, 0x44, 0x89, 0xcb, 0x03, 0x64, 0x03, 0x64, 0x04, 0x04, 0x02, 0x04, 0x67, 0x27 } } };
enum { REALS = sizeof REAL / sizeof *REAL };
/* What a list for the bus writes to a register; -1: nothing */
static int writes(const uint16_t *w, int n, int page, int reg)
{
    int v = -1;
    for (int k = 0, at = -1; k < n; k++) { if (w[k] >> 8 == 0x7c) at = w[k] & 255; else if (w[k] < 0xff00u && at == page && w[k] >> 8 == reg) v = w[k] & 255; }
    return v;
}
/* The picture's chip with these registers: does the scan begin, and is it put back as it was? */
static int begins(int mhz, const uint8_t *has, const uint16_t *all, int n)
{
    struct iqp_side_told t = { .id = SIDE_LOOK };
    uint16_t w[SIDE_WORDS];
    memcpy(t.reg, has, SIDE_REGS); t.reg[SIDE_REGS] = t.reg[SIDE_REGS + 1] = 0x0c;
    side_begin(&s, mhz, all, n); s.go = NOW; side_told(&s, &t);
    return s.state == 1 && !s.odd[0] && side_ask(&s, &q, NOW) && q.n_home == chip_words(t.reg, w) && !memcmp(q.home, w, q.n_home * sizeof *w);
}
static void asked(int mhz) { for (int i = 0; i < s.n; i++) if (s.at[i] == mhz) { s.next = i; CHECK(side_ask(&s, &q, NOW)); return; } CHECK(!"that channel is scanned"); }
static struct iqp_side_told heard(uint32_t id, double level) { const uint32_t p = (uint32_t)(level * level / 16); return (struct iqp_side_told){ .id = id, .state = SIDE_THERE, .n = 10, .sum = { p * 10, p * 5 } }; }

int main(void)
{
    char o[2048];
    known();
    CHECK(s.state == 1 && s.n == 6 && s.at[2] == 5732 && s.at[3] == 5790);     /* 5733 is 5732, and nothing near the picture */
    CHECK(side_ask(&s, &q, NOW) && q.id == 1 && side_allowed(q.to, q.n_to) && side_allowed(q.home, q.n_home));
    /* round and round, and nothing when it may not */
    for (int i = 0; i < 6; i++) side_ask(&s, &q, NOW);
    CHECK(q.id == 1);
    s.go = 0; CHECK(side_ask(&s, &q, NOW) && q.id == SIDE_LOOK && !q.n_to); s.go = NOW;       /* home, and one more look there */
    /* levels, on the search's scale; a loud one is asked again with less gain */
    struct iqp_side_told t = heard(1, 65); side_told(&s, &t); CHECK(s.dbm[0] == -71);
    t = heard(2, 1500); side_told(&s, &t); CHECK(!s.dbm[1] && s.loud[1]);
    s.next = 1; side_ask(&s, &q, NOW); CHECK(q.id == (2 | SIDE_LOUD_BIT));
    t = heard(2 | SIDE_LOUD_BIT, 200); side_told(&s, &t); CHECK(s.dbm[1] == -31 && s.loud[1]);
    t = heard(2 | SIDE_LOUD_BIT, 5); side_told(&s, &t); CHECK(!s.loud[1]);
    t = heard(7, 500); side_told(&s, &t); t = heard(3, 500); t.n = 1; side_told(&s, &t); CHECK(!s.dbm[2]);
    side_text(&s, 1, 0, -55, 1, o, sizeof o); CHECK(!strncmp(o, "live analog\nnow 5669\n5800 -55 1\n5658 -71 0 0\n5669 -", 51));
    side_text(&s, 1, 1, -80, 1, o, sizeof o); CHECK(strstr(o, "say Scan paused: weak picture\n") && !strstr(o, "now"));
    side_text(&s, 1, SIDE_FAINT, -80, 1, o, sizeof o); CHECK(!strncmp(o, "live analog\nsay Scan paused: weak signal\n", 41));
    side_text(&s, 1, SIDE_WAITS, 0, 0, o, sizeof o); CHECK(!strstr(o, "say") && !strstr(o, "now") && !strncmp(o, "live analog\n", 12));     /* in turns: at home it listens to nothing */
    side_text(&s, 0, 0, 0, 0, o, sizeof o); CHECK(!strstr(o, "live") && !strstr(o, "now") && strstr(o, "5658 -71 0 0\n"));
    CHECK(strstr(o, "by analog\n")); s.heard = 81000; side_text(&s, 0, 0, 0, 0, o, sizeof o); CHECK(strstr(o, "by analog 81000\n"));
    side_text(&s, 1, 0, -55, 1, o, 30); CHECK(strlen(o) < 30);
    /* one visit among three that met a burst is not typical; how long ago the last one was; what is from before a long rest does not count */
    side_ask(&s, &q, NOW + 100); t = heard(1, 65); side_told(&s, &t); CHECK(s.dbm[0] == -71);
    side_ask(&s, &q, NOW + 200); t = heard(1, 650); side_told(&s, &t); CHECK(s.dbm[0] == -71);
    side_ask(&s, &q, NOW + 300); t = heard(1, 650); side_told(&s, &t); CHECK(s.dbm[0] == -51);
    side_ask(&s, &q, NOW + 900); side_text(&s, 1, 0, -55, 1, o, sizeof o); CHECK(strstr(o, "\n5658 -51 0 600\n"));
    side_ask(&s, &q, NOW + 300 + VISITS_MS + 1); t = heard(1, 65); side_told(&s, &t); CHECK(s.dbm[0] == -71);
    /* the thread that says whether to listen stands still: chip 0 goes home */
    CHECK(side_ask(&s, &q, NOW + SIDE_GO_MS) && side_ask(&s, &q, NOW + SIDE_GO_MS + 1) && q.id == SIDE_LOOK);
    /* where the chip is, for the log */
    t = heard(1, 65); side_told(&s, &t); CHECK(s.away); t = (struct iqp_side_told){ .state = SIDE_HOME }; side_told(&s, &t); CHECK(!s.away);
    /* a chip that did not answer: never again; its way home may fail, too, and then its antennas are out */
    t = (struct iqp_side_told){ .state = 1u << 8 | SIDE_BACK }; side_told(&s, &t); CHECK(s.state == -1 && s.why && s.away && !side_ask(&s, &q, NOW) && !q.id);
    side_text(&s, 1, 0, -55, 1, o, sizeof o); CHECK(!strstr(o, "live") && !strncmp(o, "say No scan: radio error\n", 25));
    side_text(&s, 0, 0, -55, 1, o, sizeof o); CHECK(!strstr(o, "say"));
    t.state = 2u << 8 | SIDE_BACK; side_told(&s, &t); CHECK(s.state == -1);
    t.state = SIDE_LOST << 8 | SIDE_BACK; side_told(&s, &t); CHECK(s.state == -2 && !side_ask(&s, &q, NOW));
    side_text(&s, 1, 0, -55, 1, o, sizeof o); CHECK(!strncmp(o, "live analog\nsay Two antennas off. Restart Analog\n", 49) && !strstr(o, "now"));
    side_text(&s, 0, 0, -55, 1, o, sizeof o); CHECK(!strstr(o, "say"));
    /* a transmitter's register was not 0: never again, whatever came first, and also when only the way home says so */
    known(); t = heard(1, 65); t.state |= SIDE_TX_SET; side_told(&s, &t);
    CHECK(s.state == -1 && s.sent == 1 && !side_ask(&s, &q, NOW) && !q.id);
    side_text(&s, 1, 0, -55, 1, o, sizeof o); CHECK(!strncmp(o, "say No scan: radio error\n", 25));
    t.state = SIDE_TX_SET | SIDE_TX_DOUBT | SIDE_HOME; side_told(&s, &t); CHECK(s.sent == 2 && !s.away);
    known(); t = (struct iqp_side_told){ .state = 1u << 8 | SIDE_BACK }; side_told(&s, &t); CHECK(!s.sent);
    t.state |= SIDE_TX_SET; side_told(&s, &t); CHECK(s.state == -1 && s.sent == 1);
    t.state = SIDE_TX_SET | SIDE_LOST << 8 | SIDE_BACK; side_told(&s, &t); CHECK(s.state == -2 && s.sent == 1);
    known(); s.state = 0; t = (struct iqp_side_told){ .id = SIDE_LOOK, .state = SIDE_TX_DOUBT }; side_told(&s, &t); CHECK(s.state == -1 && s.sent == 2);
    /* another setting of the antennas: said while the panel is open, and nothing is asked of the radio */
    known(); s.no = SIDE_NO_ANTENNAS; CHECK(!side_ask(&s, &q, NOW) && !q.id);
    side_text(&s, 1, 0, -55, 1, o, sizeof o); CHECK(!strstr(o, "live") && !strstr(o, "now") && !strncmp(o, "say No scan: Antennas not on All four\n", 38));
    side_text(&s, 0, 0, -55, 1, o, sizeof o); CHECK(!strstr(o, "say"));
    /* and when two antennas are already out: that counts more, whatever the setting */
    s.state = -2; side_text(&s, 1, 0, -55, 1, o, sizeof o); CHECK(!strncmp(o, "live analog\nsay Two antennas off. Restart Analog\n", 49));
    /* it never began: not paused */
    known(); side_text(&s, 1, SIDE_FAINT, -80, 1, o, sizeof o); CHECK(strstr(o, "say No scan: weak signal\n"));
    /* other registers than expected; and a radio program that never tells them */
    known(); s.state = 0; t = (struct iqp_side_told){ .id = SIDE_LOOK }; side_told(&s, &t); CHECK(s.state == -1);
    known(); s.state = 0; s.asked = 0; for (int i = 0; i < 101; i++) side_ask(&s, &q, NOW);
    CHECK(s.state == -1);

    /* DJI's real values: the table has them all, the scan begins, and what it writes for another of these channels is what DJI writes there */
    for (int i = 0; i < REALS; i++) {
        uint8_t v[SIDE_REGS + SIDE_GAINS] = { 0 };
        uint16_t all[REALS];
        int n = 0;
        CHECK(chip_regs_of(REAL[i].mhz, v) == 0 && !memcmp(v, REAL[i].v, SIDE_REGS));
        for (int k = 0; k < REALS; k++) all[n++] = (uint16_t)REAL[k].mhz;
        side_begin(&s, REAL[i].mhz, all, n); s.go = NOW;
        t = (struct iqp_side_told){ .id = SIDE_LOOK }; memcpy(t.reg, REAL[i].v, SIDE_REGS); t.reg[SIDE_REGS] = t.reg[SIDE_REGS + 1] = 0x0c;
        side_told(&s, &t);
        CHECK(s.state == 1 && !s.off && !s.odd[0]);
        for (int k = 0; k < s.n; k++) {
            uint16_t w[SIDE_WORDS];
            CHECK(side_ask(&s, &q, NOW));
            for (int r = 0; r < REALS; r++) if (REAL[r].mhz == s.at[k]) memcpy(v, REAL[r].v, SIDE_REGS);
            v[SIDE_REGS] = v[SIDE_REGS + 1] = side_gain(SIDE_DB);
            CHECK(q.n_to == chip_words(v, w) && !memcmp(q.to, w, q.n_to * sizeof *w));
        }
        /* goggles with the other known value there keep theirs, on every channel */
        side_begin(&s, REAL[i].mhz, all, n); s.go = NOW; t.reg[CHIP_OWN] ^= 6; side_told(&s, &t);
        CHECK(s.state == 1 && side_ask(&s, &q, NOW));
        for (int k = 0, page = -1; k < q.n_to; k++) { if (q.to[k] >> 8 == 0x7c) page = q.to[k] & 255; if (page == 6 && q.to[k] >> 8 == 0x41) CHECK((q.to[k] & 7) == 4); }
        /* any other bit there, or anywhere else, is refused, and the log says which */
        for (int r = 0; r < SIDE_REGS; r++) for (int bit = 0; bit < 8; bit++) {
            if (r >= CHIP_PLL + 1 && r < CHIP_PLL + 4) continue;        /* a small part of the frequency may differ */
            if (r >= CHIP_LNA && !bit) continue;                        /* one step: below */
            side_begin(&s, REAL[i].mhz, all, n); memcpy(t.reg, REAL[i].v, SIDE_REGS); t.reg[r] ^= (uint8_t)(1 << bit); side_told(&s, &t);
            CHECK(s.state == -1 && s.odd[0]);
        }
    }
    side_begin(&s, 5685, (const uint16_t[]){ 5800 }, 1); memcpy(t.reg, REAL[0].v, SIDE_REGS); t.reg[14] = 0x07; t.reg[2] = 0x85; side_told(&s, &t);
    CHECK(!strcmp(s.odd, " at 5685 MHz: page 1 reg 46 has 85, expected 86; page 6 reg 41 has 07, expected 02"));
    memcpy(t.reg, REAL[4].v, SIDE_REGS); memcpy(t.reg, (const uint8_t[]){ 0x1f, 0xdd, 0x86, 0x08 }, 4); memcpy(t.reg + 8, REAL[0].v + 8, 10);
    side_begin(&s, 5685, (const uint16_t[]){ 5800 }, 1); side_told(&s, &t); int is, should; CHECK(sscanf(s.odd, " at 5685 MHz: synthesizer %d kHz, expected %d", &is, &should) == 2 && abs(is - 5800500) < 3 && abs(should - 5685500) < 3);

    /* 5917 MHz, as read on 2026-12-30 with a good picture: 65 and 25, where the table had 64 and 24 */
    {
        static const uint16_t all[] = { 5658, 5865, 5905, 5945 };
        uint8_t v[SIDE_REGS + SIDE_GAINS] = { 0 };
        CHECK(chip_regs_of(5917, v) == 0 && v[2] == 0x82 && v[3] == 0x05);
        v[CHIP_LNA] = 0x65; v[CHIP_LNA + 1] = 0x25;
        CHECK(begins(5917, v, all, 4) && !s.note[0]);
        CHECK(writes(q.home, q.n_home, 9, 0x45) == 0x65 && writes(q.home, q.n_home, 2, 0x45) == 0x25);
        /* one step beside the table: it goes on, is noted, home gets what was read, and so does a channel of the same step; no other */
        v[CHIP_LNA] = 0x64; v[CHIP_LNA + 1] = 0x24;
        CHECK(begins(5917, v, all, 4) && !strcmp(s.note, " at 5917 MHz: page 9 reg 45 has 64, expected 65; page 2 reg 45 has 24, expected 25"));
        CHECK(writes(q.home, q.n_home, 9, 0x45) == 0x64 && writes(q.home, q.n_home, 2, 0x45) == 0x24);
        asked(5905); CHECK(writes(q.to, q.n_to, 9, 0x45) == 0x64 && writes(q.to, q.n_to, 2, 0x45) == 0x24);
        asked(5658); CHECK(writes(q.to, q.n_to, 9, 0x45) == 0x69 && writes(q.to, q.n_to, 2, 0x45) == 0x29);
        /* two steps are none */
        v[CHIP_LNA] = 0x63; CHECK(!begins(5917, v, all, 4) && s.state == -1 && !strcmp(s.odd, " at 5917 MHz: page 9 reg 45 has 63, expected 65"));
        /* above 5923 MHz fpvOS's table goes on where DJI's stops: both are good, and one is not mixed into the channels below */
        CHECK(chip_regs_of(5945, v) == 0 && v[3] == 0x05 && v[CHIP_LNA] == 0x65);
        v[3] = 0x04; v[CHIP_LNA] = 0x64; v[CHIP_LNA + 1] = 0x24;
        static const uint16_t high[] = { 5905, 5925 };
        CHECK(begins(5945, v, high, 2));
        asked(5925); CHECK(writes(q.to, q.n_to, 1, 0x40) == 0x04 && writes(q.to, q.n_to, 9, 0x45) == 0x64);
        asked(5905); CHECK(writes(q.to, q.n_to, 1, 0x40) == 0x05 && writes(q.to, q.n_to, 9, 0x45) == 0x65);
        v[3] = 0x03; CHECK(!begins(5945, v, high, 2));
    }
    /* no channel that Analog can have a picture on is refused for one step, whichever way; what a chip had is what it gets */
    {
        uint16_t at[SPEC_MAX];
        const int n = scan_shown(at);
        int seen = 0;
        for (int b = 0; b < ANALOG_BANDS; b++) for (int c = 0; c < 8; c++) {
            const int mhz = ANALOG_MHZ[b][c];
            if (!analog_tunable(b, c)) continue;
            seen++;
            for (int k = 0; k < 36; k++) {
                uint8_t v[SIDE_REGS + SIDE_GAINS] = { 0 };
                CHECK(chip_regs_of(mhz, v) == 0);
                v[CHIP_LNA] = (uint8_t)(v[CHIP_LNA] + k % 3 - 1); v[CHIP_LNA + 1] = (uint8_t)(v[CHIP_LNA + 1] + k / 3 % 3 - 1);
                if (k / 9 & 1) v[CHIP_OWN] ^= 6;
                if (k / 18) { if (mhz <= 5923) continue; v[3] = 0x04; if (mhz > 5947) { v[CHIP_LNA] = 0x63; v[CHIP_LNA + 1] = 0x23; } }
                if (!begins(mhz, v, at, n)) { CHECK(!"one step is no error"); printf("  %d MHz, %d:%s\n", mhz, k, s.odd); break; }
            }
        }
        CHECK(seen > 40);
    }

    /* the order of the panel, band after band; what two bands share once, and none that the panel does not show */
    {
        static const int16_t shown[] = { 5865, 5845, 5825, 5785, 5765, 5745, 5725, 5733, 5752, 5771, 5790, 5828, 5705, 5685 };
        uint16_t at[SPEC_MAX];
        const int n = scan_shown(at);
        CHECK(n == 39);
        side_begin(&s, 5806, at, n);
        CHECK(s.n == 30 && !memcmp(s.at, shown, sizeof shown) && s.at[29] == 5917);
    }

    /* home again: its registers once more, and only when they are as before it is over */
    {
        struct iqp_side_told look = { .id = SIDE_LOOK };
        known(); memcpy(look.reg, s.home, sizeof look.reg);
        s.go = 0; CHECK(!side_ask(&s, &q, NOW) && !s.gone && !s.anew);          /* it was never away */
        s.go = NOW; CHECK(side_ask(&s, &q, NOW) && q.id == 1 && s.gone);
        side_told(&s, &look); CHECK(s.gone);                                    /* still the answer from before it went */
        t = heard(1, 65); side_told(&s, &t); CHECK(s.gone == 2);
        s.go = 0; CHECK(side_ask(&s, &q, NOW) && q.id == SIDE_LOOK && !q.n_to);
        t = (struct iqp_side_told){ .state = SIDE_BACK }; side_told(&s, &t); t.state = SIDE_HOME; side_told(&s, &t); CHECK(s.gone == 2);
        look.reg[SIDE_REGS] ^= 0x0f;                                            /* the picture's gain moved meanwhile */
        side_told(&s, &look); CHECK(!s.gone && !s.anew && s.state == 1 && !side_ask(&s, &q, NOW) && !q.id);
        s.go = NOW; CHECK(side_ask(&s, &q, NOW) && q.id != SIDE_LOOK);          /* and out again */
        /* any one register that is not as it was */
        for (int r = 0; r < SIDE_REGS; r++) {
            known(); memcpy(look.reg, s.home, sizeof look.reg); side_ask(&s, &q, NOW); t = heard(1, 65); side_told(&s, &t);
            s.go = 0; side_ask(&s, &q, NOW); look.reg[r] ^= 1; side_told(&s, &look);
            CHECK(s.state == -1 && s.anew && !s.sent && s.gone && strstr(s.odd, "had") && !side_ask(&s, &q, NOW));
        }
        /* asked to go, and called back before it did: what was told is still so */
        known(); memcpy(look.reg, s.home, sizeof look.reg); side_ask(&s, &q, NOW); s.go = 0;
        for (int i = 0; i <= SIDE_SETTLES; i++) { CHECK(s.gone); side_ask(&s, &q, NOW); side_told(&s, &look); }
        CHECK(!s.gone && s.state == 1);
        /* nobody can say how it is at home; a lost word; a transmitter: a fresh radio before the next picture. Nothing written yet: none */
        known(); side_ask(&s, &q, NOW); s.go = 0; for (int i = 0; i < 101; i++) side_ask(&s, &q, NOW); CHECK(s.state == -1 && s.anew);
        known(); t = (struct iqp_side_told){ .state = 1u << 8 | SIDE_BACK }; side_told(&s, &t); CHECK(s.state == -1 && s.anew);
        known(); t = (struct iqp_side_told){ .state = SIDE_TX_SET }; side_told(&s, &t); CHECK(s.anew && s.sent == 1);
        known(); s.state = 0; t = (struct iqp_side_told){ .id = SIDE_LOOK }; side_told(&s, &t); CHECK(s.state == -1 && !s.anew);
    }
    /* only the line itself says disarmed, and only while the word is young */
    CHECK(side_disarmed("at=5000\ndisarmed=1\n", 5400) && !side_disarmed("at=5000\ndisarmed=1\n", 5601) && side_disarmed("at=5000\ndisarmed=1\n", 5600) && side_word("at=5000\ndisarmed=1\n", 5601));
    CHECK(side_armed("at=5000\n", 5000) && side_armed("at=5000\n", 10000) && !side_armed("at=5000\n", 10001) && !side_armed("at=5000\n", 4800) && !side_armed("", 5) && !side_armed(NULL, 5));
    CHECK(!side_disarmed("at=5000\n", 5400) && !side_disarmed("at=5000\ndisarmed=0\n", 5400) && !side_disarmed("at=5000\ndisarmed=1", 5400) && !side_disarmed(NULL, 5));

    CHECK(side_word("at=5000\n", 5400) && !side_word("at=5000\n", 6600) && !side_word("at=5000\n", 4800) && !side_word("at=5000", 5000) && !side_word("", 5) && !side_word(NULL, 5));
    printf("%s\n", fails ? "failed" : "ok");
    return fails != 0;
}
