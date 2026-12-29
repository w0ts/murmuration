// SPDX-License-Identifier: AGPL-3.0-or-later
/* Analog with the home screen: the entry worker's own rounds (entry.c) and the real service (obey_service.c) as another
 * process; run/radio/want is written as the home screen writes it.   obey_test <obey_service> */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#define RADIO_ROOT "root"               /* below the test's own directory, which it changes into */
#define RADIO_HOME_DIR "root/home"
#include <signal.h>
#define TG_ANALOG_TEST 1
#define RADIO_HANGS_SOON_MS 10000       /* 0.4 s of these rounds: more than the pretended load and way back sleep */
#include <time.h>
static long g_later;                    /* seconds that the test's clock is ahead */
static int test_clock(clockid_t id, struct timespec *t) { const int r = clock_gettime(id, t); t->tv_sec += id == CLOCK_MONOTONIC ? g_later : 0; return r; }
#define clock_gettime test_clock
#include "../entry.c"
/* Power save watches the goggles' own state: power_watch_test.c */
void power_watch_start(const tg_host *host, const char *analog_dir) { (void)host; (void)analog_dir; }
void power_watch_step(int analog, const char *status) { (void)analog; (void)status; }
#include "../view/leftover.h"
#undef clock_gettime

static int g_checks, g_fails;
#define CHECK(c) do { g_checks++; if (!(c)) { g_fails++; printf("FAIL %s:%d %s\n", __func__, __LINE__, #c); } } while (0)

/* ---- DJI's UI, as entry.c uses it ---- */
static int g_flies, g_clear = SEE_THROUGH_GO;
static const char *g_refusal = "";
int stock_ui_flying(void) { return g_flies; }
int stock_ui_analog(void) { return 0; }
int stock_ui_type_known(void) { return 1; }
void stock_ui_set(int analog, int connecting, int battery, const char *m) { (void)analog; (void)connecting; (void)battery; (void)m; }
void stock_ui_refuse_later(const char *why) { g_refusal = why; }
int see_through_clear(void) { return g_clear; }
void see_through_share(const char *dir) { (void)dir; }          /* the camera view: entry_test's */
void see_through_step(void) {}
void see_through_wait(int ms) { usleep((useconds_t)ms * 1000); }
void see_through_wait_or(int ms, int watch, int (*come)(void)) { (void)watch; if (!come()) see_through_wait(ms); }
int see_through_open(void) { return 0; }
int record_home(int analog, const char *status) { (void)analog; (void)status; return 0; }       /* Home's recorder: recorder_test's */
int record_is_homes(void) { return 0; }
void record_auto(int on, const char *status) { (void)on; (void)status; }                         /* entry_test has it */
void record_step(int analog, const char *status) { (void)analog; (void)status; }
static int g_records, g_presses, g_starts, g_stops;
void record_request(int ask) { g_starts += ask == REC_ASK_START; g_stops += ask == REC_ASK_STOP; }     /* done later, as by DJI's UI */
int record_runs(void) { return g_records; }
int record_press(int trigger, int long_press) { CHECK(trigger == RECORD_BY_QUICK_BAR && !long_press); g_presses++; g_records = !g_records; return 1; }
static int g_warned;
static void test_log(char level, const char *mod, const char *fmt, ...) { (void)mod; (void)fmt; g_warned += level == TG_WARN; }
static int no_setting(const char *mod, const char *key, char *out, int n) { (void)mod; (void)key; (void)out; (void)n; return -1; }
static const tg_host HOST = { .log = test_log, .cfg_get = no_setting };

/* ---- files ---- */
#define STATUS "root/run/radio/status"
#define LEFT "root/run/radio/left"
#define WHY "root/run/radio/why"
static void file(const char *path, const char *text) { FILE *f = fopen(path, "w"); if (!f || fputs(text, f) < 0 || fclose(f)) { perror(path); exit(1); } }
static int has(const char *path, const char *text) { char b[4096]; return read_file(path, b, sizeof b) > 0 && strstr(b, text) != NULL; }
static int there(const char *path) { return access(path, F_OK) == 0; }
static int calls(const char *what) {
    static char b[65536];
    int n = 0;
    if (read_file("calls", b, sizeof b) <= 0) return 0;
    for (const char *p = b; (p = strstr(p, what)); p++) n++;
    return n;
}

/* ---- the home screen ---- */
static unsigned g_seq;
static char g_boot[64];
static void want(const char *source, const char *channel, int mhz, int up) {
    radio_want w = { .seq = g_seq, .mhz = mhz, .up = up };
    snprintf(w.source, sizeof w.source, "%s", source);
    snprintf(w.channel, sizeof w.channel, "%s", channel);
    if (radio_want_store("root/run/radio/want", g_boot, &w) != 0) { perror("want"); exit(1); }
}
static void choose(const char *source, const char *channel, int mhz) { g_seq++; want(source, channel, mhz, 0); }

/* The worker's rounds until something is so. A round is 10 ms here, 250 on the goggles */
#define UNTIL(c) ({ int ok_ = 0; for (int i_ = 0; i_ < 1500 && !(ok_ = (c)); i_++) { worker_round(); usleep(10000); } ok_; })
static void rounds(int n) { while (n--) { worker_round(); usleep(10000); } }

/* From nothing to a picture, or a scan */
static void begin(const char *channel, int mhz, const char *state) {
    choose("analog", channel, mhz);
    CHECK(UNTIL(service_runs()));
    want("analog", channel, mhz, 1);
    CHECK(UNTIL(has(g_status, state)));
}
static void end(void) {
    choose(RADIO_NONE, "", 0);
    CHECK(UNTIL(!service_runs() && !there(g_radio) && !there(g_cmd)));
    CHECK(!there(STATUS) && has(g_conf, "mode=0"));
    rounds(12);                                 /* and it stays so */
    CHECK(!service_runs() && !there(STATUS));
}
static pid_t service_pid(void) {                /* the only process of ours that serves */
    FILE *p = popen("pgrep -f 'obey_service serve'", "r");
    int pid = 0;
    if (!p || fscanf(p, "%d", &pid) != 1) pid = 0;
    if (p) pclose(p);
    return pid;
}

/* ---- the text, and when it is written ---- */
#define V(link, video, db, ch) "state=viewing\nlink=" #link "\nvideo=" #video "\nsignal_db=" #db "\nchannel=" ch "\nfreq_mhz=5806\n"
static void what_it_says(void) {
    radio_say s = { 0 };
    char t[128];
#define SAYS(status, text) (radio_say_text(&s, "analog", status, t, sizeof t), !strcmp(t, text))
#define A5(v, b) "source=analog\nchannel=R5\nmhz=5806\nvideo=" #v "\nsignal=" #b "\n"
    CHECK(SAYS("", "") && SAYS("state=starting\nlink=0\n", "") && SAYS("state=paused\nlink=0\n", "") && SAYS("state=live\nlink=0\n", ""));
    CHECK(SAYS(V(0, 1, -40, "R5"), A5(0, 0)));  /* the viewer's first second: not known yet is not a picture */
    CHECK(SAYS(V(1, 1, -50, "R5"), A5(1, 4)));
    CHECK(SAYS(V(0, 1, -50, "R5"), A5(1, 4)));  /* a bad second */
    CHECK(SAYS(V(0, 0, -50, "R5"), A5(0, 0)));  /* no picture, no bars */
    CHECK(SAYS(V(1, 1, -60, "R5"), A5(1, 3)) && SAYS(V(1, 1, -70, "R5"), A5(1, 2)) && SAYS(V(1, 1, -80, "R5"), A5(1, 1)) && SAYS(V(1, 1, -90, "R5"), A5(1, 0)));
    CHECK(SAYS(V(1, 1, -66, "R5"), A5(1, 2)) && SAYS(V(1, 1, -64, "R5"), A5(1, 2)) && SAYS(V(1, 1, -63, "R5"), A5(1, 3)));     /* no flicker */
    CHECK(SAYS("state=viewing\nlink=1\nvideo=1\nchannel=R5\nfreq_mhz=5806\n", "source=analog\nchannel=R5\nmhz=5806\nvideo=1\n"));
    CHECK(SAYS(V(0, 1, -50, "R6"), "source=analog\nchannel=R6\nmhz=5806\nvideo=0\nsignal=0\n"));      /* another channel: nothing known */
    CHECK(SAYS("state=viewing\nlink=1\nvideo=1\n", ""));
    CHECK(SAYS(V(1, 1, -50, "R5") "standard=PAL\nat=99999999999\n", A5(1, 4) "at=99999999999\n"));     /* the viewer's own time, at the end; armed: never */
    CHECK(SAYS(V(1, 1, -50, "R5") "at=\n", A5(1, 4)) && SAYS(V(1, 1, -50, "R5") "at=x\n", A5(1, 4)));
}

/* The word is fresh as long as the viewer speaks, and only then */
static void its_time(void) {
    radio_say s = { 0 };
#define TIMED(video, at, now, there) do { CHECK(radio_say_step(&s, STATUS, "analog", V(1, video, -50, "R5") "at=" #at "\n", now) == 0); CHECK(has(STATUS, "\nat=" there "\n")); } while (0)
    TIMED(0, 9900, 10000, "9900");
    TIMED(0, 10900, 11000, "9900");
    TIMED(0, 11900, 12000, "11900");        /* nothing else is new: every 2 s all the same */
    TIMED(1, 12150, 12250, "12150");        /* a picture came: at once */
    TIMED(1, 13900, 14100, "13900");
    TIMED(1, 13900, 18000, "13900");        /* it hangs: its last word is not made younger */
    unlink(STATUS);
}

static void when_it_is_written(void) {
    radio_say s = { 0 };
    struct stat a, b;
#define STEP(status, now) CHECK(radio_say_step(&s, STATUS, "analog", status, now) == 0)
    STEP(V(1, 1, -50, "R5"), 10000);
    CHECK(has(STATUS, A5(1, 4)) && !there(STATUS ".tmp") && stat(STATUS, &a) == 0);
    STEP(V(1, 1, -51, "R5"), 20000);
    CHECK(stat(STATUS, &b) == 0 && a.st_ino == b.st_ino);               /* nothing new: not touched */
    STEP(V(1, 1, -70, "R5"), 20250);
    STEP(V(1, 1, -50, "R5"), 20500);
    STEP(V(1, 1, -70, "R5"), 21000);
    CHECK(has(STATUS, "signal=2"));
    STEP(V(1, 1, -50, "R5"), 21250);
    STEP(V(1, 1, -50, "R5"), 22049);
    CHECK(has(STATUS, "signal=2"));                                     /* every 1.8 s at most */
    STEP(V(1, 1, -50, "R5"), 22050);
    CHECK(has(STATUS, "signal=4"));
    STEP("", 22251);
    CHECK(!there(STATUS));                                              /* it goes at once */
    STEP(V(1, 1, -50, "R5"), 30000);
    CHECK(radio_say_forget(&s, STATUS, "analog", 40000) == 0 && !there(STATUS));
    STEP(V(1, 1, -50, "R5"), 41999);                                    /* the old picture's last word */
    CHECK(!there(STATUS));
    file(STATUS, "source=raven\nchannel=R5\n");
    s.text[0] = 'x';
    STEP("", 50000);
    CHECK(has(STATUS, "source=raven"));                                 /* not ours */
    unlink(STATUS);
    CHECK(radio_say_step(&s, "no-such-dir/status", "analog", V(1, 1, -50, "R5"), 60000) == -1);
}

/* ---- with the service ---- */
static void nothing_by_itself(void) {
    file(g_conf, "mode=1\nlocked=1\nband=R\nchannel=4\nfreq_mhz=5806\n");       /* switched off while analog was on */
    rounds(12);
    CHECK(!service_runs() && !calls("load") && has(g_conf, "mode=0") && !there(g_cmd) && !*g_refusal);
}

static void picture_and_stop(void) {
    file("air", "link=1\nvideo=1\nsignal_db=-60\n");
    begin("R5", 5806, "channel=R5");
    CHECK(UNTIL(there(STATUS)) && has(STATUS, A5(1, 3)));
    CHECK(has(g_conf, "mode=1") && has(g_conf, "band=R") && has(g_conf, "channel=4") && has(g_conf, "freq_mhz=5806"));
    end();
    CHECK(calls("load") == 1 && calls("stock") == 1);
    CHECK(!there(LEFT) && !there(WHY));         /* the home screen's own stop */
}

static void another_channel_keeps_the_radio(void) {
    begin("R5", 5806, "channel=R5");
    CHECK(UNTIL(there(STATUS)));
    choose("analog", "R6", 5843);               /* seen before the home screen says "up" */
    worker_round();
    CHECK(!there(STATUS));                      /* the old channel is not reported any more */
    want("analog", "R6", 5843, 1);
    CHECK(UNTIL(there(STATUS)) && has(STATUS, "channel=R6\nmhz=5843\n"));
    choose("analog", "R7", 5880);               /* and not before */
    want("analog", "R7", 5880, 1);
    CHECK(UNTIL(has(g_status, "channel=R7")) && has(g_conf, "channel=6"));
    CHECK(UNTIL(has(STATUS, "channel=R7")));
    CHECK(calls("load") == 1 && calls("stock") == 0);
    const int pictures = calls("picture");
    rounds(20);
    CHECK(calls("picture") == pictures);        /* once each */
    end();
}

static void scan_then_channel(void) {
    begin(RADIO_SCAN, 0, "state=live");
    rounds(5);
    CHECK(!there(STATUS));
    choose("analog", "R5", 5806);
    want("analog", "R5", 5806, 1);              /* the service holds its lock: the home screen says so at once */
    CHECK(UNTIL(has(g_status, "channel=R5")) && UNTIL(has(STATUS, "channel=R5")));
    CHECK(calls("load") == 1 && calls("stock") == 0);
    choose("analog", RADIO_SCAN, 0);            /* back to the scan */
    want("analog", RADIO_SCAN, 0, 1);
    CHECK(UNTIL(has(g_status, "state=live")) && !there(STATUS) && calls("scan") == 2);
    end();
}

static void a_killed_scan_is_no_picture(void) {
    begin("R5", 5806, "channel=R5");
    choose("analog", RADIO_SCAN, 0);
    want("analog", RADIO_SCAN, 0, 1);
    CHECK(UNTIL(has(g_status, "state=live")));
    const int pictures = calls("picture");
    kill(service_pid(), SIGKILL);
    for (int i = 0; i < 200 && service_runs(); i++) usleep(1000);
    choose(RADIO_NONE, "", 0);                  /* a scan is not asked for again */
    CHECK(UNTIL(calls("stock") == 1 && !service_runs() && !there(g_radio)));
    CHECK(calls("picture") == pictures);
    end();
}

static void scan_then_nothing(void) {
    begin(RADIO_SCAN, 0, "state=live");
    end();
    CHECK(calls("load") == 1 && calls("stock") == 1 && calls("picture") == 0);
}

static void stopped_while_it_starts(void) {
    choose("analog", "R5", 5806);
    worker_round();                             /* the service is on its way, without its lock yet */
    end();
    CHECK(calls("picture") == 0);
    choose("analog", "R5", 5806);
    CHECK(UNTIL(calls("load") >= 1));           /* in the middle of loading the radio */
    end();
    CHECK(calls("stock") == calls("load"));
    g_clear = SEE_THROUGH_WAIT;                 /* while DJI's camera view is still being closed */
    choose("analog", "R5", 5806);
    rounds(3);
    g_clear = SEE_THROUGH_GO;
    const int loads = calls("load");
    g_refusal = "";
    end();
    CHECK(calls("load") == loads && !*g_refusal);
}

static void killed_service(void) {
    begin("R5", 5806, "channel=R5");
    CHECK(UNTIL(there(STATUS)));
    kill(service_pid(), SIGKILL);
    for (int i = 0; i < 200 && service_runs(); i++) usleep(1000);
    CHECK(!service_runs() && !there(LEFT));     /* a crash */
    say_step();
    CHECK(!there(STATUS));                      /* gone in the same round */
    choose(RADIO_NONE, "", 0);                  /* what the home screen does when it sees the lock free */
    CHECK(UNTIL(calls("stock") == 1 && !service_runs() && !there(g_radio)));
    end();
}

static void kill_service(void) {
    kill(service_pid(), SIGKILL);
    for (int i = 0; i < 200 && service_runs(); i++) usleep(1000);
    unlink(g_status);
}

/* DJI's UI died, and tgd ends everything of ours: an orderly end, but not one that the user meant */
static void ended_with_the_ui(void) {
    begin("R5", 5806, "channel=R5");
    want("analog", "R5", 5806, 1);
    kill(service_pid(), SIGTERM);
    for (int i = 0; i < 400 && service_runs(); i++) usleep(5000);
    CHECK(!service_runs() && !there(LEFT) && !there(WHY) && calls("stock") == 1 && !there(g_radio));
    choose(RADIO_NONE, "", 0);
    rounds(12);                         /* the next UI's worker clears the conf */
    end();
}

/* The home screen asks for the same again as soon as it sees the lock free: with the radio we have */
static void killed_service_asked_again(void) {
    begin("R5", 5806, "channel=R5");
    kill_service();
    choose("analog", "R5", 5806);
    CHECK(UNTIL(has(g_status, "channel=R5")));
    CHECK(calls("load") == 1 && calls("stock") == 0);
    want("analog", "R5", 5806, 1);
    kill_service();
    end();                                      /* the second time: back to DJI, once */
    CHECK(calls("load") == 1 && calls("stock") == 1);
}

/* The picture hangs and its service dies: the next service ends that picture before it starts its own */
static void killed_service_of_a_hung_picture(void) {
    char note[300];
    long hung = 0;
    begin("R5", 5806, "channel=R5");
    CHECK(read_file("child", note, sizeof note) > 0 && sscanf(note, "%*s %ld", &hung) == 1 && hung > 1);
    if (hung <= 1) return;
    kill((pid_t)hung, SIGSTOP);
    kill_service();
    CHECK(kill((pid_t)hung, 0) == 0);
    choose("analog", "R5", 5806);
    CHECK(UNTIL(has(g_status, "channel=R5")) && leftover_start(hung) == 0);
    CHECK(calls("load") == 1 && calls("stock") == 0);
    want("analog", "R5", 5806, 1);
    end();
    CHECK(!there("child"));
}

/* The service hangs, its picture goes on. Nobody ends it unasked, nor while a DJI aircraft is armed; after the user's stop it goes, the
 * picture with it, and the radio is DJI's again */
static void hung_service_is_ended(void) {
    char note[300];
    long picture = 0;
    begin("R5", 5806, "channel=R5");
    CHECK(read_file("child", note, sizeof note) > 0 && sscanf(note, "%*s %ld", &picture) == 1 && picture > 1);
    const pid_t service = service_pid();
    kill(service, SIGSTOP);
    rounds(120);
    CHECK(service_runs() && leftover_start(service) && leftover_start(picture));
    g_flies = 1;
    choose(RADIO_NONE, "", 0);
    rounds(120);
    CHECK(service_runs() && leftover_start(service) && !there(WHY));
    g_flies = 0;
    CHECK(UNTIL(!leftover_start(service)) && has(WHY, "source=analog\nwhy=Analog hung and was ended\n"));
    CHECK(UNTIL(calls("stock") == 1 && !service_runs() && !there(g_radio)) && !leftover_start(picture));
    end();
    CHECK(calls("load") == 1 && calls("stock") == 1);
    unlink(WHY);
}

/* It dies with a request for another channel that it has not seen, and the home screen took its lock for "up" */
static void killed_while_changing(void) {
    begin("R5", 5806, "channel=R5");
    choose("analog", "R6", 5843);
    want("analog", "R6", 5843, 1);
    kill_service();
    rounds(5);
    CHECK(!has(g_status, "channel=R5"));        /* the old channel does not come back by itself */
    choose("analog", "R6", 5843);
    CHECK(UNTIL(has(g_status, "channel=R6")) && calls("load") == 1 && calls("stock") == 0);
    want("analog", "R6", 5843, 1);
    end();
}

static void killed_service_without_a_home_screen(void) {
    begin("R5", 5806, "channel=R5");
    kill_service();
    rounds(10);
    g_later += RADIO_KEEP_MS / 1000 - 2;
    rounds(10);
    CHECK(!service_runs() && there(g_radio) && calls("stock") == 0);    /* nobody but the home screen starts it */
    g_later += 3;
    CHECK(UNTIL(calls("stock") == 1 && !service_runs() && !there(g_radio)));
    CHECK(calls("load") == 1 && calls("picture") == 1 && has(g_conf, "mode=0"));
    end();
    unlink(LEFT);
}

static void killed_picture(void) {
    begin("R5", 5806, "channel=R5");
    const int pictures = calls("picture");
    const pid_t service = service_pid();
    char cmd[64];
    CHECK(service > 1);                         /* only its own child: other tests of the same user may run beside this one */
    snprintf(cmd, sizeof cmd, "pkill -KILL -P %d -f 'n[ ]R5'", (int)service);
    CHECK(service > 1 && system(cmd) == 0);
    CHECK(UNTIL(calls("picture") == pictures + 1) && service_runs() && UNTIL(has(STATUS, "channel=R5")));
    CHECK(calls("load") == 1);
    end();
}

static void radio_that_does_not_load(void) {
    file("no-load", "");
    choose("analog", "R5", 5806);
    CHECK(UNTIL(service_runs()));
    want("analog", "R5", 5806, 1);
    CHECK(UNTIL(!service_runs()));              /* the lock is how the home screen sees it */
    CHECK(has(g_status, "state=failed") && has(g_conf, "mode=0") && !there(STATUS));
    CHECK(has(WHY, "why=The radio did not start\n") && !there(LEFT));
    unlink(WHY);
    const int loads = calls("load");
    rounds(12);
    CHECK(calls("load") == loads);              /* no new start by itself */
    unlink("no-load");
    end();
}

static void service_that_cannot_start(void) {
    char real[sizeof g_view];
    snprintf(real, sizeof real, "%s", g_view);
    snprintf(g_view, sizeof g_view, "/no/such/service");
    choose("analog", "R5", 5806);
    CHECK(UNTIL(g_starts > STARTS_MAX));
    CHECK(has(WHY, "ends as soon as it starts"));
    unlink(WHY);
    end();
    snprintf(g_view, sizeof g_view, "%s", real);
    begin("R5", 5806, "channel=R5");            /* asked again: tried again */
    end();
}

static void files_that_cannot_be_written(void) {
    const int lock = files_lock(g_conf);        /* somebody keeps it for longer than we wait */
    choose("analog", "R5", 5806);
    g_warned = 0;
    worker_round(); worker_round();
    CHECK(!there(g_cmd) && g_warned == 1);
    close(lock);
    CHECK(UNTIL(has(g_status, "channel=R5")));  /* not lost */
    want("analog", "R5", 5806, 1);
    end();
}

static void refused(void) {
    g_flies = 1;
    choose("analog", "R5", 5806);
    rounds(3);
    CHECK(!there(g_cmd) && !service_runs() && there(g_flying));
    CHECK(has(WHY, "why=Not available: drone armed\n"));
    unlink(WHY);
    g_flies = 0;                                /* disarmed later: not started behind anybody's back */
    rounds(12);
    CHECK(!service_runs() && !calls("load"));
    choose("analog", "Z9", 1);
    rounds(12);
    CHECK(!service_runs() && has(WHY, "does not have this channel"));
    unlink(WHY);
    g_clear = SEE_THROUGH_REFUSE;
    choose("analog", "R5", 5806);
    rounds(2);
    CHECK(strstr(g_refusal, "home screen") && !there(g_cmd));
    CHECK(has(WHY, "camera view"));
    unlink(WHY);
    g_clear = SEE_THROUGH_GO;
    end();
}

/* The quick bar and the channel list: the same two files (quickbar.c, tune) */
static void tune_past_home(void) {
    CHECK(cmd_append(g_cmd, "set-mode analog band R ch 7 freq 5880") == 0);
    file(g_conf, "mode=1\nlocked=1\nband=R\nchannel=6\nfreq_mhz=5880\n");
}
static void quick_bar_and_home_agree(void) {
    begin("R5", 5806, "channel=R5");
    tune_past_home();
    CHECK(UNTIL(has(g_status, "channel=R7")) && UNTIL(has(STATUS, "channel=R7\nmhz=5880\n")));
    rounds(30);
    CHECK(has(g_status, "channel=R7") && has("root/run/radio/want", "channel=R5"));      /* not tuned back, and want is the home screen's */
    kill(service_pid(), SIGKILL);
    for (int i = 0; i < 200 && service_runs(); i++) usleep(1000);
    unlink(g_status);
    choose("analog", "R7", 5880);               /* the home screen asks for what the pilot saw last */
    CHECK(UNTIL(service_runs()));
    want("analog", "R7", 5880, 1);
    CHECK(UNTIL(has(g_status, "channel=R7")));
    choose("analog", "R5", 5806);               /* the home screen's next word counts */
    want("analog", "R5", 5806, 1);
    CHECK(UNTIL(has(g_status, "channel=R5")));
    end();
    g_refusal = "";
    tune_past_home();                           /* without a receiver chosen */
    rounds(12);
    CHECK(!service_runs() && has(g_conf, "mode=0") && !there(g_cmd) && strstr(g_refusal, "home screen"));
    g_refusal = "";
    cmd_append(g_cmd, "search all");
    rounds(12);
    CHECK(!service_runs() && !there(g_cmd) && strstr(g_refusal, "home screen"));
}

static void aircraft_chosen_in_djis_list(void) {
    begin("R5", 5806, "channel=R5");
    file(g_leave, "");
    CHECK(UNTIL(!service_runs() && !there(g_radio)));
    CHECK(!there(STATUS) && !there(g_leave));
    CHECK(has(LEFT, "analog") && !there(WHY));  /* meant: not a crash */
    unlink(LEFT);
    rounds(12);
    CHECK(!service_runs() && calls("stock") == 1);      /* although it is still wanted */
    end();
}

static void texts(void) {
    char m[STOCK_UI_MESSAGE];
    const char *none = "state=viewing\nvideo=0\nchannel=R6\nfreq_mhz=5843\n";
    test_no_signal(none, m, sizeof m);
    CHECK(!m[0]);       /* Home says it itself */
    g_managed = 0;
    test_no_signal(none, m, sizeof m);
    CHECK(strstr(m, "select another channel in " ANALOG_PAGE));
    g_managed = 1;
}

static const char *said_of(const char *path) { static char b[400]; return radio_read(path, b, sizeof b) >= 0 ? b : ""; }
/* Record in the home screen's bar: a start or a stop once for each request, and what is so is said */
static void records(void) {
    char boot[64], text[200];
    const int lock = open(g_lock, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    CHECK(lock >= 0 && flock(lock, LOCK_EX | LOCK_NB) == 0);
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    home_record_step();
    CHECK(!g_starts && strstr(said_of(RADIO_ROOT "/" RADIO_RECORDING_FILE), "source=analog\non=0\n"));
    snprintf(text, sizeof text, "boot=%s\nseq=1\nsource=analog\non=1\n", boot);
    CHECK(radio_text_store(RADIO_ROOT "/" RADIO_RECORD_FILE, text) == 0);
    home_record_step();
    home_record_step();                                             /* it has not begun yet: not asked again */
    CHECK(g_starts == 1 && !g_stops && strstr(said_of(RADIO_ROOT "/" RADIO_RECORDING_FILE), "\non=0\n"));
    g_records = 1;
    home_record_step();
    CHECK(g_starts == 1 && !g_stops && strstr(said_of(RADIO_ROOT "/" RADIO_RECORDING_FILE), "\non=1\n"));
    snprintf(text, sizeof text, "boot=%s\nseq=2\nsource=analog\non=1\n", boot);        /* it runs already: the old toggle's trap */
    CHECK(radio_text_store(RADIO_ROOT "/" RADIO_RECORD_FILE, text) == 0);
    home_record_step();
    CHECK(g_starts == 1 && !g_stops);
    snprintf(text, sizeof text, "boot=%s\nseq=3\nsource=analog\non=0\n", boot);
    CHECK(radio_text_store(RADIO_ROOT "/" RADIO_RECORD_FILE, text) == 0);
    home_record_step();
    home_record_step();
    CHECK(g_starts == 1 && g_stops == 1 && !g_presses);
    close(lock);
    home_record_step();
    CHECK(access(RADIO_ROOT "/" RADIO_RECORDING_FILE, F_OK) != 0);
    g_starts = g_stops = g_records = 0;
}

/* What others see in the analog dir is what is in the other one, also after a file is replaced or gone */
static void links(void) {
    char text[64];
    CHECK(mkdir("old", 0700) == 0 && mkdir("now", 0700) == 0);
    file("old/analog.status", "from an older Analog");
    file("old/flying", "");
    file("old/analog.conf", "mode=1\n");
    CHECK(links_make("old", "../now") == 0);
    CHECK(!there("old/analog.status") && !there("old/flying") && !there("old/radio") && has("old/analog.conf", "mode=1"));
    CHECK(files_replace("now/radio", "boot", 4) == 0 && files_replace("now/radio", "boot-2", 6) == 0 && has("old/radio", "boot-2"));
    file("now/flying", "");
    CHECK(there("old/flying") && unlink("now/flying") == 0 && !there("old/flying"));
    CHECK(cmd_append("old/analog.cmd", "a line from another program") == 0 && has("now/analog.cmd", "a line from") && there("now/files.lock"));
    CHECK(unlink("now/analog.cmd") == 0 && !there("old/analog.cmd"));
    CHECK(links_make("old", "../now") == 0 && readlink("old/radio", text, sizeof text) == (ssize_t)strlen("../now/radio"));
    CHECK(unlink("old/radio") == 0 && unlink("now/radio") == 0);
    file("old/radio", "this boot");         /* Analog was replaced without a restart: the radio is still ours */
    CHECK(links_make("old", "../now") == 0 && has("now/radio", "this boot") && has("old/radio", "this boot"));
    CHECK(readlink("old/radio", text, sizeof text) == (ssize_t)strlen("../now/radio"));
    CHECK(links_make("no-such-folder", "../now") == 5);
}

/* The conf cannot be written, as on a full storage: the command has all the service needs, and the picture is reported */
static void conf_not_saved(void) {
    CHECK(rename(g_conf, "conf.kept") == 0 && mkdir(g_conf, 0700) == 0);
    begin("R6", 5843, "channel=R6");
    CHECK(UNTIL(has(STATUS, "channel=R6")));
    kill_service();
    choose("analog", "R6", 5843);
    CHECK(UNTIL(has(g_status, "channel=R6")) && calls("load") == 1 && calls("stock") == 0);
    want("analog", "R6", 5843, 1);
    choose(RADIO_NONE, "", 0);
    CHECK(UNTIL(!service_runs() && !there(g_radio) && !there(g_cmd)) && !there(STATUS) && calls("stock") == 1);
    CHECK(rmdir(g_conf) == 0 && rename("conf.kept", g_conf) == 0);
}

/* ---- from one receiver to the next without DJI's firmware (radio_between.h) ---- */
#define PEER "root/run/open_ofdm"
static void peers(int on) {             /* where the others look for Analog's note and lock */
    if (!on) { (void)unlink("root/run/analog"); (void)unlink("root/data/analog"); (void)unlink(PEER "/radio"); (void)unlink(PEER "/view.lock"); return; }
    (void)mkdir("root/data", 0700); (void)mkdir(PEER, 0700);
    CHECK(symlink("../..", "root/run/analog") == 0 && symlink("../..", "root/data/analog") == 0);
}
static void stops_for(const char *next) {
    char t[300];
    snprintf(t, sizeof t, "boot=%s\nseq=%u\nsource=none\nup=0\nchannel=\nnext=%s\nmhz=0\n", g_boot, ++g_seq, next);
    CHECK(radio_text_store("root/run/radio/want", t) == 0);
}
static int peer_lock(void) {
    const int fd = open(PEER "/view.lock", O_RDWR | O_CREAT | O_CLOEXEC, 0600);
    CHECK(fd >= 0 && flock(fd, LOCK_EX | LOCK_NB) == 0);
    return fd;
}
static void comes_to_rest(void) {
    begin("R5", 5806, "channel=R5");
    stops_for("open_ofdm");
    CHECK(UNTIL(!service_runs() && radio_note_kind(g_radio) == RADIO_NOTE_BETWEEN));
    CHECK(calls("rest") == 1 && calls("stock") == 0);
}

static void goes_straight_to_the_next(void) {
    peers(1);
    comes_to_rest();
    rounds(12);
    CHECK(!service_runs() && radio_note_kind(g_radio) == RADIO_NOTE_BETWEEN);   /* it waits */
    CHECK(radio_note_take(PEER "/radio") == 0 && radio_between_over("open_ofdm", NULL) == 0 && !there(g_radio));
    rounds(12);
    CHECK(!service_runs() && calls("stock") == 0);
    peers(0);
}

static void nobody_comes(void) {
    peers(1);
    comes_to_rest();
    end();                                      /* the home screen gives up */
    CHECK(calls("stock") == 1 && calls("rest") == 1);
    unlink("calls");
    comes_to_rest();                            /* it says nothing any more, and still names the next one */
    rounds(3);
    CHECK(calls("stock") == 0);
    g_later += RADIO_KEEP_MS / 1000 + 1;
    CHECK(UNTIL(calls("stock") == 1 && !service_runs() && !there(g_radio)) && calls("rest") == 1);
    end();
    unlink("calls");
    file("no-rest", "");                        /* it does not come to rest: DJI's firmware as always */
    begin("R5", 5806, "channel=R5");
    stops_for("open_ofdm");
    CHECK(UNTIL(!service_runs() && !there(g_radio)) && calls("stock") == 1);
    unlink("no-rest");
    end();
    peers(0);
}

static void takes_it_from_another_one(void) {
    peers(1);
    CHECK(radio_between_say("open_ofdm") == 0);
    begin("R5", 5806, "channel=R5");
    CHECK(!there(PEER "/radio") && calls("load") == 1 && calls("stock") == 0);
    end();
    CHECK(calls("stock") == 1);
    unlink("calls");
    comes_to_rest();                            /* and from itself, when it is chosen again */
    choose("analog", "R6", 5843);
    CHECK(UNTIL(has(g_status, "channel=R6")) && radio_note_kind(g_radio) == RADIO_NOTE_OURS);
    CHECK(calls("load") == 2 && calls("stock") == 0);
    want("analog", "R6", 5843, 1);
    end();
    peers(0);
}

static void another_one_has_the_radio(void) {
    peers(1);
    CHECK(radio_note_take(PEER "/radio") == 0);
    choose("analog", "R5", 5806);
    CHECK(UNTIL(there(WHY)) && has(WHY, "Another receiver still has the radio"));
    CHECK(UNTIL(!service_runs()) && !there(g_radio) && there(PEER "/radio"));
    CHECK(!calls("load") && !calls("stock") && !calls("rest"));
    end();
    unlink(WHY);
    peers(0);
}

/* A crash, and only the way back is asked for while another receiver runs: its radio is not reset */
static void the_way_back_beside_another_one(void) {
    peers(1);
    begin("R5", 5806, "channel=R5");
    kill_service();
    const int lock = peer_lock();
    choose(RADIO_NONE, "", 0);
    CHECK(UNTIL(there(g_cmd) || service_runs()));
    rounds(60);
    CHECK(calls("stock") == 0 && radio_note_kind(g_radio) == RADIO_NOTE_OURS);
    close(lock);
    CHECK(UNTIL(calls("stock") == 1 && !service_runs() && !there(g_radio)));
    end();
    peers(0);
}

int main(int argc, char **argv) {
    char dir[] = "/tmp/tg-obey-XXXXXX", c[100];
    if (argc != 2 || !mkdtemp(dir) || chdir(dir) != 0) return 2;
    if (mkdir("root", 0700) || mkdir("root/home", 0700) || mkdir("root/run", 0700) || mkdir("root/run/radio", 0700)) return 2;
    setenv("OBEY_DIR", dir, 1);
    radio_boot_id(RADIO_BOOT_ID, g_boot, sizeof g_boot);
    H = &HOST;
    g_managed = radio_managed();
    CHECK(g_managed);
    const struct { char *p; size_t n; const char *name; } names[] = {
        { g_cmd, sizeof g_cmd, "analog.cmd" }, { g_conf, sizeof g_conf, "analog.conf" }, { g_status, sizeof g_status, "analog.status" },
        { g_lock, sizeof g_lock, "service.lock" }, { g_radio, sizeof g_radio, "radio" }, { g_out, sizeof g_out, "service.log" },
        { g_enter, sizeof g_enter, "analog-enter" }, { g_menu, sizeof g_menu, "menu.cmd" }, { g_leave, sizeof g_leave, "analog-leave" },
        { g_flying, sizeof g_flying, FILES_FLYING },
    };
    for (size_t i = 0; i < sizeof names / sizeof *names; i++) snprintf(names[i].p, names[i].n, "%s/%s", dir, names[i].name);
    snprintf(g_view, sizeof g_view, "%s", argv[1]);
    static void (*const tests[])(void) = {
        what_it_says, its_time, when_it_is_written, texts, nothing_by_itself, picture_and_stop, another_channel_keeps_the_radio, scan_then_channel,
        a_killed_scan_is_no_picture, scan_then_nothing, stopped_while_it_starts, killed_service, ended_with_the_ui, killed_service_asked_again, killed_service_of_a_hung_picture, hung_service_is_ended, killed_while_changing,
        killed_service_without_a_home_screen,
        killed_picture, radio_that_does_not_load, service_that_cannot_start, files_that_cannot_be_written, refused,
        goes_straight_to_the_next, nobody_comes, takes_it_from_another_one, another_one_has_the_radio, the_way_back_beside_another_one,
        quick_bar_and_home_agree, aircraft_chosen_in_djis_list, records, links, conf_not_saved,
    };
    for (size_t i = 0; i < sizeof tests / sizeof *tests; i++) { unlink("calls"); tests[i](); }
    snprintf(c, sizeof c, "rm -rf %s", dir);
    CHECK(chdir("/") == 0 && system(c) == 0);
    printf("obey: %d checks, %d failed\n", g_checks, g_fails);
    return g_fails != 0;
}
