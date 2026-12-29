/*
 * fpvos_home_test.c — the preload's guard under a home screen: when it starts and ends the session, what is said of the
 * picture (fpvos_home.h), and what goes with a session that was killed. Built with a RADIO_ROOT of its own.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "tg_contract.h"
#undef TG_PATH_RUN
#define TG_PATH_RUN RADIO_ROOT "/run"
#include "../preload/guard.c"
void camera_view_start(const tg_host *host, const char *run, int (*runs)(void)) { (void)host; (void)run; (void)runs; }   /* camera_view.c: DJI's code, not here */
void camera_view_step(int on) { (void)on; }
void camera_view_ready(void) { }
int stock_osd_ui_runs(void) { return 1; }
int camera_view_refused(void) { return 0; }
void stock_osd_say(int what, int value) { (void)what; (void)value; }
#undef NDEBUG
#include <assert.h>
#include <dirent.h>
#include <stdarg.h>

static int g_flying;
int stock_osd_flying(void) { return g_flying; }
int stock_osd_start(const tg_host *host) { (void)host; return -1; }
void stock_osd_session(int on) { (void)on; }
void stock_osd_watch(void) { }
void record_start(const tg_host *host) { (void)host; }
void record_step(int on) { (void)on; }
int record_home(int on) { (void)on; return 0; }
static int g_records, g_presses;
int record_runs(void) { return g_records; }
void record_toggle(void) { g_presses++; g_records = !g_records; }

static void t_log(char level, const char *component, const char *fmt, ...) { (void)level; (void)component; (void)fmt; }
static int t_path(int kind, const char *mod, char *out, int n) {
    (void)mod;
    return snprintf(out, (size_t)n, RADIO_ROOT "/%s/fpvos", kind == TG_PATH_KIND_DATA ? "data" : "run");
}

static const char *text_of(const char *path) {
    static char b[512];
    return radio_read(path, b, sizeof b) >= 0 ? b : "";
}

static void age(const char *path, int s) { /* as if written so long ago */
    struct timespec now;
    clock_gettime(CLOCK_REALTIME, &now);
    const struct timespec t[2] = { { now.tv_sec - s, 0 }, { now.tv_sec - s, 0 } };
    assert(utimensat(AT_FDCWD, path, t, 0) == 0);
}

static int requests(void) { /* launch requests of ours, taken away */
    DIR *d = opendir(TG_PATH_RUN "/menu");
    int n = 0;
    assert(d);
    for (struct dirent *e; (e = readdir(d));) {
        char p[600];
        if (strncmp(e->d_name, "launch-", 7)) continue;
        snprintf(p, sizeof p, TG_PATH_RUN "/menu/%s", e->d_name);
        assert(!strcmp(text_of(p), "fpvos --last\n") && unlink(p) == 0);
        n++;
    }
    closedir(d);
    return n;
}

static void want(const char *source, const char *channel) {
    static unsigned seq;
    char boot[64];
    radio_want w = { .seq = ++seq, .mhz = 1 };
    snprintf(w.source, sizeof w.source, "%s", source);
    snprintf(w.channel, sizeof w.channel, "%s", channel);
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    assert(boot[0] && radio_want_store(RADIO_ROOT "/" RADIO_WANT_FILE, boot, &w) == 0);
}

#define WHY RADIO_ROOT "/" RADIO_WHY_FILE
#define STATUS TG_PATH_RUN "/" FPVOS_HOME_STATUS
/* The status is `lines`, and then the time of now */
static int says(const char *lines) {
    const char *t = text_of(STATUS);
    const size_t n = strlen(lines);
    struct timespec up;
    clock_gettime(CLOCK_MONOTONIC, &up);
    return !strncmp(t, lines, n) && !strncmp(t + n, "at=", 3) && llabs((long long)up.tv_sec * 1000 + up.tv_nsec / 1000000 - atoll(t + n + 3)) < 1000;
}
static void picture(void) {
    static const struct { const char *label; int ch; } t[] = { { "CH 15", 15 }, { "CH 23", 23 }, { "CH 3", -1 }, { "CH 15x", -1 }, { "CH -15", -1 },
                                                               { "CH ", -1 }, { "CH  15", -1 }, { "15", -1 }, { "", -1 }, { "scan", -1 }, { "R5", -1 } };
    for (size_t i = 0; i < sizeof t / sizeof t[0]; i++) assert(fpvos_home_channel(t[i].label) == t[i].ch);

#define SAY(ch, video, level, armed) fpvos_home_status_store(TG_PATH_RUN, ch, video, level, armed)
    assert(SAY(3, 1, 1, -1) == -1); /* no channel of ours */
    assert(SAY(15, 0, -1, -1) == 0 && says("source=fpvos\nchannel=CH 15\nmhz=5839\nvideo=0\n"));
    struct stat a, b;
    assert(stat(STATUS, &a) == 0 && SAY(15, 0, -1, -1) == 0 && stat(STATUS, &b) == 0 && a.st_ino == b.st_ino); /* nothing new yet */
    assert(SAY(15, 0, 2, -1) == 1 && says("source=fpvos\nchannel=CH 15\nmhz=5839\nvideo=0\n")); /* changed within 2 s */
    assert(SAY(15, 1, 3, -1) == 0 && says("source=fpvos\nchannel=CH 15\nmhz=5839\nvideo=1\nsignal=3\n")); /* a picture: at once */
    assert(SAY(15, 1, 3, 0) == 1); /* disarmed can wait, armed cannot, and "not known any more" neither */
    age(STATUS, 3);
    assert(SAY(15, 1, 3, 0) == 0 && says("source=fpvos\nchannel=CH 15\nmhz=5839\nvideo=1\nsignal=3\narmed=0\n"));
    assert(SAY(15, 1, 3, -1) == 0 && says("source=fpvos\nchannel=CH 15\nmhz=5839\nvideo=1\nsignal=3\n"));
    assert(SAY(15, 1, 3, 1) == 0 && says("source=fpvos\nchannel=CH 15\nmhz=5839\nvideo=1\nsignal=3\narmed=1\n"));
    age(STATUS, 3);
    usleep(5000);
    char was[256];
    snprintf(was, sizeof was, "%s", text_of(STATUS));
    assert(SAY(15, 1, 3, 1) == 0 && strcmp(was, text_of(STATUS)) != 0); /* unchanged: only the time is new */
    assert(says("source=fpvos\nchannel=CH 15\nmhz=5839\nvideo=1\nsignal=3\narmed=1\n"));
    assert(access(STATUS ".tmp", F_OK) != 0);
    age(STATUS, -100); /* the clock was set back */
    assert(SAY(24, 1, 9, -1) == 0 && says("source=fpvos\nchannel=CH 24\nmhz=5770\nvideo=1\nsignal=4\n"));
    fpvos_home_status_drop(TG_PATH_RUN);
    assert(access(STATUS, F_OK) != 0);

    static const char other[] = "source=analog\nchannel=R5\nmhz=5806\nvideo=1\n";
    assert(radio_levels_store(STATUS, other) == 0);
    fpvos_home_status_drop(TG_PATH_RUN);
    assert(!strcmp(text_of(STATUS), other));
    assert(SAY(15, 0, -1, -1) == 0 && fpvos_home_status_ours(text_of(STATUS)));
    fpvos_home_status_drop(TG_PATH_RUN);
}

/* The strip over the picture: while no receiver runs it stays, and says since when the signal is lost */
static void strip(void) {
    assert(fpvos_home_ants((const uint32_t[4]){ 16384, 16384, 0, 0 }) == 12);      /* 0 and 1: R0, R1 */
    assert(fpvos_home_ants((const uint32_t[4]){ 20000, 100, 12000, 9000 }) == 7);
    assert(fpvos_home_ants((const uint32_t[4]){ 0, 0, 0, 0 }) == -1);
    char text[512];
    const int64_t now = radio_ms();
    int64_t at;
#define LEFT(fmt, ...) (snprintf(text, sizeof text, fmt, __VA_ARGS__), radio_text_store(RADIO_SIGNS, text) == 0)
#define LOST(ch, now) fpvos_home_lost(text_of(RADIO_SIGNS), ch, now, &at)
    assert(LEFT("source=fpvos\nchannel=CH 15\nlink=4\nat=%lld\n", (long long)now));
    assert(LOST("CH 15", now + 700) == now && at == now);                          /* there was a picture until then */
    assert(LOST("CH 16", now + 700) == 0 && LOST("CH 15", now + 20000) == 0 && LOST("CH 15", now - 5) == 0);
    fpvos_home_signs_keep(15);
    assert(!strstr(text_of(RADIO_SIGNS), "lost="));                                /* the receiver writes: not ours to say */
    assert(LEFT("source=fpvos\nchannel=CH 15\nlink=4\nat=%lld\n", (long long)(now - 3000)));
    fpvos_home_signs_keep(15);
    assert(LOST("CH 15", radio_ms()) == now - 3000 && at >= now && strstr(text_of(RADIO_SIGNS), "lost="));
    assert(LEFT("source=fpvos\nchannel=CH 15\nat=%lld\n", (long long)(now - 3000))); /* it listened, without any picture */
    fpvos_home_signs_keep(15);
    assert(LOST("CH 15", radio_ms()) == 0 && at >= now && !strstr(text_of(RADIO_SIGNS), "lost="));
    radio_signs_end("analog");
    assert(access(RADIO_SIGNS, F_OK) == 0);
    radio_signs_end("fpvos");
    assert(access(RADIO_SIGNS, F_OK) != 0);
}

/* Record in the home screen's bar: one press for each request, and what is so is said */
static void records(void) {
    char boot[64], text[200];
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    home_record_step(1);
    assert(!g_presses && strstr(text_of(RADIO_ROOT "/" RADIO_RECORDING_FILE), "source=fpvos\non=0\n"));
    snprintf(text, sizeof text, "boot=%s\nseq=1\nsource=fpvos\non=1\n", boot);
    assert(radio_text_store(RADIO_ROOT "/" RADIO_RECORD_FILE, text) == 0);
    home_record_step(1);
    home_record_step(1);
    assert(g_presses == 1 && g_records && strstr(text_of(RADIO_ROOT "/" RADIO_RECORDING_FILE), "\non=1\n"));
    home_record_step(0);
    assert(access(RADIO_ROOT "/" RADIO_RECORDING_FILE, F_OK) != 0);
    g_presses = g_records = 0;
}

#define LOCK TG_PATH_RUN "/fpvos/" TG_FPVOS_LOCK_FILE
/* A program that never runs has the lock. It is left alone until the home screen wants the radio back and no DJI aircraft is armed */
static void hangs(void) {
#ifdef __linux__
    int st;
    const pid_t pid = fork();
    if (pid == 0) {
        const int fd = open(LOCK, O_RDWR | O_CREAT, 0644);          /* (kept over the exec) */
        if (fd < 0 || flock(fd, LOCK_EX) != 0) _exit(1);
        execl("/bin/sleep", "fpvos_view", "1000", (char *)NULL);
        _exit(1);
    }
    for (int i = 0; i < 300 && !radio_unhang_holder(LOCK, "fpvos_view"); i++) usleep(10000);
    assert(radio_unhang_holder(LOCK, "fpvos_view") == pid);
    usleep(100000);
    kill(pid, SIGSTOP);
    usleep(10000);
    want("fpvos", "CH 24");
    for (int i = 0; i < 2 * RADIO_HANGS_MS / ROUND_MS; i++) unhang_step(1, LOCK);
    want(RADIO_NONE, "");
    g_flying = 1;
    for (int i = 0; i < 2 * RADIO_HANGS_MS / ROUND_MS; i++) unhang_step(1, LOCK);
    g_flying = 0;
    assert(waitpid(pid, &st, WNOHANG) == 0);
    for (int i = 0; i < 1 + RADIO_WAKES_MS / ROUND_MS; i++) unhang_step(1, LOCK);
    assert(waitpid(pid, &st, 0) == pid && WIFSIGNALED(st) && WTERMSIG(st) == SIGKILL);
    assert(strstr(text_of(WHY), "\nwhy=fpvOS hung and was ended\n"));
    unhang_step(0, LOCK);
#endif
}

int main(void) {
    static const tg_host host = { .log = t_log, .path = t_path };
    static const char *const conf = RADIO_ROOT "/data/fpvos/fpvos.conf", *const leave = TG_PATH_RUN "/fpvos/" TG_FPVOS_LEAVE_FILE,
                      *const status = TG_PATH_RUN "/fpvos/" TG_HOME_STATUS;
    assert(system("rm -rf '" RADIO_ROOT "' && mkdir -p '" RADIO_HOME_DIR "' '" RADIO_ROOT "/data/fpvos' '" TG_PATH_RUN "/fpvos' '" TG_PATH_RUN "/menu' '" TG_PATH_RUN "/radio'") == 0);
    H = &host;
    snprintf(g_run, sizeof g_run, "%s", TG_PATH_RUN "/fpvos");
    assert(radio_managed());
    picture();

    obey_step(0); /* power-on: nothing is wanted */
    assert(!requests() && access(leave, F_OK) != 0);
    want("fpvos", "CH 24");
    obey_step(0);
    assert(requests() == 1 && !strcmp(text_of(conf), "channel=24\n"));
    obey_step(0);
    obey_step(1);
    assert(!requests());
    want("fpvos", "CH 23"); /* while it runs: the session does that itself, it is neither ended nor started */
    obey_step(1);
    assert(!requests() && access(leave, F_OK) != 0 && !strcmp(text_of(conf), "channel=24\n"));
    want(RADIO_NONE, "");
    obey_step(1);
    assert(unlink(leave) == 0);
    obey_step(0);
    want("fpvos", "scan"); /* has none */
    obey_step(0);
    want("fpvos", "CH 1"); /* we do not transmit there */
    obey_step(0);
    assert(strstr(text_of(WHY), "\nwhy=fpvOS does not have this channel\n"));
    want("fpvos", "CH 15");
    g_flying = 1;
    obey_step(0);
    g_flying = 0;
    assert(strstr(text_of(WHY), "\nwhy=Not available: drone armed\n")); /* the first reason of each request, for the home screen */
    assert(!requests() && !strcmp(text_of(conf), "channel=24\n"));

    want("fpvos", RADIO_PROBE); /* a look: started the same way, and the last channel stays */
    obey_step(0);
    assert(requests() == 1 && !strcmp(text_of(conf), "channel=24\n"));
    obey_step(1);
    want(RADIO_NONE, "");
    obey_step(1);
    assert(!requests() && unlink(leave) == 0);
    obey_step(0);
    want("fpvos", RADIO_PROBE);
    g_flying = 1;
    obey_step(0);
    g_flying = 0;
    assert(!requests() && strstr(text_of(WHY), "\nwhy=Not available: drone armed\n"));

    strip();
    records();
    hangs();

    /* the note that our firmware is on the radio: an old or an empty one goes, and DJI's radio is not reset for it */
    static const char *const radio = TG_PATH_RUN "/fpvos/" TG_FPVOS_RADIO_FILE, *const lock = TG_PATH_RUN "/fpvos/" TG_FPVOS_LOCK_FILE,
                      *const reset = RADIO_ROOT "/reset";
    char boot[64];
    snprintf(g_bin, sizeof g_bin, "%s", RADIO_ROOT "/stock");
    FILE *sh = fopen(g_bin, "w");
    assert(sh && fprintf(sh, "#!/bin/sh\n: > %s\n", reset) > 0 && fclose(sh) == 0 && chmod(g_bin, 0755) == 0);
    assert(radio_text_store(radio, "") == 0);
    restore_step(radio, lock);
    assert(access(radio, F_OK) != 0);
    assert(radio_text_store(radio, "00000000-0000-0000-0000-000000000000\n") == 0);
    restore_step(radio, lock);
    assert(access(radio, F_OK) != 0);
    usleep(300000);
    assert(access(reset, F_OK) != 0);
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    char line[72];
    snprintf(line, sizeof line, "%s\n", boot);
    assert(radio_text_store(radio, line) == 0);
    restore_step(radio, lock); /* of this one: a killed session's */
    for (int i = 0; i < 300 && access(reset, F_OK) != 0; i++) usleep(10000);
    assert(access(reset, F_OK) == 0 && access(radio, F_OK) == 0);
    for (int n = 0; n < TRIES + 2; n++) { /* started again before the next try would be due, and killed again: put back each time, at once */
        assert(unlink(reset) == 0 && radio_text_store(radio, line) == 0);
        restore_step(radio, lock);
        for (int i = 0; i < 300 && access(reset, F_OK) != 0; i++) usleep(10000);
        assert(access(reset, F_OK) == 0);
    }
    for (int n = 1; n < TRIES; n++) for (int i = 0; i <= RETRY_ROUNDS; i++) restore_step(radio, lock);
    usleep(300000);
    assert(unlink(reset) == 0);
    for (int i = 0; i < 2 * RETRY_ROUNDS; i++) restore_step(radio, lock); /* the same note: three tries, then no more */
    usleep(300000);
    assert(access(reset, F_OK) != 0 && unlink(radio) == 0);

    /* a killed session: its picture is not said to be there any more. A failure stays for the console */
    assert(SAY(15, 1, 4, -1) == 0 && tg_status_store(status, "tone=red\nvalue=Failed\n") == 0);
    idle_step(status);
    assert(access(STATUS, F_OK) != 0 && !strcmp(text_of(status), "tone=red\nvalue=Failed\n"));
    unlink(status);
    idle_step(status);
    assert(strstr(text_of(status), "value=Off\nshort=Off\n"));

    assert(system("rm -rf '" RADIO_ROOT "'") == 0);
    printf("fpvos_home_test: OK\n");
    return 0;
}
