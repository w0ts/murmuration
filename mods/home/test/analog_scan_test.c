/* Analog's own sweep (forks/analog/view/scan.c) with a made-up radio, asked for by the home screen: what lands in
 * run/radio/levels, read as the channel page reads it. SPDX-License-Identifier: AGPL-3.0-or-later */
#include "view/scan.c"

#include <math.h>
#include <sys/stat.h>

#include "levels.h"

static int g_n, g_bad, g_mhz, g_gain = SCAN_GAIN, g_starts;
static volatile int g_end;
static int g_stop_after;
static radio_frame_t g_frame;
#define CHECK(x) do { g_n++; if (!(x)) { g_bad++; printf("%s:%d: %s\n", __FILE__, __LINE__, #x); } } while (0)

int radio_open(void) { return 0; }
void radio_close(void) { }
void radio_gain(int db) { g_gain = db; }
void radio_gain_again(int db) { g_gain = db; }
int radio_tune(int mhz) { g_mhz = mhz; return 0; }
int radio_start(int ants, uint32_t flags) { (void)ants; (void)flags; if (++g_starts >= g_stop_after) g_end = 1; return 0; }
void radio_stop(void) { }
void radio_done(void) { }
/* A transmitter on R5; noise elsewhere */
radio_frame_t *radio_next(int ms) {
    (void)ms;
    const int off = abs(g_mhz - 5806);
    const double at0 = off < 8 ? 40000 : off < 20 ? 900 : 60, peak = at0 * pow(10, (g_gain - SCAN_GAIN) / 20.0);
    g_frame.u.h.n = 64;
    g_frame.u.h.peak = peak > 2047 ? 2047 : (uint16_t)peak;
    g_frame.gain = g_gain;
    return &g_frame;
}

static void put(const char *path, const char *text) {
    FILE *f = fopen(path, "w");
    if (!f || fputs(text, f) < 0 || fclose(f)) { perror(path); exit(1); }
}

int main(void) {
    char text[2048];
    (void)mkdir(RADIO_ROOT, 0755);
    (void)mkdir(RADIO_ROOT "/run", 0755);
    (void)mkdir(RADIO_ROOT "/run/radio", 0755);
    (void)mkdir(RADIO_HOME_DIR, 0755);
    put(RADIO_BOOT_ID, "boot-1\n");
    const radio_want w = { .seq = 1, .source = "analog", .channel = RADIO_SCAN };
    CHECK(radio_want_store(RADIO_ROOT "/" RADIO_WANT_FILE, "boot-1", &w) == 0);
    CHECK(radio_scan_wanted("analog") && !radio_scan_wanted("raven"));

    g_stop_after = 120;                         /* a sweep and a bit */
    CHECK(scan_live(RADIO_ROOT "/status", 1, 0, &g_end) == 0);
    CHECK(radio_read(RADIO_LEVELS, text, sizeof text) > 0);
    const levels l = levels_parse(text);
    CHECK(l.n == 39);                           /* all the common channels */
    CHECK(l.now >= 5000 && levels_at(&l, l.now).what != HEARD_NOT);      /* stopped in the second sweep */
    CHECK(levels_at(&l, 5806).what == HEARD_BUSY && levels_at(&l, 5805).what == HEARD_BUSY);
    CHECK(levels_at(&l, 5820).what == HEARD_WEAK && levels_at(&l, 5658).what == HEARD_FREE);
    CHECK(levels_at(&l, 5806).dbm > levels_at(&l, 5658).dbm + 40);
    printf("analog scan: %d checks, %d failed\n", g_n, g_bad);
    return g_bad != 0;
}
