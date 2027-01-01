// SPDX-License-Identifier: AGPL-3.0-or-later
/* Analog with the home screen: the entry worker's own rounds (entry.c) and the real service (obey_service.c) as another
 * process; run/radio/want is written as the home screen writes it.   obey_test <obey_service> */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#define RADIO_ROOT "root"               /* below the test's own directory, which it changes into */
#define RADIO_HOME_DIR "root/home"
#include <signal.h>
#define MODE_BOOT_ID "boot"             /* below the test's directory: another text is another power-on */
#define TG_ANALOG_TEST 1
#define RADIO_HANGS_SOON_MS 10000       /* 0.4 s of these rounds: more than the pretended load and way back sleep */
#include <time.h>
static long g_later;                    /* seconds that the test's clock is ahead */
static int test_clock(clockid_t id, struct timespec *t) { const int r = clock_gettime(id, t); t->tv_sec += id == CLOCK_MONOTONIC ? g_later : 0; return r; }
/* analog.conf: is a new one on the storage before it gets the name, and is the name then? */
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>
static ino_t g_synced;
static int g_conf_moves, g_conf_unsafe, g_name_waits;
static int g_flies, g_arms, g_loads_armed;     /* DJI's aircraft is armed, or will be with the next save */
static int g_slow, g_forks;             /* a storage that takes seconds; services started */
static pid_t test_fork(void) { g_forks++; return fork(); }
static int test_fsync(int fd)
{
    struct stat st;
    if (fstat(fd, &st) == 0) { if (S_ISDIR(st.st_mode)) g_name_waits = 0; else g_synced = st.st_ino; }
    if (g_arms) { g_arms = 0; g_flies = 1; g_loads_armed = access("analog.cmd", F_OK) == 0; }    /* true: the service has not looked yet */
    if (g_slow) usleep(g_slow * 1000);
    return fsync(fd);
}
static int test_rename(const char *from, const char *to)
{
    const char *const name = strrchr(to, '/');
    struct stat st;
    if (name && !strcmp(name, "/analog.conf") && stat(from, &st) == 0) {
        g_conf_moves++;
        g_conf_unsafe += st.st_ino != g_synced || g_name_waits;
        g_name_waits = 1;
    }
    return rename(from, to);
}
#define fsync test_fsync
#define rename test_rename
#define clock_gettime test_clock
#define fork test_fork
/* The request, or the id of this power-on, cannot be opened: as without a free file handle */
#include <fcntl.h>
#include <stdarg.h>
#include <errno.h>
#include <sys/inotify.h>
static const char *g_no_handle;         /* the end of the path; NULL: each opens */
static int test_open(const char *path, int flags, ...)
{
    va_list v;
    va_start(v, flags);
    const int mode = flags & O_CREAT ? va_arg(v, int) : 0;
    va_end(v);
    const size_t n = strlen(path), k = g_no_handle ? strlen(g_no_handle) : 0;
    if (k && n >= k && !strcmp(path + n - k, g_no_handle)) { errno = EMFILE; return -1; }
    return open(path, flags, mode);
}
#define open test_open
#include "../entry.c"
#undef open
/* Power save watches the goggles' own state: power_watch_test.c */
void power_watch_start(const tg_host *host, const char *analog_dir) { (void)host; (void)analog_dir; }
void power_watch_step(int analog, const char *status) { (void)analog; (void)status; }
#include "../view/leftover.h"
#undef clock_gettime
#undef fork
#undef fsync
#undef rename

static int g_checks, g_fails;
#define CHECK(c) do { g_checks++; if (!(c)) { g_fails++; printf("FAIL %s:%d %s\n", __func__, __LINE__, #c); } } while (0)

/* ---- DJI's UI, as entry.c uses it ---- */
static int g_clear = SEE_THROUGH_GO;
static const char *g_refusal = "";
int stock_ui_flying(void) { return g_flies; }
int stock_ui_analog(void) { return 0; }
int stock_ui_type_known(void) { return 1; }
void stock_ui_set(int analog, int connecting, int battery, const char *m) { (void)analog; (void)connecting; (void)battery; (void)m; }
void stock_ui_refuse_later(const char *why) { g_refusal = why; }
int see_through_clear(void) { return g_clear; }
void see_through_share(const char *dir) { (void)dir; }          /* the camera view: entry_test's */
void see_through_step(void) {}
void see_through_runs(void) { }
void see_through_wait(int ms) { usleep((useconds_t)ms * 1000); }
void see_through_wait_or(int ms, int watch, int (*come)(void)) { (void)watch; if (!come()) see_through_wait(ms); }
int see_through_open(void) { return 0; }
int record_home(int analog, const char *status) { (void)analog; (void)status; return 0; }       /* Home's recorder: recorder_test's */
int record_is_homes(void) { return 0; }
void record_end(int ms) { (void)ms; }                                                           /* leave_test has it */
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

/* The worker's rounds until something is so. A round is 10 ms here, 250 on the goggles: where the 8 rounds count that the UI gives a service to
 * get its lock, a busy computer needs those (a second start is no fault then: it finds the lock taken, and ends) */
#define UNTIL_BY(c, tries, us) ({ int ok_ = 0; for (int i_ = 0; i_ < (tries) && !(ok_ = (c)); i_++) { worker_round(); usleep(us); } ok_; })
#define UNTIL(c) UNTIL_BY(c, 1500, 10000)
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
    CHECK(!there(STATUS) && !files_is_on(g_conf) && !has(g_conf, "mode=1"));
    rounds(12);                                 /* and it stays so */
    CHECK(!service_runs() && !there(STATUS));
}
/* The only process of ours that serves. Its directory is this test's own (OBEY_DIR): a second test beside this one, also one in a container, has
 * a service of the same name, and it was killed instead */
static pid_t our_pid(const char *pgrep) {
    FILE *p = popen(pgrep, "r");
    struct stat ours, its;
    int pid = 0, found = 0;
    CHECK(stat(".", &ours) == 0);
    while (p && !found && fscanf(p, "%d", &pid) == 1) {
        char cwd[40];
        snprintf(cwd, sizeof cwd, "/proc/%d/cwd", pid);
        if (stat(cwd, &its) == 0 && its.st_dev == ours.st_dev && its.st_ino == ours.st_ino) found = pid;
    }
    if (p) pclose(p);
    return found;
}
static pid_t service_pid(void) { return our_pid("pgrep -f '[o]bey_service serve'"); }     /* [o]: not the shell that runs pgrep */
static void end_service_by(int sig) { const pid_t p = service_pid(); CHECK(p > 1); if (p > 1) kill(p, sig); }      /* never 0: that is ourselves */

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
    /* whether it is armed is never read out of the picture: no such word goes on to the home screen */
    CHECK(SAYS(V(1, 1, -50, "R5") "osd_disarmed=0\nat=9\n", A5(1, 4) "at=9\n") && SAYS(V(1, 1, -50, "R5") "osd_disarmed=1\n", A5(1, 4)));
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
    CHECK(!service_runs() && !calls("load") && !files_is_on(g_conf) && !has(g_conf, "mode=1") && !there(g_cmd) && !*g_refusal);
}

static void picture_and_stop(void) {
    file("air", "link=1\nvideo=1\nsignal_db=-60\n");
    begin("R5", 5806, "channel=R5");
    CHECK(UNTIL(there(STATUS)) && has(STATUS, A5(1, 3)));
    CHECK(UNTIL(has(g_conf, "band=R") && has(g_conf, "channel=4") && has(g_conf, "freq_mhz=5806")));     /* saved after the service has read its command */
    CHECK(files_is_on(g_conf) && !has(g_conf, "mode=1"));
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
    CHECK(UNTIL(has(g_status, "channel=R7")) && UNTIL(has(g_conf, "channel=6") && has(g_conf, "freq_mhz=5880")));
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
    end_service_by(SIGKILL);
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

/* The service notes each program it starts in "child", before that program can say anything */
static int g_noted = -1;
static int programs_noted(void) {
    _Alignas(struct inotify_event) char b[4096];
    int count = 0;
    for (ssize_t n; (n = read(g_noted, b, sizeof b)) > 0;)
        for (const char *p = b; p < b + n; p += sizeof(struct inotify_event) + ((const struct inotify_event *)p)->len) {
            const struct inotify_event *e = (const struct inotify_event *)p;
            count += e->len && !strcmp(e->name, "child");
        }
    return count;
}
static int is_stopped(pid_t pid) {
    char path[40], b[300];
    snprintf(path, sizeof path, "/proc/%d/stat", (int)pid);
    return read_file(path, b, sizeof b) > 0 && strstr(b, ") T ") != NULL;
}
/* DJI's firmware is back for each load, no picture is left, and nothing starts anew */
static void stays_stopped(void) {
    const int loads = calls("load"), pictures = calls("picture");
    CHECK(calls("stock") == loads && !our_pid("pgrep -f '[o]bey_service -f'"));
    rounds(60);
    CHECK(!service_runs() && calls("load") == loads && calls("picture") == pictures && calls("stock") == loads);
}

/* The stop is there before the service has looked: no load, no picture */
static void stopped_before_it_looks(void) {
    char view[sizeof g_view], text[sizeof g_view + 100];
    snprintf(view, sizeof view, "%s", g_view);
    snprintf(text, sizeof text, "#!/bin/sh\n: > held\nuntil [ -e go ]; do sleep 0.02; done\nexec %s \"$@\"\n", view);
    file("later", text);
    CHECK(chmod("later", 0700) == 0);
    snprintf(g_view, sizeof g_view, "./later");
    choose("analog", "R5", 5806);
    worker_round();
    for (int i = 0; i < 1500 && !there("held"); i++) usleep(10000);
    CHECK(there("held"));
    choose(RADIO_NONE, "", 0);
    obey_step();
    file("go", "");
    for (int i = 0; i < 1500 && our_pid("pgrep -f '[l]ater serve|[o]bey_service serve'"); i++) usleep(10000);
    snprintf(g_view, sizeof g_view, "%s", view);
    end();
    CHECK(!calls("load") && !programs_noted());
    stays_stopped();
    unlink("later"); unlink("held"); unlink("go");
}

/* tgd ends the service in the middle of the load: that is waited for, but no picture starts. The service is held meanwhile, so that it is the middle */
static void ended_while_it_loads(void) {
    int sure = 0;
    for (int i = 0; i < 20 && !sure; i++) {
        const int loads = calls("load");
        choose("analog", "R5", 5806);
        CHECK(UNTIL(calls("load") > loads));
        want("analog", "R5", 5806, 1);
        const pid_t p = service_pid();
        CHECK(p > 1);
        if (p <= 1) return;
        kill(p, SIGSTOP);
        for (int k = 0; k < 1000 && !is_stopped(p); k++) usleep(1000);
        sure = is_stopped(p) && !there("hooked");       /* the load ends with that file */
        if (sure) { (void)programs_noted(); kill(p, SIGTERM); }
        kill(p, SIGCONT);
        if (sure) {
            for (int k = 0; k < 1500 && service_runs(); k++) usleep(10000);
            CHECK(!service_runs() && !programs_noted() && calls("stock") == calls("load"));
            choose(RADIO_NONE, "", 0);
            rounds(12);                 /* the next UI's worker clears the conf */
        }
        end();
        stays_stopped();
    }
    CHECK(sure);
}

static void stopped_while_it_starts(void) {
    g_noted = inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
    CHECK(g_noted >= 0 && inotify_add_watch(g_noted, ".", IN_CREATE | IN_MOVED_TO) >= 0);
    stopped_before_it_looks();
    ended_while_it_loads();
    close(g_noted);
    /* Wherever the stop comes in between: a picture's program that has just begun may be there for a moment */
    choose("analog", "R5", 5806);
    worker_round();                             /* the service is on its way, without its lock yet */
    end();
    stays_stopped();
    const int before = calls("load");
    choose("analog", "R5", 5806);
    CHECK(UNTIL(calls("load") > before));       /* the radio is being loaded */
    end();
    stays_stopped();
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
    end_service_by(SIGKILL);
    for (int i = 0; i < 200 && service_runs(); i++) usleep(1000);
    CHECK(!service_runs() && !there(LEFT));     /* a crash */
    say_step();
    CHECK(!there(STATUS));                      /* gone in the same round */
    choose(RADIO_NONE, "", 0);                  /* what the home screen does when it sees the lock free */
    CHECK(UNTIL(calls("stock") == 1 && !service_runs() && !there(g_radio)));
    end();
}

static void kill_service(void) {
    end_service_by(SIGKILL);
    for (int i = 0; i < 200 && service_runs(); i++) usleep(1000);
    unlink(g_status);
}

/* DJI's UI died, and tgd ends everything of ours: an orderly end, but not one that the user meant */
static void ended_with_the_ui(void) {
    begin("R5", 5806, "channel=R5");
    want("analog", "R5", 5806, 1);
    end_service_by(SIGTERM);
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
    CHECK(calls("load") == 1 && calls("picture") == 1 && !files_is_on(g_conf) && !has(g_conf, "mode=1"));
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
    CHECK(has(g_status, "state=failed") && !files_is_on(g_conf) && !has(g_conf, "mode=1") && !there(STATUS));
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
    file(g_conf, "locked=1\nband=R\nchannel=6\nfreq_mhz=5880\n");
    CHECK(files_mode(g_conf, 1) == 0);
}
static void quick_bar_and_home_agree(void) {
    begin("R5", 5806, "channel=R5");
    tune_past_home();
    CHECK(UNTIL(has(g_status, "channel=R7")) && UNTIL(has(STATUS, "channel=R7\nmhz=5880\n")));
    rounds(30);
    CHECK(has(g_status, "channel=R7") && has("root/run/radio/want", "channel=R5"));      /* not tuned back, and want is the home screen's */
    end_service_by(SIGKILL);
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
    CHECK(!service_runs() && !files_is_on(g_conf) && !has(g_conf, "mode=1") && !there(g_cmd) && strstr(g_refusal, "home screen"));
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
    CHECK(files_replace("now/analog.on", "boot", 4) == 0 && has("old/analog.on", "boot"));      /* Backpack looks there */
    CHECK(unlink("old/radio") == 0 && unlink("now/radio") == 0);
    file("old/radio", "this boot");         /* Analog was replaced without a restart: the radio is still ours */
    CHECK(links_make("old", "../now") == 0 && has("now/radio", "this boot") && has("old/radio", "this boot"));
    CHECK(readlink("old/radio", text, sizeof text) == (ssize_t)strlen("../now/radio"));
    CHECK(links_make("no-such-folder", "../now") == 7);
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

/* Damaged: a start saves the channel, so a copy first, and the lines behind the zeros stay. A stop has nothing to save */
static void conf_damaged(void) {
    static const char bad[] = "mode=0\nx=\0\0\0\ntheme=Ember\nscan_ba";
    char copy[256], is[sizeof bad];
    snprintf(copy, sizeof copy, "%s.broken", g_conf);
    for (int stop = 0; stop < 2; stop++) {
        if (stop) { begin("R6", 5843, "channel=R6"); CHECK(UNTIL(!g_save_due && has(g_conf, "freq_mhz=5843"))); }
        FILE *f = fopen(g_conf, "w");
        CHECK(f && fwrite(bad, 1, sizeof bad - 1, f) == sizeof bad - 1 && fclose(f) == 0);
        if (!stop) { begin("R6", 5843, "channel=R6"); CHECK(UNTIL(!g_save_due && has(g_conf, "freq_mhz=5843"))); }        /* a stop before that saves nothing */
        end();
        CHECK(stop || (has(g_conf, "theme=Ember") && !has(g_conf, "scan_ba")));
        CHECK(there(copy) == !stop);
        f = fopen(stop ? g_conf : copy, "r");
        CHECK(f && fread(is, 1, sizeof is, f) == sizeof bad - 1 && !memcmp(is, bad, sizeof bad - 1));
        if (f) fclose(f);
        (void)unlink(copy);
    }
}

/* The storage takes its time: the command is there and the service is started before the channel is saved, and that comes, too.
 * A stop meanwhile is the last word */
static long g_sent_ms;
static void first_the_start(void) {
    struct timespec a, b;
    g_slow = 400;
    g_forks = 0;
    choose("analog", "R6", 5843);
    clock_gettime(CLOCK_MONOTONIC, &a);
    obey_step();
    clock_gettime(CLOCK_MONOTONIC, &b);
    g_sent_ms = (b.tv_sec - a.tv_sec) * 1000 + (b.tv_nsec - a.tv_nsec) / 1000000;
    CHECK(g_sent_ms < g_slow && has(g_cmd, "freq 5843") && !g_forks);
    worker_round();
    CHECK(g_forks == 1 && files_is_on(g_conf) && !has(g_conf, "mode=1") && (!there(g_cmd) || !has(g_conf, "freq_mhz=5843")));
    want("analog", "R6", 5843, 1);
    CHECK(UNTIL(has(g_status, "channel=R6")) && UNTIL(has(g_conf, "freq_mhz=5843")) && has(g_conf, "channel=5"));
    g_slow = 0;
    end();
    /* somebody else has the lock at that moment: the next round saves it */
    choose("analog", "R5", 5806);
    obey_step();
    conf_save_step();
    CHECK(!has(g_conf, "freq_mhz=5806"));       /* the service has not read its command yet */
    CHECK(unlink(g_cmd) == 0);
    int lock = files_lock(g_conf);
    CHECK(lock >= 0);
    conf_save_step();
    CHECK(!has(g_conf, "freq_mhz=5806"));
    close(lock);
    conf_save_step();
    CHECK(files_is_on(g_conf) && !has(g_conf, "mode=1") && has(g_conf, "freq_mhz=5806"));
    choose("analog", "R6", 5843);
    obey_step();
    choose(RADIO_NONE, "", 0);
    obey_step();
    conf_save_step();
    CHECK(!files_is_on(g_conf) && !has(g_conf, "mode=1") && !has(g_conf, "freq_mhz=5843"));
    end();
}

/* The save keeps the lock for longer than the service waits for it: the command is not lost, and DJI's firmware not loaded in between */
static void a_save_that_takes_long(void) {
    for (int crash = 0; crash < 2; crash++) {
        if (crash) {
            begin("R5", 5806, "channel=R5");
            want("analog", "R5", 5806, 1);
            CHECK(UNTIL(has(STATUS, "channel=R5")));
            kill_service();
            rounds(5);
        }
        g_slow = 700;
        g_forks = 0;
        choose("analog", "R5", 5806);
        CHECK(UNTIL_BY(has(g_status, "channel=R5"), 60, 250000) && g_forks == 1);
        CHECK(calls("load") == 1 && calls("stock") == 0);
        g_slow = 0;
        want("analog", "R5", 5806, 1);
        end();
        unlink("calls");
        unlink(LEFT);
    }
}

/* In the gap between the command and the save: the file says R1, with mode=1 */
static void old_word(void) { file(g_conf, "mode=1\nlocked=1\nband=R\nchannel=0\nfreq_mhz=5658\n"); }
static void gap_service_and_picture_die(void) {
    for (int lost = 0; lost < 2; lost++) {              /* 1: and the save fails for good */
        long picture = 0;
        char note[300];
        begin("R6", 5843, "channel=R6");
        old_word();
        if (lost) CHECK(rename(g_conf, "conf.kept") == 0 && mkdir(g_conf, 0700) == 0);
        choose("analog", "R5", 5806);
        obey_step(); service_step();                    /* sent, not saved */
        want("analog", "R5", 5806, 1);
        CHECK(UNTIL(has(g_status, "channel=R5")) || lost);
        if (!lost) old_word();
        CHECK(read_file("child", note, sizeof note) > 0 && sscanf(note, "%*s %ld", &picture) == 1 && picture > 1);
        unlink(g_status);
        if (picture > 1) kill((pid_t)picture, SIGKILL);         /* the picture: the service starts it again */
        for (int i = 0; i < 300 && !has(g_status, "channel=R"); i++) usleep(10000);
        CHECK(has(g_status, "channel=R5"));
        kill_service();
        for (int i = 0; i < 40; i++) { worker_round(); usleep(10000); CHECK(!has(g_status, "channel=R1")); }
        choose("analog", "R5", 5806);
        CHECK(UNTIL(has(g_status, "channel=R5")));
        want("analog", "R5", 5806, 1);
        end();
        if (lost) CHECK(rmdir(g_conf) == 0 && rename("conf.kept", g_conf) == 0);
    }
}
/* DJI's UI dies in the gap, and the picture goes on: is Home still told of it? */
static void gap_ui_dies(void) {
    int st = 1;
    file("air", "link=1\nvideo=1\nsignal_db=-60\n");
    file(g_conf, "mode=0\nlocked=1\nband=R\nchannel=0\nfreq_mhz=5658\n");
    fflush(stdout);
    pid_t p = fork();
    if (!p) { choose("analog", "R5", 5806); obey_step(); service_step(); _exit(0); }
    waitpid(p, &st, 0);
    g_seq++;
    for (int i = 0; i < 1500 && !has(g_status, "channel=R5"); i++) usleep(10000);
    want("analog", "R5", 5806, 1);
    p = fork();
    if (!p) { g_fails = 0; rounds(60); CHECK(service_runs() && has(g_status, "channel=R5")); CHECK(there(STATUS)); fflush(stdout); _exit(g_fails != 0); }
    waitpid(p, &st, 0);
    CHECK(st == 0);
    rounds(1);
    end();
}

/* A drone is in the air. The picture's program, the service, and DJI's UI with the core in it die, alone and together. Home asks again when it
 * sees the lock free (receive_test/crash.rs). The channel in the file is an old one. Each UI is a child: its statics are new */
static void ui_until_picture(void) {
    CHECK(UNTIL(service_runs()));
    want("analog", "R5", 5806, 1);
    CHECK(UNTIL(has(g_status, "channel=R5")));
    CHECK(UNTIL(has(STATUS, "channel=R5")));       /* Home is told */
    rounds(60);
    /* The status above may be the dead picture's, not seen yet: then Home is told again after SAY_EVERY_MS */
    CHECK(UNTIL(service_runs() && has(g_status, "channel=R5") && has(STATUS, "channel=R5")));
}
static void in_a_ui(void (*what)(void)) {       /* as worker() begins */
    int st = 1;
    fflush(stdout);
    const pid_t p = fork();
    if (!p) { g_fails = 0; old_mode_step(); said(radio_say_clear(SAY_PATH, RADIO_ME)); what(); fflush(stdout); _exit(g_fails != 0); }
    CHECK(p > 0 && waitpid(p, &st, 0) == p && st == 0);
}
static void ui_begins(void) { begin("R5", 5806, "channel=R5"); CHECK(UNTIL(has(STATUS, "channel=R5"))); }
static void kill_picture(void) {
    char cmd[64];
    snprintf(cmd, sizeof cmd, "pkill -KILL -P %d -f 'n[ ]R5'", (int)service_pid());
    CHECK(system(cmd) == 0);
}
static void crashes_in_the_air(void) {
    enum { PICTURE = 1, SERVICE = 2 };
    file("air", "link=1\nvideo=1\nsignal_db=-60\n");
    for (int dead = 0; dead <= (PICTURE | SERVICE); dead++) {       /* the UI is dead in each */
        in_a_ui(ui_begins);
        g_seq++;                                                    /* the child's request */
        const int loads = calls("load");
        file(g_conf, "mode=0\nlocked=1\nband=R\nchannel=0\nfreq_mhz=5658\n");
        if (dead & PICTURE) kill_picture();
        if (dead & SERVICE) { kill_service(); choose("analog", "R5", 5806); }
        in_a_ui(ui_until_picture);
        in_a_ui(ui_until_picture);                                  /* and the UI once more */
        CHECK(calls("load") == loads && !calls("stock") && !has("tunes", " R1"));
        in_a_ui(end);
        g_seq++;
        unlink("calls");
    }
}

/* Off and on; run/ is on flash, so everything of before is still there. Only Home's request starts it: its Auto-start, or its last receiver */
static void ui_starts_nothing(void) {
    rounds(60);
    CHECK(!service_runs() && !there(STATUS) && !calls("load") && !files_is_on(g_conf) && !has(g_conf, "mode=1"));
}
static void after_off_and_on(void) {
    char now[sizeof g_boot];
    in_a_ui(ui_begins);
    g_seq++;
    CHECK(there("analog.on") && files_is_on(g_conf));
    kill_service();
    file("boot", "the next power-on\n");
    file(g_radio, "another power-on");
    snprintf(now, sizeof now, "%s", g_boot);
    snprintf(g_boot, sizeof g_boot, "another-power-on");
    want("analog", "R5", 5806, 1);
    snprintf(g_boot, sizeof g_boot, "%s", now);
    unlink("calls");
    CHECK(there("analog.on") && !files_is_on(g_conf));
    in_a_ui(ui_starts_nothing);
    choose("analog", "R5", 5806);
    in_a_ui(ui_until_picture);
    CHECK(calls("load") == 1 && files_is_on(g_conf) && !has(g_conf, "mode=1"));
    in_a_ui(end);
    g_seq++;
}

/* The real worker, as it starts with DJI's UI: nobody has asked for Analog. The file is one of 0.5.0, 27 or 28 */
static pid_t a_worker(void) {
    fflush(stdout);
    const pid_t p = fork();
    if (!p) { worker(NULL); _exit(1); }
    return p;
}
static void end_worker(pid_t p) { int st; CHECK(p > 0 && kill(p, SIGKILL) == 0 && waitpid(p, &st, 0) == p); }
static void an_older_file_without_a_press(void) {
    static const char is[] = "mode=1\nlocked=1\nband=R\nchannel=4\nfreq_mhz=5806\ntheme=Ember\n";
    unlink("analog.on");
    file(g_conf, is);
    pid_t p = a_worker();
    for (int i = 0; i < 300 && has(g_conf, "mode=1"); i++) usleep(10000);
    CHECK(has(g_conf, "mode=0\nlocked=1\nband=R\nchannel=4\nfreq_mhz=5806\ntheme=Ember\n"));
    CHECK(!service_runs() && !calls("load") && !files_is_on(g_conf));
    end_worker(p);
    in_a_ui(ui_begins);                         /* and one that a receiver runs from */
    g_seq++;
    want("analog", "R5", 5806, 1);
    unlink("analog.on");
    file(g_conf, is);
    p = a_worker();
    usleep(1500000);
    CHECK(has(g_conf, "mode=1") && service_runs() && has(g_status, "channel=R5") && files_is_on(g_conf));
    end_worker(p);
    in_a_ui(end);
    g_seq++;
}

/* ---- a request that is not whole: no file handle, no id of this power-on, no file, cut short, empty, zeros, of another power-on ---- */
#define UNREAD_KINDS 7
static void unread(int kind) {
    static const char zeros[64];
    char text[512];
    const char *const path = "root/run/radio/want";
    if (kind == 0) { g_no_handle = "run/radio/want"; return; }
    if (kind == 1) { g_no_handle = "boot_id"; return; }
    if (kind == 2) { CHECK(unlink(path) == 0); return; }
    CHECK(read_file(path, text, sizeof text) > 0);
    if (kind == 3) *strstr(text, "mhz=") = 0;
    if (kind == 4) text[0] = 0;
    if (kind == 6) text[strlen("boot=")] ^= 1;
    FILE *const f = fopen(path, "w");
    CHECK(f && (kind == 5 ? fwrite(zeros, 1, sizeof zeros, f) == sizeof zeros : fputs(text, f) >= 0) && fclose(f) == 0);
}
/* The picture goes on, whatever it is, and the pilot's stop ends it (end) */
static void unread_request_ends_nothing(void) {
    for (int kind = 0; kind < UNREAD_KINDS; kind++) {
        begin("R5", 5806, "channel=R5");
        want("analog", "R5", 5806, 1);
        CHECK(UNTIL(has(STATUS, "channel=R5")));
        const pid_t service = service_pid();
        unread(kind);
        rounds(40);
        if (service_pid() != service || !has(STATUS, "channel=R5") || !files_is_on(g_conf) || calls("stock")) { CHECK(!"it goes on"); printf("  kind %d\n", kind); }
        if (kind == 3) {                        /* a crash meanwhile: the radio is kept, and Home asks once more */
            kill_service();
            rounds(20);
            CHECK(!service_runs() && there(g_radio) && !calls("stock"));
            choose("analog", "R5", 5806);
            CHECK(UNTIL(has(g_status, "channel=R5")) && calls("load") == 1);
        }
        g_no_handle = NULL;
        end();
        unlink("calls");
    }
}
/* The service hangs and its picture goes on: not ended for a request that cannot be read */
static void unread_request_of_a_hung_service(void) {
    begin("R5", 5806, "channel=R5");
    want("analog", "R5", 5806, 1);
    const pid_t service = service_pid();
    kill(service, SIGSTOP);
    for (int kind = 0; kind < UNREAD_KINDS; kind++) {
        unread(kind);
        rounds(20);
        g_no_handle = NULL;
        want("analog", "R5", 5806, 1);
    }
    CHECK(service_runs() && leftover_start(service) && !there(WHY));
    kill(service, SIGCONT);
    end();
    unlink(WHY);
}
/* DJI's UI starts anew and has never read one: what runs goes on, and nothing is started. Then it reads the request */
static void a_ui_that_goes_on(void) { const pid_t was = service_pid(); rounds(12); CHECK(was > 1 && service_pid() == was && has(g_status, "channel=R5")); }
static void a_ui_that_starts_nothing(void) { rounds(12); CHECK(!service_runs() && !calls("load")); }
static void unread_request_and_a_new_ui(void) {
    file("air", "link=1\nvideo=1\nsignal_db=-60\n");
    in_a_ui(ui_begins);
    for (int kind = 0; kind < UNREAD_KINDS; kind++) {
        want("analog", "R5", 5806, 1);
        unread(kind);
        in_a_ui(a_ui_that_goes_on);
        g_no_handle = NULL;
    }
    want("analog", "R5", 5806, 1);
    in_a_ui(a_ui_that_goes_on);
    in_a_ui(end);
    unlink("calls");
    for (int kind = 0; kind < UNREAD_KINDS; kind++) {
        choose("analog", "R5", 5806);
        unread(kind);
        in_a_ui(a_ui_that_starts_nothing);
        g_no_handle = NULL;
    }
    choose(RADIO_NONE, "", 0);
}

/* ---- another channel that cannot be had: the picture goes on, and Home hears why ---- */
static void stays(const char *why) {
    const pid_t service = service_pid();
    CHECK(UNTIL(has("root/run/radio/why", "stays=1") && has("root/run/radio/why", why)));
    unlink(STATUS);                             /* as Home does with each request */
    want("analog", "R5", 5806, 1);              /* Home goes back to it */
    CHECK(UNTIL(has(STATUS, "channel=R5")));
    rounds(20);
    CHECK(service_pid() == service && has(g_status, "channel=R5") && !calls("stock") && calls("load") == 1);
    CHECK(files_is_on(g_conf) && !there(g_cmd));
    unlink("root/run/radio/why");
}
static void refused_change(void) {
    begin("R5", 5806, "channel=R5");
    want("analog", "R5", 5806, 1);
    CHECK(UNTIL(has(STATUS, "channel=R5")));
    choose("analog", "no such", 1);
    stays("does not have this channel");
    g_no_handle = "/analog.cmd";                       /* the command cannot be written */
    choose("analog", "R1", 5658);
    rounds(1);
    CHECK(!there("root/run/radio/why"));        /* it may be busy for a moment */
    for (int i = 0; i < 40 && !there("root/run/radio/why"); i++) { usleep(100000); rounds(1); }
    g_no_handle = NULL;
    stays("Storage error");
    choose("analog", "R1", 5658);               /* and it works again */
    CHECK(UNTIL(has(g_status, "channel=R1")));
    end();
    unlink("calls");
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
    g_forks = 0;
    choose(RADIO_NONE, "", 0);
    CHECK(UNTIL(there(g_cmd) || service_runs() || g_forks));        /* it may be gone again within the round */
    rounds(60);
    CHECK(calls("stock") == 0 && radio_note_kind(g_radio) == RADIO_NOTE_OURS);
    close(lock);
    CHECK(UNTIL(calls("stock") == 1 && !service_runs() && !there(g_radio)));
    end();
    peers(0);
}

/* Somebody has the lock for `ms`, or until it is killed */
static pid_t lock_held(int ms) {
    int up[2];
    char c;
    CHECK(pipe(up) == 0);
    const pid_t p = fork();
    if (p == 0) { const int lock = files_lock(g_conf); if (lock < 0 || write(up[1], "x", 1) != 1) _exit(1); usleep((useconds_t)ms * 1000); _exit(0); }
    close(up[1]);
    CHECK(p > 0 && read(up[0], &c, 1) == 1);
    close(up[0]);
    return p;
}
static void lock_let_go(pid_t p) { kill(p, SIGKILL); waitpid(p, NULL, 0); }
static long since_ms(const struct timespec *a) {
    struct timespec b;
    clock_gettime(CLOCK_MONOTONIC, &b);
    return (b.tv_sec - a->tv_sec) * 1000 + (b.tv_nsec - a->tv_nsec) / 1000000;
}

/* The service cannot read its command, as the lock is somebody else's, who dies (0) or stays: the pilot's stop (1) or another receiver (2) acts
 * all the same, and the radio is not touched for a picture that nobody wants any more */
static void a_lock_that_is_held(void) {
    for (int crash = 0; crash < 2; crash++) for (int how = 0; how < 3; how++) {
        struct timespec a;
        if (how == 2) peers(1);
        if (crash) { begin("R5", 5806, "channel=R5"); kill_service(); rounds(9); }       /* more than the 8 in which a start is not repeated (service_step) */
        unlink("calls");
        g_forks = 0;
        choose("analog", "R5", 5806);
        obey_step();
        const pid_t holder = lock_held(60000);
        service_step();
        for (int i = 0; i < 100; i++) usleep(10000);
        CHECK(service_runs() && there(g_cmd) && g_forks == 1 && !calls("load") && !calls("stock"));
        clock_gettime(CLOCK_MONOTONIC, &a);
        if (how == 0) {
            lock_let_go(holder);
            CHECK(UNTIL(has(g_status, "channel=R5")) && since_ms(&a) < 1500 && g_forks == 1);
            CHECK(calls("load") == !crash && calls("stock") == 0);
        } else {
            choose(how == 1 ? RADIO_NONE : "another", how == 1 ? "" : "R1", how == 1 ? 0 : 5658);
            CHECK(UNTIL(!service_runs()) && since_ms(&a) < 2500 && !calls("load") && !calls("picture"));
            lock_let_go(holder);
            CHECK(UNTIL(!files_is_on(g_conf)));         /* made good without another choice */
        }
        end();
        if (how == 2) peers(0);
        unlink(LEFT);
    }
}

/* An aircraft is armed while the storage is slow: a radio that DJI has is not taken any more. The save begins only after the service's look */
static void armed_while_it_saves(void) {
    g_slow = 700;
    g_arms = 1;
    choose("analog", "R5", 5806);
    for (int i = 0; i < 300 && !g_flies; i++) { worker_round(); usleep(10000); }
    CHECK(g_flies && !g_loads_armed);
    g_slow = 0;
    g_flies = 0;
    rounds(30);
    end();
}

/* Another channel is chosen beside Home (the Backpack, the quick bar) while the service has not read Home's yet: the newer one is on, and stays saved */
/* What the quick bar and the list do for a tune: the command first, then the conf (quickbar.c, channels.c) */
static void r5_is_sent(void) { CHECK(cmd_append(g_cmd, "set-mode analog band R ch 5 freq 5806") == 0); }
static void r5_is_saved(void) {
    static const char *const kv[][2] = { { "band", "R" }, { "channel", "4" }, { "freq_mhz", "5806" }, { "locked", "1" } };
    const int lock = files_lock(g_conf);
    CHECK(lock >= 0 && conf_set_all(g_conf, kv, 4) == 0);
    close(lock);
}
static void home_sends_r1(void) {
    choose("analog", "R1", 5658);
    obey_step();
    CHECK(g_save_due && has(g_conf, "freq_mhz=5806"));
}
static void service_reads(void) {       /* and no round of ours meanwhile */
    for (int i = 0; i < 1500 && there(g_cmd); i++) usleep(10000);
    CHECK(!there(g_cmd));
}
/* The pilot's last choice is saved and shown, also when it is the channel that the conf still has. Each case by the order of its steps */
static void back_to_the_old_one(void) {
    enum { UNREAD, READ, NOT_IN_THE_CONF_YET, HOME_TWICE, HOME_LAST, SEARCHED, OTHER_LINE, NO_NOTE, CASES };
    char note[256], room[264];
    files_now(g_conf, "analog.home", note, sizeof note);
    snprintf(room, sizeof room, "%s.tmp", note);
    for (int k = 0; k < CASES; k++) {
        const int home = k == HOME_LAST || k == SEARCHED || k == OTHER_LINE || k == NO_NOTE, before = g_fails;
        begin("R5", 5806, "channel=R5");
        CHECK(UNTIL(has(g_conf, "freq_mhz=5806") && !g_save_due && has(STATUS, "channel=R5")));
        const pid_t p = service_pid();
        CHECK(p > 1);
        if (p <= 1) return;
        if (k == NO_NOTE) { unlink(note); CHECK(mkdir(room, 0755) == 0); }        /* as with no room for it */
        if (k != READ) { kill(p, SIGSTOP); for (int i = 0; i < 1000 && !is_stopped(p); i++) usleep(1000); }
        if (k == HOME_LAST) { r5_is_sent(); r5_is_saved(); }
        home_sends_r1();
        if (k == READ) service_reads();
        if (k == UNREAD || k == READ) { r5_is_sent(); r5_is_saved(); }
        if (k == NOT_IN_THE_CONF_YET) r5_is_sent();
        if (k == HOME_TWICE) { choose("analog", "R5", 5806); obey_step(); }
        if (k == SEARCHED) CHECK(cmd_append(g_cmd, "search all") == 0);
        if (k == OTHER_LINE) {
            static const char *const kv[][2] = { { "scan_bands", "1" } };
            const int lock = files_lock(g_conf);
            CHECK(lock >= 0 && conf_set_all(g_conf, kv, 1) == 0);
            close(lock);
        }
        kill(p, SIGCONT);
        service_reads();
        conf_save_step();               /* the next round's save */
        CHECK(!g_save_due && !g_unsaved);
        if (k == NOT_IN_THE_CONF_YET) { CHECK(has(g_conf, "freq_mhz=5806")); r5_is_saved(); }
        CHECK(has(g_conf, home ? "freq_mhz=5658" : "freq_mhz=5806") && has(g_conf, home ? "channel=0" : "channel=4") && files_is_on(g_conf));
        if (k != SEARCHED) {
            const char *const ch = home ? "channel=R1" : "channel=R5";
            CHECK(UNTIL(has(g_status, ch) && has(STATUS, ch)));
            rounds(30);
            CHECK(has(g_status, ch) && has(STATUS, ch) && has(g_conf, home ? "freq_mhz=5658" : "freq_mhz=5806"));
        }
        if (k == NO_NOTE) CHECK(rmdir(room) == 0);
        end();
        if (g_fails != before) printf("back_to_the_old_one case %d: %d failed\n", k, g_fails - before);
    }
}
/* Another one saves its channel while Home waits for the lock: Home's line comes after it, so Home's is the last choice */
static void home_waits_for_the_backpack(void) {
    static const char *const kv[][2] = { { "band", "R" }, { "channel", "6" }, { "freq_mhz", "5880" }, { "locked", "1" } };
    char note[256];
    int ready[2], failed = 1;
    char c;
    files_now(g_conf, HOME_NOW_FILE, note, sizeof note);
    begin("R5", 5806, "channel=R5");
    CHECK(UNTIL(has(g_conf, "freq_mhz=5806") && !g_save_due && has(STATUS, "channel=R5")));
    CHECK(pipe(ready) == 0);
    const pid_t backpack = fork();
    if (backpack == 0) {
        const int lock = files_lock(g_conf);
        const int held = lock >= 0 && write(ready[1], "1", 1) == 1;
        usleep(200000);                 /* the storage */
        const int saved = held && conf_set_all(g_conf, kv, 4) == 0;
        home_not_last(note);
        const int fd = open(g_cmd, O_WRONLY | O_APPEND | O_CREAT, 0644);
        _exit(saved && dprintf(fd, "set-mode analog band R ch 7 freq 5880\n") > 0 ? 0 : 1);
    }
    CHECK(backpack > 0 && read(ready[0], &c, 1) == 1);
    choose("analog", "R1", 5658);
    obey_step();
    CHECK(waitpid(backpack, &failed, 0) == backpack && failed == 0);
    close(ready[0]);
    close(ready[1]);
    CHECK(UNTIL(has(g_status, "channel=R1") && has(STATUS, "channel=R1") && !g_save_due));
    rounds(30);
    CHECK(has(STATUS, "channel=R1") && has(g_conf, "freq_mhz=5658") && has(g_conf, "channel=0") && files_is_on(g_conf));
    end();
}
static void a_newer_choice_while_it_waits(void) {
    static const char *const kv[][2] = { { "band", "R" }, { "channel", "6" }, { "freq_mhz", "5880" }, { "locked", "1" } };
    begin("R5", 5806, "channel=R5");
    CHECK(UNTIL(has(g_conf, "freq_mhz=5806")));
    end();
    choose("analog", "R1", 5658);
    obey_step();
    conf_save_step();
    CHECK(there(g_cmd) && cmd_append(g_cmd, "set-mode analog band R ch 7 freq 5880") == 0);
    const int lock = files_lock(g_conf);
    CHECK(lock >= 0 && conf_set_all(g_conf, kv, 4) == 0);
    close(lock);
    CHECK(UNTIL(has(g_status, "channel=R7") && !g_save_due));
    rounds(12);
    CHECK(has(g_conf, "freq_mhz=5880") && has(g_conf, "channel=6") && files_is_on(g_conf) && !g_unsaved);
    end();
    begin("R1", 5658, "channel=R1");            /* chosen after that one: saved */
    CHECK(UNTIL(has(g_conf, "freq_mhz=5658") && has(g_conf, "channel=0")));
    end();
}

int main(int argc, char **argv) {
    char dir[] = "/tmp/tg-obey-XXXXXX", c[100];
    if (argc != 2 || !mkdtemp(dir) || chdir(dir) != 0) return 2;
    if (mkdir("root", 0700) || mkdir("root/home", 0700) || mkdir("root/run", 0700) || mkdir("root/run/radio", 0700)) return 2;
    setenv("OBEY_DIR", dir, 1);
    radio_boot_id(RADIO_BOOT_ID, g_boot, sizeof g_boot);
    file("boot", "this power-on\n");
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
    snprintf(g_view, sizeof g_view, "%s/analog_view-obey_service", dir);        /* the name by which it is asked to end */
    CHECK(symlink(argv[1], g_view) == 0);
    static void (*const tests[])(void) = {
        an_older_file_without_a_press, crashes_in_the_air, unread_request_and_a_new_ui, after_off_and_on, nothing_by_itself, gap_ui_dies,        /* first: a UI that starts knows nothing */
        what_it_says, its_time, when_it_is_written, texts, picture_and_stop, another_channel_keeps_the_radio, scan_then_channel,
        a_killed_scan_is_no_picture, scan_then_nothing, stopped_while_it_starts, killed_service, ended_with_the_ui, killed_service_asked_again, killed_service_of_a_hung_picture, hung_service_is_ended, killed_while_changing,
        killed_service_without_a_home_screen,
        killed_picture, radio_that_does_not_load, service_that_cannot_start, files_that_cannot_be_written, refused,
        goes_straight_to_the_next, nobody_comes, takes_it_from_another_one, another_one_has_the_radio, the_way_back_beside_another_one,
        quick_bar_and_home_agree, aircraft_chosen_in_djis_list, records, links, unread_request_ends_nothing, refused_change, unread_request_of_a_hung_service, conf_not_saved, conf_damaged, first_the_start, a_save_that_takes_long, a_lock_that_is_held, a_newer_choice_while_it_waits, back_to_the_old_one, home_waits_for_the_backpack, armed_while_it_saves, gap_service_and_picture_die,
    };
    for (size_t i = 0; i < sizeof tests / sizeof *tests; i++) { unlink("calls"); tests[i](); }
    CHECK(g_conf_moves > 5 && g_conf_unsafe == 0 && !g_name_waits);
    snprintf(c, sizeof c, "rm -rf %s", dir);
    CHECK(chdir("/") == 0 && system(c) == 0);
    printf("obey: %d checks, %d failed\n", g_checks, g_fails);
    return g_fails != 0;
}
