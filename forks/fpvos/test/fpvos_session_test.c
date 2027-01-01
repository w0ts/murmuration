/*
 * fpvos_session_test.c — when a session starts its receiver again, and who gets the radio.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#undef NDEBUG
#include <assert.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>

static char g_by_home[64] = "/nowhere", g_by_boot[64];
#define FPVOS_BY_HOME g_by_home
#define FPVOS_BY_HOME_BOOT g_by_boot
#include "fpvos_by_home.h"
#include "fpvos_analog.h"
#include "fpvos_left_behind.h"
#include "fpvos_power_held.h"
#include "fpvos_session.h"
#include "fpvos_view_internal.h"
#include "tg_fpvos_contract.h"

volatile sig_atomic_t g_stop;
static char g_root[] = "/tmp/fpvos_session_XXXXXX";
static const char *g_run = g_root;
const char *fpvos_run_root(void) { return g_run; }

static void path_of(char *out, size_t cap, const char *name) { snprintf(out, cap, "%s/%s", g_root, name); }

/* fpvos_radio_claim() in a process of its own: the lock lives as long as that. NULL: claimed */
static const char *claim(void) {
    static char why[80];
    int p[2];
    assert(pipe(p) == 0);
    const pid_t pid = fork();
    if (pid == 0) {
        const char *w = "";
        const int r = fpvos_radio_claim(&w);
        if (r != 0) (void)!write(p[1], w, strlen(w));
        _exit(r != 0);
    }
    close(p[1]);
    const ssize_t n = read(p[0], why, sizeof why - 1);
    close(p[0]);
    why[n > 0 ? n : 0] = 0;
    int st;
    assert(waitpid(pid, &st, 0) == pid && WIFEXITED(st));
    return WEXITSTATUS(st) ? why : NULL;
}

static void policy(void) {
    fpvos_session_policy p = { 0 };
    assert(!fpvos_session_again(&p, FPVOS_END_STOPPED, 1000));
    assert(!fpvos_session_again(&p, FPVOS_END_SCREEN, 1000));
    assert(!fpvos_session_again(&p, FPVOS_END_VIEW, 1000) && !fpvos_session_relinks(FPVOS_END_VIEW));
    for (int i = 0; i < 100; i++) { /* an air unit that is away is waited for */
        assert(fpvos_session_again(&p, FPVOS_END_NO_AIR_UNIT, 30000));
        assert(fpvos_session_again(&p, FPVOS_END_LOST, 9000));
        assert(fpvos_session_again(&p, FPVOS_END_PAIRING, 9000));
        assert(fpvos_session_again(&p, FPVOS_END_SETTING, 9000));
        assert(fpvos_session_again(&p, FPVOS_END_NO_MODE, 9000));
    }
    for (int i = 1; i < FPVOS_SESSION_FAILS; i++) assert(fpvos_session_again(&p, i & 1 ? FPVOS_END_RADIO : -SIGSEGV, 5000));
    assert(!fpvos_session_again(&p, FPVOS_END_STREAM, 5000));
    for (int i = 0; i < 100; i++) assert(fpvos_session_again(&p, -SIGSEGV, FPVOS_SESSION_STEADY_MS));
    p.fails = 0;
    for (int i = 1; i < FPVOS_SESSION_FAILS; i++) assert(fpvos_session_again(&p, FPVOS_END_DECODER, 5000));
    assert(!fpvos_session_again(&p, FPVOS_END_DECODER, 5000));

    /* The decoder on its own: a few times shortly after one another, for ever if there is time between */
    fpvos_faults f = { 0 };
    for (int i = 1; i <= FPVOS_FAULTS; i++) assert(fpvos_fault_again(&f, 1000000u * (uint64_t)i));
    assert(!fpvos_fault_again(&f, 5000000u));
    for (uint64_t t = 100000000u, i = 0; i < 20; i++, t += FPVOS_FAULT_US) assert(fpvos_fault_again(&f, t));
}

static void put(const char *path, const char *text) {
    FILE *f = fopen(path, "w");
    assert(f && fputs(text, f) >= 0 && fclose(f) == 0);
}

static int has(const char *path, const char *text) {
    char all[2048] = "";
    FILE *f = fopen(path, "r");
    if (!f) return 0;
    all[fread(all, 1, sizeof all - 1u, f)] = 0;
    fclose(f);
    return strstr(all, text) != NULL;
}

static const uint8_t A[4] = { 0xe5, 0x2e, 0xd7, 0x90 }, B[4] = { 1, 2, 3, 4 };
static void links(const uint8_t air[4]) {
    pid_t w = 0;
    int st;
    assert(fpvos_unit_use(air, &w) == 1 && waitpid(w, &st, 0) == w && st == 0 && fpvos_unit_done(air) == 0);
}

/* What was kept for B is damaged, or cannot be read: the defaults, never A's */
static void units_damaged(const char *dir, const char *mark, const char *page) {
    char kept[200];
    snprintf(kept, sizeof kept, "%s/" FPVOS_PICTURE_FILE "-01020304", dir);
    static const struct { const char *text; int on; } k[] = {
        { "rotate=180 degrees\nvideo=\n", 1 }, { "rotate=180 degrees\npower=501\nvideo=\n", 1 } /* as an older version wrote it */,
        { "", 0 }, { "rotate=180 degrees\nvid", 0 }, { "rotate=180 degrees\nvideo=\xff\xff\n", 0 }, { NULL, 0 } };
    for (size_t i = 0; i < sizeof k / sizeof *k; i++) {
        (void)remove(kept);
        if (k[i].text) put(kept, k[i].text);
        else assert(mkdir(kept, 0755) == 0);
        put(mark, "01020304 01020304\n"); /* to be got again */
        put(page, "rotate=Off\nev=+0.3\n");
        links(B);
        assert(has(page, k[i].on ? "rotate=180 degrees\n" : "rotate=Off\n") && has(page, "ev=0\n"));
    }
    (void)remove(kept);
}

/* Another air unit links: its own settings, and the other one's back when that is there again */
static void units(void) {
    char dir[] = "/tmp/fpvos_units_XXXXXX", page[64], tgd[64], power[64], old[64], video[64], mark[64], cmd[80];
    pid_t w = 0;
    int st;
    assert(mkdtemp(dir) && setenv("TG_DATA_DIR", dir, 1) == 0);
    snprintf(page, sizeof page, "%s/page", dir);
    snprintf(tgd, sizeof tgd, "%s/tgd", dir);
    snprintf(power, sizeof power, "%s/" "power", dir);
    snprintf(video, sizeof video, "%s/" TG_FPVOS_VIDEO_FILE, dir);
    snprintf(mark, sizeof mark, "%s/" FPVOS_PICTURE_FILE, dir);
    snprintf(old, sizeof old, "%s/unit", dir);
    put(old, "0a0b0c0d\n"); /* an older version's */
    /* as tinkerglass's: "config set fpvos key=value ..." changes these and leaves the others */
    put(tgd, "#!/bin/sh\n[ -e \"$FPVOS_SETTINGS.fails\" ] && exit 3\n[ \"$1 $2 $3\" = 'config set fpvos' ] || exit 4\nshift 3\ngrep max_bitrate \"$FPVOS_SETTINGS\" > \"$FPVOS_SETTINGS.new\"\n"
             "for i in \"$@\"; do echo \"$i\" >> \"$FPVOS_SETTINGS.new\"; done\nmv \"$FPVOS_SETTINGS.new\" \"$FPVOS_SETTINGS\"\n");
    assert(chmod(tgd, 0755) == 0 && setenv("FPVOS_TGD", tgd, 1) == 0 && setenv("FPVOS_SETTINGS", page, 1) == 0);
    put(page, "rotate=180 degrees\nmax_bitrate=8 Mbps\nev=+0.3\n");
    put(power, "501\n"); /* and its power: nothing here reads or changes it */
    put(video, "1280x720@90\n");

    assert(fpvos_unit_use(A, &w) == 0 && has(mark, "e52ed790\n") && has(page, "rotate=180")); /* the first one there is: all this is its own */
    assert(fpvos_unit_use(A, &w) == 0 && !w);
    assert(fpvos_unit_use(B, &w) == 1 && has(mark, "e52ed790 01020304\n")); /* a new one */
    assert(waitpid(w, &st, 0) == w && st == 0 && fpvos_unit_done(B) == 0 && has(mark, "01020304\n") && !has(mark, "e52ed790"));
    assert(has(page, "rotate=Off\n") && has(page, "ev=0\n") && has(page, "max_bitrate=8 Mbps\n") && has(power, "501\n") && access(video, F_OK) != 0);

    assert(fpvos_unit_use(A, &w) == 1 && waitpid(w, &st, 0) == w && st == 0); /* switched off before it was done: the mark names both */
    assert(has(page, "rotate=180 degrees\n") && has(page, "ev=+0.3\n") && has(video, "1280x720@90"));
    assert(fpvos_unit_use(B, &w) == 1 && waitpid(w, &st, 0) == w && st == 0 && fpvos_unit_done(B) == 0);
    assert(has(page, "rotate=Off\n") && access(video, F_OK) != 0);
    snprintf(cmd, sizeof cmd, "%s.fails", page);
    put(cmd, "");
    assert(fpvos_unit_use(A, &w) == 1 && waitpid(w, &st, 0) == w && WEXITSTATUS(st) == 3); /* it cannot write: the next receiver tries again */
    unlink(cmd);
    assert(fpvos_unit_use(A, &w) == 1 && waitpid(w, &st, 0) == w && st == 0 && fpvos_unit_done(A) == 0 && has(page, "rotate=180 degrees\n"));
    units_damaged(dir, mark, page);
    assert(has(power, "501\n") && has(old, "0a0b0c0d\n"));
    unsetenv("FPVOS_TGD");
    unsetenv("FPVOS_SETTINGS");
    unsetenv("TG_DATA_DIR");
    snprintf(cmd, sizeof cmd, "rm -rf '%s'", dir);
    assert(system(cmd) == 0);
}

static void settings_more(int fd) {
    static const char text[] = "max_mcs=MCS 6\nlink_profile=Low latency\nev=-0.7\nwhite_balance=Temperature\nwb_kelvin=4300\nrotate=Keep\nmax_bitrate=25 Mbps\nfocus=Of\nstrips=3\nrefresh_sync=0\n";
    ar8030_picture_mode m;
    int32_t want[FPVOS_SETS];
    assert(ftruncate(fd, 0) == 0);
    char dir[] = "/tmp/fpvos_video_XXXXXX", own[64];
    assert(mkdtemp(dir) && setenv("TG_DATA_DIR", dir, 1) == 0);
    snprintf(own, sizeof own, "%s/" TG_FPVOS_VIDEO_FILE, dir);
    static const struct { const char *text; unsigned w, h, fps; int chosen; } v[] = {
        { "1280x720@90\n", 1280, 720, 90, 1 }, { "1920x1080@60\n", 1920, 1080, 60, 1 }, { "1280x720@90\n", 1280, 720, 90, 1 },
        { "1280x720@91\n", 1280, 720, 90, 1 }, { "", 1280, 720, 90, 1 } }; /* damaged: it runs on with what it has */
    assert(!fpvos_setting_video(&m) && m.width == 1920 && m.height == 1080 && m.fps == 60);
    for (size_t i = 0; i < sizeof v / sizeof v[0]; i++) {
        put(own, v[i].text);
        assert(fpvos_setting_video(&m) == v[i].chosen && m.width == v[i].w && m.height == v[i].h && m.fps == v[i].fps);
    }
    /* a try with strips: the note stays until it went well or another number is chosen */
    assert(!fpvos_strips_tried(2));
    fpvos_strips_try(2);
    assert(fpvos_strips_tried(2) && fpvos_strips_tried(2) && !fpvos_strips_tried(1) && !fpvos_strips_tried(2));
    fpvos_strips_try(3);
    fpvos_strips_try(0);
    assert(!fpvos_strips_tried(3));
    unlink(own);
    assert(rmdir(dir) == 0);
    unsetenv("TG_DATA_DIR");
    assert(fpvos_setting_max_mcs() == -1 && fpvos_setting_strips() == 1 && fpvos_setting_sync() == 1 && fpvos_setting_profile() == 0);
    fpvos_setting_air_set(want);
    for (int i = 0; i < FPVOS_SETS; i++) assert(want[i] == k_fpvos_set[i].usual);
    assert(pwrite(fd, text, sizeof text - 1u, 0) == (ssize_t)(sizeof text - 1u));
    assert(fpvos_setting_max_mcs() == 6 && fpvos_setting_profile() == 1 && fpvos_setting_strips() == 3 && fpvos_setting_sync() == 0);
    fpvos_setting_air_set(want);
    for (int i = 0; i < FPVOS_SETS; i++)
        assert(want[i] == (i == FPVOS_SET_EV ? -7 : i == FPVOS_SET_WB ? 4300 : i == FPVOS_SET_KBPS ? 25000 : k_fpvos_set[i].usual));
    static const struct { const char *text; int strips; } s[] = { { "strips=2\n", 2 }, { "strips=4\n", 4 }, { "strips=Off\n", 1 } };
    for (size_t i = 0; i < sizeof s / sizeof s[0]; i++) {
        assert(ftruncate(fd, 0) == 0 && pwrite(fd, s[i].text, strlen(s[i].text), 0) == (ssize_t)strlen(s[i].text));
        assert(fpvos_setting_strips() == s[i].strips);
    }
}

/* What a receiver finds that has just started */
static int fresh(int (*setting_is)(void)) {
    int p[2], is = -1, st;
    assert(pipe(p) == 0);
    fflush(NULL);
    const pid_t pid = fork();
    if (pid == 0) {
        is = setting_is();
        _exit(write(p[1], &is, sizeof is) != sizeof is);
    }
    assert(read(p[0], &is, sizeof is) == sizeof is && waitpid(pid, &st, 0) == pid && st == 0);
    close(p[0]);
    close(p[1]);
    return is;
}
static int low_is(void) { return fpvos_setting_air().low_power; }

/* The page is damaged while a receiver runs: these stay, for some begin it anew */
static void damaged(const char *page) {
    fflush(NULL);
    const pid_t pid = fork();
    if (pid == 0) {
        static const char *const bad[] = { "max_mcs=MCS 8\nrubbish\n", "", "max_mcs=MCS 8" };
        put(page, "max_mcs=MCS 3\nlow_power=0\nstrips=3\n");
        assert(fpvos_setting_max_mcs() == 3 && fpvos_setting_strips() == 3 && !fpvos_setting_air().low_power);
        for (size_t i = 0; i < sizeof bad / sizeof bad[0]; i++) {
            put(page, bad[i]);
            assert(fpvos_setting_max_mcs() == 3 && fpvos_setting_strips() == 3 && !fpvos_setting_air().low_power);
        }
        exit(0);
    }
    int st;
    assert(waitpid(pid, &st, 0) == pid && st == 0);
}

static void setting(void) {
    char f[] = "/tmp/fpvos_setting_XXXXXX";
    const int fd = mkstemp(f);
    assert(fd >= 0 && setenv("FPVOS_SETTINGS", f, 1) == 0);
    /* the power is the session's, whatever an older version's page says */
    static const struct { const char *text; int low; } u[] = { { "", 1 }, { "low_power=1\n", 1 }, { "low_power=0\nair_power=Up to 500 mW\n", 0 } };
    for (size_t i = 0; i < sizeof u / sizeof u[0]; i++) {
        assert(ftruncate(fd, 0) == 0 && pwrite(fd, u[i].text, strlen(u[i].text), 0) == (ssize_t)strlen(u[i].text));
        assert(fresh(low_is) == u[i].low && !fpvos_setting_air().power);
    }
    settings_more(fd);
    close(fd);
    damaged(f);
    unlink(f);
    assert(fresh(low_is) == 1); /* no file */
    assert(unsetenv("FPVOS_SETTINGS") == 0);
}

static void radio(void) {
    char f[200];
    assert(mkdtemp(g_root));
    assert(!claim());
    assert(!claim()); /* free again when its process is gone */

    path_of(f, sizeof f, "fpvos/" TG_FPVOS_LOCK_FILE);
    const int a = open(f, O_RDWR);
    assert(a >= 0 && !fpvos_lock_held(f) && flock(a, LOCK_EX | LOCK_NB) == 0 && fpvos_lock_held(f));
    assert(!strcmp(claim(), "fpvOS already runs"));
    assert(fpvos_session_held(f) && write(a, "lo", 2) == 2 && fpvos_session_held(f));
    assert(write(a, "ok\n", 3) == 3 && !fpvos_session_held(f) && fpvos_lock_held(f)); /* it only looks */
    close(a);
    assert(!fpvos_session_held(f));

    path_of(f, sizeof f, "open_ofdm");
    assert(mkdir(f, 0755) == 0);
    path_of(f, sizeof f, TG_FPVOS_OPEN_OFDM_LOCK);
    const int b = open(f, O_RDWR | O_CREAT, 0644);
    assert(b >= 0 && !claim());
    assert(flock(b, LOCK_EX | LOCK_NB) == 0);
    assert(!strcmp(claim(), "OpenOFDM has the radio"));
    close(b);

    path_of(f, sizeof f, "twotoz_analog");
    assert(mkdir(f, 0755) == 0);
    path_of(f, sizeof f, TG_FPVOS_RAVEN_LOCK);
    const int r = open(f, O_RDWR | O_CREAT, 0644);
    assert(r >= 0 && !claim());
    assert(flock(r, LOCK_EX | LOCK_NB) == 0);
    assert(!strcmp(claim(), "Raven has the radio"));
    close(r);

    path_of(f, sizeof f, "fpvos/" TG_FPVOS_FLYING_FILE);
    const int c = open(f, O_RDWR | O_CREAT, 0644);
    assert(c >= 0);
    close(c);
    assert(!strcmp(claim(), "An O4 aircraft is armed"));
    unlink(f);
    assert(!claim());

    /* the lock outlives the process that took it as long as a child of it runs */
    int up[2], down[2];
    assert(pipe(up) == 0 && pipe(down) == 0);
    const pid_t pid = fork();
    if (pid == 0) {
        const char *w;
        if (fpvos_radio_claim(&w) != 0) _exit(1);
        if (fork() == 0) {
            char x;
            close(down[1]);
            (void)!write(up[1], "x", 1);
            (void)!read(down[0], &x, 1);
            _exit(0);
        }
        _exit(0);
    }
    char x;
    int st;
    close(down[0]);
    assert(read(up[0], &x, 1) == 1 && waitpid(pid, &st, 0) == pid && WEXITSTATUS(st) == 0);
    assert(!strcmp(claim(), "fpvOS already runs"));
    path_of(f, sizeof f, "fpvos/" TG_FPVOS_LOCK_FILE);
    assert(fpvos_session_held(f)); /* what the look before it wrote is gone */
    assert(fpvos_radio_claimed()); /* what `join --session` asks before it goes on without a claim of its own */
    close(down[1]);
    for (int i = 0; i < 100 && claim(); i++) usleep(10000);
    assert(!claim());    assert(!fpvos_radio_claimed());
}

/* A session that is started to pair: not when an air unit was linked less than a minute ago that was not known to be disarmed */
static void pair_first(void) {
    char f[200], boot[64];
    struct timespec t;
    path_of(f, sizeof f, "fpvos/" TG_FPVOS_MAY_FLY_FILE);
    assert(fpvos_boot_read(boot, sizeof boot) == 0 && clock_gettime(CLOCK_MONOTONIC, &t) == 0);
    const uint64_t now = (uint64_t)t.tv_sec * 1000000u;
    assert(now > 120000000u && fpvos_session_pair_first()); /* none */
    assert(fpvos_may_fly_note(f, boot, now) == 0 && !fpvos_session_pair_first());
    assert(fpvos_may_fly_note(f, boot, now - 50000000u) == 0 && !fpvos_session_pair_first());
    assert(fpvos_may_fly_note(f, boot, now - 70000000u) == 0 && fpvos_session_pair_first());
    assert(fpvos_may_fly_note(f, "another\n", now) == 0 && fpvos_session_pair_first()); /* before a restart */
    assert(unlink(f) == 0);
}

/* A line of test/by_home_want.txt: its first word, and behind the blanks the file, "\n" for a line's end. 0: it is none */
static int by_home_case(char *line, char *is, char *file) {
    if (line[0] == '#' || sscanf(line, "%7s", is) != 1) return 0;
    line[strcspn(line, "\n")] = 0;
    for (const char *p = line + (strlen(line) < 6 ? strlen(line) : 6); *p; p++) {
        if (p[0] == '\\' && p[1] == 'n') *file++ = '\n', p++;
        else *file++ = *p;
    }
    *file = 0;
    return 1;
}

/* A home screen that runs the product: only its request of this start of the goggles, whole, and for fpvOS */
static void by_home(void) {
    char dir[96], want[128], line[600], text[600], is[8];
    int cases = 0, wrong = 0;
    path_of(dir, sizeof dir, "radio");
    path_of(want, sizeof want, "radio/want");
    path_of(g_by_boot, sizeof g_by_boot, "boot");
    assert(mkdir(dir, 0755) == 0 && fpvos_home_lets(g_root, 0)); /* no such home screen */
    path_of(g_by_home, sizeof g_by_home, "by_home");
    FILE *f = fopen(g_by_home, "w");
    assert(f && fclose(f) == 0 && !fpvos_home_lets(g_root, 0));  /* the start is not known */
    f = fopen(g_by_boot, "w");
    assert(f && fputs("b1\n", f) >= 0 && fclose(f) == 0 && !fpvos_home_lets(g_root, 0)); /* nobody has asked: Home is missing */
    FILE *k = fopen("test/by_home_want.txt", "r");
    assert(k);
    while (fgets(line, sizeof line, k)) {
        if (!by_home_case(line, is, text)) continue;
        f = fopen(want, "w");
        assert(f && fputs(text, f) >= 0 && fclose(f) == 0);
        const int ours = !strcmp(is, "ours"), look = !strcmp(is, "look");
        cases++;
        if (fpvos_home_lets(g_root, 1) == (ours || look) && fpvos_home_lets(g_root, 0) == ours) continue;
        fprintf(stderr, "by home, not %s: %s", is, line), fputc('\n', stderr);
        wrong++;
    }
    assert(fclose(k) == 0 && cases >= 25 && !wrong);
    f = fopen(want, "w"); /* longer than Home writes one */
    assert(f && fputs("boot=b1\nseq=7\nsource=fpvos\nup=0\nchannel=CH 15\nmhz=5839\n", f) >= 0);
    for (int i = 0; i < 100; i++) assert(fputs("later\n", f) >= 0);
    assert(fclose(f) == 0 && !fpvos_home_lets(g_root, 0));
    assert(unlink(g_by_home) == 0 && fpvos_home_lets(g_root, 0));
}

/* Whether Analog has the radio: its lock, and its note of this boot */
static void analog(void) {
    char dir[] = "/tmp/fpvos_analog_XXXXXX", lock[64], mark[64], leave[64], boot[64] = "", cmd[80];
    assert(mkdtemp(dir));
    snprintf(lock, sizeof lock, "%s/" TG_FPVOS_ANALOG_LOCK, dir);
    snprintf(mark, sizeof mark, "%s/" TG_FPVOS_ANALOG_RADIO, dir);
    snprintf(leave, sizeof leave, "%s/" TG_FPVOS_ANALOG_LEAVE, dir);
    assert(fpvos_analog_state("/tmp/fpvos_no_analog") == 0 && fpvos_analog_leave("/tmp/fpvos_no_analog") != 0); /* not installed */
    assert(fpvos_analog_state(dir) == 0);
    const int fd = open(lock, O_RDWR | O_CREAT, 0644);
    assert(fd >= 0 && fpvos_analog_state(dir) == 0);
    assert(flock(fd, LOCK_EX | LOCK_NB) == 0 && fpvos_analog_state(dir) == 1);
    assert(fpvos_analog_leave(dir) == 0 && has(leave, "1\n"));
    const int b = open(TG_FPVOS_BOOT_ID, O_RDONLY);
    assert(b >= 0 && read(b, boot, sizeof boot - 1) > 0);
    close(b);
    put(mark, boot);
    close(fd);
    assert(fpvos_analog_state(dir) == 1); /* it died with the radio */
    boot[0] = boot[0] == '0' ? '1' : '0';
    put(mark, boot);
    assert(fpvos_analog_state(dir) == 0); /* before a restart */
    put(mark, "");
    assert(fpvos_analog_state(dir) == -1);
    snprintf(cmd, sizeof cmd, "rm -rf '%s'", dir);
    assert(system(cmd) == 0);
}

int main(void) {
    policy();
    analog();
    setting();
    units();
    radio();
    pair_first();
    by_home();
    char cmd[80];
    snprintf(cmd, sizeof cmd, "rm -rf '%s'", g_root);
    assert(system(cmd) == 0);
    printf("fpvos_session_test: OK\n");
    return 0;
}
