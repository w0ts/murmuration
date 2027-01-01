// SPDX-License-Identifier: AGPL-3.0-or-later
/* The viewer's own beside(), with a picture and a radio of the test's own: where nothing is on the air the antennas 0 and 1 listen on the other
 * channels as soon as the channel panel opens, and when a picture gets worse they are home soon. Only what beside() calls runs; the linker
 * leaves out the rest of the viewer:
 *   cc -std=gnu11 -D_GNU_SOURCE -g -O1 -DCVBS_OUT_YUV -DTG_SCAN_BESIDE=1 -DRADIO_ROOT='"/tmp/analog_view"' -DRADIO_HOME_DIR='"/tmp/analog_view/home"' \
 *      -DANALOG_NOW_DIR='"/tmp/analog_view/run/analog"' -ffunction-sections -fdata-sections -Wl,--gc-sections -I. -Iview -Igen -I$T/sdk -I$T/runtime/common \
 *      -o t test/side_view_test.c view/{offset,pair,mrc4,iqlp,follow}.c -lm -lpthread        (T: tinkerglass/device) */
#define DARK_MS 1500                    /* a minute on the goggles */
#define main view_main
#include "../view/view.c"
#undef main

void radio_gain(int db) { (void)db; }
void radio_gain_again(int db) { (void)db; }
int radio_small(void) { return 1; }
uint64_t now_us(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return (uint64_t)t.tv_sec * 1000000u + (uint64_t)t.tv_nsec / 1000u; }
static int64_t ms_now(void) { return (int64_t)(now_us() / 1000u); }

static int fails;
#define CHECK(c) do { if (!(c)) { fails++; printf("FAIL line %d: %s\n", __LINE__, #c); } } while (0)
#define IS(x) __atomic_load_n(&(x), __ATOMIC_ACQUIRE)
#define SET(x, v) __atomic_store_n(&(x), v, __ATOMIC_RELEASE)
static int f_panel, f_end, f_disarmed, f_armed, f_old /* ms: how old the words are */, f_stays /* chip 0 does not come home as it was */;
static int f_lines = 99, f_noise = 5, f_db = -55;        /* the picture: % of the lines on time, 0.1 %, dBm */

/* A field each 17 ms; the radio's two antennas go and come some 50 ms after they are told; Home's word */
static void *world(void *arg) {
    (void)arg;
    int64_t told = 0, word = 0, up = 0;
    int out = 0, video = 0;
    while (!IS(f_end)) {
        const int64_t now = ms_now(), go = IS(g_beside.go);
        const int lines = IS(f_lines);
        const int gain = 6;
        SET(g_heard, (uint32_t)lrint(2047 * pow(10.0, (IS(f_db) + gain + 30) / 20.0)) | (uint32_t)(gain + 128) << 16);        /* signal_db backwards */
        __atomic_add_fetch(&g_kept, (uint64_t)(262 * lines / 100) << 32 | 262u, __ATOMIC_RELAXED);
        __atomic_add_fetch(&g_snow, (uint64_t)IS(f_noise) << 32 | 1000u, __ATOMIC_RELAXED);
        video = lines > 40 ? 180 : video ? video - 1 : 0;       /* it is said for some 3 s longer than there is one */
        SET(g_video, video > 0);
        const int goes = go && now - go <= SIDE_GO_MS;
        if (goes != out) { out = goes; told = now; }
        if (now - told >= 50) SET(g_beside.away, out);
        if (IS(g_beside.state) > 0 && goes) SET(g_beside.gone, 2);
        else if (now - told >= 100 && !IS(f_stays)) SET(g_beside.gone, 0);
        SET(g_beside.clock, now);
        if (!IS(f_panel)) unlink(RADIO_ROOT "/run/radio/" SIDE_FILE);
        else if (now - word >= 400) {
            FILE *f = fopen(RADIO_ROOT "/run/radio/word", "w");
            if (f) { fprintf(f, "at=%lld\n%s", (long long)now - IS(f_old), IS(f_disarmed) ? "disarmed=1\n" : ""); fclose(f); rename(RADIO_ROOT "/run/radio/word", RADIO_ROOT "/run/radio/" SIDE_FILE); }
            word = now;
        }
        if (!IS(f_armed)) unlink(RADIO_ROOT "/run/radio/" SIDE_ARMED);
        else if (now - up >= 400) {
            FILE *f = fopen(RADIO_ROOT "/run/radio/up", "w");
            if (f) { fprintf(f, "at=%lld\n", (long long)now - IS(f_old)); fclose(f); rename(RADIO_ROOT "/run/radio/up", RADIO_ROOT "/run/radio/" SIDE_ARMED); }
            up = now;
        }
        usleep(17000);
    }
    return NULL;
}
static void picture(int lines, int noise, int db) { SET(f_lines, lines); SET(f_noise, noise); SET(f_db, db); }
/* How long until the antennas are away or home, ms; `most` if not */
static int until(int away, int most) {
    const int64_t t = ms_now();
    while (IS(g_beside.away) != away && ms_now() - t < most) usleep(1000);
    return (int)(ms_now() - t);
}
/* How long of these ms they were away */
static int away_in(int ms) {
    int n = 0;
    for (int64_t from = ms_now(), last = from, now; (now = ms_now()) - from < ms; last = now) { if (IS(g_beside.away)) n += (int)(now - last); usleep(1000); }
    return n;
}
static int says(const char *what) {
    char text[2048] = "";
    (void)radio_read(RADIO_LEVELS, text, sizeof text);
    return strstr(text, what) != NULL;
}

/* A viewer's own thread, from the marks that it finds, as view.c's main has it */
static pthread_t b;
static int begins(void) {
    static const uint16_t all[] = { 5865, 5845, 5733, 5658 };
    side_begin(&g_beside, 5806, all, 4);
    g_beside.state = 1; g_beside.now = 5865;            /* as side_ask leaves it */
    if (side_marked(ANALOG_NOW_DIR, SIDE_OFF)) side_never(&g_beside, "off");
    if (side_marked(ANALOG_NOW_DIR, SIDE_SENDS)) { side_never(&g_beside, "not known"); g_beside.sent = 2; g_beside.anew = 1; }
    SET(g_beside_quit, 0); SET(g_beside_lost, 0);
    memset(&g_beside_mark, 0, sizeof g_beside_mark);
    return pthread_create(&b, NULL, beside, NULL) == 0;
}
static int ends(void) { const int64_t t = ms_now(); SET(g_beside_quit, 1); pthread_join(b, NULL); return (int)(ms_now() - t); }
#define MARKED(name) side_marked(ANALOG_NOW_DIR, name)
static void forget(void) { side_unmark(ANALOG_NOW_DIR, SIDE_OFF); side_unmark(ANALOG_NOW_DIR, SIDE_SENDS); }

/* When the radio is to be loaded again, and that it costs no picture of a drone that may fly */
static void marks(void) {
    forget(); picture(99, 5, -55); SET(f_disarmed, 0); SET(f_panel, 0);
    /* the mark stands as long as they are away, and goes when they are home */
    CHECK(begins()); usleep(1500000); CHECK(!MARKED(SIDE_SENDS));
    SET(f_panel, 1); CHECK(until(1, 12000) < 12000 && MARKED(SIDE_SENDS) && !MARKED(SIDE_OFF));
    SET(f_panel, 0); CHECK(until(0, 2500) < 2500); usleep(400000); CHECK(!MARKED(SIDE_SENDS));
    /* a channel is chosen in the panel: the viewer ends in the middle of a scan, and sees them home before */
    SET(f_panel, 1); CHECK(until(1, 12000) < 12000);
    { const int ms = ends(); printf("side_view: a viewer that ends in the middle of a scan: %d ms for the way home and the look\n", ms); CHECK(ms < 300 && !MARKED(SIDE_SENDS) && !MARKED(SIDE_OFF)); }
    /* they do not come home as they were: it ends all the same, soon, and the mark stays */
    CHECK(begins() && until(1, 12000) < 12000); SET(f_stays, 1);
    { const int ms = ends(); CHECK(ms < 700 && MARKED(SIDE_SENDS)); }
    SET(f_stays, 0);
    /* the next viewer, when the radio was not loaded: no scan, and the picture goes on while nobody says "disarmed" */
    CHECK(begins()); usleep(2500000);
    CHECK(!IS(g_beside_lost) && !IS(g_beside.away) && says("say No scan") && MARKED(SIDE_OFF) && MARKED(SIDE_SENDS));
    SET(f_panel, 0); usleep(500000); SET(f_disarmed, 1); usleep(700000); CHECK(!IS(g_beside_lost));     /* no word, no matter what */
    SET(f_old, SIDE_DISARMED_MS + 100); usleep(700000); SET(f_panel, 1); usleep(900000); CHECK(!IS(g_beside_lost));     /* disarmed, but said too long ago */
    SET(f_old, 0); usleep(900000); CHECK(IS(g_beside_lost));                    /* surely disarmed: at once */
    ends(); forget();
    /* a register was set to 0, and is known to be: disarmed or not, the picture goes on */
    CHECK(begins()); usleep(500000);
    side_never(&g_beside, "the test's"); SET(g_beside.sent, 1); SET(g_beside.anew, 1); usleep(900000);
    CHECK(!IS(g_beside_lost) && MARKED(SIDE_OFF) && MARKED(SIDE_SENDS));
    ends(); forget(); SET(f_disarmed, 0); SET(f_panel, 0);
    /* the picture has gone, too: after DARK_MS the radio is loaded, but not while Backpack says "armed", the panel closed or open */
    SET(f_armed, 1); usleep(500000);        /* and no "disarmed" is left of the case before */
    CHECK(begins()); side_never(&g_beside, "the test's"); SET(g_beside.sent, 2); SET(g_beside.anew, 1);
    picture(5, 280, -92); usleep(9000000); CHECK(!IS(g_video) && !IS(g_beside_lost));
    SET(f_panel, 1); usleep(1500000); CHECK(!IS(g_beside_lost));
    SET(f_panel, 0); SET(f_old, SIDE_ARMED_MS + 1000); usleep(900000); CHECK(IS(g_beside_lost));     /* Home is gone: not known, it goes ahead */
    ends(); forget(); SET(f_old, 0); SET(f_armed, 0);
    CHECK(begins()); side_never(&g_beside, "the test's"); SET(g_beside.sent, 1); SET(g_beside.anew, 1); usleep(900000);
    CHECK(!IS(g_beside_lost)); usleep(1200000); CHECK(IS(g_beside_lost));       /* nobody says anything of the drone */
    ends(); forget();
}

int main(void) {
    static const uint16_t all[] = { 5865, 5845, 5733, 5658 };
    pthread_t w;
    setvbuf(stdout, NULL, _IOLBF, 0);
    if (system("rm -rf " RADIO_ROOT " && mkdir -p " RADIO_ROOT "/run/radio " RADIO_ROOT "/run/analog") != 0) return 1;
    side_begin(&g_beside, 5806, all, 4);
    CHECK(signal_db((int)lrint(2047 * pow(10.0, (-79 + 36) / 20.0)), 6) == -79);
    g_beside.state = 1; g_beside.now = 5865;            /* as side_ask leaves it */
    picture(5, 168, -88);
    SET(f_panel, 1);
    if (pthread_create(&w, NULL, world, NULL) || pthread_create(&b, NULL, beside, NULL)) return 1;
    /* a new viewer with the panel open, as after another channel was chosen in it: all four look first */
    { const int ms = until(1, 9000); printf("side_view: away %d ms after a viewer began without a picture\n", ms); CHECK(ms >= SIDE_BEGIN_MS && ms <= SIDE_BEGIN_MS + 500); }
    SET(f_panel, 0); CHECK(until(0, 2500) < 2500);

    /* seen on the goggles: nothing on R7, the panel opens. It began 5 to 8 s later */
    for (int i = 0; i < 4; i++) {
        SET(f_panel, 1);
        const int ms = until(1, 9000);
        printf("side_view: away %d ms after the panel was opened without a picture, of them 50 for the way\n", ms);
        CHECK(ms <= 500 && away_in(4000) > 3900 && says("now ") && !says("say "));
        SET(f_panel, 0);
        CHECK(until(0, 2500) < 2500);
        usleep(700000 * (i + 1));
    }
    /* a good picture: they go, and with the signal falling they are home before it is lost */
    static const struct { const char *how; int lines, noise, db, most; } F[] = {
        { "lines lost", 80, 60, -60, 200 }, { "noise", 99, 115, -72, 350 }, { "24 dB less", 98, 60, -79, 350 }, { "nothing left", 5, 280, -92, 200 } };
    for (unsigned i = 0; i < sizeof F / sizeof *F; i++) {
        picture(99, 5, -55); SET(f_panel, 0); sleep(1); SET(f_panel, 1);
        CHECK(until(1, 12000) < 12000 && away_in(3000) > 2900);
        int worst = 0;
        for (int k = 0; k < 2; k++) {        /* each rest is twice as long as the one before */
            usleep(23000 * k);
            picture(F[i].lines, F[i].noise, F[i].db);
            const int ms = until(0, 5000);
            if (ms > worst) worst = ms;
            CHECK(!away_in(1500) && says("say "));
            picture(99, 5, -55);
            CHECK(until(1, 20000) < 20000);
            usleep(500000);
        }
        printf("side_view: %s: home after %d ms at most, of them 50 for the way\n", F[i].how, worst);
        CHECK(worst <= F[i].most);
    }
    /* the drone is lost, the panel opened for it: all four stay at first. Another viewer, started again in the air, does the same */
    for (int i = 0; i < 2; i++) {
        picture(5, 280, -92); SET(f_panel, 0); usleep(1500000);
        if (i) { SET(g_beside_quit, 1); pthread_join(b, NULL); SET(g_beside_quit, 0); if (pthread_create(&b, NULL, beside, NULL)) return 1; }
        SET(f_panel, 1);
        CHECK(!away_in(2500) && says("say "));
        CHECK(until(1, 12000) < 12000);
        picture(99, 5, -55); CHECK(until(0, 3000) <= 400); usleep(3000000);
    }
    SET(f_panel, 0);
    CHECK(until(0, 2500) < 2500 && !away_in(500));
    /* a transmitter's register was not 0: the panel says so, and no picture scans again in this start of the goggles */
    CHECK(!side_marked(ANALOG_NOW_DIR, SIDE_OFF));
    SET(f_panel, 1); usleep(500000);
    side_never(&g_beside, "the test's"); SET(g_beside.sent, 1); SET(g_beside.anew, 1); usleep(700000);
    CHECK(says("say No scan: radio error") && !says("live ") && MARKED(SIDE_OFF) && MARKED(SIDE_SENDS) && !IS(g_beside_lost));
    SET(f_panel, 0);
    ends();
    marks();
    SET(f_end, 1); pthread_join(w, NULL);
    if (system("rm -rf " RADIO_ROOT) != 0) fails++;
    printf(fails ? "side_view: %d wrong\n" : "side_view: ok\n", fails);
    return fails != 0;
}
