/*
 * fpvos_ui.c — the fpvOS UI of a session (fpvos_ui.h): one thread reads the buttons, keeps the menu in step with the
 * settings page, and draws the HUD, the menu and the Stats screen over the video.
 *
 * DJI's UI is invisible but for while it is in use: its quick bar (down: record, defog, brightness), menu or a popup. Then
 * the HUD makes way for it, the OSD stays, and the buttons are DJI's.
 *
 * Parts of this file are ported from kestrel-gnd, the receiver of fpvOS (https://github.com/gehee/kestrel-gnd):
 * the clock and pairing texts of ui/idle_screen.hpp, ui/bind_guard.hpp, the CPU load of ui_lvgl/hud_source.cpp.
 * Copyright (C) 2026 gehee and the kestrel-gnd contributors.
 * Those parts are free software under the GNU General Public License, version 3, as published by the Free
 * Software Foundation, and come WITHOUT ANY WARRANTY; see LICENSES/GPL-3.0-only.txt. Changed for this mod
 * since 2026-12-29.
 *
 * Parts of this file are derived from Open8030 (https://github.com/gehee/Open8030): link_rate_kbps() of
 * src/rf_device.c.
 * Copyright (c) 2026 mh1412 and contributors. MIT License; see LICENSES/MIT-Open8030.txt.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later AND GPL-3.0-only AND MIT
 */
#include <fcntl.h>
#include <linux/input.h>
#include <poll.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/statvfs.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#include "fpvos_beep.h"
#include "fpvos_bind.h"
#include "fpvos_channels.h"
#include "fpvos_disarmed.h"
#include "fpvos_layers.h"
#include "fpvos_motion.h"
#include "fpvos_streamrec.h"
#include "fpvos_picture.h"
#include "fpvos_rate.h"
#include "fpvos_session.h"
#include "fpvos_ui.h"
#include "fpvos_ui_air.h"
#include "fpvos_ui_hud.h"
#include "fpvos_ui_menu.h"
#include "fpvos_ui_region.h"
#include "fpvos_ui_settings.h"
#include "fpvos_ui_stats.h"
#include "fpvos_view_internal.h"
#include "tg_contract.h"
#include "tg_fpvos_contract.h"

#define FRAME_US       100000u /* between drawings for changed figures, at least */
#define SLOW_US        200000u /* and at most, when drawing is slow */
#define NO_PICTURE_US 1500000u
#define FADE_US        450000u
#define VALUES_US      250000u /* a reading on the HUD is at most this old */
#define SECOND_US     1000000u
#define BAR_US        4000000u /* DJI's quick bar, if it never says it is in use */

/* The layer's buffers. The Dynamic HUD's thread moves the side panels in `px` between drawings. */
typedef struct {
    pthread_mutex_t mu; /* all below */
    uint32_t *px, *fixed[2], *pan[2];
    fpvos_panels panels[2];
    fpvos_ink ink[2]; /* of fixed[] */
    fpvos_composed composed;
    fpvos_motion motion;
    float scale;  /* the Dynamic HUD's, 0: the panels stay */
    int front, live; /* live: px is the panels and fixed alone: they may be moved */
    int ox, oy;
} ui_screen;

struct fpvos_ui {
    ui_screen sc;
    fpvos_srec *srec;      /* the camera stream recorder */
    uint64_t rec_us;       /* since when something records, 0: nothing */
    uint64_t rec_failed_at;
    char rec_why[16];
    uint64_t osd_us;       /* atomic: when the air unit's last OSD screen came */
    pthread_t mover;
    pthread_mutex_t motion_mu;
    fpvos_motion_in motion_in; /* under motion_mu: what the Dynamic HUD moves by */
    int motion_on;  /* atomic: Dynamic HUD is set */
    int motion_cam; /* atomic: the air unit has a camera IMU to read; 2: its camera is turned 180 */
    uint64_t motion_video_us; /* atomic: the last picture */
    fpvos_ui_cfg cfg;
    fpvos_ui_hud *hud;
    pthread_t thread;
    int done, gone; /* atomic: stop asked for; the screen layer takes no picture */
    int alerts_off; /* atomic: bit FPVOS_TONE_* */
    int others; /* atomic, OTHERS_* */
    uint64_t beat_us; /* atomic: when the thread last came round */
    int ended;  /* atomic: the thread is done */
    int covers; /* atomic: what it drew last hides the picture, all or in part */

    pthread_mutex_t mu; /* guards screen, screen_seq and parser */
    ar8030_osd_screen screen;
    uint32_t screen_seq;
    fpvos_ui_parser parser;

    pthread_mutex_t history_mu;
    fpvos_ui_stats history;
    fpvos_ui_stats_frame link_frame; /* the link's figures, for the pictures of the Stats screen */
    uint32_t skipped_seen;

    /* the thread's own */
    fpvos_ui_menu menu;
    fpvos_ui_page page;
    fpvos_ours_shown held; /* power and bandwidth */
    fpvos_ui_air air;
    fpvos_ui_fc fc;
    fpvos_ui_link link;
    fpvos_ui_hud_data data;
    fpvos_ui_menu_act act;
    int have_act;
    pid_t writer; /* the settings page's writer, 0: none */
    int fc_armed; /* -1: nothing says */
    int tight;    /* atomic: LEAD TIGHT is chosen */
    int linked_was, armed_last, bound;
    uint64_t armed_at, flying_since, pairing_since, bound_at, heard_us[5];
    fpvos_ui_hud_sag sag;
    int picture_pct;
    int pct, temp, room;
    char stats_line[80];
};

/* ---- what the receiver gives ---- */

/* What a link carries at `mcs` and `mhz`, kbps; 0: not known. Open8030's link_rate_kbps() (MIT), which gives stock's figure: eight blocks
 * a cycle of 288 symbols x the modulation's bits, doubled per width step from 5 MHz (40 MHz are coded as 20 and take a shorter cycle), seven
 * bytes off per group of code words. MCS -1 is MCS 0 with each bit twice. */
static int fpvos_rate_kbps(int mcs, int mhz) {
    static const uint8_t bits[5] = { 1, 2, 4, 6, 8 }, cr[16] = { 0,0,0,1,2,0,1,2,0,1,2,0,1,2,0,1 };
    static const uint8_t mod[16] = { 0,0,0,0,0,1,1,1,2,2,2,3,3,3,4,4 }, grp[3] = { 4, 4, 8 };
    if (mcs < -1 || mcs > 13 || (mhz != 5 && mhz != 10 && mhz != 20 && mhz != 40)) return 0;
    const int index = mcs + 2, shift = (mhz == 5 ? 2 : mhz == 10 ? 3 : 4) - (index == 0 ? 2 : index == 1 ? 1 : 0);
    const uint32_t coded = (bits[mod[index]] * 288u) << shift, c = cr[index];
    const uint32_t groups = (coded / 2304u + grp[c] - 1u) / grp[c];
    const int bytes = (int)(coded * (c + 1u) / (c + 2u) / 8u) - 7 * (int)groups;
    return bytes > 0 ? (int)((uint64_t)bytes * 64000u / (mhz == 40 ? 4234u : 5634u)) : 0;
}

static uint64_t ui_now_us(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (uint64_t)t.tv_sec * 1000000u + (uint64_t)t.tv_nsec / 1000u;
}

void fpvos_ui_osd(fpvos_ui *ui, const ar8030_osd_screen *screen) {
    if (!ui) return;
    pthread_mutex_lock(&ui->mu);
    memcpy(&ui->screen, screen, sizeof ui->screen);
    ui->screen_seq++;
    __atomic_store_n(&ui->osd_us, ui_now_us(), __ATOMIC_RELAXED);
    pthread_mutex_unlock(&ui->mu);
}

void fpvos_ui_air_bytes(fpvos_ui *ui, const uint8_t *data, size_t len) {
    if (!ui) return;
    pthread_mutex_lock(&ui->mu);
    fpvos_ui_air_push(&ui->parser, data, len);
    pthread_mutex_unlock(&ui->mu);
}

/* MSP_FC_VARIANT and MSP_RAW_IMU from the flight controller; under ui->mu */
static void ui_msp(uint16_t cmd, const uint8_t *payload, size_t len, void *ctx) {
    fpvos_ui *ui = ctx;
    fpvos_srec_msp(ui->srec, cmd, payload, len);
    if (cmd != 2u && cmd != 102u) return;
    pthread_mutex_lock(&ui->motion_mu);
    if (cmd == 2u) fpvos_motion_variant(&ui->motion_in, payload, len);
    else fpvos_motion_raw_imu(&ui->motion_in, payload, len, ui_now_us());
    pthread_mutex_unlock(&ui->motion_mu);
}

static void ui_parser_reset(fpvos_ui *ui) {
    fpvos_ui_air_init(&ui->parser);
    ui->parser.on_msp = ui_msp;
    ui->parser.msp_ctx = ui;
}

static void ui_motion_picture(fpvos_ui *ui, const uint8_t *annexb, size_t len) {
    const uint64_t now = ui_now_us();
    __atomic_store_n(&ui->motion_video_us, now, __ATOMIC_RELAXED);
    const int cam = __atomic_load_n(&ui->motion_cam, __ATOMIC_RELAXED);
    if (!cam || !__atomic_load_n(&ui->motion_on, __ATOMIC_RELAXED)) return;
    fpvos_motion_in got;
    memset(&got, 0, sizeof got);
    fpvos_motion_picture(&got, annexb, len, cam == 2, now);
    if (!got.cam_n) return;
    pthread_mutex_lock(&ui->motion_mu);
    ui->motion_in.cam[0] = got.cam[0], ui->motion_in.cam[1] = got.cam[1], ui->motion_in.cam_us = now;
    ui->motion_in.cam_n++;
    pthread_mutex_unlock(&ui->motion_mu);
}

int fpvos_ui_au(fpvos_ui *ui, const uint8_t *annexb, size_t len, int keyframe, uint64_t time_us) {
    if (!ui) return 0;
    ui_motion_picture(ui, annexb, len);
    if (!ui->srec) return 0;
    fpvos_srec_au(ui->srec, annexb, len, keyframe, time_us);
    return fpvos_srec_wants_key(ui->srec);
}

void fpvos_ui_picture(fpvos_ui *ui, const fpvos_lat_one *one, uint64_t shown_us, uint32_t lost) {
    if (!ui) return;
    uint32_t skipped = 0u;
    fpvos_video_stats(ui->cfg.video, NULL, NULL, &skipped, NULL);
    pthread_mutex_lock(&ui->history_mu);
    fpvos_ui_stats_frame f = ui->link_frame;
    f.t_us = shown_us, f.cap_us = one->capture, f.key = one->keyframe != 0, f.lost = lost;
    for (int k = 0; k < FPVOS_UI_STATS_STAGES; k++) f.stage[k] = (float)one->us[k] / 1000.0f;
    const uint32_t newly = skipped > ui->skipped_seen ? skipped - ui->skipped_seen : 0u;
    f.skipped = newly > 65535u ? 65535u : (uint16_t)newly;
    ui->skipped_seen = skipped;
    fpvos_ui_stats_add(&ui->history, &f);
    pthread_mutex_unlock(&ui->history_mu);
}

int fpvos_ui_quiet(const fpvos_ui *ui, int tone) {
    return ui && tone > FPVOS_TONE_NONE && tone < FPVOS_TONES && (__atomic_load_n(&ui->alerts_off, __ATOMIC_RELAXED) >> tone & 1);
}

static void ui_ask(fpvos_ui *ui, int what) { ui->cfg.act(what, ui->cfg.ctx); }

void fpvos_ui_video_prepare(const char *data_dir) {
    if (!fpvos_setting_ui()) return;
    fpvos_video_picture_size(fpvos_ui_picture_size(data_dir));
    fpvos_video_with_box(1);
}

/* ---- what is kept on the goggles ---- */

static void ui_read_menu(const char *data_dir, fpvos_ui_menu *m) {
    char path[320], text[1024];
    fpvos_ui_menu_init(m);
    snprintf(path, sizeof path, "%s/hud.conf", data_dir);
    FILE *f = fopen(path, "re");
    if (!f) return;
    text[fread(text, 1u, sizeof text - 1u, f)] = 0;
    fclose(f);
    fpvos_ui_menu_load(m, text);
}

int fpvos_ui_picture_size(const char *data_dir) {
    fpvos_ui_menu m;
    ui_read_menu(data_dir, &m);
    const int pct = (int)m.want[FPVOS_ROW_PICTURE];
    return pct > 0 && pct < 100 ? pct : 100;
}

static void ui_save(fpvos_ui *ui) {
    fpvos_ui_menu kept = ui->menu;
    char path[320], tmp[336], text[1024];
    fpvos_ui_page_not_kept(kept.want);
    const int n = fpvos_ui_menu_save(&kept, text, sizeof text);
    if (n < 0) return;
    snprintf(path, sizeof path, "%s/hud.conf", ui->cfg.data_dir);
    snprintf(tmp, sizeof tmp, "%s.new", path);
    FILE *f = fopen(tmp, "we");
    if (!f) return;
    const int ok = fwrite(text, 1u, (size_t)n, f) == (size_t)n;
    if (fclose(f) != 0 || !ok || rename(tmp, path) != 0) printf("join: ui: the settings were not saved\n");
}

/* ---- the settings page ---- */

/* Power and bandwidth: what the session holds, and how the last choice goes */
static void ui_held(fpvos_ui *ui, uint64_t now) {
    fpvos_ours_step(ui->cfg.mine, now);
    fpvos_ours_show(ui->cfg.mine, &ui->held, now);
}

/* Max Bandwidth was changed in the menu */
static void ui_width(fpvos_ui *ui, int32_t before, uint64_t now) {
    const int32_t is = ui->menu.want[FPVOS_ROW_WIDTH];
    if (is != before) fpvos_ours_choose(ui->cfg.mine, FPVOS_ASK_WIDTH, (int)before, (int)is, now);
}

static void ui_read_page(fpvos_ui *ui) {
    fpvos_ui_page *p = &ui->page;
    const fpvos_air_want air = fpvos_setting_air();
    p->width = ui->held.mhz;
    p->max_mcs = fpvos_setting_max_mcs();
    p->profile = fpvos_setting_profile();
    p->sync = fpvos_setting_sync();
    p->strips = fpvos_setting_strips();
    p->power = ui->held.mw;
    p->low_power = air.low_power;
    fpvos_setting_air_set(p->air);
    ui->menu.width_default = p->width;
}

/* Writes the pairs that say something else than the page does. 0: the writer before this one still runs. */
static int ui_write_page(fpvos_ui *ui, const fpvos_ui_pairs *pairs) {
    if (ui->writer) return 0;
    const char *args[FPVOS_UI_PAIRS];
    int n = 0;
    for (int i = 0; i < pairs->n; i++) {
        char key[48], line[128];
        const char *eq = strchr(pairs->s[i], '=');
        if (!eq) continue;
        snprintf(key, sizeof key, "%.*s", (int)(eq - pairs->s[i]), pairs->s[i]);
        const char *is = fpvos_setting_text(key, line, sizeof line);
        const size_t len = strcspn(is, "\r\n");
        if (len == strlen(eq + 1) && !memcmp(is, eq + 1, len)) continue;
        args[n++] = pairs->s[i];
    }
    if (!n) return 1;
    const pid_t pid = fpvos_setting_write(args, n);
    if (pid > 0) ui->writer = pid;
    else printf("join: ui: the settings page was not written\n");
    return 1;
}

static void ui_reap(fpvos_ui *ui) {
    if (!ui->writer) return;
    int status = 0;
    const pid_t got = waitpid(ui->writer, &status, WNOHANG);
    if (!got) return;
    if (got == ui->writer && (!WIFEXITED(status) || WEXITSTATUS(status))) printf("join: ui: the settings page refused a change\n");
    ui->writer = 0;
    ui_read_page(ui);
    fpvos_ui_page_want(&ui->page, ui->menu.want);
}

/* ---- what the menu asks for ---- */

static void ui_channel(fpvos_ui *ui, int chosen) {
    char path[320], text[32];
    snprintf(path, sizeof path, "%s/" TG_FPVOS_CONF_FILE, ui->cfg.data_dir);
    fpvos_ch_text(chosen, text, sizeof text);
    FILE *f = fopen(path, "we"); /* as channels.c writes it */
    if (!f) return;
    const int ok = fputs(text, f) >= 0;
    if (fclose(f) != 0 || !ok) printf("join: ui: the channel was not saved\n");
}

/* A file in the run folder that the preload looks for (preload/record.c) */
static void ui_flag(const fpvos_ui *ui, const char *name, int on) {
    char path[320];
    snprintf(path, sizeof path, "%s/fpvos/%s", ui->cfg.run_root, name); /* the mod's own folder: the preload's */
    if (!on) {
        (void)unlink(path);
        return;
    }
    const int fd = open(path, O_WRONLY | O_CREAT | O_CLOEXEC, 0644);
    if (fd >= 0) close(fd);
}

/* The next thing the menu asks for. A change of the page waits until the writer before it has ended. */
static void ui_act(fpvos_ui *ui) {
    for (;;) {
        if (!ui->have_act) ui->have_act = fpvos_ui_menu_take(&ui->menu, &ui->act);
        if (!ui->have_act) return;
        const fpvos_ui_menu_act *a = &ui->act;
        switch (a->type) {
        case FPVOS_ACT_SAVE: ui_save(ui); break;
        case FPVOS_ACT_BIND:
            ui_ask(ui, ui->link.pairing && !ui->link.linked ? FPVOS_UI_DO_UNPAIR : FPVOS_UI_DO_PAIR);
            break;
        case FPVOS_ACT_MOVE: ui_channel(ui, a->channel); break;
        case FPVOS_ACT_CH_MODE: ui_channel(ui, a->channel == FPVOS_UI_CH_FIXED ? ui->link.channel : a->channel); break;
        case FPVOS_ACT_SEND: {
            fpvos_ui_write w;
            switch (fpvos_ui_send(a, &w)) {
            case FPVOS_UI_TO_PAGE:
                if (!ui_write_page(ui, &w.page)) return;
                break;
            case FPVOS_UI_TO_VIDEO: (void)fpvos_setting_file(TG_FPVOS_VIDEO_FILE, w.file); break;
            case FPVOS_UI_TO_POWER: fpvos_ours_choose(ui->cfg.mine, FPVOS_ASK_POWER, a->shown, w.mw, ui_now_us()); break;
            default: break;
            }
            break;
        }
        case FPVOS_ACT_RECORD: ui_flag(ui, TG_FPVOS_REC_REQUEST_FILE, 1); break; /* the preload has the recorder */
        case FPVOS_ACT_SEARCH:
            if (!ui->link.linked && !ui->link.pairing) ui_ask(ui, FPVOS_UI_DO_SEARCH);
            break;
        default: break;
        }
        ui->have_act = 0;
    }
}

/* ---- the goggles' own readings ---- */

/* percent charged, from the last report dji_sys wrote to the system log. -1: not known */
static int ui_goggles_battery(void) {
    static char buf[256 * 1024 + 1];
    FILE *f = fopen(TG_PATH_BLACKBOX_LOG, "re");
    if (!f) return -1;
    size_t got = 0;
    if (fseek(f, 0, SEEK_END) == 0) {
        const long n = ftell(f), take = n > (long)sizeof buf - 1 ? (long)sizeof buf - 1 : n;
        if (take > 0 && fseek(f, n - take, SEEK_SET) == 0) got = fread(buf, 1, (size_t)take, f);
    }
    fclose(f);
    for (size_t i = 0; i < got; i++)
        if (!buf[i]) buf[i] = ' ';
    while (got && buf[got - 1] != '\n') got--; /* not a line that is still being written */
    buf[got] = 0;
    const char *last = NULL;
    for (const char *q = strstr(buf, "real_soc:"); q; q = strstr(q + 1, "real_soc:")) last = q;
    int v = 0;
    return last && sscanf(last, "real_soc:%d", &v) == 1 && v >= 0 && v <= 100 ? v : -1;
}

/* degrees C: the hottest of their processor chip's sensors (thousandths there) */
static int ui_goggles_temp(void) {
    int hottest = AR8030_NO_TEMP;
    for (int i = 0; i < 5; i++) {
        char path[128];
        snprintf(path, sizeof path, TG_FPVOS_SOC_TEMP_PATH, i);
        FILE *f = fopen(path, "re");
        if (!f) continue;
        int v = 0;
        if (fscanf(f, "%d", &v) == 1 && v > -40000 && v < 150000 && (hottest == AR8030_NO_TEMP || v / 1000 > hottest)) hottest = v / 1000;
        fclose(f);
    }
    return hottest;
}

/* room left on the recordings' card, MB; -1: no card */
static int ui_card_room(void) {
    struct statvfs v;
    if (access(TG_FPVOS_CARD_MOUNT, F_OK) != 0 || statvfs(TG_FPVOS_CARD_MOUNT, &v) != 0) return -1;
    return (int)((uint64_t)v.f_bavail * v.f_frsize / (1024u * 1024u));
}

/* The clock runs in the chosen time zone; none chosen: the goggles' own */
static void ui_zone(int zone) {
    static int applied = -1;
    if (zone == applied || zone >= fpvos_zone_count) return;
    applied = zone;
    if (zone >= 0) setenv("TZ", fpvos_zones[zone].posix, 1);
    else unsetenv("TZ");
    tzset();
}

/* The clock as the setting writes it: 1, 2 only with no picture, 3, 4 always; the odd ones in twelve hours */
static void ui_clock(int mode, int idle, char *out, size_t cap) {
    out[0] = 0;
    if (mode < 1 || mode > 4 || (mode < 3 && !idle)) return;
    const time_t now = time(NULL);
    struct tm t;
    if (!localtime_r(&now, &t)) return;
    if (mode & 1) snprintf(out, cap, "%d:%02d %s", t.tm_hour % 12 ? t.tm_hour % 12 : 12, t.tm_min, t.tm_hour < 12 ? "AM" : "PM");
    else snprintf(out, cap, "%02d:%02d", t.tm_hour, t.tm_min);
}

/* Debug: processor and memory in use, and the pictures a second */
static void ui_stats_line(int fps, char *out, size_t cap) {
    static unsigned long long was_busy, was_all;
    unsigned long long n[8] = { 0 }, all = 0;
    FILE *f = fopen("/proc/stat", "re");
    int cpu = -1;
    if (f) {
        if (fscanf(f, "cpu %llu %llu %llu %llu %llu %llu %llu %llu", &n[0], &n[1], &n[2], &n[3], &n[4], &n[5], &n[6], &n[7]) >= 4) {
            for (int i = 0; i < 8; i++) all += n[i];
            const unsigned long long busy = all - n[3] - n[4]; /* all but idle and waiting for the disk */
            if (was_all && all > was_all && busy >= was_busy) cpu = (int)((busy - was_busy) * 100u / (all - was_all));
            was_busy = busy, was_all = all;
        }
        fclose(f);
    }
    long total = 0, available = 0;
    f = fopen("/proc/meminfo", "re");
    if (f) {
        char line[96];
        while (fgets(line, sizeof line, f)) {
            (void)sscanf(line, "MemTotal: %ld", &total);
            (void)sscanf(line, "MemAvailable: %ld", &available);
        }
        fclose(f);
    }
    int at = 0;
    if (cpu >= 0) at = snprintf(out, cap, "CPU %d%%   ", cpu);
    else out[0] = 0;
    if (total > 0 && at >= 0 && (size_t)at < cap) at += snprintf(out + at, cap - (size_t)at, "MEM %ld/%ld MB   ", (total - available) / 1024, total / 1024);
    if (fps >= 0 && at >= 0 && (size_t)at < cap) snprintf(out + at, cap - (size_t)at, "%d FPS", fps);
}

/* ---- the link, the menu and the HUD's figures ---- */

/* Armed by what the flight controller draws, for a link that carries no MSP_STATUS: its OSD says DISARMED until it
 * arms. -1: that word has not been seen, so its absence says nothing. */
static int ui_osd_armed(const ar8030_osd_screen *o) {
    static int seen;
    int words = 0;
    for (int r = 0; r < AR8030_OSD_ROWS; r++) {
        char line[AR8030_OSD_COLS + 1];
        for (int i = 0; i < AR8030_OSD_COLS; i++) line[i] = o->cell[r][i] ? (char)o->cell[r][i] : ' ';
        line[AR8030_OSD_COLS] = 0;
        if (strstr(line, "DISARMED") || strstr(line, "STATS") || strstr(line, "MENU")) return seen = 1, 0;
        words |= (int)(strspn(line, " ") < AR8030_OSD_COLS);
    }
    return seen && words ? 1 : -1;
}

int fpvos_ui_armed(const fpvos_ui *ui) {
    if (fpvos_ui_gone(ui)) return -1;
    const uint64_t beat = __atomic_load_n(&ui->beat_us, __ATOMIC_ACQUIRE), now = ui_now_us();
    return now > beat && now - beat >= FPVOS_DISARMED_OLD_US ? -1 : __atomic_load_n(&ui->fc_armed, __ATOMIC_RELAXED); /* it hangs: nobody reads on */
}

int fpvos_ui_lead_tight(const fpvos_ui *ui) { return ui ? __atomic_load_n(&ui->tight, __ATOMIC_RELAXED) : 0; }

static fpvos_ui_menu_world ui_world(const fpvos_ui *ui, uint64_t now) {
    static uint8_t ch[FPVOS_NCH];
    static uint16_t mhz[FPVOS_NCH];
    for (int i = 0; i < FPVOS_NCH; i++) ch[i] = (uint8_t)FPVOS_CH[i].index, mhz[i] = (uint16_t)FPVOS_CH[i].mhz;
    const fpvos_ui_link *l = &ui->link;
    const int chosen = fpvos_ch_load(ui->cfg.data_dir);
    const int binding = l->pairing && !l->linked;
    const uint64_t window = now - ui->pairing_since;
    const fpvos_ui_menu_world w = {
        .linked = l->linked, .can_send = l->can_send, .binding = binding,
        .strips_failed = l->strips_failed,
        .power = ui->held.mw, .power_is = ui->held.power_is, .width_is = ui->held.width_is,
        .fc_why = l->fc_why, .channel_held = l->channel_held, .width_held = l->width_held,
        .bind_s = binding && window < FPVOS_BIND_WINDOW_US ? (int)((FPVOS_BIND_WINDOW_US - window) / 1000000u) : 0,
        .bind_state = binding ? FPVOS_BIND_RUNNING : ui->bound_at && now - ui->bound_at < FPVOS_BIND_RESULT_US ? FPVOS_BIND_OK : FPVOS_BIND_IDLE,
        /* the flight controller's word; without one, full power with low-until-armed set */
        .armed = l->linked && (ui->fc_armed >= 0 ? ui->fc_armed : ui->air.low_setting == 1 && ui->air.low_power == 0),
        /* a link lost in flight is when a press would cost the most; a craft that stays away stops refusing after 30 s (here after a minute),
         * as fpvOS has it (kestrel-gnd ui/bind_guard.hpp) */
        .bind_armed = !l->linked && (l->pair_no || (ui->armed_last && now - ui->armed_at < 30000000u)),
        .searching = l->searching ? fpvos_ui_ch_number(l->channel) : 0,
        .channel = l->channel, .channel_mode = chosen > 0 ? FPVOS_UI_CH_FIXED : chosen, .width_mhz = l->width_mhz,
        .recording = ui->rec_us != 0u, .folder = TG_FPVOS_CARD_MEDIA_DIR, .free_mb = ui->room, .channels = ch, .mhz = mhz, .channel_count = FPVOS_NCH,
        .air = &ui->air,
    };
    return w;
}

/* Four times a second: what the receiver and the air unit say, as the HUD's figures */
static void ui_values(fpvos_ui *ui, const ar8030_osd_screen *screen, uint64_t now) {
    fpvos_ui_link *l = &ui->link;
    ui->cfg.latency(ui->cfg.ctx); /* first: the status line clears the figures each time, and the sample would find none */
    ui->cfg.sample(l, ui->cfg.ctx);
    pthread_mutex_lock(&ui->mu);
    if (!l->linked && ui->linked_was) ui_parser_reset(ui); /* a new link's air unit may be another */
    const int live = ui->parser.air.serial_frames != ui->air.serial_frames;
    ui->air = ui->parser.air;
    ui->air.serial_live = (uint8_t)live;
    ui->fc = ui->parser.fc;
    ui->parser.fc.heard = 0u;
    pthread_mutex_unlock(&ui->mu);
    ui->linked_was = l->linked;
    /* no settings report: the mode is that of the pictures coming in */
    if (l->linked && !ui->air.have_settings && l->video_width)
        ui->air.width = (uint16_t)l->video_width, ui->air.height = (uint16_t)l->video_height, ui->air.fps = (uint8_t)l->video_fps;
    fpvos_ui_page_air(&ui->page, &ui->air);

    const fpvos_ui_fc *f = &ui->fc;
    const fpvos_ui_figures seen = fpvos_ui_osd_read(screen);
    unsigned fresh = 0u; /* heard on this link: kept while it lasts, dimmed once nothing came for 2 s */
    uint64_t newest = 0u;
    for (int i = 0; i < 5; i++) {
        if (f->heard >> i & 1u) ui->heard_us[i] = now;
        if (!l->linked) ui->heard_us[i] = 0u;
        if (ui->heard_us[i]) fresh |= 1u << i;
        if (ui->heard_us[i] > newest) newest = ui->heard_us[i];
    }

    fpvos_ui_hud_data d = fpvos_ui_hud_none();
    d.channel = l->channel, d.mhz = l->mhz, d.width_mhz = l->width_mhz ? l->width_mhz : 5;
    if (fresh & FPVOS_UI_FC_BATT) d.pack_mv = f->pack_mv, d.cells = f->cells, d.amps_ca = f->amps_ca;
    /* what the OSD shows wins: the same figure at the same moment on both */
    if (l->linked && seen.volt_mv > 0) d.pack_mv = seen.volt_mv >= 5000 || d.cells <= 1 ? seen.volt_mv : seen.volt_mv * d.cells;
    if (l->linked && seen.amps_ca >= 0) d.amps_ca = seen.amps_ca;
    if (l->linked) d.rc_lq = seen.rc_lq;
    d.fc_stale = newest && now - newest >= 2000000u;
    if (l->linked) d.batt_alert = seen.warn;
    if (fresh & FPVOS_UI_FC_BATT && (f->batt_state == 1u || f->batt_state == 2u) && f->batt_state > d.batt_alert) d.batt_alert = f->batt_state;
    const float cell = d.cells > 0 ? (float)d.pack_mv / (float)d.cells : 0.0f;
    if (!l->linked) ui->sag.at_us = 0u;
    else if (!d.fc_stale && cell > 2500.0f) d.sag_mv = fpvos_ui_hud_sag_mv(&ui->sag, cell, now);
    if (fresh & FPVOS_UI_FC_ALT) d.have_alt = 1, d.alt_m = f->alt_dm / 10;
    if (fresh & FPVOS_UI_FC_GPS) d.speed_kmh = f->speed_kmh;
    if (fresh & FPVOS_UI_FC_HOME) d.dist_m = f->dist_m;
    if (fresh & FPVOS_UI_FC_MODE) d.armed = f->armed, memcpy(d.mode, f->mode, sizeof d.mode);

    /* an old word is none: it may be flying by now */
    const uint64_t mode_us = ui->heard_us[__builtin_ctz(FPVOS_UI_FC_MODE)], osd_us = __atomic_load_n(&ui->osd_us, __ATOMIC_RELAXED);
    const int by_mode = mode_us && now - mode_us < FPVOS_DISARMED_OLD_US, by_osd = osd_us && (osd_us > now || now - osd_us < FPVOS_DISARMED_OLD_US);
    __atomic_store_n(&ui->fc_armed, !l->linked ? -1 : by_mode ? f->armed : by_osd ? ui_osd_armed(screen) : -1, __ATOMIC_RELAXED);
    if (l->linked) {
        d.link_pct = l->quality, d.kbps = l->kbps, d.fps = l->fps, d.latency_ms = l->latency_ms;
        d.mcs = l->mcs;
        d.pic_w = ui->air.height ? (int)ui->air.width : l->video_width;
        d.link_kbps = l->mcs > -99 ? fpvos_rate_kbps(l->mcs, d.width_mhz) : 0;
        d.air_temp_c = ui->air.temp_c;
        d.pic_h = ui->air.height ? ui->air.height : l->video_height;
        if (d.pic_h == 1044 || d.pic_h == 1088) d.pic_h = 1080;
        if (l->fps > 0 && ui->air.fps) d.fps = ui->air.fps;
        d.low_power = ui->air.low_power == 1;
        const int set_mw = ui->air.power; /* AUTO is the level plus one */
        d.air_auto = set_mw > 1 && set_mw % 5 == 1; /* 26, 101 ... 4001 */
        const int live_dbm = fpvos_ui_hud_live_dbm(set_mw ? set_mw - d.air_auto : 0,
                                                   ui->air.dbm > 0.0f ? ui->air.dbm + (float)fpvos_ui_air_scale_db(&ui->air) : 0.0f);
        d.air_mw = fpvos_ui_hud_air_mw(set_mw ? set_mw - d.air_auto : 0, live_dbm, d.low_power);
        d.range_blocks = fpvos_ui_hud_range(l->mcs, d.width_mhz, set_mw, live_dbm);
        const fpvos_ui_menu_world w = ui_world(ui, now);
        if (d.armed < 0 && ui->fc_armed >= 0) d.armed = ui->fc_armed; /* by its OSD */
        if (d.armed < 0 && w.armed) d.armed = 1;                      /* no word from the FC: the air unit at full power */
        ui->armed_last = w.armed;
        if (w.armed) ui->armed_at = now;
    }
    char rec[320];
    snprintf(rec, sizeof rec, "%s/fpvos/" TG_FPVOS_RECORDING_FILE, ui->cfg.run_root);
    if (access(rec, F_OK) != 0) ui->rec_us = 0u;
    else if (!ui->rec_us) ui->rec_us = now;
    if (ui->rec_us) d.rec_s = (int)((now - ui->rec_us) / 1000000u);
    d.rec_stream = ui->srec && fpvos_srec_active(ui->srec);
    const char *why = ui->srec ? fpvos_srec_take_failure(ui->srec) : NULL;
    if (why) snprintf(ui->rec_why, sizeof ui->rec_why, "%s", why), ui->rec_failed_at = now;
    if (ui->rec_failed_at && now - ui->rec_failed_at < 5000000u) memcpy(d.rec_why, ui->rec_why, sizeof d.rec_why);
    if (d.armed != 1) ui->flying_since = 0u;
    else if (!ui->flying_since) ui->flying_since = now;
    if (ui->flying_since) d.flight_s = (int)((now - ui->flying_since) / 1000000u);
    ui->data = d;
    if (d.rec_stream) {
        const uint64_t osd = __atomic_load_n(&ui->osd_us, __ATOMIC_RELAXED);
        fpvos_ui_hud_data all = d;
        all.goggles_temp_c = ui->temp, all.goggles_pct = ui->pct;
        const fpvos_srec_more more = { .linked = l->linked, .osd_fresh = osd && now - osd < 5000000u, .video_width = l->video_width,
                                       .sats = fresh & FPVOS_UI_FC_GPS ? f->sats : -1, .mcs = l->linked ? d.mcs : -99 };
        fpvos_srec_readings(ui->srec, &all, &more);
    }

    pthread_mutex_lock(&ui->history_mu);
    fpvos_ui_stats_frame *s = &ui->link_frame;
    s->video_mbps = l->linked && l->kbps > 0 ? (float)l->kbps / 1000.0f : 0.0f;
    s->link_mbps = l->linked ? (float)d.link_kbps / 1000.0f : 0.0f;
    s->air_dbm = l->linked ? ui->air.dbm : 0.0f;
    s->freq_mhz = l->linked ? (uint16_t)d.mhz : 0u;
    s->mcs = l->linked && d.mcs > -99 ? (int8_t)(d.mcs + 2) : -1;
    s->bw = !l->linked ? -1 : d.width_mhz == 5 ? 2 : d.width_mhz == 10 ? 3 : d.width_mhz == 20 ? 4 : d.width_mhz == 40 ? 5 : -1;
    s->dist_m = l->linked ? d.dist_m : -1;
    pthread_mutex_unlock(&ui->history_mu);
}

/* ---- the thread ---- */

/* A try that did not end well. The N3 has no note: it has run there */
static void ui_try(int on) { if (!TG_S2DSP_BOARD_N3) fpvos_try_note(TG_FPVOS_UI_TRY_FILE, on ? "1\n" : ""); }
static int ui_failed(const char *data_dir) {
    char path[320];
    const char *off = getenv(FPVOS_UI_ENV);
    snprintf(path, sizeof path, "%s/" TG_FPVOS_UI_TRY_FILE, data_dir);
    return !TG_S2DSP_BOARD_N3 && ((off && !strcmp(off, "off")) || access(path, F_OK) == 0);
}

int fpvos_ui_hangs(const fpvos_ui *ui, uint64_t last_video_us, uint64_t now_us) {
    if (fpvos_ui_gone(ui)) return FPVOS_UI_RUNS;
    const uint64_t beat = __atomic_load_n(&ui->beat_us, __ATOMIC_ACQUIRE);
    if (now_us < beat || now_us - beat < FPVOS_UI_HUNG_US) return FPVOS_UI_RUNS;
    const int comes = last_video_us > now_us || (last_video_us && now_us - last_video_us < NO_PICTURE_US);
    return comes && __atomic_load_n(&ui->covers, __ATOMIC_ACQUIRE) ? FPVOS_UI_COVERS : FPVOS_UI_STILL;
}

enum { OTHERS_NONE, OTHERS_NOW /* another program reads the buttons */, OTHERS_WERE /* one did, in this run */ };

void fpvos_ui_others_keys(fpvos_ui *ui, int on) {
    if (!ui || (!on && __atomic_load_n(&ui->others, __ATOMIC_RELAXED) == OTHERS_NONE)) return;
    __atomic_store_n(&ui->others, on ? OTHERS_NOW : OTHERS_WERE, __ATOMIC_RELAXED);
}

typedef struct {
    fpvos_ui_menu menu;
    fpvos_ui_hud_data data;
    fpvos_ui_air air;
    int linked, can_send, armed, channel, dji, bind_s, bind_state;
    unsigned veil, osd_seq;
    char clock[12], stats[80];
    uint32_t peer;
    fpvos_ours_shown held;
    int fc_why, stays;
} ui_seen; /* what a picture is drawn from; compared as bytes */

static int ui_key(int code, int value) {
    return code == TG_KEY_UP_CODE ? FPVOS_KEY_UP : code == TG_KEY_DOWN_CODE ? FPVOS_KEY_DOWN
         : code == TG_KEY_LEFT_CODE ? FPVOS_KEY_LEFT : code == TG_KEY_RIGHT_CODE ? FPVOS_KEY_RIGHT
         : code == TG_KEY_OK_CODE && value == 1 ? FPVOS_KEY_OK : code == TG_KEY_BACK_CODE && value == 1 ? FPVOS_KEY_BACK : -1;
}

static void *ui_mover(void *ctx) {
    fpvos_ui *ui = ctx;
    ui_screen *s = &ui->sc;
    uint64_t next = ui_now_us();
    while (!__atomic_load_n(&ui->done, __ATOMIC_ACQUIRE)) {
        /* even steps, whatever the last one took */
        next += FPVOS_MOTION_STEP_US;
        const uint64_t at = ui_now_us();
        if (next <= at) next = at + FPVOS_MOTION_STEP_US;
        usleep((useconds_t)(next - at));
        if (!__atomic_load_n(&ui->motion_on, __ATOMIC_RELAXED)) continue;
        pthread_mutex_lock(&ui->motion_mu);
        fpvos_motion_in in = ui->motion_in;
        pthread_mutex_unlock(&ui->motion_mu);
        pthread_mutex_lock(&s->mu);
        if (s->live && s->scale > 0.0f) {
            const uint64_t now = ui_now_us(), last = __atomic_load_n(&ui->motion_video_us, __ATOMIC_RELAXED);
            if (!last || (now > last && now - last > 400000u)) in.cam_us = in.fc_us = 0u; /* no link: back to the middle */
            int ox, oy;
            fpvos_motion_step(&s->motion, &in, s->scale, now, &ox, &oy);
            if (ox != s->ox || oy != s->oy) {
                fpvos_ink dirty;
                s->ox = ox, s->oy = oy;
                fpvos_compose(&s->composed, s->px, &s->panels[s->front], s->fixed[s->front], &s->ink[s->front], ox, oy, 0, &dirty);
                (void)fpvos_video_overlay_show_dirty(ui->cfg.video, s->px, &dirty);
            }
        }
        pthread_mutex_unlock(&s->mu);
    }
    return NULL;
}

static void ui_screen_free(ui_screen *s) {
    free(s->px);
    for (int i = 0; i < 2; i++) free(s->fixed[i]), free(s->pan[i]);
}

static void *ui_thread(void *arg) {
    fpvos_ui *ui = arg;
    static const char *const dev[2] = { "/dev/input/" TG_KEY_OK_DEV, "/dev/input/" TG_KEY_UP_DEV };
    struct pollfd fd[2];
    for (int i = 0; i < 2; i++) fd[i] = (struct pollfd){ .fd = open(dev[i], O_RDONLY | O_NONBLOCK | O_CLOEXEC), .events = POLLIN };
    if (fd[0].fd < 0 || fd[1].fd < 0) printf("join: ui: the buttons cannot be read: no menu\n");
    const int keys_ok = fd[0].fd >= 0 && fd[1].fd >= 0;
    char busy[320], popup[320];
    snprintf(busy, sizeof busy, "%s/%s", ui->cfg.run_root, TG_FILE_UI_BUSY);
    snprintf(popup, sizeof popup, "%s/%s", ui->cfg.run_root, TG_FILE_POPUP_LOCK);

    /* what is shown, and all but the menu as last drawn: a key press only draws the menu over that */
    const size_t bytes = (size_t)FPVOS_UI_HUD_W * FPVOS_UI_HUD_H * 4u;
    ui_screen *const sc = &ui->sc;
    uint32_t *const px = sc->px, *small = NULL;
    static ui_seen was, is, hud_is;
    static fpvos_ui_menu was_menu;
    static ar8030_osd_screen screen;
    for (int i = 0; i < 2; i++) fpvos_ink_reset(&sc->ink[i]);
    memset(&was, 0, sizeof was);

    fpvos_batt_tone goggles = { 0, 0 };
    int drawn = 0, stats_up = 0, shown_small = 0, bar_busy = 0, bind_was = 0;
    int flags_was = -1;
    uint64_t sign_at = 0u; /* since when DJI's REC sign is wanted on the screen, 0: it is not */
    int move_us = 0; /* the HUD wants drawing again this soon, changed or not */
    uint64_t frame_us = FRAME_US, drawn_at = 0u, linked_at = 0u, values_at = 0u, second_at = 0u, slow_at = 0u, bar_until = 0u;
    uint64_t picture_at = 0u, lock_us = 0u, locked_us = 0u, pairing_beep = 0u, stats_at = 0u;
    uint32_t screen_seq = 0u;
    uint64_t proven_at = 0u; /* the first picture, 0: none yet, or the note is gone */
    int proven = 0;
    int tune = !getenv("FPVOS_RESTARTED"); /* not again when the receiver starts anew within a session */

    while (!__atomic_load_n(&ui->done, __ATOMIC_ACQUIRE)) {
        int wait_ms = 100;
        if (move_us && move_us < 100000) { /* from the last drawing, so its own time is not waited twice */
            const int64_t left = (int64_t)(drawn_at + (uint64_t)move_us) - (int64_t)ui_now_us();
            wait_ms = left > 0 ? (int)(left / 1000) : 0;
        }
        if (poll(fd, 2, wait_ms) < 0) usleep(100000);
        /* a mod's popup is on DJI's layer too, and nothing of it would be seen */
        const int ui_busy = access(busy, F_OK) == 0 || fpvos_lock_held(popup), others = __atomic_load_n(&ui->others, __ATOMIC_RELAXED);
        if (others == OTHERS_NOW) bar_until = 0u, bar_busy = 0;
        const uint64_t now = ui_now_us();
        __atomic_store_n(&ui->beat_us, now, __ATOMIC_RELEASE);
        if (proven_at && now - proven_at >= FPVOS_UI_PROVEN_US) ui_try(0), proven_at = 0u;

        pthread_mutex_lock(&ui->mu);
        if (ui->screen_seq != screen_seq) memcpy(&screen, &ui->screen, sizeof screen), screen_seq = ui->screen_seq;
        pthread_mutex_unlock(&ui->mu);
        if (!slow_at || now - slow_at >= 5000000u) ui->pct = ui_goggles_battery(), ui->temp = ui_goggles_temp(), ui->room = ui_card_room(), slow_at = now;
        ui_held(ui, now);
        ui_reap(ui);
        if (!values_at || now - values_at >= VALUES_US) ui_values(ui, &screen, now), values_at = now;

        /* a pairing: its window from when it was first seen, its result for a moment */
        const int binding = ui->link.pairing && !ui->link.linked;
        if (binding && !bind_was) ui->pairing_since = now, ui->bound_at = 0u;
        if (!binding && bind_was && ui->link.linked) ui->bound_at = now;
        bind_was = binding;

        fpvos_ui_menu_world w = ui_world(ui, now);
        if (!second_at || now - second_at >= SECOND_US) {
            if (!ui->writer && !ui->have_act) {
                ui_read_page(ui);
                fpvos_ui_page_want(&ui->page, ui->menu.want);
            }
            fpvos_ui_menu_tick(&ui->menu, &w);
            __atomic_store_n(&ui->tight, ui->menu.want[FPVOS_ROW_SYNC] == 2, __ATOMIC_RELAXED);
            second_at = now;
        }
        for (int i = 0; i < 2; i++) {
            struct input_event e;
            while (fd[i].fd >= 0 && read(fd[i].fd, &e, sizeof e) == (ssize_t)sizeof e) {
                if (!keys_ok || e.type != EV_KEY || (e.value != 1 && e.value != 2) || others == OTHERS_NOW) continue;
                if (ui_busy || bar_until) { /* the buttons are DJI's */
                    if (bar_until) bar_until = e.code == TG_KEY_BACK_CODE && !ui_busy ? 0u : now + BAR_US;
                    continue;
                }
                if (e.code == TG_KEY_DOWN_CODE && e.value == 1 && ui->menu.stage == FPVOS_UI_MENU_CLOSED) {
                    bar_until = now + BAR_US; /* it has gone to DJI's UI too: show its quick bar */
                    bar_busy = 0;
                    continue;
                }
                const int k = ui_key(e.code, e.value);
                if (k < 0 || (others != OTHERS_NONE && k != FPVOS_KEY_BACK)) continue;
                if (k == FPVOS_KEY_BACK && ui->menu.stage == FPVOS_UI_MENU_CLOSED && !w.armed) { /* BACK with no menu: end the session */
                    printf("join: ui: BACK: leaving\n");
                    ui_ask(ui, FPVOS_UI_DO_STOP);
                    continue;
                }
                int32_t before[FPVOS_ROW_COUNT];
                memcpy(before, ui->menu.want, sizeof before);
                fpvos_ui_menu_key(&ui->menu, &w, (fpvos_btn)k);
                fpvos_ui_pairs changed;
                fpvos_ui_rows_page(before, ui->menu.want, &changed);
                ui_width(ui, before[FPVOS_ROW_WIDTH], now);
                if (changed.n && !ui_write_page(ui, &changed)) printf("join: ui: the settings page is busy: not written\n");
                if (ui->menu.want[FPVOS_ROW_ALERT_KEY] == 1) (void)fpvos_osd_link_tone(ui->cfg.osd, FPVOS_TONE_CLICK);
            }
        }
        ui_act(ui);
        if (ui_busy && bar_until) bar_busy = 1;
        if (!ui_busy && (bar_busy || now >= bar_until)) bar_until = 0u, bar_busy = 0; /* closed, or never opened */
        const int dji = ui_busy || bar_until;
        w = ui_world(ui, now);
        if (dji || others != OTHERS_NONE) fpvos_ui_menu_close(&ui->menu, &w);
        const int32_t *on = ui->menu.want;

        /* the tones: the receiver has those of the air unit's battery and of a pairing that worked */
        __atomic_store_n(&ui->alerts_off,
                         (on[FPVOS_ROW_ALERT_AIR] & 1 ? 0 : 1 << FPVOS_TONE_LOW_BATT | 1 << FPVOS_TONE_CRIT_BATT) |
                         (on[FPVOS_ROW_ALERT_PAIR] == 1 ? 0 : 1 << FPVOS_TONE_PAIRED),
                         __ATOMIC_RELAXED);
        if (tune && on[FPVOS_ROW_ALERT_START] == 1) (void)fpvos_osd_link_tone(ui->cfg.osd, FPVOS_TONE_STARTUP);
        tune = 0;
        if (binding && on[FPVOS_ROW_ALERT_PAIR] == 1 && now - pairing_beep >= FPVOS_BEEP_PAIRING_US)
            (void)fpvos_osd_link_tone(ui->cfg.osd, FPVOS_TONE_PAIRING), pairing_beep = now;
        const int goggles_tone = fpvos_batt_step(&goggles, ui->pct < 0 ? 0 : ui->pct <= 10 ? 2 : ui->pct <= 20 ? 1 : 0, now);
        if (goggles_tone && on[FPVOS_ROW_ALERT_GOGGLES] == 1) (void)fpvos_osd_link_tone(ui->cfg.osd, goggles_tone);

        /* Picture Size: the video starts anew with it, once the menu is closed, not in flight */
        const int size_now = on[FPVOS_ROW_PICTURE] > 0 && on[FPVOS_ROW_PICTURE] < 100 ? (int)on[FPVOS_ROW_PICTURE] : 100;
        if (size_now != ui->picture_pct && ui->menu.stage == FPVOS_UI_MENU_CLOSED && !w.armed && !ui->have_act) {
            ui->picture_pct = size_now;
            ui_ask(ui, FPVOS_UI_DO_RESTART);
        }

        memset(&is, 0, sizeof is);
        memcpy(&is.menu, &ui->menu, sizeof is.menu);
        memcpy(&is.data, &ui->data, sizeof is.data);
        memcpy(&is.air, &ui->air, sizeof is.air);
        is.data.goggles_temp_c = ui->temp;
        is.data.goggles_pct = ui->pct;
        /* red too when the pictures stop; one must have come on this link first */
        const uint64_t last = ui->link.last_video_us;
        if (!w.linked) linked_at = 0u;
        else if (!linked_at) linked_at = now;
        is.data.frozen = linked_at && last >= linked_at && now > last && now - last > 400000u;
        /* with no picture the idle screen covers the video layer, or "LAST PICTURE" keeps what it holds */
        const int picture = last && (on[FPVOS_ROW_NO_SIGNAL] == 1 || now < last || now - last < NO_PICTURE_US);
        if (!picture) picture_at = 0u;
        else if (!picture_at) picture_at = now;
        const uint64_t shown = picture ? now - picture_at : 0u;
        is.veil = !picture ? 255u : shown < FADE_US ? (unsigned)(255u - 255u * shown / FADE_US) : 0u;
        is.bind_s = w.bind_s, is.bind_state = w.bind_state;
        is.peer = w.bind_state == FPVOS_BIND_OK ? ui->link.peer : 0u;
        is.data.pack_volts = on[FPVOS_ROW_VOLTS] == 1;
        is.data.debug = on[FPVOS_ROW_DEBUG] == 1;
        is.data.menu_awake = is.menu.stage != FPVOS_UI_MENU_CLOSED;
        is.data.menu = (uint8_t)(is.menu.stage == FPVOS_UI_MENU_CLOSED ? FPVOS_UI_HUD_MENU_SHUT
                                 : is.menu.stage == FPVOS_UI_MENU_PICK ? FPVOS_UI_HUD_MENU_PICKING : FPVOS_UI_HUD_MENU_UNFOLDED);
        is.data.menu_side = (uint8_t)is.menu.side;
        is.data.camera_off = w.linked && ui->air.camera_off == 1;
        is.data.quiet_alert = !(on[FPVOS_ROW_ALERT_AIR] & 2);
        is.data.quiet_rec = !(on[FPVOS_ROW_ALERT_REC] & 2);
        is.data.quiet_edge = !on[FPVOS_ROW_ALERT_LINK];
        ui_zone(on[FPVOS_ROW_ZONE] < 0 ? -1 : (int)on[FPVOS_ROW_ZONE]);
        ui_clock((int)on[FPVOS_ROW_CLOCK], is.veil == 255u, is.clock, sizeof is.clock);
        if (on[FPVOS_ROW_DEBUG] != 1) ui->stats_line[0] = 0, stats_at = 0u;
        else if (!stats_at || now - stats_at >= SECOND_US) ui_stats_line(is.data.fps, ui->stats_line, sizeof ui->stats_line), stats_at = now;
        memcpy(is.stats, ui->stats_line, sizeof is.stats);
        is.osd_seq = screen_seq, is.dji = dji;
        is.held = ui->held, is.fc_why = w.fc_why, is.stays = w.channel_held | w.width_held << 1;
        is.linked = w.linked, is.can_send = w.can_send, is.armed = w.armed | w.bind_armed << 1, is.channel = w.channel;

        const int open = is.menu.stage != FPVOS_UI_MENU_CLOSED;
        fpvos_video_claim_keys(ui->cfg.video, dji || !keys_ok || others == OTHERS_NOW ? FPVOS_KEYS_NONE : open ? FPVOS_KEYS_MENU : FPVOS_KEYS_OK);
        /* With the HUD off DJI's REC sign and its time show a recording: the preload hides all else of DJI's OSD first,
         * so its screen comes a moment after that is asked */
        const int sign = ui->rec_us && !on[FPVOS_ROW_HUD] && !dji && !open;
        if (!sign) sign_at = 0u;
        else if (!sign_at) sign_at = now;
        fpvos_video_show_ui(ui->cfg.video, dji || (sign && now - sign_at >= 600000u) ? FPVOS_UI_SHOWN : FPVOS_UI_UNSEEN);
        const int theme = (int)on[FPVOS_ROW_THEME];
        /* what the recorder takes, the camera's stream or the screen, and Record on Arm: the preload's to act on */
        const int from = (on[FPVOS_ROW_SOURCE] != FPVOS_UI_MENU_UNSET ? on[FPVOS_ROW_SOURCE] : ui->menu.source_default) == 0 && ui->srec;
        /* the fpvOS HUD draws its own REC: DJI's sign only while that HUD is not drawn */
        const int flags = from | (on[FPVOS_ROW_REC_ARM] == 1) << 1 | (on[FPVOS_ROW_HUD] && !dji) << 2 | sign << 3;
        if (flags != flags_was) {
            flags_was = flags;
            ui_flag(ui, TG_FPVOS_REC_SOURCE_FILE, flags & 1);
            ui_flag(ui, TG_FPVOS_REC_ON_ARM_FILE, flags & 2);
            ui_flag(ui, TG_FPVOS_HUD_REC_FILE, flags & 4);
            ui_flag(ui, TG_FPVOS_REC_ONLY_FILE, flags & 8);
        }
        const int shrunk = ui->picture_pct < 100 && (small || (small = malloc(bytes)));
        const float scale = 0.5f * (float)(on[FPVOS_ROW_DYNAMIC] == 3 ? 6 : on[FPVOS_ROW_DYNAMIC]); /* small, medium, extreme */
        __atomic_store_n(&ui->motion_on, scale > 0.0f, __ATOMIC_RELAXED);
        __atomic_store_n(&ui->motion_cam, is.air.features & FPVOS_UI_FEAT_CAM_IMU ? (is.air.angle ? 2 : 1) : 0, __ATOMIC_RELAXED);

        /* the Stats screen, in place of the HUD and the menu, which stay as they are under it */
        if (is.menu.stats_open && !dji) {
            static fpvos_ui_stats_view view, figures;
            static uint64_t built_at, figures_at;
            static int drawn_boxed, window = -1, drawn_theme = -1;
            const int w_i = is.menu.stats_window;
            int fresh = 0;
            if (window != w_i || !stats_up || now - built_at >= fpvos_ui_stats_period_us(w_i)) {
                ui->cfg.latency(ui->cfg.ctx);
                pthread_mutex_lock(&ui->history_mu);
                fpvos_ui_stats_build(&ui->history, ui_now_us(), fpvos_ui_stats_window_s(w_i),
                                     ui->air.fps ? 1000.0f / (float)ui->air.fps : 0.0f, &view);
                pthread_mutex_unlock(&ui->history_mu);
                double cam, cam_s, scr, scr_s;
                fpvos_video_rates(ui->cfg.video, &cam, &cam_s, &scr, &scr_s);
                view.screen_w = 1920, view.screen_h = 1080, view.screen_mode_hz = 60;
                view.screen_hz = (float)scr, view.refresh_ms = scr > 0 ? (float)(1000.0 / scr) : 1000.0f / 60.0f;
                view.vrx_temp_c = ui->temp == AR8030_NO_TEMP ? -1 : ui->temp;
                view.vtx_temp_c = ui->air.temp_c == AR8030_NO_TEMP ? -1 : ui->air.temp_c;
                view.video_h = is.data.pic_h;
                if (window != w_i || !stats_up || now - figures_at >= 500000u) figures = view, figures_at = now;
                built_at = now, window = w_i, fresh = 1;
            }
            move_us = 100000;
            drawn_at = now;
            /* the live picture's box (fpvos_ui_stats_page) */
            const int boxed = fpvos_video_slot(ui->cfg.video, 1, 1310, 28);
            if (!fresh && stats_up && theme == drawn_theme && boxed == drawn_boxed) continue;
            drawn_boxed = boxed;
            pthread_mutex_lock(&sc->mu);
            sc->live = 0;
            fpvos_ink_full(&sc->composed.ink);
            fpvos_ink_full(&sc->composed.panels);
            fpvos_ui_stats_page(ui->hud, px, theme, &view, &figures, fpvos_ui_stats_window_s(w_i));
            if (!boxed) /* no engine: a dark box, not a corner of the picture */
                fpvos_ui_hud_box(px, 1310, 28, 1310 + FPVOS_SLOT_W, 28 + FPVOS_SLOT_H, 0x0f111au, 1.0f);
            (void)fpvos_video_overlay_show(ui->cfg.video, px); /* the whole panel at any Picture Size, as the box's place */
            pthread_mutex_unlock(&sc->mu);
            shown_small = 0;
            drawn_theme = theme, stats_up = 1;
            continue;
        }
        if (stats_up) (void)fpvos_video_slot(ui->cfg.video, 0, 0, 0), drawn = 0, stats_up = 0, move_us = 0; /* everything again */

        const int moving = move_us && now - drawn_at >= (uint64_t)move_us;
        /* the HUD: everything but where the menu's cursor is */
        memcpy(&hud_is, &is, sizeof hud_is);
        memset(&hud_is.menu, 0, sizeof hud_is.menu);
        memcpy(hud_is.menu.want, is.menu.want, sizeof hud_is.menu.want);
        const int urgent = !drawn || is.dji != was.dji || is.data.menu != was.data.menu || is.data.menu_side != was.data.menu_side ||
                           memcmp(hud_is.menu.want, was.menu.want, sizeof was.menu.want);
        const int redraw = urgent || moving || (now - drawn_at >= frame_us && memcmp(&hud_is, &was, sizeof was));
        if (!redraw && !memcmp(&is.menu, &was_menu, sizeof was_menu)) continue;
        memcpy(&was_menu, &is.menu, sizeof was_menu);
        const uint64_t began = ui_now_us();
        const int back = sc->front ^ 1;
        if (redraw) {
            uint32_t *const fixed = sc->fixed[back];
            /* the panels kept apart, to be moved, but not where something goes behind them */
            const int layered = scale > 0.0f && !dji && !shrunk && !is.veil;
            memcpy(&was, &hud_is, sizeof was);
            move_us = 0;
            const int hud = on[FPVOS_ROW_HUD] && !dji;
            is.data.style = on[FPVOS_ROW_HUD] >= 2 ? (uint8_t)(on[FPVOS_ROW_HUD] - 1) : 0;
            fpvos_ui_hud_place(ui->hud, (int)on[FPVOS_ROW_HUD_UP], (int)on[FPVOS_ROW_HUD_INSET], (int)on[FPVOS_ROW_HUD_SCALE]);
            is.data.menu_only = !hud;
            fpvos_ink_clear(fixed, &sc->ink[back]);
            fpvos_ui_hud_layered(ui->hud, layered ? 2 : 0);
            if (!dji) move_us = fpvos_ui_hud_draw(ui->hud, fixed, &is.data, theme, now); /* HUD off: the menu's side names */
            if (on[FPVOS_ROW_OSD] && w.linked) fpvos_ui_hud_osd(hud ? ui->hud : NULL, ui->hud, (int)on[FPVOS_ROW_OSD], fixed, &screen);
            if (is.veil && !dji) {
                const int side = is.menu.stage == FPVOS_UI_MENU_BROWSE || is.menu.stage == FPVOS_UI_MENU_EDIT ? is.menu.side : -1;
                const int ready = !binding && !w.linked; /* "HD Ready" waits for the link */
                const char *head = ready ? "HD " : "", *tail = ready ? "Ready" : "";
                if (binding || is.bind_state > FPVOS_BIND_RUNNING) head = "", tail = ""; /* the pairing figure says it */
                fpvos_ui_hud_backdrop(ui->hud, fixed, theme, is.veil, side, head, tail);
            }
            if (is.veil && is.veil < 255u && (!move_us || move_us > 33000)) move_us = 33000; /* the fade */
            /* pairing, and its result: fpvOS's figure, over the idle screen or the picture */
            const int bound = is.bind_state == FPVOS_BIND_OK;
            if ((binding || bound) && !dji) {
                char head[24] = "BOUND", sub[80] = "saved";
                if (binding) {
                    snprintf(head, sizeof head, "BINDING   %ds", is.bind_s);
                    snprintf(sub, sizeof sub, "Push the bind button on the air unit  -  bind again to cancel");
                } else if (is.peer)
                    snprintf(sub, sizeof sub, "%02X:%02X:%02X:%02X   saved", (unsigned)(is.peer >> 24), (unsigned)(is.peer >> 16 & 255u),
                             (unsigned)(is.peer >> 8 & 255u), (unsigned)(is.peer & 255u));
                if (!lock_us) lock_us = now;
                if (!bound) locked_us = 0u;
                else if (!locked_us) locked_us = now;
                fpvos_ui_hud_lock(ui->hud, fixed, theme, (float)(now - lock_us) / 1e6f,
                                  locked_us ? (float)(now - locked_us) / 1e6f : -1.0f, head, sub);
                if (!move_us || move_us > 33000) move_us = 33000;
            } else lock_us = locked_us = 0u;
            if (on[FPVOS_ROW_CROSSHAIR] == 1 && !dji && !is.veil) fpvos_ui_hud_crosshair(fixed);
            if (!dji) fpvos_ui_hud_corner(ui->hud, fixed, theme, is.clock, is.stats);
            fpvos_ink_scan(&sc->ink[back], fixed);
            if (layered) fpvos_ui_hud_panels(ui->hud, sc->pan[back], &sc->panels[back]);
            else memset(&sc->panels[back], 0, sizeof sc->panels[back]);
            drawn_at = now;
            const uint64_t took = ui_now_us() - began;
            frame_us = took * 5u / 2u;
            if (frame_us < FRAME_US) frame_us = FRAME_US;
            if (frame_us > SLOW_US) frame_us = SLOW_US;
        }
        fpvos_ink dirty;
        pthread_mutex_lock(&sc->mu);
        if (redraw) sc->front = back;
        /* the panels stay in the middle under a menu */
        const int still = is.menu.stage != FPVOS_UI_MENU_CLOSED || dji || scale <= 0.0f || shrunk ||
                          !(sc->panels[sc->front].on[0] || sc->panels[sc->front].on[1]);
        sc->scale = scale;
        if (still) sc->ox = sc->oy = 0, memset(&sc->motion, 0, sizeof sc->motion);
        fpvos_compose(&sc->composed, px, &sc->panels[sc->front], sc->fixed[sc->front], &sc->ink[sc->front], sc->ox, sc->oy, 1, &dirty);
        sc->live = !still;
        if (!dji && is.menu.stage != FPVOS_UI_MENU_CLOSED) {
            fpvos_ui_menu_world world = w;
            world.air = &is.air;
            fpvos_ui_hud_menu(ui->hud, px, &is.menu, &world, theme);
            fpvos_ink_scan(&sc->composed.ink, px);
            fpvos_ink_or(&dirty, &sc->composed.ink);
        }
        __atomic_store_n(&ui->covers, is.veil != 0u && !dji, __ATOMIC_RELEASE);
        int gave;
        if (shrunk) {
            fpvos_picture_shrink(small, px, FPVOS_UI_HUD_W, FPVOS_UI_HUD_H, ui->picture_pct);
            gave = fpvos_video_overlay_show(ui->cfg.video, small);
            shown_small = 1;
        } else {
            gave = shown_small ? fpvos_video_overlay_show(ui->cfg.video, px) : fpvos_video_overlay_show_dirty(ui->cfg.video, px, &dirty);
            shown_small = 0;
        }
        pthread_mutex_unlock(&sc->mu);
        if (gave != 0 && !drawn) {
            printf("join: ui: the screen layer takes no picture\n");
            break;
        }
        if (!proven) proven = 1, proven_at = now;
        drawn = 1;
    }
    if (!__atomic_load_n(&ui->done, __ATOMIC_ACQUIRE)) { /* it cannot draw: DJI's UI is shown */
        __atomic_store_n(&ui->gone, 1, __ATOMIC_RELEASE);
        fpvos_video_show_ui(ui->cfg.video, FPVOS_UI_SHOWN);
    }
    pthread_mutex_lock(&sc->mu);
    sc->live = 0;
    pthread_mutex_unlock(&sc->mu);
    fpvos_video_claim_keys(ui->cfg.video, FPVOS_KEYS_NONE);
    ui_flag(ui, TG_FPVOS_REC_SOURCE_FILE, 0);
    ui_flag(ui, TG_FPVOS_REC_ON_ARM_FILE, 0);
    ui_flag(ui, TG_FPVOS_HUD_REC_FILE, 0);
    ui_flag(ui, TG_FPVOS_REC_ONLY_FILE, 0);
    free(small);
    for (int i = 0; i < 2; i++)
        if (fd[i].fd >= 0) close(fd[i].fd);
    __atomic_store_n(&ui->ended, 1, __ATOMIC_RELEASE);
    return NULL;
}

int fpvos_ui_gone(const fpvos_ui *ui) { return !ui || __atomic_load_n(&ui->gone, __ATOMIC_ACQUIRE); }

fpvos_ui *fpvos_ui_start(const fpvos_ui_cfg *cfg) {
    char dir[384];
    if (!cfg->video) return NULL;
    if (!fpvos_setting_ui()) {
        ui_try(0); /* chosen anew it is worth another try */
        return NULL;
    }
    if (ui_failed(cfg->data_dir)) {
        printf("join: ui: it did not go well before: no fpvOS UI\n");
        return NULL;
    }
    if (fpvos_asset_dir("hud_small.tgf", dir, sizeof dir) != 0) {
        printf("join: ui: no fonts: no fpvOS UI\n");
        return NULL;
    }
    fpvos_ui *ui = calloc(1, sizeof *ui);
    if (!ui) return NULL;
    ui->cfg = *cfg;
    if (!(ui->hud = fpvos_ui_hud_open(dir))) {
        printf("join: ui: no fonts: no fpvOS UI\n");
        free(ui);
        return NULL;
    }
    /* the panels' spots as the card's file has them (fpvOS's "canopy_<side>_<spot>: <field>" lines) */
    FILE *lf = fopen(TG_FPVOS_HUD_LAYOUT_FILE, "r");
    if (lf) {
        char text[2048];
        text[fread(text, 1, sizeof text - 1, lf)] = 0;
        fclose(lf);
        fpvos_ui_hud_layout(ui->hud, text);
    }
    ui_try(1);
    int layer = fpvos_video_overlay_open(cfg->video);
    for (int i = 0; layer != 0 && i < 10; i++) { /* a service that was just stopped may still hold it */
        usleep(100000);
        layer = fpvos_video_overlay_open(cfg->video);
    }
    pthread_mutex_init(&ui->mu, NULL);
    pthread_mutex_init(&ui->history_mu, NULL);
    pthread_mutex_init(&ui->motion_mu, NULL);
    ui_parser_reset(ui);
    ui->air = ui->parser.air;
    ui->data = fpvos_ui_hud_none();
    ui->fc_armed = -1;
    ui->pct = ui->room = -1;
    ui->temp = AR8030_NO_TEMP;
    ui_read_menu(cfg->data_dir, &ui->menu);
    ui_read_page(ui);
    fpvos_ui_page_want(&ui->page, ui->menu.want);
    char request[320];
    snprintf(request, sizeof request, "%s/fpvos/" TG_FPVOS_STREAM_REC_FILE, cfg->run_root);
    ui->srec = fpvos_srec_new(request, TG_FPVOS_CARD_MEDIA_DIR, TG_FPVOS_CARD_MOUNT, TG_FPVOS_RECORD_MAX_BYTES);
    ui->picture_pct = fpvos_ui_picture_size(cfg->data_dir);
    const size_t bytes = (size_t)FPVOS_UI_HUD_W * FPVOS_UI_HUD_H * 4u;
    pthread_mutex_init(&ui->sc.mu, NULL);
    ui->sc.px = calloc(1, bytes);
    for (int i = 0; i < 2; i++)
        ui->sc.fixed[i] = calloc(1, bytes), ui->sc.pan[i] = calloc(1, (size_t)FPVOS_PAN_STRIDE * FPVOS_UI_HUD_H * 4u);
    const int roomy = ui->sc.px && ui->sc.fixed[0] && ui->sc.fixed[1] && ui->sc.pan[0] && ui->sc.pan[1];
    ui->beat_us = ui_now_us();
    if (!roomy || layer != 0 || pthread_create(&ui->thread, NULL, ui_thread, ui) != 0) {
        printf("join: ui: no screen layer: no fpvOS UI\n");
        ui_try(0); /* nothing was shown, and nothing went down */
        fpvos_ui_hud_close(ui->hud);
        ui_screen_free(&ui->sc);
        fpvos_srec_free(ui->srec);
        free(ui);
        return NULL;
    }
    if (pthread_create(&ui->mover, NULL, ui_mover, ui) != 0) ui->mover = 0; /* the panels stay */
    fpvos_video_show_ui(cfg->video, FPVOS_UI_UNSEEN);
    return ui;
}

int fpvos_ui_stop(fpvos_ui *ui) {
    if (!ui) return 0;
    __atomic_store_n(&ui->done, 1, __ATOMIC_RELEASE);
    /* it comes round ten times a second; what is behind this puts DJI's radio firmware back, and waits for no screen */
    for (int i = 0; !__atomic_load_n(&ui->ended, __ATOMIC_ACQUIRE); i++) {
        if (i >= 100 && ui_now_us() - __atomic_load_n(&ui->beat_us, __ATOMIC_ACQUIRE) >= FPVOS_UI_HUNG_US) {
            printf("join: ui: it hangs: left behind\n");
            return -1;
        }
        usleep(10000);
    }
    pthread_join(ui->thread, NULL);
    ui_try(0);
    if (ui->mover) pthread_join(ui->mover, NULL);
    ui_screen_free(&ui->sc);
    fpvos_srec_free(ui->srec); /* finishes the file */
    if (ui->writer) (void)waitpid(ui->writer, NULL, 0);
    fpvos_ui_hud_close(ui->hud);
    pthread_mutex_destroy(&ui->mu);
    pthread_mutex_destroy(&ui->history_mu);
    free(ui);
    return 0;
}
