/*
 * fpvos_supervisor_test.c — cmd_session() with a stand-in for the receiver and the radio (Linux only: /proc/self/exe).
 *
 * This program is also the receiver: started as `join --session ...` it takes the next step of $TEST_STEPS, one letter
 * per start: L the air unit is lost, C crash, R the radio does not start, V no 1080p,
 * M the air unit was told to go to CH 24, N nothing heard, S run until SIGTERM. Cut off for heat, which it notes itself
 * (fpvos_hot_note()), and then: H run until SIGTERM, K crash, A the stream broke; G it cooled down again and runs until SIGTERM.
 * T it did not begin, for heat.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#define _GNU_SOURCE
#undef NDEBUG
#include <assert.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>

#include "fpvos_by_home.h"
#include "fpvos_channels.h"
#include "fpvos_left_behind.h"
#include "fpvos_goggles_heat.h"
#include "fpvos_session.h"
#include "fpvos_unhang.h"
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

/* A hot one, and none since that had a link */
static int hot_before(const char *steps, size_t n) {
    int hot = getenv("TEST_HOT") != NULL; /* the session before this one left it */
    for (size_t i = 0; i < n && steps[i]; i++) hot = strchr("THKA", steps[i]) || (hot && !strchr("LMV", steps[i]));
    return hot;
}

static int receiver(void) {
    const char *steps = getenv("TEST_STEPS"), *e = events();
    size_t n = 0;
    for (; *e; e++) n += *e == 'l';
    const char step = n < strlen(steps) ? steps[n] : 'S';
    note(getenv("TEST_BIND") ? 'b' : 'j');
    if (!getenv(FPVOS_WAS_HOT_ENV) != !hot_before(steps, n)) { note('!'); abort(); } /* told of the heat, or not */
    int without = 0; /* the HUD: once a receiver crashed or that hung */
    for (size_t i = 0; i < n && steps[i]; i++) without |= strchr("CKU", steps[i]) != NULL;
    if (!getenv("FPVOS_UI") != !without) { note('?'); abort(); }
    if (step == 'R') return FPVOS_END_RADIO;
    if (step == 'W') return FPVOS_END_VIEW; /* before it takes the radio */
    assert(fpvos_radio_load(NULL, &g_stop) == 0);
    if (strchr("HKAG", step)) assert(fpvos_hot_note(1) == 0);
    if (step == 'G') assert(fpvos_hot_note(0) == 0);
    if (step == 'C' || step == 'K') { signal(SIGSEGV, SIG_DFL); raise(SIGSEGV); }
    while (strchr("SHG", step) && !g_stop) usleep(1000);
    assert(fpvos_radio_stock() == 0);
    if (step == 'M') {
        char to[200];
        assert(fpvos_run_file(to, sizeof to, TG_FPVOS_CHANNEL_FILE) == 0);
        fpvos_ch_note(to, 24);
        return FPVOS_END_LOST;
    }
    if (step == 'N') return FPVOS_END_NO_AIR_UNIT;
    if (step == 'T') return FPVOS_END_HOT;
    if (step == 'A') return FPVOS_END_STREAM;
    if (step == 'U') return FPVOS_END_UI;
    return step == 'L' ? FPVOS_END_LOST : step == 'V' ? FPVOS_END_NO_MODE : FPVOS_END_STOPPED;
}

static int has(const char *name) {
    char p[200];
    return fpvos_run_file(p, sizeof p, name) == 0 && access(p, F_OK) == 0;
}

static int locked(void) {
    char p[200];
    return fpvos_run_file(p, sizeof p, TG_FPVOS_LOCK_FILE) == 0 && fpvos_lock_held(p);
}

static int g_pair;
static pid_t start(const char *steps) {
    char p[200];
    snprintf(p, sizeof p, "%s/events", fpvos_run_root());
    unlink(p);
    setenv("TEST_STEPS", steps, 1);
    if (has("hot")) setenv("TEST_HOT", "1", 1); else unsetenv("TEST_HOT");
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

/* The main chip's monitor: its hottest place in 0.001 C */
static void soc(int runs, int hottest) {
    const struct { const char *name; int v; } files[] = { { "start", runs }, { "temp0", 41000 }, { "temp3", hottest } };
    (void)mkdir(FPVOS_SOC_DIR, 0755);
    for (size_t i = 0; i < sizeof files / sizeof *files; i++) {
        char p[200];
        snprintf(p, sizeof p, "%s/%s", FPVOS_SOC_DIR, files[i].name);
        FILE *f = fopen(p, "w");
        assert(f && fprintf(f, "%d\n", files[i].v) > 0 && fclose(f) == 0);
    }
}
static int says(const char *what) {
    char p[200], b[600] = "";
    assert(fpvos_run_file(p, sizeof p, "status") == 0);
    FILE *f = fopen(p, "r");
    if (!f) return 0;
    const size_t n = fread(b, 1, sizeof b - 1, f);
    fclose(f);
    b[n] = 0;
    return strstr(b, what) != NULL;
}
static void ends(pid_t pid) { kill(pid, SIGTERM); assert(end(pid) == 0); }

static void test_ui(void) {
    pid_t pid = start("LUCS");
    until("jlsjlsjljl");
    ends(pid);
}

/* DJI's camera view does not close: once, the reason stays, and the radio was never ours */
static void test_view(void) {
    assert(end(start("WS")) == 1 && !strcmp(events(), "j") && says("DJI camera view open") && says("tone=red") && !has(TG_FPVOS_RADIO_FILE) && !locked());
}

/* Who runs stands in the lock's file, for the guard in DJI's UI */
static void test_who(void) {
    char p[200], proc[64];
    fpvos_who session, receiver;
    fpvos_stat st;
    const pid_t pid = start("LS");
    until("jlsjl");
    assert(fpvos_run_file(p, sizeof p, TG_FPVOS_LOCK_FILE) == 0 && fpvos_who_read(p, &session, &receiver) == 0 && fpvos_session_held(p));
    assert(session.pid == pid && fpvos_who_is(&session, &st) && fpvos_who_is(&receiver, &st));
    snprintf(proc, sizeof proc, "/proc/%ld/stat", receiver.pid);
    assert(fpvos_stat_read(proc, &st) == 0 && st.parent == pid);
    ends(pid);
}

static void test_hot(void) {
    soc(1, 90000); /* no receiver at all while the main chip is as hot as this */
    pid_t pid = start("S");
    usleep(1000000);
    assert(!events()[0] && says("Goggles: high temperature"));
    soc(1, 89999);
    until("jl");
    soc(1, 95000); /* one that runs is not ended from here: it looks for itself */
    usleep(500000);
    assert(!strcmp(events(), "jl"));
    ends(pid);
    pid = start("S");
    usleep(500000);
    assert(!events()[0]);
    ends(pid); /* also while it waits */
    assert(!events()[0]);
    soc(0, 95000); /* a monitor that is stopped keeps its last values */
    pid = start("S");
    until("jl");
    ends(pid);
    soc(1, 40000);

    pid = start("TS"); /* not again at once, but again */
    until("jls");
    usleep(3000000);
    assert(!strcmp(events(), "jls") && says("Goggles: high temperature"));
    until("jlsjl");
    ends(pid);
    assert(has("hot"));
    pid = start("NKLS"); /* who comes after this session is told too, over all that can end a receiver, until there was a link */
    until("jlsjljlsjl");
    assert(!has("hot"));
    ends(pid);
    pid = start("ALS"); /* cut off, and the stream broke */
    until("jlsjlsjl");
    ends(pid);
    assert(!has("hot"));
    pid = start("H"); /* the pilot leaves while it is cut off */
    until("jl");
    for (int i = 0; i < 500 && !has("hot"); i++) usleep(10000);
    ends(pid);
    assert(has("hot"));
    pid = start("G"); /* and it cools down */
    until("jl");
    for (int i = 0; i < 500 && has("hot"); i++) usleep(10000);
    ends(pid);
    assert(!has("hot"));
    char hot[200]; /* one from before the goggles were off and on */
    assert(fpvos_run_file(hot, sizeof hot, "hot") == 0);
    FILE *f = fopen(hot, "w");
    assert(f && fputs("another boot", f) >= 0 && fclose(f) == 0 && !fpvos_was_hot());
    unlink(hot);
}

/* A home screen runs the product: a session, one to pair too, starts only when it has asked, and touches nothing before */
static void test_by_home(void) {
    char p[200], boot[64];
    assert(fpvos_boot_read(boot, sizeof boot) == 0);
    close(open(FPVOS_BY_HOME, O_WRONLY | O_CREAT, 0644));
    for (g_pair = 0; g_pair < 2; g_pair++)
        assert(end(start("S")) == 1 && !events()[0] && !locked() && !has(TG_FPVOS_RADIO_FILE) && says(FPVOS_BY_HOME_WHY));
    g_pair = 0;
    snprintf(p, sizeof p, "%s/radio", fpvos_run_root());
    assert(mkdir(p, 0755) == 0);
    snprintf(p, sizeof p, "%s/radio/want", fpvos_run_root());
    FILE *f = fopen(p, "w");
    assert(f && fprintf(f, "boot=%sseq=1\nsource=fpvos\nup=0\nchannel=5839\nmhz=5839\n", boot) > 0 && fclose(f) == 0);
    pid_t pid = start("S");
    until("jl");
    ends(pid);
    /* "Pair fpvOS" pressed while Home only listens for the paired air unit */
    f = fopen(p, "w");
    assert(f && fprintf(f, "boot=%sseq=2\nsource=fpvos\nup=0\nchannel=probe\nmhz=0\n", boot) > 0 && fclose(f) == 0);
    for (g_pair = 0; g_pair < 2; g_pair++) assert(end(start("S")) == 1 && !events()[0] && !locked() && says(FPVOS_BY_HOME_WHY));
    g_pair = 0;
    assert(unlink(p) == 0 && end(start("S")) == 1 && !events()[0] && unlink(FPVOS_BY_HOME) == 0);
}

/* No room for the note that the radio is taken: a killed receiver's of this start still says it, and the radio is loaded. Without one, or with one of
 * an earlier start, it is left alone */
static void test_note_no_room(void) {
    char p[200], t[240];
    assert(fpvos_run_file(p, sizeof p, "events") == 0 && (unlink(p) == 0 || !has("events")));
    assert(fpvos_run_file(p, sizeof p, TG_FPVOS_RADIO_FILE) == 0 && !has(TG_FPVOS_RADIO_FILE));
    snprintf(t, sizeof t, "%s.%d.tmp", p, (int)getpid()); /* tg_status_store() cannot write there */
    assert(mkdir(t, 0755) == 0 && fpvos_radio_load(NULL, &g_stop) != 0 && !*events() && !has(TG_FPVOS_RADIO_FILE));
    assert(!fpvos_radio_maybe_ours()); /* not noted, so not loaded */
    assert(rmdir(t) == 0 && fpvos_radio_load(NULL, &g_stop) == 0 && !strcmp(events(), "l"));
    assert(mkdir(t, 0755) == 0 && fpvos_radio_load(NULL, &g_stop) == 0 && !strcmp(events(), "ll") && has(TG_FPVOS_RADIO_FILE));
    FILE *f = fopen(p, "w");
    assert(f && fputs("an earlier start\n", f) >= 0 && fclose(f) == 0);
    assert(fpvos_radio_load(NULL, &g_stop) != 0 && !strcmp(events(), "ll"));
    assert(rmdir(t) == 0 && unlink(p) == 0);
    /* whether ours may be on the radio: this program knows it without the note, and the note tells of another one's. One that cannot be looked at: maybe */
    assert(fpvos_radio_maybe_ours() && fpvos_radio_stock() == 0 && !fpvos_radio_maybe_ours() && !strcmp(events(), "lls"));
    assert((f = fopen(p, "w")) && fclose(f) == 0 && fpvos_radio_maybe_ours() && unlink(p) == 0 && !fpvos_radio_maybe_ours());
    assert(symlink(TG_FPVOS_RADIO_FILE, p) == 0 && fpvos_radio_maybe_ours() && unlink(p) == 0 && !fpvos_radio_maybe_ours()); /* it leads to itself: ELOOP */
    /* the link begins anew (fpvos_join.c), or the session starts another receiver: DJI's firmware is back in between, and nobody reads that ours is on.
     * The note's room is still ours, whoever fills the storage then */
    assert(fpvos_radio_load(NULL, &g_stop) == 0 && fpvos_radio_stock() == 0 && !has(TG_FPVOS_RADIO_FILE) && !strcmp(events(), "llsls"));
    for (int i = 0; i < 2; i++) {
        assert(mkdir(t, 0755) == 0 && fpvos_radio_load(NULL, &g_stop) == 0 && has(TG_FPVOS_RADIO_FILE) && !has(FPVOS_RADIO_ROOM_FILE));
        assert(fpvos_radio_stock() == 0 && !has(TG_FPVOS_RADIO_FILE) && rmdir(t) == 0);
    }
    assert(!strcmp(events(), "llslslsls"));
    assert(fpvos_run_file(p, sizeof p, FPVOS_RADIO_ROOM_FILE) == 0 && (f = fopen(p, "w")) && fputs("an earlier start\n", f) >= 0 && fclose(f) == 0);
    assert(mkdir(t, 0755) == 0 && fpvos_radio_load(NULL, &g_stop) != 0 && !has(TG_FPVOS_RADIO_FILE) && !strcmp(events(), "llslslsls"));
    assert(rmdir(t) == 0 && unlink(p) == 0);
}

int main(int argc, char **argv) {
    signal(SIGTERM, on_signal);
    if (argc > 1 && !strcmp(argv[1], "join")) {
        assert(!strcmp(argv[2], "--session"));
        if (!strcmp(argv[argc - 1], "--bind")) setenv("TEST_BIND", "1", 1);
        /* 1080p is asked for until the air unit was found not to send it */
        int full = 0, starts = 0;
        for (int i = 3; i < argc; i++) full |= !strcmp(argv[i], "--video=1920x1080@60");
        for (const char *e = events(); *e; e++) starts += *e == 'l';
        int ant = 0;
        for (int i = 3; i < argc; i++) ant += !strcmp(argv[i], "--tx-ant=2");
        assert(ant == 1); /* the only one the radio core sends on */
        const char *none = strchr(getenv("TEST_STEPS"), 'V');
        assert(full == !(none && none - getenv("TEST_STEPS") < starts));
        int there = 0; /* where the last one left the link */
        for (const char *k = getenv("TEST_STEPS"); *k && starts--; k++) there |= *k == 'M';
        char noted[200];
        assert(!strcmp(argv[4], there ? "--channel=24" : "--channel=15"));
        assert(fpvos_run_file(noted, sizeof noted, TG_FPVOS_CHANNEL_FILE) == 0 && fpvos_ch_file(noted) == atoi(argv[4] + 10));
        return receiver();
    }
    char root[] = "/tmp/fpvos_super_XXXXXX", p[200];
    assert(mkdtemp(root));
    setenv("TG_RUN_ROOT", root, 1);
    setenv("TG_DATA_DIR", root, 1);

    soc(1, 40000);
    pid_t pid = start("LLS"); /* the air unit goes away twice, then the user ends it */
    until("jlsjlsjl");
    assert(locked() && has(TG_FPVOS_RADIO_FILE));
    kill(pid, SIGTERM);
    assert(end(pid) == 0 && !strcmp(events(), "jlsjlsjls"));
    assert(!locked() && !has(TG_FPVOS_RADIO_FILE) && !has("status"));

    pid = start("LVLS"); /* no 1080p: on without asking, also after the next loss */
    until("jlsjlsjlsjl");
    kill(pid, SIGTERM);
    assert(end(pid) == 0 && !strcmp(events(), "jlsjlsjlsjls"));

    pid = start("NMLNNS"); /* the link went to another channel: the next receiver looks there first */
    until("jlsjlsjlsjlsjlsjl");
    kill(pid, SIGTERM);
    assert(end(pid) == 0 && !strcmp(events(), "jlsjlsjlsjlsjlsjls"));
    assert(!has(TG_FPVOS_CHANNEL_FILE));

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
    g_pair = 1;
    pid = start("LS");
    until("blsjl");
    close(open(leave, O_WRONLY | O_CREAT, 0644));
    assert(end(pid) == 0 && !strcmp(events(), "blsjls") && !has(TG_FPVOS_LEAVE_FILE));
    assert(!has(FPVOS_RADIO_ROOM_FILE)); /* for good */
    g_pair = 0;

    pid = start("S"); /* the supervisor is killed: the receiver ends by itself, and the lock is held until then */
    until("jl");
    kill(pid, SIGKILL);
    int st;
    assert(waitpid(pid, &st, 0) == pid);
    until("jls");
    for (int i = 0; i < 500 && locked(); i++) usleep(10000);
    assert(!locked() && !has(TG_FPVOS_RADIO_FILE));

    test_ui();
    test_by_home();
    test_note_no_room();
    test_view();
    test_who();
    test_hot();
    snprintf(p, sizeof p, "rm -rf '%s' '%s'", root, FPVOS_SOC_DIR);
    assert(system(p) == 0);
    printf("fpvos_supervisor_test: OK\n");
    return 0;
}
