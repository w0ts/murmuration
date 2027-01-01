/* Analog's own sweep (forks/analog/view/scan.c) with a made-up radio, asked for by the home screen: what lands in
 * run/radio/levels, read as the channel page reads it. SPDX-License-Identifier: AGPL-3.0-or-later */
#define LEVELS_EVERY_MS 0                       /* each step to the file, to look at it */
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
static int g_tuned[400], g_tunes, g_apart, g_frames[400], g_bursts, g_frame_no;
/* What two bands share has its level at all its places at once, and it says where it listened */
static void together(void) {
    char text[2048];
    if (radio_read(RADIO_LEVELS, text, sizeof text) <= 0) return;
    g_apart += !strstr(text, "5845 ") != !strstr(text, "5843 ") || !strstr(text, "5845 ") != !strstr(text, "5847 ");
    g_apart += strstr(text, "now 5843\n") || strstr(text, "now 5847\n");
}
int radio_tune(int mhz) { together(); g_mhz = mhz; if (g_tunes < 400) g_tuned[g_tunes++] = mhz; return 0; }        /* its frames: g_frames[g_tunes - 1] */
int radio_start(int ants, uint32_t flags) { (void)ants; (void)flags; if (++g_starts >= g_stop_after) g_end = 1; return 0; }
void radio_stop(void) { }
void radio_done(void) { }
/* A transmitter on R5; noise elsewhere */
radio_frame_t *radio_next(int ms) {
    (void)ms;
    const int off = abs(g_mhz - 5806);
    if (g_tunes) g_frames[g_tunes - 1]++;
    const int burst = g_bursts && g_mhz == 5658 && ++g_frame_no % 190 == 0;        /* a frame of every 100 ms */
    const double at0 = off < 8 ? 40000 : off < 20 ? 900 : burst ? 700 : 60, peak = at0 * pow(10, (g_gain - SCAN_GAIN) / 20.0);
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
    /* band after band as on the screen, channel 1 to 8; what lies within 2 MHz of one before is not listened to again */
    static const int SHOWN[] = { 5865, 5845, 5825, 5805, 5785, 5765, 5745, 5725, 5733, 5752, 5771, 5790, 5809, 5828, 5705, 5685, 5665, 5645,
                                 5885, 5905, 5925, 5945, 5740, 5760, 5780, 5800, 5820, 5840, 5860, 5880, 5658, 5695, 5917 };
    enum { ONCE = sizeof SHOWN / sizeof *SHOWN };
    CHECK(g_tunes > ONCE && !memcmp(g_tuned, SHOWN, sizeof SHOWN));
    CHECK(!g_apart);
    CHECK(!strcmp(l.by, "analog"));
    int ranged = 0;
    for (int i = 0; i < l.n; i++) ranged += l.l[i].range && l.l[i].least <= l.l[i].dbm && l.l[i].dbm <= l.l[i].most && l.l[i].age >= 0;
    CHECK(ranged == 39);

    /* the first round is short, from the second on each channel has 110 ms and more: a burst is caught there, and typical stays */
    CHECK(g_frames[0] < 100 && g_frames[ONCE + 8] >= LEVEL_LONG);
    g_end = g_starts = g_tunes = 0; g_bursts = 1;
    CHECK(scan_live(RADIO_ROOT "/status", 1, 0, &g_end) == 0 && radio_read(RADIO_LEVELS, text, sizeof text) > 0);
    CHECK(strlen(text) < 2047);                 /* what Home reads */
    const levels b = levels_parse(text);
    for (int i = 0; i < b.n; i++) if (b.l[i].mhz == 5658) CHECK(b.l[i].dbm == levels_at(&l, 5658).dbm && b.l[i].most >= b.l[i].dbm + 15);
    g_bursts = 0;

    /* for the channels of another receiver, whose list rises: by MHz */
    const radio_want other = { .seq = 2, .source = "analog", .channel = RADIO_SCAN, .mhz = 5740 };
    CHECK(radio_want_store(RADIO_ROOT "/" RADIO_WANT_FILE, "boot-1", &other) == 0);
    g_end = g_starts = g_tunes = 0;
    (void)unlink(RADIO_LEVELS);
    CHECK(scan_live(RADIO_ROOT "/status", 1, 0, &g_end) == 0);
    int falls = 0;
    for (int i = 1; i < ONCE; i++) falls += g_tuned[i] <= g_tuned[i - 1];
    CHECK(g_tunes > ONCE && !falls);
    printf("analog scan: %d checks, %d failed\n", g_n, g_bad);
    return g_bad != 0;
}
