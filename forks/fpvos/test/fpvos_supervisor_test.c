/*
 * fpvos_supervisor_test.c — cmd_session() with a stand-in for the receiver and the radio (Linux only: /proc/self/exe).
 *
 * This program is also the receiver: started as `join --session ...` it takes the next step of $TEST_STEPS, one letter
 * per start: L the air unit is lost, C crash, R the radio does not start, S run until SIGTERM, V the same with video, W no 1080p,
 * M the air unit was told to go to CH 24, N nothing heard. Cut off for heat, which it notes itself (fpvos_hot_note()), and then: H runs until
 * SIGTERM, K crash, X hangs, E another setting, A the stream broke, D the screen is in use, G it has cooled down and runs until SIGTERM.
 *
 * Built with a RADIO_ROOT of its own (and TEST_HOME) it is the session under a home screen: test_home(), and its looks for the
 * paired air unit: test_look(). Started as `probe --session ...` it is the one that listens: listener().
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#define _GNU_SOURCE
#undef NDEBUG
#include <assert.h>
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>

#include "fpvos_channels.h"
#include "fpvos_goggles_heat.h"
#include "fpvos_session.h"
#include "fpvos_view_internal.h"
#include "tg_fpvos_contract.h"

volatile sig_atomic_t g_stop;
static void on_signal(int s) { (void)s; g_stop = 1; }
const char *fpvos_run_root(void) { return getenv("TG_RUN_ROOT"); }

static void note(char c) {
    char p[200];
    snprintf(p, sizeof p, "%s/events", fpvos_run_root());
    const int fd = open(p, O_WRONLY | O_CREAT | O_APPEND, 0644);
    assert(fd >= 0 && write(fd, &c, 1) == 1);
    close(fd);
}

static const char *events(void) {
    static char b[200];
    char p[200];
    snprintf(p, sizeof p, "%s/events", fpvos_run_root());
    const int fd = open(p, O_RDONLY);
    const ssize_t n = fd >= 0 ? read(fd, b, sizeof b - 1) : 0;
    if (fd >= 0) close(fd);
    b[n > 0 ? n : 0] = 0;
    return b;
}

/* the radio: l loaded, s stock again */
int s2_radio_load_volatile(const s2_load_plan *p, const volatile int *stop) { (void)p; (void)stop; note('l'); return 0; }
int s2_radio_stock(int wait) { (void)wait; note('s'); return 0; }
int s2_radio_rest(void) { return -1; }

/* A hot one, and none since that had a link */
static int hot_before(const char *steps, size_t n) {
    int hot = getenv("TEST_HOT") != NULL; /* the session before this one left it */
    for (size_t i = 0; i < n && steps[i]; i++) hot = strchr("THKXEAD", steps[i]) || (hot && !strchr("LMW", steps[i]));
    return hot;
}

static int receiver(void) {
    const char *steps = getenv("TEST_STEPS"), *e = events();
    size_t n = 0;
    for (; *e; e++) n += *e == 'l';
    const char step = n < strlen(steps) ? steps[n] : 'S';
    note(getenv("TEST_BIND") ? 'b' : 'j');
    if (!getenv(FPVOS_WAS_HOT_ENV) != !hot_before(steps, n)) { note('!'); abort(); } /* told of the heat, or not */
    if (step == 'R') return FPVOS_END_RADIO;
    assert(fpvos_radio_load(NULL, &g_stop) == 0);
    if (strchr("HKXEADG", step)) assert(fpvos_hot_note(1) == 0);
    if (step == 'G') assert(fpvos_hot_note(0) == 0);
    if (step == 'X') { signal(SIGTERM, SIG_IGN); for (;;) usleep(1000000); }
    if (step == 'C' || step == 'K') { signal(SIGSEGV, SIG_DFL); raise(SIGSEGV); }
    if (step == 'V') {
        fpvos_session_status_on();
        while (!g_stop) { (void)fpvos_session_picture(atoi(getenv("TEST_ON")), 1, 3); usleep(1000); }
        fpvos_session_picture_ended();
    }
    while (strchr("SHG", step) && !g_stop) usleep(1000);
    assert(fpvos_radio_stock() == 0);
    if (step == 'E') return FPVOS_END_SETTING;
    if (step == 'A') return FPVOS_END_STREAM;
    if (step == 'D') return FPVOS_END_SCREEN;
    if (step == 'M') {
        char to[200];
        assert(fpvos_run_file(to, sizeof to, TG_FPVOS_CHANNEL_FILE) == 0);
        fpvos_ch_note(to, 24);
        return FPVOS_END_LOST;
    }
    if (step == 'N') return FPVOS_END_NO_AIR_UNIT;
    if (step == 'T') return FPVOS_END_HOT;
    return step == 'L' ? FPVOS_END_LOST : step == 'W' ? FPVOS_END_NO_MODE : FPVOS_END_STOPPED;
}

static int has(const char *name) {
    char p[200];
    return fpvos_run_file(p, sizeof p, name) == 0 && access(p, F_OK) == 0;
}

static int locked(void) {
    char p[200];
    return fpvos_run_file(p, sizeof p, TG_FPVOS_LOCK_FILE) == 0 && fpvos_lock_held(p);
}

static int g_pair, g_old_note;
static pid_t start(const char *steps) {
    char p[200];
    snprintf(p, sizeof p, "%s/events", fpvos_run_root());
    unlink(p);
    setenv("TEST_STEPS", steps, 1);
    if (has("hot") && !g_old_note) setenv("TEST_HOT", "1", 1); else unsetenv("TEST_HOT");
    const pid_t pid = fork();
    if (pid == 0) {
        char *av[] = { (char *)"x", (char *)"session", (char *)"--pair", NULL };
        _exit(cmd_session(g_pair ? 3 : 2, av));
    }
    return pid;
}

static void until(const char *want) {
    for (int i = 0; i < 500 && strcmp(events(), want); i++) usleep(10000);
    if (strcmp(events(), want)) { fprintf(stderr, "events %s, not %s\n", events(), want); abort(); }
}

static int end(pid_t pid) {
    int st;
    assert(waitpid(pid, &st, 0) == pid && WIFEXITED(st));
    return WEXITSTATUS(st);
}

static void until_hot(int hot) {
    for (int i = 0; i < 500 && has("hot") != hot; i++) usleep(10000);
    assert(has("hot") == hot);
}

#ifdef TEST_HOME
#include "fpvos_home.h"
#include "tg_dji.h"

static void want(const char *source, const char *channel) {
    static unsigned seq;
    char boot[64];
    radio_want w = { .seq = ++seq, .mhz = 1 };
    snprintf(w.source, sizeof w.source, "%s", source);
    snprintf(w.channel, sizeof w.channel, "%s", channel);
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    assert(boot[0] && radio_want_store(RADIO_ROOT "/" RADIO_WANT_FILE, boot, &w) == 0);
}

#define STATUS RADIO_ROOT "/run/" FPVOS_HOME_STATUS
static const char *said(void) {
    static char b[256];
    if (radio_read(STATUS, b, sizeof b) <= 0) return "";
    char *at = strstr(b, "\nat="); /* the time it was said: always there, always the last line */
    if (at) at[1] = 0; else strcpy(b, "without at=");
    return b;
}
static void says(const char *text) {
    for (int i = 0; i < 500 && strcmp(said(), text); i++) usleep(10000);
    if (strcmp(said(), text)) { fprintf(stderr, "status %s, not %s\n", said(), text); abort(); }
}
static void put(const char *name) {
    char p[200];
    assert(fpvos_run_file(p, sizeof p, name) == 0);
    close(open(p, O_WRONLY | O_CREAT, 0644));
}

#include "fpvos_probe.h"

/* $TEST_STEPS: H the air unit is heard, W listens until SIGTERM, X hangs, C crashes with our firmware on the radio, Q before that */
static int listener(char **argv) {
    const char step = *getenv("TEST_STEPS");
    const unsigned seq = (unsigned)atoi(argv[5] + 6);
    const fpvos_probe_ear ear = { .air = { 0xa1, 0xb2, 0xc3, 0xd4 }, .at_ms = 1 };
    assert(!strcmp(argv[2], "--session") && !strcmp(argv[4], getenv("TEST_CHANNEL")) && fpvos_radio_claimed());
    if (step == 'Q') return 1;
    assert(fpvos_radio_load(NULL, &g_stop) == 0);
    if (step == 'C') { signal(SIGSEGV, SIG_DFL); raise(SIGSEGV); }
    if (step == 'X') { signal(SIGTERM, SIG_IGN); for (;;) usleep(1000000); }
    while (step == 'W' && !g_stop) usleep(1000);
    assert(fpvos_look_answer(seq, step == 'H' ? FPVOS_PROBE_OK : FPVOS_PROBE_STOPPED, &ear, 15, 5839, 81, 900) == 0);
    assert(fpvos_radio_stock() == 0);
    return 0;
}

static void dji(int linked, int lost) {
    char t[160], boot[64];
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    snprintf(t, sizeof t, "boot=%s\npid=%d\nlinked=%d\narmed=-1\nlost=%d\n", boot, (int)getpid(), linked, lost);
    assert(tg_dji_stamp(t, sizeof t, tg_dji_now_ms()) == 0);
    assert(radio_text_store(RADIO_ROOT "/run/radio/dji", t) == 0);
}

static int64_t ms_now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

/* The answer is for the last request, has this end, and names an air unit or not; the radio is DJI's and free */
static void looked(const char *how, int named) {
    char b[FPVOS_PROBE_TEXT], first[128], boot[64];
    const radio_want w = radio_wanted_now();
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    assert(radio_read(RADIO_ROOT "/run/radio/seen", b, sizeof b) > 0);
    snprintf(first, sizeof first, "boot=%s seq=%u source=fpvos\n", boot, w.seq);
    if ((!strcmp(w.source, "fpvos") && strncmp(b, first, strlen(first))) || !strstr(b, how) || !strstr(b, "seen id=a1b2c3d4 ") != !named) { fprintf(stderr, "said %s\n", b); abort(); }
    assert(!locked() && !has(TG_FPVOS_RADIO_FILE) && !*said());
}

static int has_text(const char *name, const char *text) {
    char p[200], b[4096];
    return fpvos_run_file(p, sizeof p, name) == 0 && radio_read(p, b, sizeof b) > 0 && strstr(b, text) != NULL;
}

static void test_look(void) {
    char p[200];
    dji(0, 0);
    assert(unlink(RADIO_ROOT "/" TG_FPVOS_CONF_FILE) == 0 || errno == ENOENT);
    assert(fpvos_run_file(p, sizeof p, TG_FPVOS_LOG_FILE) == 0 && radio_text_store(p, "what the last session said\n") == 0);
    (void)unlink(RADIO_ROOT "/" RADIO_WHY_FILE);
    if (fpvos_run_file(p, sizeof p, "status") == 0) (void)unlink(p);

    want("fpvos", RADIO_PROBE);
    setenv("TEST_CHANNEL", "--channel=15", 1);
    pid_t pid = start("H");
    assert(end(pid) == 0 && !strcmp(events(), "ls"));
    looked("\nend=ok ", 1);
    assert(!has("status") && access(RADIO_ROOT "/" TG_FPVOS_CONF_FILE, F_OK) != 0 && access(RADIO_ROOT "/" RADIO_WHY_FILE, F_OK) != 0); /* it says and saves nothing else */
    assert(has_text(TG_FPVOS_LOG_FILE, "what the last session said\n") && has_text(TG_FPVOS_LOG_FILE, "look: ended\n") && !has_text(TG_FPVOS_LOG_FILE, "a1b2c3d4"));

    pid = start("W"); /* the user starts a receiver meanwhile */
    until("l");
    int64_t t0 = ms_now();
    want(RADIO_NONE, "");
    assert(end(pid) == 0 && ms_now() - t0 < 500 && !strcmp(events(), "ls"));
    looked("\nend=stopped ", 0);
    want("fpvos", RADIO_PROBE);
    pid = start("W"); /* the same, told by the preload */
    until("l");
    put(TG_FPVOS_LEAVE_FILE);
    assert(end(pid) == 0 && !strcmp(events(), "ls"));
    looked("\nend=stopped ", 0);
    assert(access(RADIO_ROOT "/" RADIO_LEFT_FILE, F_OK) != 0);

    pid = start("C"); /* it crashes: never an answer of an earlier look */
    assert(end(pid) == 0 && !strcmp(events(), "ls"));
    looked("\nend=failed ", 0);
    pid = start("Q");
    assert(end(pid) == 0 && !strcmp(events(), ""));
    looked("\nend=failed ", 0);

    t0 = ms_now(); /* it hangs and does not hear SIGTERM either: killed, and the radio is put back */
    pid = start("X");
    assert(end(pid) == 0 && !strcmp(events(), "ls") && ms_now() - t0 >= FPVOS_LOOK_KILL_MS && ms_now() - t0 < FPVOS_LOOK_KILL_MS + 1000);
    looked("\nend=failed ", 0);
    dji(0, 0); /* said again, as by a living UI */
    pid = start("X"); /* the same when it was told to stop */
    until("l");
    t0 = ms_now();
    kill(pid, SIGTERM);
    assert(end(pid) == 0 && !strcmp(events(), "ls") && ms_now() - t0 < FPVOS_LOOK_QUIT_MS + 1000);
    looked("\nend=stopped ", 0);

    dji(0, 0);
    pid = start("W"); /* we are killed: the listener gives the radio back itself */
    until("l");
    kill(pid, SIGKILL);
    int st;
    assert(waitpid(pid, &st, 0) == pid);
    for (int i = 0; i < 500 && locked(); i++) usleep(10000);
    assert(!strcmp(events(), "ls"));
    looked("\nend=stopped ", 0);

    static const struct { int linked, lost; const char *why; } NO[] = { { 1, 0, "drone connected" }, { 0, 2, "connection lost" }, { -1, 0, "status unknown" } };
    for (size_t i = 0; i < sizeof NO / sizeof *NO; i++) {
        char why[256];
        dji(NO[i].linked, NO[i].lost);
        want("fpvos", RADIO_PROBE);
        pid = start("H"); /* the radio is not touched */
        assert(end(pid) == 1 && !strcmp(events(), ""));
        looked("\nend=failed ", 0);
        assert(radio_read(RADIO_ROOT "/" RADIO_WHY_FILE, why, sizeof why) > 0 && strstr(why, NO[i].why));
    }
    /* The same with a note that our firmware is on the radio: of an earlier power-on, empty (the battery came off before it was on
     * flash), and even of this one, which is the preload's to see to. A refused look never resets DJI's radio */
    char radio[200], boot[64], note_text[72];
    assert(fpvos_run_file(radio, sizeof radio, TG_FPVOS_RADIO_FILE) == 0);
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    snprintf(note_text, sizeof note_text, "%s\n", boot);
    const char *const NOTES[] = { "00000000-0000-0000-0000-000000000000\n", "", note_text };
    for (int i = 0; i < 3; i++) {
        dji(1, 0);
        assert(radio_text_store(radio, NOTES[i]) == 0);
        want("fpvos", RADIO_PROBE);
        pid = start("H");
        assert(end(pid) == 1 && !strcmp(events(), ""));
        dji(0, 0);
        if (i == 2) {                   /* the radio is still ours after a killed session: no look, the preload puts it back */
            pid = start("H");
            assert(end(pid) == 1 && !strcmp(events(), ""));
            break;
        }
        /* allowed, but the listener ends before it touches the radio: an old note is not believed */
        pid = start("Q");
        assert(end(pid) == 0 && !strcmp(events(), ""));
        want("fpvos", "CH 15");
        pid = start("RRRR");            /* a receiver that does not get as far as the radio */
        assert(end(pid) == 1 && !strcmp(events(), "jjjj"));
        (void)unlink(RADIO_ROOT "/" RADIO_WHY_FILE);
        if (fpvos_run_file(p, sizeof p, "status") == 0) (void)unlink(p);
    }
    assert(unlink(radio) == 0);

    put(TG_FPVOS_FLYING_FILE);
    want("fpvos", RADIO_PROBE);
    pid = start("H");
    assert(end(pid) == 1 && !strcmp(events(), "") && !has("status"));
    if (fpvos_run_file(p, sizeof p, TG_FPVOS_FLYING_FILE) == 0) (void)unlink(p);
}

static int test_home(void) {
    assert(system("rm -rf '" RADIO_ROOT "' && mkdir -p '" RADIO_HOME_DIR "' '" RADIO_ROOT "/run/radio' '" RADIO_ROOT "/run/fpvos'") == 0);
    setenv("TG_RUN_ROOT", RADIO_ROOT "/run", 1);
    setenv("TG_DATA_DIR", RADIO_ROOT, 1);
    setenv("TEST_ON", "15", 1);

    want("fpvos", "CH 15");
    pid_t pid = start("SV"); /* another channel while it runs: another receiver, and the radio is never let go */
    until("jl");
    says("source=fpvos\nchannel=CH 15\nmhz=5839\nvideo=0\n");
    setenv("TEST_CHANNEL", "", 1);
    want("fpvos", "CH 9"); /* not one of ours: goes on */
    usleep(300000);
    assert(!strcmp(events(), "jl") && locked());
    want("fpvos", "CH 24");
    for (int i = 0; i < 500 && strcmp(events(), "jlsjl"); i++) { assert(locked()); usleep(1000); }
    until("jlsjl");
    char p[200], b[64];
    snprintf(p, sizeof p, "%s/last", fpvos_run_root());
    for (int i = 0; i < 100 && (radio_read(p, b, sizeof b) < 0 || strcmp(b, "--channel=24")); i++) usleep(10000);
    assert(!strcmp(b, "--channel=24"));
    assert(radio_read(RADIO_ROOT "/" TG_FPVOS_CONF_FILE, b, sizeof b) > 0 && !strcmp(b, "channel=24\n"));
    assert(strstr(said(), "source=fpvos\n"));
    put(TG_FPVOS_LEAVE_FILE);
    assert(end(pid) == 0 && !strcmp(events(), "jlsjls") && !*said());
    char b2[96];
    assert(radio_read(RADIO_ROOT "/" RADIO_LEFT_FILE, b2, sizeof b2) > 0 && !strncmp(b2, "fpvos", 5)); /* meant: not brought back */
    unlink(RADIO_ROOT "/" RADIO_LEFT_FILE);

    want("fpvos", "CH 15");
    assert(unlink(RADIO_ROOT "/" TG_FPVOS_CONF_FILE) == 0);
    put(TG_FPVOS_PAIR_FILE); /* an old one does not count */
    pid = start("VSL"); /* video, then pairing in the same session */
    says("source=fpvos\nchannel=CH 15\nmhz=5839\nvideo=1\nsignal=3\n");
    assert(!strcmp(events(), "jl"));
    put(TG_FPVOS_PAIR_FILE);
    until("jlsbl");
    says("source=fpvos\nchannel=CH 15\nmhz=5839\nvideo=0\n");
    assert(locked());
    put(TG_FPVOS_LEAVE_FILE);
    assert(end(pid) == 0 && !*said() && !locked());
    assert(unlink(RADIO_ROOT "/" RADIO_LEFT_FILE) == 0);

    want("fpvos", "CH 15");
    pid = start("TS"); /* another channel while the goggles cool down: the next receiver is on it at once */
    until("jls");
    want("fpvos", "CH 24");
    usleep(4000000);
    until("jlsjl");
    for (int i = 0; i < 100 && (radio_read(p, b, sizeof b) < 0 || strcmp(b, "--channel=24")); i++) usleep(10000);
    assert(!strcmp(b, "--channel=24"));
    usleep(300000);
    assert(!strcmp(events(), "jlsjl"));
    put(TG_FPVOS_LEAVE_FILE);
    assert(end(pid) == 0);
    unlink(RADIO_ROOT "/" RADIO_LEFT_FILE);
    unlink(RADIO_ROOT "/" TG_FPVOS_CONF_FILE);
    want("fpvos", "CH 15");

    until_hot(1);
    assert(fpvos_hot_note(0) == 0);
    (void)unlink(RADIO_ROOT "/" RADIO_WHY_FILE);
    pid = start("HLGS"); /* another channel while the radio core has it cut off: the next receiver is told */
    until("jl");
    until_hot(1);
    want("fpvos", "CH 24");
    until("jlsjlsjl"); /* and the one after it, which had a link in between, is not */
    until_hot(0);
    want("fpvos", "CH 15"); /* nor after one that cooled down by itself */
    until("jlsjlsjlsjl");
    assert(!has("hot") && access(RADIO_ROOT "/" RADIO_WHY_FILE, F_OK) != 0); /* the pilot chose a channel: that is no failure */
    put(TG_FPVOS_LEAVE_FILE);
    assert(end(pid) == 0);
    unlink(RADIO_ROOT "/" RADIO_LEFT_FILE);
    pid = start("H"); /* the pilot leaves fpvOS while it is cut off */
    until("jl");
    until_hot(1);
    put(TG_FPVOS_LEAVE_FILE);
    assert(end(pid) == 0 && !strcmp(events(), "jls") && access(RADIO_ROOT "/" RADIO_WHY_FILE, F_OK) != 0);
    unlink(RADIO_ROOT "/" RADIO_LEFT_FILE);
    until_hot(1);
    unlink(RADIO_ROOT "/" TG_FPVOS_CONF_FILE);

    pid = start("CCCC"); /* gives up: nothing is said of a picture any more, and the lock is free, which the home screen sees */
    assert(end(pid) == 1 && !*said() && !locked() && has("status"));
    assert(access(RADIO_ROOT "/" RADIO_LEFT_FILE, F_OK) != 0); /* not meant, and it says why */
    char why[256];
    assert(radio_read(RADIO_ROOT "/" RADIO_WHY_FILE, why, sizeof why) > 0 && strstr(why, "source=fpvos\n") && strstr(why, "\nwhy="));

    want(RADIO_NONE, ""); /* taken back before it began: the radio is not touched */
    pid = start("S");
    assert(end(pid) == 0 && !*events() && !*said());
    want("fpvos", "CH 15");

    pid = start("V"); /* the supervisor is killed: the receiver takes the word back itself */
    says("source=fpvos\nchannel=CH 15\nmhz=5839\nvideo=1\nsignal=3\n");
    kill(pid, SIGKILL);
    int st;
    assert(waitpid(pid, &st, 0) == pid);
    for (int i = 0; i < 500 && locked(); i++) usleep(10000);
    assert(!locked() && !*said() && !has(TG_FPVOS_RADIO_FILE));
    test_look();

    assert(system("rm -rf '" RADIO_ROOT "'") == 0);
    printf("fpvos_supervisor_test, home screen: OK\n");
    return 0;
}
#endif

#ifndef TEST_HOME
/* The main chip's monitor: whether it runs, its hottest place in 0.001 C */
static void soc(int runs, int hottest) {
    const struct { const char *name; int v; } FILES[] = { { "start", runs }, { "temp0", 41000 }, { "temp3", hottest } };
    for (int i = 0; i < 3; i++) {
        char p[200];
        snprintf(p, sizeof p, "%s/%s", FPVOS_SOC_DIR, FILES[i].name);
        FILE *f = fopen(p, "w");
        assert(f && fprintf(f, "%d\n", FILES[i].v) > 0 && fclose(f) == 0);
    }
}

/* The second stop: no receiver at all while the main chip is as hot as this */
static void test_soc(void) {
    assert(system("rm -rf '" FPVOS_SOC_DIR "' && mkdir -p '" FPVOS_SOC_DIR "'") == 0);
    soc(1, FPVOS_SOC_START_MC);
    pid_t pid = start("LS");
    usleep(1000000);
    assert(!strcmp(events(), "") && locked() && has("status")); /* waits, and says so */
    soc(1, FPVOS_SOC_START_MC - 1);
    until("jlsjl");                     /* cool enough: at once, and after a loss too */
    soc(1, FPVOS_SOC_STOP_MC);          /* one that runs is not ended from here: it looks for itself */
    usleep(500000);
    assert(!strcmp(events(), "jlsjl"));
    kill(pid, SIGTERM);
    assert(end(pid) == 0);

    pid = start("S");                   /* the user ends it while it waits */
    usleep(300000);
    kill(pid, SIGTERM);
    assert(end(pid) == 0 && !strcmp(events(), "") && !locked());

    soc(0, FPVOS_SOC_STOP_MC);          /* a monitor that is stopped keeps its last values: it is not waited for, the radio core has its own */
    pid = start("S");
    until("jl");
    kill(pid, SIGTERM);
    assert(end(pid) == 0);
    assert(system("rm -rf '" FPVOS_SOC_DIR "'") == 0);
}

/* Every way out of "cut off" that is not FPVOS_END_HOT: whoever comes next is told ('!' in the events if not), until one had a link */
static void told_next(void) {
    until_hot(1);
    const pid_t pid = start("LS");
    until("jlsjl");
    assert(!has("hot"));
    kill(pid, SIGTERM);
    assert(end(pid) == 0);
}

static void test_cut_off(void) {
    pid_t pid = start("KLELALS"); /* it crashes; another setting; the stream breaks */
    until("jljlsjlsjlsjlsjlsjl");
    until_hot(0);
    kill(pid, SIGTERM);
    assert(end(pid) == 0);

    pid = start("H"); /* the user ends it */
    until("jl");
    until_hot(1);
    kill(pid, SIGTERM);
    assert(end(pid) == 0 && !strcmp(events(), "jls"));
    told_next();

    pid = start("X"); /* the same, but it hangs and is killed */
    until("jl");
    until_hot(1);
    kill(pid, SIGTERM);
    assert(end(pid) == 0 && !strcmp(events(), "jls"));
    told_next();

    pid = start("D"); /* it ends the session */
    assert(end(pid) == 1 && !strcmp(events(), "jls"));
    told_next();

    pid = start("H"); /* the supervisor is killed */
    until("jl");
    until_hot(1);
    kill(pid, SIGKILL);
    int st;
    assert(waitpid(pid, &st, 0) == pid);
    for (int i = 0; i < 500 && locked(); i++) usleep(10000);
    assert(!locked());
    told_next();

    pid = start("G"); /* it has cooled down and sent again: nothing to tell */
    until("jl");
    until_hot(0);
    kill(pid, SIGTERM);
    assert(end(pid) == 0 && !has("hot"));
}
#endif

int main(int argc, char **argv) {
    signal(SIGTERM, on_signal);
    if (argc > 1 && !strcmp(argv[1], "join")) {
#ifdef TEST_HOME
        char p[200];
        snprintf(p, sizeof p, "%s/last", fpvos_run_root());
        const int fd = open(p, O_WRONLY | O_CREAT | O_TRUNC, 0644);
        assert(fd >= 0 && write(fd, argv[4], strlen(argv[4])) == (ssize_t)strlen(argv[4]));
        close(fd);
#endif
        assert(!strcmp(argv[2], "--session"));
        if (!strcmp(argv[argc - 1], "--bind")) setenv("TEST_BIND", "1", 1);
        int asks = 0;
        for (int i = 3; i < argc; i++) asks |= !strncmp(argv[i], "--video=", 8);
#ifdef TEST_HOME
        assert(!asks && !has(TG_FPVOS_CHANNEL_FILE)); /* the home screen has the channel, "VTX control" or not, and no mode was chosen */
#else
        if (!fpvos_setting_control()) { /* as delivered: the chosen channel each time, and the video as it comes */
            const char *want = getenv("TEST_BIND") ? "--channel=15" : getenv("TEST_CHANNEL"); /* an air unit in pairing mode is there */
            assert(!asks && !strcmp(argv[4], want) && !has(TG_FPVOS_CHANNEL_FILE));
            return receiver();
        }
        /* The mode that was chosen is asked for until the air unit was found not to send it */
        int full = 0, starts = 0;
        for (int i = 3; i < argc; i++) full |= !strcmp(argv[i], "--video=1920x1080@60");
        for (const char *e = events(); *e; e++) starts += *e == 'l';
        const char *none = strchr(getenv("TEST_STEPS"), 'W');
        assert(full == !(none && none - getenv("TEST_STEPS") < starts));
        int there = 0; /* where the last one left the link */
        for (const char *k = getenv("TEST_STEPS"); *k && starts--; k++) there |= *k == 'M';
        char noted[200];
        assert(!strcmp(argv[4], there ? "--channel=24" : "--channel=15"));
        assert(fpvos_run_file(noted, sizeof noted, TG_FPVOS_CHANNEL_FILE) == 0 && fpvos_ch_file(noted) == atoi(argv[4] + 10));
#endif
        return receiver();
    }
#ifdef TEST_HOME
    if (argc > 1 && !strcmp(argv[1], "probe")) return listener(argv);
    return test_home();
#else
    char root[] = "/tmp/fpvos_super_XXXXXX", p[200];
    assert(mkdtemp(root));
    setenv("TG_RUN_ROOT", root, 1);
    setenv("TG_DATA_DIR", root, 1);
    setenv("TEST_CHANNEL", "--channel=15", 1);

    test_soc();
    pid_t pid = start("LLS"); /* the air unit goes away twice, then the user ends it */
    until("jlsjlsjl");
    assert(locked() && has(TG_FPVOS_RADIO_FILE));
    kill(pid, SIGTERM);
    assert(end(pid) == 0 && !strcmp(events(), "jlsjlsjls"));
    assert(!locked() && !has(TG_FPVOS_RADIO_FILE) && !has("status"));

    char page[200], chosen[200];
    snprintf(page, sizeof page, "%s/page", root);
    snprintf(chosen, sizeof chosen, "%s/" TG_FPVOS_VIDEO_FILE, root);
    FILE *s = fopen(page, "w");
    assert(s && fputs("air_control=1\n", s) >= 0 && fclose(s) == 0 && (s = fopen(chosen, "w")) && fputs("1920x1080@60\n", s) >= 0 && fclose(s) == 0);
    setenv("FPVOS_SETTINGS", page, 1);

    pid = start("LWLS"); /* no 1080p: on without asking, also after the next loss */
    until("jlsjlsjlsjl");
    kill(pid, SIGTERM);
    assert(end(pid) == 0 && !strcmp(events(), "jlsjlsjlsjls"));

    pid = start("NMLNNS"); /* the link went to another channel: the next receiver looks there first */
    until("jlsjlsjlsjlsjlsjl");
    kill(pid, SIGTERM);
    assert(end(pid) == 0 && !strcmp(events(), "jlsjlsjlsjlsjlsjls"));
    assert(!has(TG_FPVOS_CHANNEL_FILE));
    assert(unlink(page) == 0); /* off again: the mode that is still in its file is not asked for */

    pid = start("TS"); /* the goggles are too hot: not again at once, but again */
    until("jls");
    usleep(2000000);
    assert(!strcmp(events(), "jls") && locked());
    usleep(2500000);
    until("jlsjl");
    kill(pid, SIGTERM);
    assert(end(pid) == 0);

    pid = start("TNCLS"); /* one that heard nobody and one that crashed say nothing about the heat, a link does */
    until("jls");
    usleep(4500000); /* it cools down */
    until("jlsjlsjljlsjl");
    kill(pid, SIGTERM);
    assert(end(pid) == 0);

    pid = start("TR"); /* nor does a radio that did not start */
    assert(end(pid) == 1 && !strncmp(events(), "jlsjj", 5) && !strchr(events(), '!'));

    pid = start("T"); /* the user ends it while it waits */
    until("jls");
    usleep(500000);
    kill(pid, SIGTERM);
    assert(end(pid) == 0 && !strcmp(events(), "jls") && !locked());

    assert(has("hot"));
    pid = start("WS"); /* and chooses it again: still told, until there was a link */
    until("jlsjl");
    assert(!has("hot"));
    kill(pid, SIGTERM);
    assert(end(pid) == 0);
    char hot[200];
    assert(fpvos_run_file(hot, sizeof hot, "hot") == 0);
    FILE *note_of = fopen(hot, "w");
    assert(note_of && fputs("an earlier start", note_of) >= 0 && fclose(note_of) == 0);
    g_old_note = 1; /* the goggles were off since: it is not told */
    pid = start("S");
    until("jl");
    kill(pid, SIGTERM);
    assert(end(pid) == 0 && unlink(hot) == 0);
    g_old_note = 0;

    test_cut_off();

    pid = start("CCCC"); /* it crashes every time: gives up, and the radio is DJI's again */
    assert(end(pid) == 1 && !strcmp(events(), "jljljljls"));
    assert(!has(TG_FPVOS_RADIO_FILE) && has("status"));

    pid = start("RRRR"); /* never took the radio: nothing to put back */
    assert(end(pid) == 1 && !strcmp(events(), "jjjj"));

    /* pairing until the air unit was heard and lost, then as always; another aircraft chosen ends it */
    char leave[200];
    assert(fpvos_run_file(leave, sizeof leave, TG_FPVOS_LEAVE_FILE) == 0);
    close(open(leave, O_WRONLY | O_CREAT, 0644)); /* an old one does not count */
    snprintf(p, sizeof p, "%s/" TG_FPVOS_CONF_FILE, root);
    FILE *f = fopen(p, "w");
    assert(f && fputs("channel=24\n", f) >= 0 && fclose(f) == 0);
    setenv("TEST_CHANNEL", "--channel=24", 1); /* the one that is saved: from the first loss on */
    g_pair = 1;
    pid = start("LS");
    until("blsjl");
    close(open(leave, O_WRONLY | O_CREAT, 0644));
    assert(end(pid) == 0 && !strcmp(events(), "blsjls") && !has(TG_FPVOS_LEAVE_FILE));
    g_pair = 0;

    pid = start("S"); /* the supervisor is killed: the receiver ends by itself, and the lock is held until then */
    until("jl");
    kill(pid, SIGKILL);
    int st;
    assert(waitpid(pid, &st, 0) == pid);
    until("jls");
    for (int i = 0; i < 500 && locked(); i++) usleep(10000);
    assert(!locked() && !has(TG_FPVOS_RADIO_FILE));

    snprintf(p, sizeof p, "rm -rf '%s'", root);
    assert(system(p) == 0);
    printf("fpvos_supervisor_test: OK\n");
    return 0;
#endif
}
