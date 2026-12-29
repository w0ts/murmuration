/* Host test of the receiver switch: made-up receivers in a temporary folder, a clock of our own. Run: test/run.sh
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include <sys/file.h>
#include <sys/stat.h>

#include "../radio/radio.h"

static int g_failed, g_checks;
#define CHECK(x) do { g_checks++; if (!(x)) { g_failed++; printf("  FAILED %s:%d: %s\n", __func__, __LINE__, #x); } } while (0)

static char g_root[200], g_boot[256];
static const char *const DIRS[] = { "run/radio", "data/analog", "run/twotoz_analog", "run/fpvos", "run/open_ofdm" };

static const char *in(const char *name) {
    static char p[4][400];
    static int k;
    k = (k + 1) % 4;
    snprintf(p[k], sizeof p[k], "%s/%s", g_root, name);
    return p[k];
}

static void put(const char *name, const char *text) {
    FILE *f = fopen(in(name), "w");
    if (!f || fputs(text, f) < 0 || fclose(f) != 0) { perror(name); exit(2); }
}

static int hold(const char *name) {
    const int fd = open(in(name), O_RDWR | O_CREAT, 0644);
    if (fd < 0 || flock(fd, LOCK_EX | LOCK_NB) != 0) { perror(name); exit(2); }
    return fd;
}

static radio_want wanted(void) { return radio_want_load(in(RADIO_WANT_FILE), "boot-1"); }
static int wants(const char *source) { return !strcmp(wanted().source, source); }

static radio_switch begin(void) {
    static const char *const files[] = { "want", "view.lock", "service.lock", "radio", "flying", "left", "why" };
    char p[64];
    for (size_t d = 0; d < sizeof DIRS / sizeof *DIRS; d++)
        for (size_t f = 0; f < sizeof files / sizeof *files; f++) {
            snprintf(p, sizeof p, "%s/%s", DIRS[d], files[f]);
            (void)unlink(in(p));
        }
    put("boot_id", "boot-1\n");
    radio_switch r;
    CHECK(radio_init(&r, g_root, g_boot, 0) == 0);
    return r;
}

static void nothing_runs_until_chosen(void) {
    radio_switch r = begin();
    CHECK(radio_step(&r, 100) == RADIO_OFF && wants(RADIO_NONE));
}

static void starts_the_choice_with_its_channel(void) {
    radio_switch r = begin();
    CHECK(radio_choose(&r, "analog", "R5", 5806, 0) == RADIO_OK);
    CHECK(wants(RADIO_NONE));                       /* first everybody lets go */
    CHECK(radio_step(&r, 100) == RADIO_STARTING);
    CHECK(wants("analog") && wanted().mhz == 5806 && !strcmp(wanted().channel, "R5"));
    const int a = hold("data/analog/service.lock");
    CHECK(radio_step(&r, 200) == RADIO_UP);
    close(a);
}

static void never_two_at_once(void) {
    radio_switch r = begin();
    const int a = hold("data/analog/service.lock");
    put("data/analog/radio", "boot-1\n");
    CHECK(radio_choose(&r, "fpvos", "CH 15", 5839, 0) == RADIO_OK);
    CHECK(radio_step(&r, 5000) == RADIO_STOPPING && wants(RADIO_NONE));
    close(a);                                       /* killed: its firmware is still on the radio */
    CHECK(radio_step(&r, 6000) == RADIO_STOPPING && wants(RADIO_NONE));
    (void)unlink(in("data/analog/radio"));
    CHECK(radio_step(&r, 7000) == RADIO_STARTING && wants("fpvos"));
}

static void a_stuck_receiver_starts_nothing(void) {
    radio_switch r = begin();
    const int o = hold("run/open_ofdm/view.lock");
    CHECK(radio_choose(&r, "raven", "R1", 5658, 0) == RADIO_OK);
    CHECK(radio_step(&r, RADIO_STOP_MS - 1) == RADIO_STOPPING);
    CHECK(radio_step(&r, RADIO_STOP_MS) == RADIO_FAILED && r.why && wants(RADIO_NONE));
    close(o);
    CHECK(radio_step(&r, RADIO_STOP_MS + 100) == RADIO_FAILED && wants(RADIO_NONE));
    CHECK(radio_choose(&r, "raven", "R1", 5658, RADIO_STOP_MS + 200) == RADIO_OK);
    CHECK(radio_step(&r, RADIO_STOP_MS + 300) == RADIO_STARTING);
}

static void a_receiver_that_never_starts_is_taken_back(void) {
    radio_switch r = begin();
    CHECK(radio_choose(&r, "fpvos", "CH 15", 5839, 0) == RADIO_OK);
    CHECK(radio_step(&r, 0) == RADIO_STARTING);
    CHECK(radio_step(&r, RADIO_START_MS) == RADIO_FAILED && wants(RADIO_NONE));
}

static void an_armed_aircraft_keeps_the_radio(void) {
    radio_switch r = begin();
    put("run/fpvos/flying", "");
    CHECK(radio_choose(&r, "analog", "R5", 5806, 0) == RADIO_ARMED && r.phase == RADIO_OFF && wants(RADIO_NONE));
    (void)unlink(in("run/fpvos/flying"));
    put(RADIO_FLYING_FILE, "1\n");                      /* on DJI's own link */
    CHECK(radio_armed(&r) && radio_choose(&r, "analog", "R5", 5806, 0) == RADIO_ARMED);
    (void)unlink(in(RADIO_FLYING_FILE));
    CHECK(!radio_armed(&r));
    CHECK(radio_choose(&r, "analog", "R5", 5806, 0) == RADIO_OK);
    put("run/fpvos/flying", "");                        /* armed between the choice and the start */
    CHECK(radio_step(&r, 100) == RADIO_FAILED && wants(RADIO_NONE));
}

/* A scan or a look has the radio, and a DJI aircraft is armed: it is given back, but to nobody else */
static void a_scan_is_ended_in_flight(void) {
    static const char *const WHAT[] = { RADIO_SCAN, RADIO_PROBE, "R5" };
    for (int i = 0; i < 3; i++) {
        radio_switch r = begin();
        CHECK(radio_choose(&r, "analog", WHAT[i], 5806, 0) == RADIO_OK);
        CHECK(radio_step(&r, 5000) == RADIO_STARTING && wants("analog"));
        put(RADIO_FLYING_FILE, "1\n");
        CHECK(radio_choose(&r, "fpvos", "CH 15", 5839, 5100) == RADIO_ARMED && radio_choose(&r, "analog", "R1", 5658, 5100) == RADIO_ARMED && wants("analog"));
        CHECK(radio_choose(&r, RADIO_NONE, "", 0, 5200) == (i < 2 ? RADIO_OK : RADIO_ARMED) && wants(i < 2 ? RADIO_NONE : "analog"));
        (void)unlink(in(RADIO_FLYING_FILE));
    }
}

static void one_that_ends_is_not_started_again(void) {
    radio_switch r = begin();
    CHECK(radio_choose(&r, "analog", "R5", 5806, 0) == RADIO_OK);
    (void)radio_step(&r, 0);
    const int a = hold("data/analog/service.lock");
    CHECK(radio_step(&r, 100) == RADIO_UP);
    close(a);
    CHECK(radio_step(&r, 200) == RADIO_OFF && wants(RADIO_NONE));
}

/* Analog on R5, running. The lock */
static int up(radio_switch *r) {
    CHECK(radio_choose(r, "analog", "R5", 5806, 0) == RADIO_OK);
    (void)radio_step(r, 0);
    const int a = hold("data/analog/service.lock");
    CHECK(radio_step(r, 100) == RADIO_UP);
    return a;
}

static void a_crash_is_told_from_the_users_word(void) {
    radio_switch r = begin();
    put("run/radio/left", "analog");                    /* from an earlier time: goes with the start */
    int a = up(&r);
    CHECK(access(in("run/radio/left"), F_OK) != 0);
    close(a);
    CHECK(radio_step(&r, 200) == RADIO_OFF && !r.left && !r.why);

    a = up(&r);
    put("run/radio/left", "raven");                     /* another one's */
    close(a);
    CHECK(radio_step(&r, 200) == RADIO_OFF && !r.left);

    a = up(&r);
    put("run/radio/left", "analog");
    CHECK(radio_step(&r, 150) == RADIO_UP);             /* it still puts DJI's firmware back */
    close(a);
    CHECK(radio_step(&r, 200) == RADIO_OFF && r.left);
}

static void why_text(const radio_switch *r, int ahead, const char *source) {
    char t[160];
    snprintf(t, sizeof t, "seq=%u\nsource=%s\nwhy=The radio did not start\n", r->seq + (unsigned)ahead, source);
    put("run/radio/why", t);
}

/* Its firmware is still on the radio: asked for again without "none" in between, but only when the home screen allows it */
static void a_crash_keeps_the_radio(void) {
    radio_switch r = begin();
    int a = up(&r);
    const unsigned seq = wanted().seq;
    put("data/analog/radio", "boot-1\n");
    r.again = 1;
    close(a);
    CHECK(radio_step(&r, 200) == RADIO_STARTING && wants("analog") && !wanted().up && wanted().seq == seq + 1 && wanted().mhz == 5806);
    a = hold("data/analog/service.lock");
    CHECK(radio_step(&r, 300) == RADIO_UP && wanted().up && wanted().seq == seq + 1);
    r.again = 0;                                        /* the second time */
    close(a);
    CHECK(radio_step(&r, 400) == RADIO_OFF && wants(RADIO_NONE));

    static const char *const files[] = { "data/analog/flying", "run/radio/left", "run/radio/why" };
    for (int i = 0; i < 5; i++) {                       /* armed, ended by the user, gave up, another boot's note, no note */
        r = begin();
        a = up(&r);
        put("data/analog/radio", i == 3 ? "boot-0\n" : "boot-1\n");
        if (i == 4) (void)unlink(in("data/analog/radio"));
        if (i < 2) put(files[i], "analog");
        if (i == 2) why_text(&r, 0, "analog");
        r.again = 1;
        close(a);
        CHECK(radio_step(&r, 200) == RADIO_OFF && wants(RADIO_NONE));
    }
}

/* DJI's UI crashed, and Home and the receiver with it. The next Home finds the request */
static void a_crash_of_everybody(void) {
    for (int note = 0; note < 2; note++) {
        radio_switch r = begin();
        close(up(&r));
        if (note) put("data/analog/radio", "boot-1\n");
        radio_switch next;
        CHECK(radio_init(&next, g_root, g_boot, 300) == 0 && !radio_runs(&next));
        radio_moved(&next, "R1", 5658);
        next.again = 1;
        CHECK(radio_step(&next, 310) == (note ? RADIO_STARTING : RADIO_OFF) && wants(note ? "analog" : RADIO_NONE));
        CHECK(!note || (wanted().mhz == 5658 && !wanted().up));
        (void)unlink(in("data/analog/radio"));
    }
}

/* It dies while it is asked for another channel, and Home saw its lock once more: the new channel comes, not the old one */
static void a_crash_while_changing(void) {
    radio_switch r = begin();
    const int a = up(&r);
    CHECK(!r.stayed);
    put("data/analog/radio", "boot-1\n");
    CHECK(radio_choose(&r, "analog", "R1", 5658, 200) == RADIO_OK && r.stayed);
    CHECK(radio_step(&r, 210) == RADIO_UP && wanted().up);
    r.again = 1;
    close(a);
    CHECK(radio_step(&r, 300) == RADIO_STARTING && !wanted().up && wanted().mhz == 5658 && !strcmp(wanted().channel, "R1"));
}

static void a_reason_is_shown_at_once(void) {
    radio_switch r = begin();
    CHECK(radio_choose(&r, "analog", "R5", 5806, 0) == RADIO_OK);
    CHECK(radio_step(&r, 0) == RADIO_STARTING);
    why_text(&r, -1, "analog");                         /* about an earlier request, and another one's */
    CHECK(radio_step(&r, 100) == RADIO_STARTING);
    why_text(&r, 0, "fpvos");
    CHECK(radio_step(&r, 200) == RADIO_STARTING);
    why_text(&r, 0, "analog");
    CHECK(radio_step(&r, 300) == RADIO_FAILED && !strcmp(r.why, "The radio did not start") && wants(RADIO_NONE));
    CHECK(radio_choose(&r, "analog", "R5", 5806, 400) == RADIO_OK);
    CHECK(radio_step(&r, 400 + RADIO_CALM_MS) == RADIO_STARTING && access(in("run/radio/why"), F_OK) != 0);

    r = begin();                                        /* it gives up while it runs, and has its lock until DJI's firmware is back */
    const int a = up(&r);
    why_text(&r, 0, "analog");
    CHECK(radio_step(&r, 200) == RADIO_OFF && !r.left && r.why && wants(RADIO_NONE));
    CHECK(radio_choose(&r, "analog", "R5", 5806, 300) == RADIO_OK);
    CHECK(radio_step(&r, 400) == RADIO_STOPPING);       /* not before */
    close(a);
    CHECK(radio_step(&r, 500) == RADIO_STARTING && wants("analog"));
}

static void another_channel_keeps_the_radio(void) {
    radio_switch r = begin();
    CHECK(radio_choose(&r, "analog", "R5", 5806, 0) == RADIO_OK);
    (void)radio_step(&r, 0);
    const int a = hold("data/analog/service.lock");
    CHECK(radio_step(&r, 100) == RADIO_UP);
    CHECK(radio_choose(&r, "analog", "R4", 5769, 200) == RADIO_OK && wants("analog") && !strcmp(wanted().channel, "R4"));
    CHECK(radio_step(&r, 300) == RADIO_UP && wanted().up);
    close(a);                                           /* it ended just now: from the start */
    CHECK(radio_choose(&r, "analog", "R3", 5732, 400) == RADIO_OK && wants(RADIO_NONE));
    CHECK(radio_step(&r, 500) == RADIO_STARTING && wants("analog"));

    r = begin();                                        /* so do the others */
    CHECK(radio_choose(&r, "raven", "R5", 5806, 0) == RADIO_OK);
    (void)radio_step(&r, 0);
    const int b = hold("run/twotoz_analog/view.lock");
    CHECK(radio_step(&r, 100) == RADIO_UP);
    CHECK(radio_choose(&r, "raven", "R4", 5769, 200) == RADIO_OK && wants("raven") && wanted().mhz == 5769);
    CHECK(radio_choose(&r, "open_ofdm", "R4", 5769, 300) == RADIO_OK && wants(RADIO_NONE));      /* another receiver: never at once */
    close(b);
}

/* The receiver ends by itself after a look: a channel is asked for only when it has let go */
static void after_a_look(void) {
    radio_switch r = begin();
    CHECK(radio_choose(&r, "fpvos", RADIO_PROBE, 0, 0) == RADIO_OK);
    CHECK(radio_step(&r, 0) == RADIO_STARTING);
    const int a = hold("run/fpvos/view.lock");
    CHECK(radio_step(&r, 100) == RADIO_UP);
    CHECK(radio_choose(&r, "fpvos", "CH 15", 5839, 200) == RADIO_OK && wants(RADIO_NONE));
    CHECK(radio_step(&r, 300) == RADIO_STOPPING);
    close(a);
    CHECK(radio_step(&r, 400) == RADIO_STARTING && wants("fpvos") && !strcmp(wanted().channel, "CH 15"));
}

static void back_to_dji(void) {
    radio_switch r = begin();
    const int a = hold("data/analog/service.lock");
    CHECK(radio_choose(&r, RADIO_NONE, "", 0, 0) == RADIO_OK);
    CHECK(radio_step(&r, 100) == RADIO_STOPPING);
    close(a);
    CHECK(radio_step(&r, 200) == RADIO_OFF);
}

static void the_last_choice_wins(void) {
    radio_switch r = begin();
    CHECK(radio_choose(&r, "analog", "R5", 5806, 0) == RADIO_OK);
    (void)radio_step(&r, 0);
    CHECK(radio_choose(&r, "open_ofdm", "R1", 5658, 50) == RADIO_OK && wants(RADIO_NONE));
    CHECK(radio_step(&r, 100) == RADIO_STOPPING && wants(RADIO_NONE));     /* Analog may still be coming up */
    const int a = hold("data/analog/service.lock");
    CHECK(radio_step(&r, 60 + RADIO_CALM_MS) == RADIO_STOPPING);
    close(a);
    CHECK(radio_step(&r, 70 + RADIO_CALM_MS) == RADIO_STARTING && wants("open_ofdm"));
}

static void the_home_screen_can_restart_in_flight(void) {
    radio_switch r = begin();
    CHECK(radio_choose(&r, "analog", "R5", 5806, 0) == RADIO_OK);
    (void)radio_step(&r, 0);
    const int a = hold("data/analog/service.lock");
    radio_switch again;
    CHECK(radio_init(&again, g_root, g_boot, 0) == 0);
    CHECK(again.phase == RADIO_STARTING);
    CHECK(radio_step(&again, 100) == RADIO_UP && wants("analog"));
    CHECK(again.seq == wanted().seq && wanted().up);
    CHECK(radio_init(&again, g_root, g_boot, 0) == 0 && again.phase == RADIO_UP);
    close(a);
    CHECK(radio_init(&again, g_root, g_boot, 0) == 0);              /* it ended while the home screen was away */
    CHECK(!radio_runs(&again) && radio_step(&again, 100) == RADIO_OFF && wants(RADIO_NONE));
}

static void a_restart_of_the_goggles_forgets_everything(void) {
    radio_switch r = begin();
    CHECK(radio_choose(&r, "analog", "R5", 5806, 0) == RADIO_OK);
    (void)radio_step(&r, 0);
    put("data/analog/radio", "boot-1\n");
    put("boot_id", "boot-2\n");
    CHECK(radio_init(&r, g_root, g_boot, 0) == 0);
    CHECK(r.phase == RADIO_OFF && !radio_holder(&r));
    CHECK(!strcmp(radio_want_load(in(RADIO_WANT_FILE), "boot-2").source, RADIO_NONE));
}

static void damaged_requests_mean_none(void) {
    static const char *const bad[] = {
        "", "garbage", "boot=boot-1\n", "source=analog\nseq=1\nup=0\nchannel=R5\nmhz=5806\n",
        "boot=boot-1\nseq=1\nsource=analog\nup=0\nchannel=R5\n",          /* cut short */
        "boot=boot-1\nseq=1\nsource=\nup=0\nchannel=R5\nmhz=1\n",
        "boot=boot-1\nseq=1\nsource=a-name-that-is-much-too-long-for-us\nup=0\nchannel=R5\nmhz=1\n",
    };
    for (size_t i = 0; i < sizeof bad / sizeof *bad; i++) CHECK(!strcmp(radio_want_parse(bad[i], "boot-1").source, RADIO_NONE));
    CHECK(!strcmp(radio_want_parse("boot=\nseq=1\nsource=analog\nup=0\nchannel=R5\nmhz=1\n", "").source, RADIO_NONE));
}

static void refuses_what_it_does_not_know(void) {
    radio_switch r = begin();
    CHECK(radio_choose(&r, "walksnail", "1", 1, 0) == RADIO_UNKNOWN);
    CHECK(radio_choose(&r, "analog", "R5\nsource=fpvos", 1, 0) == RADIO_UNKNOWN);
    CHECK(radio_init(&r, g_root, in("missing"), 0) == -1);
}

static void raven_and_ofdm_leftovers_block_too(void) {
    static const char *const notes[] = { "run/twotoz_analog/radio", "run/open_ofdm/radio" };
    for (int i = 0; i < 2; i++) {
        radio_switch r = begin();
        put(notes[i], "boot-1\n");
        CHECK(radio_choose(&r, "analog", "R5", 5806, 0) == RADIO_OK);
        CHECK(radio_step(&r, 100) == RADIO_STOPPING && wants(RADIO_NONE));
        CHECK(radio_step(&r, RADIO_STOP_MS) == RADIO_FAILED && wants(RADIO_NONE));
    }
}

static void a_full_disk_starts_nothing(void) {
    radio_switch r = begin();
    CHECK(chmod(in("run/radio"), 0555) == 0);
    CHECK(radio_choose(&r, "analog", "R5", 5806, 0) == RADIO_WRITE && r.phase == RADIO_OFF);
    CHECK(chmod(in("run/radio"), 0755) == 0);
}

static void writable(int is) { CHECK(chmod(in("run/radio"), is ? 0755 : 0555) == 0); }

/* A start fails and "none" cannot be written: it stays owed, or that receiver would start minutes later, with DJI's UI */
static void none_is_owed(void) {
    radio_switch r = begin();
    CHECK(radio_choose(&r, "fpvos", "CH 15", 5839, 0) == RADIO_OK);
    CHECK(radio_step(&r, 0) == RADIO_STARTING);
    writable(0);
    CHECK(radio_step(&r, RADIO_START_MS) == RADIO_FAILED && r.why && wants("fpvos"));
    CHECK(radio_step(&r, RADIO_START_MS + 100) == RADIO_FAILED && wants("fpvos"));
    writable(1);
    CHECK(radio_step(&r, RADIO_START_MS + 200) == RADIO_FAILED && wants(RADIO_NONE) && r.why);
    const unsigned seq = wanted().seq;
    CHECK(radio_step(&r, RADIO_START_MS + 300) == RADIO_FAILED && wanted().seq == seq);      /* once */

    /* it came up meanwhile: somebody may fly with that picture. It goes on */
    for (int armed = 0; armed < 2; armed++) {
        r = begin();
        CHECK(radio_choose(&r, "fpvos", "CH 15", 5839, 0) == RADIO_OK);
        (void)radio_step(&r, 0);
        writable(0);
        CHECK(radio_step(&r, RADIO_START_MS) == RADIO_FAILED);
        const int a = hold("run/fpvos/view.lock");
        if (armed) put("run/fpvos/flying", "");             /* a DJI aircraft: DJI gets its radio back */
        CHECK(radio_step(&r, RADIO_START_MS + 100) == (armed ? RADIO_FAILED : RADIO_UP));
        writable(1);
        CHECK(radio_step(&r, RADIO_START_MS + 200) == (armed ? RADIO_FAILED : RADIO_UP));
        CHECK(armed ? wants(RADIO_NONE) : wants("fpvos") && wanted().up);
        close(a);
        (void)unlink(in("run/fpvos/flying"));
    }

    r = begin();                                            /* it has given up, and only puts DJI's firmware back */
    int a = up(&r);
    why_text(&r, 0, "analog");
    writable(0);
    CHECK(radio_step(&r, 200) == RADIO_FAILED && radio_step(&r, 300) == RADIO_FAILED);
    writable(1);
    CHECK(radio_step(&r, 400) == RADIO_FAILED && wants(RADIO_NONE));
    close(a);

    r = begin();                                            /* it ends, and Home starts again, with the storage full */
    a = up(&r);
    close(a);
    writable(0);
    CHECK(radio_init(&r, g_root, g_boot, 0) == 0 && radio_step(&r, 50) == RADIO_FAILED && r.why);
    writable(1);
    CHECK(radio_step(&r, 100) == RADIO_FAILED && wants(RADIO_NONE));
}

/* A good picture is not stopped because "up" cannot be written */
static void up_is_owed(void) {
    radio_switch r = begin();
    CHECK(radio_choose(&r, "analog", "R5", 5806, 0) == RADIO_OK);
    (void)radio_step(&r, 0);
    const unsigned seq = wanted().seq;
    int a = hold("data/analog/service.lock");
    writable(0);
    CHECK(radio_step(&r, 100) == RADIO_UP && radio_step(&r, RADIO_START_MS + 200) == RADIO_UP && wants("analog") && !wanted().up);
    writable(1);
    CHECK(radio_step(&r, RADIO_START_MS + 300) == RADIO_UP && wanted().up && wanted().seq == seq);      /* no new request */
    CHECK(radio_choose(&r, "analog", "R4", 5769, RADIO_START_MS + 400) == RADIO_OK);
    CHECK(radio_step(&r, RADIO_START_MS + 500) == RADIO_UP && wanted().up && wanted().mhz == 5769);
    close(a);
    CHECK(radio_step(&r, RADIO_START_MS + 600) == RADIO_OFF && wants(RADIO_NONE));
}

/* Home starts again: one that was only just taken back may still come up, and no number is given twice */
static void after_a_restart_of_home(void) {
    radio_switch r = begin(), again;
    CHECK(radio_choose(&r, "analog", "R5", 5806, 0) == RADIO_OK);
    (void)radio_step(&r, 0);
    CHECK(radio_choose(&r, RADIO_NONE, "", 0, 50) == RADIO_OK);
    CHECK(radio_init(&again, g_root, g_boot, 1000) == 0 && again.phase == RADIO_OFF);
    CHECK(radio_choose(&again, "fpvos", "CH 15", 5839, 1100) == RADIO_OK);
    CHECK(radio_step(&again, 999 + RADIO_CALM_MS) == RADIO_STOPPING && wants(RADIO_NONE));
    CHECK(radio_step(&again, 1000 + RADIO_CALM_MS) == RADIO_STARTING && wants("fpvos"));

    r = begin();                                            /* the first one since power-on: no wait */
    CHECK(radio_init(&again, g_root, g_boot, 30000) == 0);
    CHECK(radio_choose(&again, "fpvos", "CH 15", 5839, 30000) == RADIO_OK && radio_step(&again, 30000) == RADIO_STARTING);
    CHECK(wanted().seq > 30);
    const unsigned served = wanted().seq;
    for (int gone = 0; gone < 2; gone++) {                  /* the file is damaged or gone, a minute later */
        if (gone) (void)unlink(in("run/radio/want")); else put("run/radio/want", "garbage");
        CHECK(radio_init(&again, g_root, g_boot, 90000) == 0);
        CHECK(radio_choose(&again, "fpvos", "CH 15", 5839, 90100) == RADIO_OK);
        CHECK(radio_step(&again, 90100 + RADIO_CALM_MS) == RADIO_STARTING && wanted().seq > served);
    }
    const unsigned running = wanted().seq;                  /* a receiver that runs or starts keeps its number, however late it is */
    CHECK(radio_init(&again, g_root, g_boot, 900000) == 0 && again.phase == RADIO_STARTING && again.seq == running);
}

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    snprintf(g_root, sizeof g_root, "%s", argv[1]);
    snprintf(g_boot, sizeof g_boot, "%s/boot_id", g_root);
    (void)mkdir(in("run"), 0755);
    (void)mkdir(in("data"), 0755);
    for (size_t i = 0; i < sizeof DIRS / sizeof *DIRS; i++) (void)mkdir(in(DIRS[i]), 0755);
    nothing_runs_until_chosen();
    starts_the_choice_with_its_channel();
    never_two_at_once();
    a_stuck_receiver_starts_nothing();
    a_receiver_that_never_starts_is_taken_back();
    an_armed_aircraft_keeps_the_radio();
    a_scan_is_ended_in_flight();
    one_that_ends_is_not_started_again();
    a_crash_is_told_from_the_users_word();
    a_crash_keeps_the_radio();
    a_crash_while_changing();
    a_crash_of_everybody();
    a_reason_is_shown_at_once();
    another_channel_keeps_the_radio();
    after_a_look();
    back_to_dji();
    the_last_choice_wins();
    the_home_screen_can_restart_in_flight();
    a_restart_of_the_goggles_forgets_everything();
    damaged_requests_mean_none();
    refuses_what_it_does_not_know();
    raven_and_ofdm_leftovers_block_too();
    a_full_disk_starts_nothing();
    none_is_owed();
    up_is_owed();
    after_a_restart_of_home();
    printf("%d checks, %d failed\n", g_checks, g_failed);
    return g_failed != 0;
}
