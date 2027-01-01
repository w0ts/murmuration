/*
 * fpvos_session.c — the session the menu starts, and who has the radio (fpvos_session.h).
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "fpvos_session.h"
#include "fpvos_sure.h"
#include "fpvos_tx_lock.h"
#include "fpvos_ui_settings.h"

#include <dirent.h>
#include <errno.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#ifdef __linux__
#include <sys/prctl.h>
#if defined(__ANDROID__)
#include <sys/system_properties.h>
#endif
#endif

#include "fpvos_view_internal.h"
#include "fpvos_by_home.h"
#include "fpvos_channels.h"
#include "fpvos_disarmed.h"
#include "fpvos_goggles_heat.h"
#include "fpvos_left_behind.h"
#include "fpvos_power_keep.h"
#include "fpvos_rate.h"
#include "fpvos_unhang.h"
#include "fpvos_unit.h"
#include "fpvos_video.h"
#include "fpvos_width.h"
#include "tg_contract.h"
#include "tg_fpvos_contract.h"
#include "tg_status.h"
#include "video_dec.h"

#define POLL_MS 100
#define SESSION_SENDS (TG_S2DSP_TX_LIVE && !FPVOS_TX_LOCKED)
#define STOP_MS 45000   /* for the child to put DJI's firmware back */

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

static int g_claim = -1; /* the lock's file */

int fpvos_radio_claim(const char **why) {
    char path[320];
    *why = "cannot create the lock file";
    snprintf(path, sizeof path, "%s/%s", fpvos_run_root(), TG_FPVOS_OPEN_OFDM_LOCK);
    if (fpvos_lock_held(TG_PATH_ANALOG_DIR "/" TG_FPVOS_ANALOG_LOCK)) { *why = "Analog has the radio"; return -1; }
    if (fpvos_lock_held(path)) { *why = "OpenOFDM has the radio"; return -1; }
    snprintf(path, sizeof path, "%s/%s", fpvos_run_root(), TG_FPVOS_RAVEN_LOCK);
    if (fpvos_lock_held(path) || fpvos_lock_held(TG_FPVOS_RAVEN_STANDALONE_LOCK)) { *why = "Raven has the radio"; return -1; }
    if (fpvos_run_file(path, sizeof path, TG_FPVOS_FLYING_FILE) != 0) return -1;
    if (access(path, F_OK) == 0) { *why = "An O4 aircraft is armed"; return -1; }

    if (fpvos_run_file(path, sizeof path, "") != 0) return -1;
    (void)mkdir(path, 0771);
    if (fpvos_run_file(path, sizeof path, TG_FPVOS_LOCK_FILE) != 0) return -1;
    const int fd = open(path, O_RDWR | O_CREAT, 0644); /* no O_CLOEXEC: the child holds it too */
    if (fd < 0) return -1;
    for (int i = 0; i < 20; i++) { /* who only looks holds it for a moment */
        if (flock(fd, LOCK_EX | LOCK_NB) == 0) {
            if (ftruncate(fd, 0) != 0) fprintf(stderr, "fpvos_view: the lock file: %s\n", strerror(errno)); /* fpvos_session_held() */
            g_claim = fd; /* stays open until the process ends */
            return 0;
        }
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
    const int fd = open(TG_FPVOS_BOOT_ID, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return -1;
    const ssize_t n = read(fd, out, cap - 1);
    close(fd);
    if (n <= 0) return -1;
    out[n] = 0;
    return 0;
}

/* The note that our firmware is on the radio: a new one, else one of this start that is there or was put aside */
static int radio_note(const char *path, const char *id) {
    char room[320];
    if (tg_status_store(path, id) == 0 || fpvos_note_again(path, id) == 0) return 0;
    const int why = errno;
    const int back = fpvos_run_file(room, sizeof room, FPVOS_RADIO_ROOM_FILE) == 0 && fpvos_note_again(room, id) == 0 && rename(room, path) == 0;
    errno = why;
    return back ? 0 : -1;
}

static int g_loaded; /* this program has begun to load ours, and DJI's is not back since */

int fpvos_radio_load(const s2_load_plan *plan, const volatile int *stop) {
    char path[320], id[64];
    if (fpvos_run_file(path, sizeof path, TG_FPVOS_RADIO_FILE) != 0 || boot_id(id, sizeof id) != 0 || radio_note(path, id) != 0) {
        fprintf(stderr, "fpvos_view: cannot note that the radio is taken: %s\n", strerror(errno));
        return -1;
    }
    g_loaded = 1;
    return s2_radio_load_volatile(plan, stop);
}

int fpvos_radio_stock(void) {
    char path[320], room[320];
    if (s2_radio_stock(1) != 0) return -1;
    g_loaded = 0;
    if (fpvos_run_file(path, sizeof path, TG_FPVOS_RADIO_FILE) == 0 &&
        (fpvos_run_file(room, sizeof room, FPVOS_RADIO_ROOM_FILE) != 0 || rename(path, room) != 0)) (void)unlink(path);
    return 0;
}

static int radio_taken(void) {
    char path[320];
    return fpvos_run_file(path, sizeof path, TG_FPVOS_RADIO_FILE) == 0 && access(path, F_OK) == 0;
}

/* By the note, which is there before the radio is touched, or by what this program did. A note that cannot be looked at counts as one */
int fpvos_radio_maybe_ours(void) {
    char path[320];
    return g_loaded || fpvos_run_file(path, sizeof path, TG_FPVOS_RADIO_FILE) != 0 || access(path, F_OK) == 0 || errno != ENOENT;
}

/* ---- status and log ---- */

static int g_status_on, g_hud_battery;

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
    if ((size_t)n < sizeof text && with_pid && g_hud_battery) n += snprintf(text + n, sizeof text - (size_t)n, TG_FPVOS_HUD_BATTERY_LINE "\n");
    if ((size_t)n >= sizeof text || !strcmp(text, last)) return;
    if (tg_status_store(path, text) == 0) memcpy(last, text, sizeof last);
}

void fpvos_session_status_on(void) { g_status_on = 1; }
void fpvos_session_hud_battery(int known) { g_hud_battery = known; }

void fpvos_session_status(const char *tone, const char *value, const char *detail, const char *shortv, int level) {
    status_write(1, tone, value, detail, shortv, level);
}

/* fpvos.log to fpvos.log.1 */
static void log_copy(void) {
    char path[320], old[324], buf[4096];
    if (fpvos_run_file(path, sizeof path, TG_FPVOS_LOG_FILE) != 0) return;
    snprintf(old, sizeof old, "%s.1", path);
    const int in = open(path, O_RDONLY | O_CLOEXEC);
    const int out = in < 0 ? -1 : open(old, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    ssize_t n;
    while (out >= 0 && (n = read(in, buf, sizeof buf)) > 0)
        if (write(out, buf, (size_t)n) != n) break;
    if (out >= 0) close(out);
    if (in >= 0) close(in);
}

void fpvos_session_log_cap(void) {
    struct stat st;
    if (g_status_on && fstat(STDOUT_FILENO, &st) == 0 && S_ISREG(st.st_mode) && st.st_size > TG_FPVOS_LOG_MAX_BYTES) {
        log_copy(); /* a copy, not a rename: the other processes of the session keep this file open */
        if (ftruncate(STDOUT_FILENO, 0) != 0) return; /* it goes on growing; the next round tries again */
    }
}

static void log_open(void) {
    char path[320];
    if (fpvos_run_file(path, sizeof path, TG_FPVOS_LOG_FILE) != 0) return;
    /* The last session's log is kept, with its own older part: a fault is often looked at after a restart. With the
     * two of this session that is four files of TG_FPVOS_LOG_MAX_BYTES at most. */
    char old[336], prev[336];
    snprintf(prev, sizeof prev, "%s.prev", path);
    (void)rename(path, prev);
    snprintf(old, sizeof old, "%s.1", path);
    snprintf(prev, sizeof prev, "%s.prev.1", path);
    if (rename(old, prev) != 0) (void)unlink(prev);
    const int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC | O_APPEND | O_CLOEXEC, 0644);
    if (fd < 0) return;
    (void)dup2(fd, STDOUT_FILENO);
    (void)dup2(fd, STDERR_FILENO);
    close(fd);
    setvbuf(stdout, NULL, _IOLBF, 0);
}

/* ---- settings (mod.json "config") ---- */

static const char *page_path(void) {
    const char *path = getenv("FPVOS_SETTINGS"); /* tests */
    return path && *path ? path : TG_PATH_CONFIG "/" TG_FPVOS_SETTINGS_FILE;
}

/* What the file says for `key`, "" if nothing. While a damaged file or none is there: what the last whole one said, for a receiver that runs begins
 * anew for some of these */
static const char *setting(const char *key, char *line, size_t cap) {
    static char kept[FPVOS_SURE_MOST + 1];
    static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
    char text[sizeof kept];
    const int n = fpvos_sure_read(page_path(), text, sizeof text);
    int found = 0;
    pthread_mutex_lock(&mu);
    if (n > 0 && fpvos_sure_whole(text, (size_t)n)) memcpy(kept, text, (size_t)n + 1u);
    for (const char *l = kept; *l && !found; l += strcspn(l, "\n"), l += *l == '\n') {
        const size_t k = strlen(key), len = strcspn(l, "\n");
        if (strncmp(l, key, k) != 0 || l[k] != '=' || len - k > cap) continue;
        found = 1;
        memcpy(line, l + k + 1u, len - k - 1u);
        line[len - k - 1u] = 0;
    }
    pthread_mutex_unlock(&mu);
    return found ? line : "";
}

const char *fpvos_setting_text(const char *key, char *line, size_t cap) { return setting(key, line, cap); }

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

int fpvos_setting_file(const char *name, const char *text) { return data_put(name, text); }

fpvos_air_want fpvos_setting_air(void) {
    char line[128];
    fpvos_air_want w = { 0 };
    w.low_power = *setting(TG_FPVOS_LOW_POWER_KEY, line, sizeof line) != '0';
    return w;
}

int fpvos_setting_video(ar8030_picture_mode *m) {
    char line[128];
    static int kept = -1; /* __atomic: a damaged file changes nothing for a receiver that runs */
    char path[320];
    const char *s = data_line(TG_FPVOS_VIDEO_FILE, line, sizeof line);
    int row = fpvos_video_parse(s, strlen(s));
    if (row < 0 && data_path(path, sizeof path, TG_FPVOS_VIDEO_FILE) == 0 && (access(path, F_OK) == 0 || errno != ENOENT)) row = __atomic_load_n(&kept, __ATOMIC_RELAXED);
    __atomic_store_n(&kept, row, __ATOMIC_RELAXED);
    *m = k_fpvos_video[row < 0 ? FPVOS_VIDEO_DEFAULT : row].ask;
    return row >= 0;
}

int fpvos_setting_max_mcs(void) {
    static const fpvos_choice k[] = { { "MCS 8", 8 }, { "MCS 6", 6 }, { "MCS 5", 5 }, { "MCS 3", 3 }, { "MCS 0", 0 }, { NULL, 0 } };
    char line[128];
    return fpvos_choice_parse(k, setting(TG_FPVOS_MAX_MCS_KEY, line, sizeof line), -1);
}

int fpvos_setting_profile(void) {
    static const fpvos_choice k[] = { { "Low latency", FPVOS_PROFILE_LOW }, { "Quality", FPVOS_PROFILE_QUALITY }, { NULL, 0 } };
    char line[128];
    return fpvos_choice_parse(k, setting(TG_FPVOS_PROFILE_KEY, line, sizeof line), FPVOS_PROFILE_BALANCED);
}

int fpvos_setting_strips(void) {
    static const fpvos_choice k[] = { { "2", 2 }, { "3", 3 }, { "4", 4 }, { NULL, 0 } };
    char line[128];
    return fpvos_choice_parse(k, setting(TG_FPVOS_STRIPS_KEY, line, sizeof line), 1);
}

int fpvos_setting_ui(void) {
    char line[128];
    return fpvos_ui_wanted(setting(TG_FPVOS_UI_KEY, line, sizeof line), TG_S2DSP_BOARD_N3);
}

int fpvos_setting_sync(void) {
    char line[128];
    return *setting(TG_FPVOS_SYNC_KEY, line, sizeof line) != '0';
}

void fpvos_setting_hud(fpvos_hud_set *set) {
    static const fpvos_choice side[] = { { "Right", FPVOS_HUD_RIGHT }, { "Left", FPVOS_HUD_LEFT }, { "Off", FPVOS_HUD_OFF }, { NULL, 0 } };
    static const fpvos_choice vpos[] = { { "Middle", FPVOS_HUD_MIDDLE }, { "Bottom", FPVOS_HUD_BOTTOM }, { NULL, 0 } };
    static const fpvos_choice size[] = { { "Small", FPVOS_HUD_SMALL }, { "Large", FPVOS_HUD_LARGE }, { "Extra large", FPVOS_HUD_XLARGE }, { NULL, 0 } };
    char line[128];
    set->side = fpvos_choice_parse(side, setting(TG_FPVOS_HUD_SIDE_KEY, line, sizeof line), FPVOS_HUD_CENTER);
    set->vpos = fpvos_choice_parse(vpos, setting(TG_FPVOS_HUD_VPOS_KEY, line, sizeof line), FPVOS_HUD_TOP);
    set->size = fpvos_choice_parse(size, setting(TG_FPVOS_HUD_SIZE_KEY, line, sizeof line), FPVOS_HUD_MEDIUM);
}

void fpvos_try_note(const char *name, const char *text) {
    char path[320];
    if (data_put(name, text) != 0) printf("session: %s: %s\n", name, strerror(errno));
    const int dir = *text && data_path(path, sizeof path, "") == 0 ? open(path, O_RDONLY | O_CLOEXEC) : -1; /* its name has to be there too */
    if (dir < 0) return;
    (void)fsync(dir);
    (void)close(dir);
}

void fpvos_strips_try(int strips) {
    char text[16] = "";
    if (strips) snprintf(text, sizeof text, "%d\n", strips);
    fpvos_try_note(TG_FPVOS_STRIPS_TRY_FILE, text);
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
    snprintf(out, 24, FPVOS_PICTURE_FILE "-%s", id);
}

/* What was put away for a unit. 0: nothing, it is new. A damaged file is lost as a whole */
static int unit_get(const char *name, fpvos_unit *u) {
    char path[320], text[1025];
    const int n = data_path(path, sizeof path, name) == 0 ? fpvos_sure_read(path, text, sizeof text) : -2;
    fpvos_unit_usual(u);
    if (n == -1) return 0;
    if (n > 0 && fpvos_sure_whole(text, (size_t)n))
        for (const char *l = text; *l; l += strcspn(l, "\n") + 1u) fpvos_unit_line(u, l);
    else
        printf("session: what was kept for this air unit's picture is damaged: the defaults\n");
    return 1;
}

/* What the page and the list have now, under this one's address */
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

#define PAGE_PAIRS 64

/* The page has one writer, which knows its lock: tinkerglass's own tgd. Between fork and exec there are only system calls: other threads may
 * hold any lock */
pid_t fpvos_setting_write(const char *const *pairs, int count) {
    extern char **environ;
    const char *tgd = getenv("FPVOS_TGD"); /* tests */
    if (!tgd || !*tgd) tgd = TG_PATHS_TGD;
    char *argv[5 + PAGE_PAIRS] = { (char *)"tgd", (char *)"config", (char *)"set", (char *)"fpvos" }, *envp[128];
    if (count < 0 || count > PAGE_PAIRS) return -1;
    for (int i = 0; i < count; i++) argv[4 + i] = (char *)pairs[i];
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

static pid_t unit_write_page(const fpvos_unit *u) {
    static char pairs[FPVOS_UNIT_KEYS][64];
    const char *list[FPVOS_UNIT_KEYS];
    _Static_assert(FPVOS_UNIT_KEYS <= PAGE_PAIRS, "the unit's settings fit one write");
    for (size_t i = 0; i < FPVOS_UNIT_KEYS; i++) {
        (void)fpvos_unit_pair(u, i, pairs[i], sizeof pairs[i]);
        list[i] = pairs[i];
    }
    return fpvos_setting_write(list, FPVOS_UNIT_KEYS);
}

static int unit_mark(const fpvos_unit_mark *m) {
    char text[32];
    return fpvos_unit_mark_text(m, text, sizeof text) > 0 ? data_put(FPVOS_PICTURE_FILE, text) : -1;
}

int fpvos_unit_done(const uint8_t air[4]) {
    fpvos_unit_mark m = { .known = 1 };
    memcpy(m.air, air, 4u);
    return unit_mark(&m);
}

/* No mark says whose settings these are. They are this one's only where there was never a mark, nor anything that was put away */
static int unit_is_first(void) {
    char path[320], text[2];
    const struct dirent *e;
    int first = data_path(path, sizeof path, FPVOS_PICTURE_FILE) == 0 && fpvos_sure_read(path, text, sizeof text) == -1;
    char *name = strrchr(path, '/');
    if (!first || !name) return 0;
    *name = 0;
    DIR *d = opendir(path);
    while (d && first && (e = readdir(d))) first = strncmp(e->d_name, FPVOS_PICTURE_FILE "-", sizeof FPVOS_PICTURE_FILE) != 0;
    if (d) (void)closedir(d);
    return first;
}

/* 1: the page is still to be written, from `u`; -1: the files could not be exchanged */
static int unit_change(const uint8_t air[4], fpvos_unit *u) {
    char line[128], name[24];
    fpvos_unit_mark m;
    fpvos_unit_mark_read(&m, data_line(FPVOS_PICTURE_FILE, line, sizeof line));
    const int what = fpvos_unit_step(&m, air);
    if (what == FPVOS_UNIT_SAME) return 0;
    if (what == FPVOS_UNIT_TAKE && unit_is_first()) return fpvos_unit_done(air);
    if (what == FPVOS_UNIT_SWAP && unit_put_away(m.air) != 0) return -1;
    m.changing = 1;
    memcpy(m.next, air, 4u);
    if (unit_mark(&m) != 0) return -1;
    unit_file(air, name);
    const int kept = unit_get(name, u);
    printf("session: the settings of air unit %s from now on%s\n", name + sizeof FPVOS_PICTURE_FILE, kept ? "" : ", the defaults: it is new");
    for (size_t i = 0; i < FPVOS_UNIT_FILES; i++) {
        snprintf(line, sizeof line, "%s%s", u->file[i], u->file[i][0] ? "\n" : "");
        if (data_put(k_fpvos_unit_file[i], line) != 0) return -1;
    }
    return 1;
}

int fpvos_unit_use(const uint8_t air[4], pid_t *writer) {
    fpvos_unit u;
    const int r = unit_change(air, &u);
    if (r <= 0) return r;
    *writer = unit_write_page(&u);
    return *writer > 0 ? 1 : -1;
}

/* ---- the supervisor ---- */

/* The channel list, or another aircraft chosen in Select Aircraft, wants the session to end. */
static int left(void) {
    char p[320];
    return fpvos_run_file(p, sizeof p, TG_FPVOS_LEAVE_FILE) == 0 && unlink(p) == 0;
}

#include "fpvos_session_heat.h"

/* For the guard in DJI's UI, which ends one that hangs (fpvos_unhang.h). receiver 0: none runs */
static void say_who(pid_t receiver) {
    if (fpvos_who_say(g_claim, fpvos_who_now(getpid()), fpvos_who_now(receiver)) != 0) printf("session: not noted who runs: one that hangs is not ended\n");
}

/* mode: the video to have the air unit send, NULL: whatever comes */
static pid_t child_start(const char *assets, int channel, int pair, const ar8030_picture_mode *mode) {
    char a[360], c[24], v[48];
    snprintf(a, sizeof a, "--assets=%s", assets);
    snprintf(c, sizeof c, "--channel=%d", channel);
    char *argv[14] = { (char *)"fpvos_view", (char *)"join", (char *)"--session", a, c };
    int n = 5;
    /* No transmit while the contract has it off. join's own defaults set the gain and the front end for the board. */
    if (SESSION_SENDS) argv[n++] = (char *)"--live-tx";
    argv[n++] = (char *)"--width=auto:10"; /* until it has the session's word, and all it gets without one: FPVOS_HELD_LEAST_MHZ */
    argv[n++] = (char *)"--quad"; /* all four antennas, at every width */
    if (SESSION_SENDS && !TG_S2DSP_BOARD_N3) argv[n++] = (char *)"--tx-ant=2"; /* the one the radio core sends on: fpvos_tx_limit.h */
    if (mode && SESSION_SENDS) { /* asking takes transmit */
        snprintf(v, sizeof v, "--video=%ux%u@%u", mode->width, mode->height, mode->fps);
        argv[n++] = v;
        if (TG_S2DSP_BOARD_N3) argv[n++] = (char *)"--free-panel"; /* its panel is not locked to the camera: video_out.c */
    }
    const char *held = fpvos_keep_child();
    if (*held) argv[n++] = (char *)held;
    if (pair) argv[n++] = (char *)"--bind";
    argv[n] = NULL;
    fflush(stdout);
    const pid_t parent = getpid(), pid = fork();
    if (pid == 0) {
#ifdef __linux__
        (void)prctl(PR_SET_PDEATHSIG, SIGTERM); /* it must not go on without us */
#endif
        if (getppid() != parent) _exit(FPVOS_END_STOPPED);
        fpvos_keep_in_child();
        execv("/proc/self/exe", argv);
        _exit(127);
    }
    return pid;
}

/* Its exit code, or minus the signal. Ends it on SIGTERM to us, or when left() says so. */
static int child_wait(pid_t pid) {
    int64_t asked = 0;
    int killed = 0;
    for (;;) {
        int st;
        const pid_t w = waitpid(pid, &st, WNOHANG);
        if (w == pid) return WIFEXITED(st) ? WEXITSTATUS(st) : -WTERMSIG(st);
        if (w < 0 && errno != EINTR) return -1;
        fpvos_keep_turn(POLL_MS);
        if (left()) {
            printf("session: another aircraft or channel was chosen\n");
            g_stop = 1;
        }
        if (g_stop && !asked) {
            asked = mono_ms();
            fpvos_session_status("amber", "Stopping", "Back to O4", "Stopping", -1);
            kill(pid, SIGTERM);
        } else if (asked && !killed && mono_ms() - asked > STOP_MS) {
            printf("session: the receiver hangs: killed\n");
            killed = 1;
            kill(pid, SIGKILL);
        }
    }
}

#define LEFT_MS 10000
#define KEEP_END_MS 3000 /* a choice that is still being stored gets so long at the end */
/* What a receiver left behind comes to us (PR_SET_CHILD_SUBREAPER): its decoders' program, if it crashed. Two of those at a time can take the goggles
 * down, so the next receiver waits. -1: it does not end */
static int leftovers_wait(void) {
    const int64_t t0 = mono_ms();
    for (;;) {
        const pid_t w = waitpid(-1, NULL, WNOHANG);
        if (w < 0 && errno == ECHILD) return 0;
        if (w > 0) continue;
        if (mono_ms() - t0 > LEFT_MS) return -1;
        fpvos_keep_turn(5);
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
    case FPVOS_END_NO_MODE:     return "The air unit has no such video mode";
    case FPVOS_END_DECODER:     return "The video decoder failed";
    case FPVOS_END_HOT:         return "Goggles: high temperature";
    case FPVOS_END_BLIND:       return "Goggles: no temperature";
    case FPVOS_END_UI:          return "The HUD hung";
    case FPVOS_END_VIEW:        return "DJI camera view open";
    default:                    return "The receiver crashed";
    }
}

/* The fpvOS UI's bind button: the receiver ended to pair, or to stop pairing */
static void pair_asked(int *pair) {
    char path[320];
    if (fpvos_run_file(path, sizeof path, TG_FPVOS_PAIR_FILE) != 0) return;
    FILE *f = fopen(path, "re");
    if (!f) return;
    const int c = fgetc(f);
    fclose(f);
    (void)unlink(path);
    if (c == '0' || c == '1') *pair = c == '1';
}

/* DJI's arhome service holds gfx1, the layer the fpvOS HUD draws on: with that HUD it is stopped for the session
 * and started again after it, or when the other HUD is chosen meanwhile. A supervisor that is killed leaves it stopped until a restart. */
#if defined(__ANDROID__)
static int g_arhome_stopped;

static void arhome_pause(void) {
    char v[PROP_VALUE_MAX] = "";
    if (__system_property_get(TG_FPVOS_ARHOME_PROP, v) <= 0 || strcmp(v, "1")) return; /* not ours to start again */
    if (__system_property_get(TG_FPVOS_ARHOME_SVC, v) <= 0 || strcmp(v, "running")) return;
    if (__system_property_set(TG_FPVOS_ARHOME_PROP, "0") != 0) {
        printf("session: cannot stop dji_arhome: no HUD\n");
        return;
    }
    g_arhome_stopped = 1;
    for (int i = 0; i < 50; i++) {
        if (__system_property_get(TG_FPVOS_ARHOME_SVC, v) > 0 && !strcmp(v, "stopped")) return;
        fpvos_keep_turn(100);
    }
    printf("session: dji_arhome did not stop: the HUD may be missing\n");
}

static void arhome_resume(void) {
    if (!g_arhome_stopped) return;
    if (__system_property_set(TG_FPVOS_ARHOME_PROP, "1") != 0) printf("session: cannot start dji_arhome: restart the goggles\n");
    else g_arhome_stopped = 0;
}
#else
static void arhome_pause(void) {}
static void arhome_resume(void) {}
#endif

/* Started to pair ("Pair fpvOS" on the console): not while the last air unit may be flying (fpvos_pair_may()). Then it looks for that one */
int fpvos_session_pair_first(void) {
    char path[320], boot[64];
    const uint64_t now = (uint64_t)mono_ms() * 1000u;
    if (fpvos_run_file(path, sizeof path, TG_FPVOS_MAY_FLY_FILE) != 0 || fpvos_boot_read(boot, sizeof boot) != 0) return 0;
    return fpvos_pair_may(0, 0, fpvos_may_fly_noted(path, boot, now), now);
}

int cmd_session(int argc, char **argv) {
    int pair = argc > 2 && !strcmp(argv[2], "--pair");
    const char *why = NULL, *assets = getenv("TG_DATA_DIR");
    if (!assets || !*assets) assets = TG_PATH_DATA "/fpvos";
    if ((!fpvos_home_lets(fpvos_run_root(), 0) && (why = FPVOS_BY_HOME_WHY)) || fpvos_radio_claim(&why) != 0 || (FPVOS_TX_LOCKED && (why = FPVOS_TX_LOCKED_WHY))) {
        fprintf(stderr, "session: not started: %s\n", why);
        if (strcmp(why, "fpvOS already runs") != 0) { /* else the status is the other one's */
            fpvos_session_status_on();
            status_write(0, "red", "Not started", why, "Refused", -1);
        }
        return 1;
    }
    log_open();
    say_who(0);
    fpvos_session_status_on();
#ifdef __linux__
    (void)prctl(PR_SET_CHILD_SUBREAPER, 1);
#endif

    if (pair && !fpvos_session_pair_first()) {
        printf("session: no pairing: the last air unit may be flying\n");
        pair = 0;
    }
    char channel_file[320] = "";
    (void)left(); /* meant for an earlier one */
    (void)fpvos_run_file(channel_file, sizeof channel_file, TG_FPVOS_CHANNEL_FILE);
    const char *name = pair ? "Pairing" : "Looking for the air unit";

    fpvos_keep_begin();
    fpvos_session_policy policy = { 0 };
    const char *detail = name;
    int code = FPVOS_END_STOPPED, again = 1, hot = hot_noted();
    ar8030_picture_mode mode, missing = { 0 }; /* missing: the air unit does not have it */
    while (again && !g_stop) {
        cool_wait(code == FPVOS_END_HOT, hot);
        if (g_stop) break;
        fpvos_session_status("amber", "Starting", detail, "Starting", -1);
        const int from = fpvos_ch_next(channel_file, pair);
        const int64_t t0 = mono_ms();
        (void)fpvos_setting_video(&mode);
        if (fpvos_setting_ui()) arhome_pause(); /* it has none while it is stopped by us */
        else arhome_resume();
        const pid_t pid = child_start(assets, from, pair, memcmp(&mode, &missing, sizeof mode) ? &mode : NULL);
        if (pid < 0) {
            printf("session: fork: %s\n", strerror(errno));
            code = -1;
            break;
        }
        say_who(pid);
        code = child_wait(pid);
        say_who(0);
        hot = hot_since(hot, code);
        if (leftovers_wait() != 0) {
            printf("session: a program of the receiver does not end: no other is started\n");
            code = FPVOS_END_DECODER;
            break;
        }
        if (g_stop) break;
        if (code == FPVOS_END_DECODER) (void)setenv(VIDEO_DEC_ENV, "here", 1); /* from now on within the receiver, as before it had a program of its own */
        if (code < 0 || code == FPVOS_END_UI) (void)setenv("FPVOS_UI", "off", 1); /* for this session: the reception HUD can do less wrong (fpvos_ui.h) */
        again = fpvos_session_again(&policy, code, mono_ms() - t0);
        detail = end_text(code);
        pair = fpvos_session_pairs(pair, code);
        if (code == FPVOS_END_SETTING) pair_asked(&pair); /* else no receiver has looked whether it may: the next one does (join_front_pair()) */
        (void)setenv("FPVOS_RESTARTED", "1", 1); /* no start-up tune again */
        if (code == FPVOS_END_NO_MODE) missing = mode; /* rather another picture than none */
        if (code == FPVOS_END_SETTING) memset(&missing, 0, sizeof missing); /* chosen anew: worth another try */
        printf("session: the receiver ended with %d: %s%s\n", code, code ? detail : "stopped", again ? ", again" : "");
        fpvos_session_log_cap();
    }

    arhome_resume();
    (void)unlink(channel_file);
    fpvos_keep_end(KEEP_END_MS);

    /* A child that crashed or was killed left our firmware on the radio */
    int stuck = radio_taken() && fpvos_radio_stock() != 0;
    char room[320];
    if (fpvos_run_file(room, sizeof room, FPVOS_RADIO_ROOM_FILE) == 0) (void)unlink(room);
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
