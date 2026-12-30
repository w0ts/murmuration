/*
 * fpvos_session.c — the session the menu starts, and who has the radio (fpvos_session.h).
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "fpvos_session.h"

#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#ifdef __linux__
#include <sys/prctl.h>
#endif

#include "camera_first.h"
#include "fpvos_goggles_heat.h"
#include "fpvos_view_internal.h"
#include "fpvos_channels.h"
#include "fpvos_home.h"
#include "fpvos_probe.h"
#include "fpvos_rate.h"
#include "fpvos_unit.h"
#include "fpvos_video.h"
#include "fpvos_width.h"
#include "leftover.h"
#include "radio_pause.h"
#include "radio_start.h"
#include "radio_between.h"
#include "tg_contract.h"
#include "tg_fpvos_contract.h"
#include "tg_oom.h"
#include "tg_status.h"

#define POLL_MS 100
#ifndef STOP_MS
#define STOP_MS 45000   /* for the child to put DJI's firmware back */
#endif

static int64_t mono_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

int fpvos_run_file(char *out, size_t cap, const char *name) {
    const int n = snprintf(out, cap, "%s/fpvos/%s", fpvos_run_root(), name);
    return n > 0 && (size_t)n < cap ? 0 : -1;
}

/* ---- who has the radio ---- */

int fpvos_radio_claim(const char **why) {
    char path[320];
    *why = "cannot create the lock file";
    snprintf(path, sizeof path, "%s/%s", fpvos_run_root(), TG_FPVOS_OPEN_OFDM_LOCK);
    if (fpvos_lock_held(TG_PATH_ANALOG_DIR "/" TG_FPVOS_ANALOG_LOCK)) { *why = "Analog has the radio"; return -1; }
    if (fpvos_lock_held(path)) { *why = "OpenOFDM has the radio"; return -1; }
    snprintf(path, sizeof path, "%s/%s", fpvos_run_root(), TG_FPVOS_RAVEN_LOCK);
    if (fpvos_lock_held(path) || fpvos_lock_held(TG_FPVOS_RAVEN_STANDALONE_LOCK)) { *why = "Raven has the radio"; return -1; }
    if (fpvos_run_file(path, sizeof path, TG_FPVOS_FLYING_FILE) != 0) return -1;
    if (access(path, F_OK) == 0) { *why = "Not available: drone armed"; return -1; }

    if (fpvos_run_file(path, sizeof path, "") != 0) return -1;
    (void)mkdir(path, 0771);
    if (fpvos_run_file(path, sizeof path, TG_FPVOS_LOCK_FILE) != 0) return -1;
    const int fd = open(path, O_RDWR | O_CREAT, 0644); /* no O_CLOEXEC: the child holds it too */
    if (fd < 0) return -1;
    for (int i = 0; i < 20; i++) { /* who only looks holds it for a moment */
        if (flock(fd, LOCK_EX | LOCK_NB) == 0) return 0; /* fd stays open until the process ends */
        usleep(10000);
    }
    close(fd);
    *why = "fpvOS already runs";
    return -1;
}

int fpvos_radio_claimed(void) {
    char path[320];
    return fpvos_run_file(path, sizeof path, TG_FPVOS_LOCK_FILE) == 0 && fpvos_lock_held(path);
}

static int boot_id(char *out, size_t cap) {
    const int fd = open("/proc/sys/kernel/random/boot_id", O_RDONLY | O_CLOEXEC);
    if (fd < 0) return -1;
    const ssize_t n = read(fd, out, cap - 1);
    close(fd);
    if (n <= 0) return -1;
    out[n] = 0;
    return 0;
}

static int g_refused;
int fpvos_radio_refused(void) { return g_refused; }

int fpvos_radio_load(const s2_load_plan *plan, const volatile int *stop) {
    char path[320], id[64];
    const int before = fpvos_radio_taken(); /* our firmware is on it already, left by a session that was killed */
    if (fpvos_run_file(path, sizeof path, TG_FPVOS_RADIO_FILE) != 0 || boot_id(id, sizeof id) != 0 ||
        (tg_status_store(path, id) != 0 && !fpvos_radio_taken())) { /* no room, but noted before in this boot: as good */
        fprintf(stderr, "fpvos_view: cannot note that the radio is taken: %s\n", strerror(errno));
        return -1;
    }
    g_refused = radio_between_over(FPVOS_HOME_ME, stop) != 0;
    if (g_refused) {
        if (!before) (void)unlink(path);
        fprintf(stderr, "fpvos_view: another receiver still has the radio\n");
        return -1;
    }
    return s2_radio_load_volatile(plan, stop);
}

int fpvos_radio_stock(void) {
    char path[320];
    if (g_refused) return 0; /* it is the other one's, which puts DJI's firmware back */
    if (s2_radio_stock(1) != 0) return -1;
    if (fpvos_run_file(path, sizeof path, TG_FPVOS_RADIO_FILE) == 0) (void)unlink(path);
    return 0;
}

int fpvos_radio_leave(void) {
    if (g_refused) return 0;
    const radio_peer *const next = radio_next_peer(FPVOS_HOME_ME);
    if (next && s2_radio_rest() == 0 && radio_between_say(FPVOS_HOME_ME) == 0) {
        fprintf(stderr, "fpvos_view: the radio rests for %s, DJI's firmware is not loaded in between\n", next->name);
        return 0;
    }
    return fpvos_radio_stock();
}

int fpvos_radio_taken(void) {
    char path[320], mark[64], id[64];
    if (fpvos_run_file(path, sizeof path, TG_FPVOS_RADIO_FILE) != 0 || radio_read(path, mark, sizeof mark) <= 0 || boot_id(id, sizeof id) != 0) return 0;
    mark[strcspn(mark, "\n")] = 0;
    id[strcspn(id, "\n")] = 0;
    if (radio_note_kind(path) == RADIO_NOTE_BETWEEN) return 0; /* it rests in its ROM */
    return !strcmp(mark, id); /* of an earlier start of the goggles: the radio was off since, and DJI's must not be reset for it */
}

/* ---- status and log ---- */

static int g_status_on;

static void status_write(int with_pid, const char *tone, const char *value, const char *detail, const char *shortv, int level) {
    static char last[512];
    char path[320], text[512];
    if (!g_status_on || fpvos_run_file(path, sizeof path, TG_HOME_STATUS) != 0) return;
    int n = with_pid ? tg_status_self(text, sizeof text) : 0;
    if (n < 0 || (size_t)n >= sizeof text) return;
    n += snprintf(text + n, sizeof text - (size_t)n, "tone=%s\nvalue=%s\ndetail=%s\nshort=%s\npill=picture %s -\n",
                  tone, value, detail, shortv, tone);
    if ((size_t)n >= sizeof text) return;
    if (level >= 0) n += snprintf(text + n, sizeof text - (size_t)n, "glyph=signal\nlevel=%d\n", level);
    if ((size_t)n >= sizeof text || !strcmp(text, last)) return;
    if (tg_status_store(path, text) == 0) memcpy(last, text, sizeof last);
}

void fpvos_session_status_on(void) { g_status_on = 1; }

void fpvos_session_status(const char *tone, const char *value, const char *detail, const char *shortv, int level) {
    status_write(1, tone, value, detail, shortv, level);
}

static struct { int channel, video, level, armed; } g_picture = { 0, 0, -1, -1 };
int fpvos_session_picture(int channel, int video, int level) {
    static int said;
    g_picture.channel = channel, g_picture.video = video, g_picture.level = level;
    if (!g_status_on || !radio_managed()) return 0;
    const int r = fpvos_home_status_store(fpvos_run_root(), channel, video, level, g_picture.armed);
    if (r < 0 && !said++) printf("session: the home screen cannot be told of the picture: %s\n", strerror(errno));
    return r > 0;
}

void fpvos_session_armed(int armed) {
    if (armed == g_picture.armed) return;
    g_picture.armed = armed;
    if (g_picture.channel) (void)fpvos_session_picture(g_picture.channel, g_picture.video, g_picture.level);
}

void fpvos_session_picture_ended(void) {
    if (g_status_on && radio_managed()) fpvos_home_status_drop(fpvos_run_root()), radio_signs_end(FPVOS_HOME_ME);
}

void fpvos_session_log_cap(void) {
    struct stat st;
    if (g_status_on && fstat(STDOUT_FILENO, &st) == 0 && S_ISREG(st.st_mode) && st.st_size > TG_FPVOS_LOG_MAX_BYTES)
        (void)ftruncate(STDOUT_FILENO, 0);
}

/* anew: else what the last session said stays, unless it is full */
static void log_open(int anew) {
    char path[320];
    if (fpvos_run_file(path, sizeof path, TG_FPVOS_LOG_FILE) != 0) return;
    const int fd = open(path, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0644);
    struct stat st;
    if (fd < 0) return;
    if (anew || (fstat(fd, &st) == 0 && st.st_size > TG_FPVOS_LOG_MAX_BYTES)) (void)ftruncate(fd, 0);
    (void)dup2(fd, STDOUT_FILENO);
    (void)dup2(fd, STDERR_FILENO);
    close(fd);
    setvbuf(stdout, NULL, _IOLBF, 0);
}

/* ---- settings (mod.json "config") ---- */

/* What the file says for `key`, "" if nothing */
static const char *setting_in(const char *path, const char *key, char *line, size_t cap) {
    const size_t n = strlen(key);
    int found = 0;
    FILE *f = fopen(path, "re");
    while (f && !found && fgets(line, (int)cap, f)) found = !strncmp(line, key, n) && line[n] == '=';
    if (f) fclose(f);
    return found ? line + n + 1u : NULL;
}

static int data_path(char *out, size_t cap, const char *name);

/* The page's. What it does not have (yet: never tried with an air unit) comes from the bench file in the data directory, key=value as well:
 * docs/bench-settings.md. No such file as delivered */
static const char *setting(const char *key, char *line, size_t cap) {
    const char *path = getenv("FPVOS_SETTINGS"); /* tests */
    char bench[320];
    const char *v = setting_in(path && *path ? path : TG_PATH_CONFIG "/" TG_FPVOS_SETTINGS_FILE, key, line, cap);
    if (!v && data_path(bench, sizeof bench, TG_FPVOS_BENCH_FILE) == 0) v = setting_in(bench, key, line, cap);
    return v ? v : "";
}

int fpvos_setting_width(void) {
    char line[128];
    const int mhz = fpvos_width_parse(setting(TG_FPVOS_WIDTH_KEY, line, sizeof line));
    return mhz ? mhz : TG_FPVOS_WIDTH_DEFAULT_MHZ;
}

static int data_path(char *out, size_t cap, const char *name) {
    const char *data = getenv("TG_DATA_DIR");
    const int n = snprintf(out, cap, "%s/%s", data && *data ? data : TG_PATH_DATA "/fpvos", name);
    return n > 0 && (size_t)n < cap ? 0 : -1;
}

/* The first line of a file in the data directory, without its end; "" if there is none */
static const char *data_line(const char *name, char *line, size_t cap) {
    char path[320];
    FILE *f = data_path(path, sizeof path, name) == 0 ? fopen(path, "re") : NULL;
    if (!f || !fgets(line, (int)cap, f)) line[0] = 0;
    if (f) fclose(f);
    line[strcspn(line, "\r\n")] = 0;
    return line;
}

/* Whole or not at all, also if the goggles are switched off meanwhile. "": no such file */
static int data_put(const char *name, const char *text) {
    char path[320], part[330];
    if (data_path(path, sizeof path, name) != 0) return -1;
    if (!*text) return unlink(path) == 0 || errno == ENOENT ? 0 : -1;
    snprintf(part, sizeof part, "%s.new", path);
    FILE *f = fopen(part, "we");
    if (!f) return -1;
    int ok = fputs(text, f) >= 0 && fflush(f) == 0 && fsync(fileno(f)) == 0;
    ok &= fclose(f) == 0;
    if (ok && rename(part, path) == 0) return 0;
    (void)unlink(part);
    return -1;
}

/* "VTX control": off as delivered. Only with it the air unit is told more than its power and low power: the camera's and the encoder's settings, the
 * video mode, strips, Refresh Sync, and where to go */
int fpvos_setting_control(void) {
    char line[128];
    return *setting(TG_FPVOS_CONTROL_KEY, line, sizeof line) == '1';
}

/* Whether the link may go to another channel than the one it was started on. Not under a home screen: that one chooses the channel, and has the
 * receiver started again for another */
int fpvos_channel_moves(void) { return fpvos_setting_control() && !radio_managed(); }

/* "Record while armed": off as delivered */
int fpvos_setting_auto_record(void) {
    char line[128];
    return *setting(TG_FPVOS_AUTO_RECORD_KEY, line, sizeof line) == '1';
}

/* The setting "VTX power". With "VTX control" the list `channels --power` comes first, which has a file of its own */
int fpvos_setting_power(void) {
    char line[128];
    const int power = fpvos_setting_control() ? atoi(data_line(TG_FPVOS_POWER_FILE, line, sizeof line)) : -1;
    if (fpvos_air_level(power) >= 0) return power;
    return fpvos_air_parse(setting(TG_FPVOS_AIR_POWER_KEY, line, sizeof line), TG_FPVOS_AIR_POWER_DEFAULT);
}

fpvos_air_want fpvos_setting_air(void) {
    char line[128];
    fpvos_air_want w = { .power = fpvos_setting_power() };
    w.low_power = *setting(TG_FPVOS_LOW_POWER_KEY, line, sizeof line) != '0';
    return w;
}

int fpvos_setting_video(ar8030_picture_mode *m) {
    char line[128];
    const char *s = fpvos_setting_control() ? data_line(TG_FPVOS_VIDEO_FILE, line, sizeof line) : "";
    const int row = fpvos_video_parse(s, strlen(s));
    *m = k_fpvos_video[row < 0 ? FPVOS_VIDEO_DEFAULT : row].ask;
    return row >= 0;
}

/* Strips need to know the size of the picture. Else the air unit is asked only for a mode that was chosen, and what comes is shown */
int fpvos_setting_asks_video(ar8030_picture_mode *m) { return fpvos_setting_video(m) || fpvos_setting_strips() > 1; }

int fpvos_setting_max_mcs(void) {
    static const fpvos_choice k[] = { { "MCS 8", 8 }, { "MCS 6", 6 }, { "MCS 5", 5 }, { "MCS 3", 3 }, { "MCS 0", 0 }, { NULL, 0 } };
    char line[128];
    return fpvos_choice_parse(k, setting(TG_FPVOS_MAX_MCS_KEY, line, sizeof line), -1);
}

int fpvos_setting_profile(void) {
    static const fpvos_choice k[] = { { "Low latency", FPVOS_PROFILE_LOW }, { "Balanced", FPVOS_PROFILE_BALANCED }, { "Quality", FPVOS_PROFILE_QUALITY }, { NULL, 0 } };
    char line[128];
    return fpvos_choice_parse(k, setting(TG_FPVOS_PROFILE_KEY, line, sizeof line), FPVOS_PROFILE_STANDARD);
}

int fpvos_setting_strips(void) {
    static const fpvos_choice k[] = { { "2", 2 }, { "3", 3 }, { "4", 4 }, { NULL, 0 } };
    char line[128];
    return fpvos_setting_control() ? fpvos_choice_parse(k, setting(TG_FPVOS_STRIPS_KEY, line, sizeof line), 1) : 1;
}

int fpvos_setting_sync(void) {
    char line[128];
    return fpvos_setting_control() && *setting(TG_FPVOS_SYNC_KEY, line, sizeof line) == '1';
}

void fpvos_strips_try(int strips) {
    char text[16] = "", path[320];
    if (strips) snprintf(text, sizeof text, "%d\n", strips);
    if (data_put(TG_FPVOS_STRIPS_TRY_FILE, text) != 0) printf("session: %s: %s\n", TG_FPVOS_STRIPS_TRY_FILE, strerror(errno));
    const int dir = strips && data_path(path, sizeof path, "") == 0 ? open(path, O_RDONLY | O_CLOEXEC) : -1; /* its name has to be there too */
    if (dir < 0) return;
    (void)fsync(dir);
    (void)close(dir);
}

int fpvos_strips_tried(int strips) {
    char line[16];
    const int was = atoi(data_line(TG_FPVOS_STRIPS_TRY_FILE, line, sizeof line));
    if (was && was != strips) fpvos_strips_try(0);
    return was && was == strips;
}

void fpvos_setting_air_set(int32_t want[FPVOS_SETS]) {
    char line[128];
    for (int i = 0; i < FPVOS_SETS; i++) want[i] = fpvos_choice_parse(k_fpvos_set[i].choices, setting(k_fpvos_set[i].key, line, sizeof line), k_fpvos_set[i].usual);
    if (want[FPVOS_SET_WB] != FPVOS_WB_KELVIN) return;
    const int k = atoi(setting(TG_FPVOS_WB_KELVIN_KEY, line, sizeof line));
    want[FPVOS_SET_WB] = k >= TG_FPVOS_WB_KELVIN_MIN && k <= TG_FPVOS_WB_KELVIN_MAX ? k : TG_FPVOS_WB_KELVIN_DEFAULT;
}

/* ---- the settings of one air unit (fpvos_unit.h) ---- */

static void unit_file(const uint8_t air[4], char out[24]) {
    char id[9];
    fpvos_unit_name(air, id);
    snprintf(out, 24, TG_FPVOS_UNIT_FILE "-%s", id);
}

/* What the page and the lists have now, under this one's address */
static int unit_put_away(const uint8_t air[4]) {
    fpvos_unit u;
    char name[24], text[1024], pair[64], line[128];
    size_t n = 0;
    fpvos_unit_usual(&u);
    for (size_t i = 0; i < FPVOS_UNIT_KEYS; i++) {
        snprintf(pair, sizeof pair, "%s=%.40s", k_fpvos_unit[i].key, setting(k_fpvos_unit[i].key, line, sizeof line));
        fpvos_unit_line(&u, pair);
        if (fpvos_unit_pair(&u, i, pair, sizeof pair) > 0) n += (size_t)snprintf(text + n, sizeof text - n, "%s\n", pair);
    }
    for (size_t i = 0; i < FPVOS_UNIT_FILES; i++)
        n += (size_t)snprintf(text + n, sizeof text - n, "%s=%s\n", k_fpvos_unit_file[i], data_line(k_fpvos_unit_file[i], line, sizeof line));
    unit_file(air, name);
    return n < sizeof text ? data_put(name, text) : -1;
}

/* The page has one writer, which knows its lock: tinkerglass's own tgd. Between fork and exec there are only system calls: other threads may
 * hold any lock */
static pid_t unit_write_page(const fpvos_unit *u) {
    static char pairs[FPVOS_UNIT_KEYS][64];
    extern char **environ;
    const char *tgd = getenv("FPVOS_TGD"); /* tests */
    if (!tgd || !*tgd) tgd = TG_PATH_CURRENT "/" TG_FILE_TGD;
    char *argv[5 + FPVOS_UNIT_KEYS] = { (char *)"tgd", (char *)"config", (char *)"set", (char *)"fpvos" }, *envp[128];
    for (size_t i = 0; i < FPVOS_UNIT_KEYS; i++) {
        (void)fpvos_unit_pair(u, i, pairs[i], sizeof pairs[i]);
        argv[4 + i] = pairs[i];
    }
    int n = 0;
    for (char **e = environ; e && *e && n < 127; e++) if (strncmp(*e, "LD_PRELOAD=", 11) != 0) envp[n++] = *e;
    envp[n] = NULL;
    fflush(stdout);
    const pid_t pid = fork();
    if (pid == 0) {
        for (int i = 3; i < 1024; i++) (void)close(i); /* the radio, the display and the session's lock must not stay open in it */
        execve(tgd, argv, envp);
        _exit(127);
    }
    return pid;
}

static int unit_mark(const fpvos_unit_mark *m) {
    char text[32];
    return fpvos_unit_mark_text(m, text, sizeof text) > 0 ? data_put(TG_FPVOS_UNIT_FILE, text) : -1;
}

int fpvos_unit_done(const uint8_t air[4]) {
    fpvos_unit_mark m = { .known = 1 };
    memcpy(m.air, air, 4u);
    return unit_mark(&m);
}

int fpvos_unit_use(const uint8_t air[4], pid_t *writer) {
    char line[128], name[24], path[320];
    fpvos_unit_mark m;
    fpvos_unit u;
    fpvos_unit_mark_read(&m, data_line(TG_FPVOS_UNIT_FILE, line, sizeof line));
    const int what = fpvos_unit_step(&m, air);
    if (what == FPVOS_UNIT_SAME) return 0;
    if (what == FPVOS_UNIT_TAKE) return fpvos_unit_done(air);
    if (what == FPVOS_UNIT_SWAP && unit_put_away(m.air) != 0) return -1;
    m.changing = 1;
    memcpy(m.next, air, 4u);
    if (unit_mark(&m) != 0) return -1;
    fpvos_unit_usual(&u);
    unit_file(air, name);
    FILE *f = data_path(path, sizeof path, name) == 0 ? fopen(path, "re") : NULL;
    printf("session: the settings of air unit %s from now on%s\n", name + sizeof TG_FPVOS_UNIT_FILE, f ? "" : ", the defaults: it is new");
    while (f && fgets(line, sizeof line, f)) fpvos_unit_line(&u, line);
    if (f) fclose(f);
    for (size_t i = 0; i < FPVOS_UNIT_FILES; i++) if (data_put(k_fpvos_unit_file[i], u.file[i]) != 0) return -1;
    *writer = unit_write_page(&u);
    return *writer > 0 ? 1 : -1;
}

/* ---- the supervisor ---- */

/* The channel list, or another aircraft chosen in Select Aircraft, wants the session to end. */
int fpvos_session_left(void) {
    char p[320];
    return fpvos_run_file(p, sizeof p, TG_FPVOS_LEAVE_FILE) == 0 && unlink(p) == 0;
}

/* What the home screen and its pairing want of the session that runs. Their answer is another start of the receiver: the
 * session keeps the radio meanwhile, or the home screen would take it for ended. */
typedef struct { int channel, pair; } session_plan;

/* 1: another plan than the one that runs */
static int plan_changed(session_plan *p) {
    char f[320];
    if (!radio_managed()) return 0;
    const radio_want w = radio_wanted_now();
    const int ch = !strcmp(w.source, FPVOS_HOME_ME) ? fpvos_home_channel(w.channel) : -1; /* not us: the preload ends the session */
    if (ch >= 0 && ch != p->channel) {
        *p = (session_plan){ .channel = ch };
        return 1;
    }
    if (fpvos_run_file(f, sizeof f, TG_FPVOS_PAIR_FILE) != 0 || unlink(f) != 0 || p->pair || p->channel != TG_FPVOS_PAIRING_CHANNEL) return 0;
    p->pair = 1;
    return 1;
}

/* In the receiver: the session that started it was killed. The radio stays ours then: the home screen asks once more, and until then the
 * preload has it in its hands (radio_give_back). The transmitter is off 200 ms after our last word (FPVOS_SCHED_HB_MAX). */
int fpvos_session_crashed(int session, int parent) {
    char flying[320];
    return session && getppid() != parent && radio_managed() && radio_is_wanted(FPVOS_HOME_ME) &&
           fpvos_run_file(flying, sizeof flying, TG_FPVOS_FLYING_FILE) == 0 && access(flying, F_OK) != 0;
}

/* mode: the video to have the air unit send, NULL: whatever comes */
static pid_t child_start(const char *assets, int channel, int pair, int slow, const ar8030_picture_mode *mode) {
    char a[360], c[24], w[24], v[48];
    snprintf(a, sizeof a, "--assets=%s", assets);
    snprintf(c, sizeof c, "--channel=%d", channel);
    snprintf(w, sizeof w, "--width=auto:%d", fpvos_setting_width());
    /* All four antennas, at every width */
    char *argv[12] = { (char *)"fpvos_view", (char *)"join", (char *)"--session", a, c, (char *)"--live-tx", w, (char *)"--quad" };
    int n = 8;
    if (mode) {
        snprintf(v, sizeof v, "--video=%ux%u@%u", mode->width, mode->height, mode->fps);
        argv[n++] = v;
    }
    if (pair) argv[n++] = (char *)"--bind";
    if (slow) (void)setenv(RADIO_SLOW_ENV, "1", 1); /* one thread here */
    else (void)unsetenv(RADIO_SLOW_ENV);
    radio_start_hand_on();
    fflush(stdout);
    const pid_t parent = getpid(), pid = fork();
    if (pid == 0) {
#ifdef __linux__
        (void)prctl(PR_SET_PDEATHSIG, SIGTERM); /* it must not go on without us */
#endif
        if (getppid() != parent) _exit(FPVOS_END_STOPPED);
        tg_oom_raise(TG_OOM_RECEIVER); /* not the session: it gives the radio back when the picture was ended */
        execv("/proc/self/exe", argv);
        _exit(127);
    }
    char noted[320];
    if (pid > 0 && radio_managed() && (fpvos_run_file(noted, sizeof noted, LEFTOVER_FILE) != 0 || leftover_note(noted, pid) != 0)) /* preload/guard.c */
        printf("session: the receiver is not written down: if we are killed and it hangs, it keeps the radio\n");
    return pid;
}

static void left_look(void) {
    if (!fpvos_session_left()) return;
    printf("session: another aircraft or channel was chosen\n");
    if (radio_is_wanted(FPVOS_HOME_ME) && radio_left_say(FPVOS_HOME_ME) != 0) /* past the home screen: no crash */
        printf("session: the home screen cannot be told: %s\n", strerror(errno));
    g_stop = 1;
}

#ifndef FPVOS_SOC_DIR
#define FPVOS_SOC_DIR TG_PATH_SOC_MONITOR
#endif
#define COOL_MS 5000 /* the radio's own sensors are only looked at with our program on it: not again at once */

/* A receiver ended for heat, and none has transmitted since: kept over all that can end the ones after it (another channel, a radio that did not
 * start, a crash). Only a link proves that the radio core let one send again, and a receiver that is told of the heat asks it for more */
static int hot_since(int hot, int code) {
    return code == FPVOS_END_HOT || (hot && code != FPVOS_END_LOST && code != FPVOS_END_NO_MODE);
}

/* The same for who comes after this session (fpvos_session.h). Who leaves fpvOS and chooses it again has not cooled the goggles */
#define HOT_FILE "hot"
static int hot_noted(void) {
    char path[320], boot[64], text[72];
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    return boot[0] && fpvos_run_file(path, sizeof path, HOT_FILE) == 0 && radio_read(path, text, sizeof text) > 0 && !strcmp(text, boot);
}
int fpvos_was_hot(void) { return getenv(FPVOS_WAS_HOT_ENV) != NULL || hot_noted(); }
int fpvos_hot_note(int hot) {
    char path[320], boot[64];
    if (fpvos_run_file(path, sizeof path, HOT_FILE) != 0) return -1;
    if (!hot) return unlink(path) == 0 || errno == ENOENT ? 0 : -1;
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    if (boot[0] && radio_text_store(path, boot) == 0) return 0;
    printf("session: the heat is not noted for the next receiver: %s\n", strerror(errno));
    return -1;
}

/* No receiver as long as the goggles are too hot for one. `was`: the last one ended for that. `hot`: hot_since(). 1: another plan came meanwhile */
static int cool_wait(int was, int hot, session_plan *plan) {
    const int64_t t0 = mono_ms();
    int told = 0, moved = 0;
    while (!g_stop && (fpvos_soc_stops(fpvos_soc_hottest(FPVOS_SOC_DIR), 0) || (was && mono_ms() - t0 < COOL_MS))) {
        if (!told++) printf("session: waiting for the goggles to cool down\n");
        fpvos_session_status("amber", "Goggles too hot", "Waiting", "Too hot", -1);
        fpvos_home_signs_keep(plan->channel);
        usleep(POLL_MS * 1000u);
        left_look();
        if (!g_stop && plan_changed(plan)) moved = 1;
    }
    if (hot) (void)setenv(FPVOS_WAS_HOT_ENV, "1", 1); /* for the next receiver; one thread here */
    else (void)unsetenv(FPVOS_WAS_HOT_ENV);
    return moved;
}

/* Its exit code, or minus the signal. Ends it on SIGTERM to us, or when fpvos_session_left() says so, or for another plan: *moved is 1 then. */
static int child_wait(pid_t pid, session_plan *plan, int *moved) {
    int64_t asked = 0;
    int killed = 0, tell = 1;
    *moved = 0;
    for (;;) {
        int st;
        const pid_t w = waitpid(pid, &st, WNOHANG);
        if (w == pid) return WIFEXITED(st) ? WEXITSTATUS(st) : -WTERMSIG(st);
        if (w < 0 && errno != EINTR) return -1;
        usleep(POLL_MS * 1000u);
        left_look();
        if (!asked) fpvos_home_signs_keep(plan->channel);
        if (tell && !asked) tell = fpvos_session_picture(plan->channel, 0, -1); /* long before the receiver has anything to say */
        if (!g_stop && !*moved && plan_changed(plan)) {
            printf("session: the home screen wants CH %d%s\n", plan->channel, plan->pair ? ", pairing" : "");
            *moved = 1;
        }
        if ((g_stop || *moved) && !asked) {
            asked = mono_ms();
            if (g_stop) fpvos_session_status("amber", "Stopping", "Back to O4", "Stopping", -1);
            kill(pid, SIGTERM);
        } else if (asked && !killed && mono_ms() - asked > STOP_MS) {
            printf("session: the receiver hangs: killed\n");
            killed = 1;
            kill(pid, SIGKILL);
        }
    }
}

static const char *end_text(int code) {
    switch (code) {
    case FPVOS_END_RADIO:       return "The radio did not start";
    case FPVOS_END_STREAM:      return "The radio stopped";
    case FPVOS_END_NO_AIR_UNIT: return "No air unit heard";
    case FPVOS_END_PAIRING:     return "The air unit is in pairing mode";
    case FPVOS_END_LOST:        return "Air unit lost";
    case FPVOS_END_SCREEN:      return "The screen is in use";
    case FPVOS_END_SETTING:     return "Another setting";
    case FPVOS_END_REFUSED:     return "Another receiver has the radio";
    case FPVOS_END_NO_MODE:     return "The air unit has no such video mode";
    case FPVOS_END_HOT:         return "Goggles too hot";
    case FPVOS_END_BLIND:       return "Goggles: no temperature";
    default:                    return "The receiver crashed";
    }
}

/* The home screen shows it at once, long before the radio is back */
static void home_why(const char *text) {
    if (radio_why_say(FPVOS_HOME_ME, text) != 0) fprintf(stderr, "session: the home screen cannot be told: %s\n", strerror(errno));
}

/* The last channel, for the next start */
static void channel_keep(const char *data_dir, int channel) {
    char path[320], text[16];
    snprintf(path, sizeof path, "%s/" TG_FPVOS_CONF_FILE, data_dir);
    snprintf(text, sizeof text, "%d", channel);
    const char *const kv[][2] = { { "channel", text } };
    if (radio_conf_set(path, kv, 1) != 0) printf("session: the channel is not saved: %s\n", strerror(errno));
}

/* Another plan than before: its name, and it starts afresh */
static const char *plan_take(const session_plan *plan, const char *assets, char *name, size_t cap, fpvos_session_policy *policy) {
    snprintf(name, cap, "%sCH %d", plan->pair ? "Pairing on " : "", plan->pair ? TG_FPVOS_PAIRING_CHANNEL : plan->channel);
    *policy = (fpvos_session_policy){ 0 };
    channel_keep(assets, plan->channel);
    return name;
}

/* DJI's camera view is open: it is closed first (camera_first.h). 0: go on, else the session ends with *r */
static int g_camera_channel;
static int camera_stop(void) { return g_stop || (fpvos_session_left() && (g_stop = 1)); }
static void camera_alive(void) {
    fpvos_session_status("amber", "Starting", "DJI's camera view is closed first", "Starting", -1);
    (void)fpvos_session_picture(g_camera_channel, 0, -1);
}
static int camera_wait(int channel, int *r) {
    char run[320];
    g_camera_channel = channel;
    const int how = fpvos_run_file(run, sizeof run, "") == 0 ? camera_first(run, camera_stop, camera_alive) : CAMERA_GO;
    if (how == CAMERA_GO) return 0;
    printf("session: not started: %s\n", how == CAMERA_STAYS ? "DJI's camera view stays open" : "stopped while DJI's camera view was closed");
    fpvos_session_picture_ended();
    if ((*r = how == CAMERA_STAYS)) {
        home_why(CAMERA_FIRST_WHY);
        status_write(0, "red", "Not started", CAMERA_FIRST_WHY, "Refused", -1);
    } else if (fpvos_run_file(run, sizeof run, TG_HOME_STATUS) == 0) (void)unlink(run);
    return 1;
}

int cmd_session(int argc, char **argv) {
    const int pair = argc > 2 && !strcmp(argv[2], "--pair");
    const char *why = NULL, *assets = getenv("TG_DATA_DIR");
    if (!assets || !*assets) assets = TG_PATH_DATA "/fpvos";
    const int look = !pair && fpvos_look_wanted();
    if (fpvos_radio_claim(&why) != 0) {
        fprintf(stderr, "session: not started: %s\n", why);
        if (strcmp(why, "fpvOS already runs") != 0) { /* else the status is the other one's */
            home_why(why);
            if (look) return 1;
            fpvos_session_status_on();
            status_write(0, "red", "Not started", why, "Refused", -1);
        }
        return 1;
    }
    log_open(!look);
    (void)fpvos_session_left(); /* meant for an earlier one */
    if (look) return fpvos_look(assets); /* it says nothing of a picture, and changes no setting */
    fpvos_session_status_on();

    session_plan plan = { .channel = fpvos_ch_fixed(assets), .pair = pair };
    char old[320];
    if (radio_managed() && fpvos_run_file(old, sizeof old, TG_FPVOS_PAIR_FILE) == 0) (void)unlink(old); /* the same */
    if (radio_managed() && !radio_is_wanted(FPVOS_HOME_ME)) { /* taken back while we started. From here on fpvos_session_left() is for us */
        printf("session: not started: the home screen does not want it any more\n");
        return 0;
    }
    int ended;
    if (camera_wait(plan.channel, &ended)) return ended;
    char name[48];
    snprintf(name, sizeof name, "%sCH %d", plan.pair ? "Pairing on " : "", plan.pair ? TG_FPVOS_PAIRING_CHANNEL : plan.channel);

    fpvos_session_policy policy = { 0 };
    const char *detail = name;
    int code = FPVOS_END_STOPPED, again = 1, moved, slow = 0, hot = hot_noted();
    char channel_file[320] = "";
    (void)fpvos_run_file(channel_file, sizeof channel_file, TG_FPVOS_CHANNEL_FILE);
    ar8030_picture_mode mode, missing = { 0 }; /* missing: the air unit does not have it */
    while (again && !g_stop) {
        moved = cool_wait(code == FPVOS_END_HOT, hot, &plan);
        if (g_stop) break;
        if (moved) detail = plan_take(&plan, assets, name, sizeof name, &policy);
        fpvos_session_status("amber", "Starting", detail, "Starting", -1);
        /* Where the link was, for the receiver to look there first; an air unit that begins anew is on the first channel */
        const int moves = fpvos_channel_moves(), last = moves ? fpvos_ch_file(channel_file) : -1;
        const int from = plan.pair ? TG_FPVOS_PAIRING_CHANNEL : !moves ? plan.channel : last > 0 ? last : TG_FPVOS_OPEN8030_DEFAULT_CHANNEL;
        if (moves) fpvos_ch_note(channel_file, from);
        const int64_t t0 = mono_ms();
        radio_start_begin();
        radio_start_mark("session");
        const int asks = fpvos_setting_asks_video(&mode) && memcmp(&mode, &missing, sizeof mode) != 0;
        const pid_t pid = child_start(assets, from, plan.pair, slow, asks ? &mode : NULL);
        if (pid < 0) {
            printf("session: fork: %s\n", strerror(errno));
            code = -1;
            break;
        }
        code = child_wait(pid, &plan, &moved);
        hot = hot_since(hot || hot_noted(), code); /* noted: it was cut off, however it ended */
        if (hot != hot_noted()) (void)fpvos_hot_note(hot);
        if (g_stop) break;
        if (moved) {
            detail = plan_take(&plan, assets, name, sizeof name, &policy);
            continue;
        }
        slow = code == FPVOS_END_RADIO;
        again = fpvos_session_again(&policy, code, mono_ms() - t0);
        detail = end_text(code);
        if (code == FPVOS_END_LOST || code == FPVOS_END_NO_MODE) plan.pair = 0; /* it was heard and has had its replies */
        if (code == FPVOS_END_NO_MODE) missing = mode; /* rather another picture than none */
        if (code == FPVOS_END_SETTING) memset(&missing, 0, sizeof missing); /* chosen anew: worth another try */
        printf("session: the receiver ended with %d: %s%s\n", code, code ? detail : "stopped", again ? ", again" : "");
        fpvos_session_log_cap();
    }

    if (!g_stop && code != FPVOS_END_STOPPED) home_why(end_text(code));
    fpvos_session_picture_ended();
    if (radio_managed()) radio_pause_gone(FPVOS_HOME_ME);
    (void)unlink(channel_file);
    /* A child that crashed or was killed left our firmware on the radio */
    int stuck = code != FPVOS_END_REFUSED && fpvos_radio_taken() && fpvos_radio_stock() != 0;
    if (stuck) {
        printf("session: DJI's radio firmware did not come back: restart the goggles\n");
        status_write(0, "red", "Radio not restored", "Restart the goggles", "Failed", -1);
    } else if (!g_stop && code != FPVOS_END_STOPPED) {
        status_write(0, "red", "Failed", end_text(code), "Failed", -1);
    } else {
        char path[320];
        if (fpvos_run_file(path, sizeof path, TG_HOME_STATUS) == 0) (void)unlink(path);
    }
    printf("session: ended\n");
    return stuck || (!g_stop && code) ? 1 : 0;
}
