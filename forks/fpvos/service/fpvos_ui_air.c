/*
 * fpvos_ui_air.c - see fpvos_ui_air.h.
 *
 * Parts of this file are ported from kestrel-gnd, the receiver of fpvOS (https://github.com/gehee/kestrel-gnd):
 * msp/msp_telem.cpp, system/air/unit.hpp, radio/ar8030_link_air.cpp, msp/msp_osd.cpp.
 * Copyright (C) 2026 gehee and the kestrel-gnd contributors.
 * Those parts are free software under the GNU General Public License, version 3, as published by the Free
 * Software Foundation, and come WITHOUT ANY WARRANTY; see LICENSES/GPL-3.0-only.txt. Changed for this mod
 * since 2026-12-29.
 *
 * Parts of this file are derived from fpvDROID (https://github.com/apoorv1in/fpvDROID): native/ar8030/osd.h.
 * Copyright (C) 2026 apoorv1in and the fpvDROID contributors.
 * Those parts are free software under the GNU General Public License, version 2 or (at your option) any later
 * version, and come WITHOUT ANY WARRANTY. This mod uses them under version 3; see LICENSES/GPL-3.0-only.txt.
 * Changed for this mod since 2026-12-29.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later AND GPL-3.0-only AND GPL-2.0-or-later
 */
#include "fpvos_ui_air.h"

static uint8_t crc8_dvb_s2(uint8_t crc, uint8_t v) {
    crc ^= v;
    for (int i = 0; i < 8; i++) {
        unsigned v2 = (unsigned)crc << 1;
        crc = (uint8_t)((crc & 0x80u) ? (v2 ^ 0xd5u) : v2);
    }
    return crc;
}

static int msp_restart(fpvos_ui_parser *p, uint8_t v) {
    p->msp_len = 0u;
    if (v == '$') p->msp_buf[p->msp_len++] = v;
    return 0;
}

static int le16s(const uint8_t *d) { return (int16_t)(uint16_t)(d[0] | (unsigned)d[1] << 8); }

/* the flight mode from MSP_STATUS's flags, which are bits by position in the list MSP_BOXIDS answers with */
static void fc_mode(fpvos_ui_fc *fc) {
    if (!fc->have_flags || !fc->n_boxes) return;
    int angle = 0, horizon = 0, failsafe = 0, rescue = 0;
    for (int i = 0; i < fc->n_boxes; i++) {
        if (!(fc->flags >> i & 1u)) continue;
        angle |= fc->box[i] == 1, horizon |= fc->box[i] == 2, failsafe |= fc->box[i] == 27, rescue |= fc->box[i] == 46;
    }
    memcpy(fc->mode, rescue ? "RESC" : failsafe ? "FAIL" : angle ? "ANGL" : horizon ? "HOR\0" : "ACRO", 5u);
}

static void take_fc(fpvos_ui_fc *fc, unsigned func, const uint8_t *d, size_t n) {
    if (func == 130u && n >= 11u) { /* MSP_BATTERY_STATE */
        const int cv = d[9] | d[10] << 8;
        fc->cells = d[0];
        fc->pack_mv = cv ? cv * 10 : d[3] * 100;
        fc->amps_ca = le16s(d + 6);
        fc->batt_state = d[8];
        fc->heard |= FPVOS_UI_FC_BATT;
    } else if (func == 109u && n >= 4u) { /* MSP_ALTITUDE, cm */
        const int32_t cm = (int32_t)((uint32_t)d[0] | (uint32_t)d[1] << 8 | (uint32_t)d[2] << 16 | (uint32_t)d[3] << 24);
        fc->alt_dm = cm / 10;
        fc->heard |= FPVOS_UI_FC_ALT;
    } else if (func == 106u && n >= 14u) { /* MSP_RAW_GPS, speed in cm/s */
        fc->sats = d[1];
        fc->speed_kmh = (d[12] | d[13] << 8) * 36 / 1000;
        fc->heard |= FPVOS_UI_FC_GPS;
    } else if (func == 107u && n >= 4u) { /* MSP_COMP_GPS: distance home, m */
        fc->dist_m = d[0] | d[1] << 8;
        fc->heard |= FPVOS_UI_FC_HOME;
    } else if (func == 119u && n) { /* MSP_BOXIDS */
        fc->n_boxes = (uint8_t)(n < sizeof fc->box ? n : sizeof fc->box);
        memcpy(fc->box, d, fc->n_boxes);
        fc->lists++;
        fc_mode(fc);
    } else if ((func == 101u || func == 150u) && n >= 10u) { /* MSP_STATUS; the first box is ARM */
        fc->flags = (uint32_t)d[6] | (uint32_t)d[7] << 8 | (uint32_t)d[8] << 16 | (uint32_t)d[9] << 24;
        fc->have_flags = 1;
        fc->armed = (int)(fc->flags & 1u);
        fc->heard |= FPVOS_UI_FC_MODE;
        fc_mode(fc);
    }
}

/* MSP v2 ($X) and v1 ($M) */
static void msp_feed_byte(fpvos_ui_parser *p, uint8_t v) {
    if (p->msp_len >= sizeof p->msp_buf) { msp_restart(p, v); return; }
    p->msp_buf[p->msp_len++] = v;
    size_t n = p->msp_len;

    if ((n == 1u && v != '$') || (n == 2u && v != 'X' && v != 'M') || (n == 3u && v != '>' && v != '<')) { msp_restart(p, v); return; }
    if (n < 6u) return;

    if (p->msp_buf[1] == 'M') { /* size, function, payload, XOR of those */
        const size_t size = p->msp_buf[3];
        if (n < 6u + size) return;
        uint8_t sum = 0u;
        for (size_t i = 3u; i + 1u < n; i++) sum ^= p->msp_buf[i];
        if (sum == p->msp_buf[n - 1u] && p->msp_buf[2] == '>') take_fc(&p->fc, p->msp_buf[4], p->msp_buf + 5u, size);
        if (sum == p->msp_buf[n - 1u]) p->air.serial_frames++;
        if (sum == p->msp_buf[n - 1u] && p->on_msp) p->on_msp(p->msp_buf[4], p->msp_buf + 5u, size, p->msp_ctx);
        p->msp_len = 0u;
        return;
    }
    if (n < 8u) return;
    size_t size = (size_t)p->msp_buf[6] | ((size_t)p->msp_buf[7] << 8);
    if (size > AR8030_MSP_MAX_SIZE) { msp_restart(p, v); return; }
    if (n < 9u + size) return;

    uint8_t crc = 0u;
    for (size_t i = 3u; i + 1u < n; i++) crc = crc8_dvb_s2(crc, p->msp_buf[i]);
    const unsigned func = (unsigned)p->msp_buf[4] | ((unsigned)p->msp_buf[5] << 8);
    if (crc == p->msp_buf[n - 1u]) {
        p->air.serial_frames++;
        if (p->on_msp) p->on_msp((uint16_t)func, p->msp_buf + 8u, size, p->msp_ctx);
        if (func != 182u && p->msp_buf[2] == '>') take_fc(&p->fc, func, p->msp_buf + 8u, size); /* 182: the OSD's */
    }
    p->msp_len = 0u;
}

/* one "key=value" line's value, if the line is this key's */
static const char *value_of(const char *s, const char *eol, const char *key) {
    const size_t n = strlen(key);
    return (size_t)(eol - s) > n && !memcmp(s, key, n) && s[n] == '=' ? s + n + 1u : NULL;
}

/* printable text of a value, of the allowed characters if given */
static void copy_value(char *out, size_t cap, const char *v, const char *eol, const char *allowed) {
    size_t n = strlen(out);
    for (; v < eol && n + 1u < cap; v++)
        if (*v >= 32 && *v < 127 && (!allowed || strchr(allowed, *v))) out[n++] = *v;
    out[n] = 0;
}

/* modes= and 4x3= both list modes */
static void add_modes(fpvos_ui_air *a, const char *v, const char *eol) {
    const size_t n = strlen(a->modes);
    if (n && n + 1u < sizeof a->modes) {
        a->modes[n] = ',';
        a->modes[n + 1u] = 0;
    }
    copy_value(a->modes, sizeof a->modes, v, eol, "0123456789x@,");
}

static uint16_t camera_of(const char *v, const char *eol) {
    static const struct {
        const char *name;
        uint16_t bits;
    } names[] = {
        { "rotate", FPVOS_UI_CAM_ROTATE }, { "scene", FPVOS_UI_CAM_SCENE }, { "ev", FPVOS_UI_CAM_EV },
        { "wb", FPVOS_UI_CAM_WB | FPVOS_UI_CAM_WB_KELVIN }, { "wb_lock", FPVOS_UI_CAM_WB | FPVOS_UI_CAM_WB_LOCK }, { "sat", FPVOS_UI_CAM_SAT },
        { "contrast", FPVOS_UI_CAM_CONTRAST }, { "sharpness", FPVOS_UI_CAM_SHARPNESS }, { "3dnr", FPVOS_UI_CAM_3DNR }, { "focus", FPVOS_UI_CAM_FOCUS },
    };
    uint16_t bits = 0u;
    while (v < eol) {
        const char *end = memchr(v, ',', (size_t)(eol - v));
        if (!end) end = eol;
        for (size_t i = 0u; i < sizeof names / sizeof names[0]; i++)
            if (strlen(names[i].name) == (size_t)(end - v) && !memcmp(v, names[i].name, (size_t)(end - v))) bits |= names[i].bits;
        v = end + 1;
    }
    return bits;
}

/* The info message is "key=value" lines. Each says everything anew. */
static void take_info(fpvos_ui_parser *p) {
    static const struct {
        const char *key;
        uint8_t flag;
    } flags[] = {
        { "864p144", FPVOS_UI_AIR_864P144 }, { "1080p120", FPVOS_UI_AIR_1080P120 }, { "720p90", FPVOS_UI_AIR_720P90 }, { "50fps", FPVOS_UI_AIR_50FPS },
        { "pwr400", FPVOS_UI_AIR_PWR400 },   { "maxexp", FPVOS_UI_AIR_MAXEXP },     { "antiflicker", FPVOS_UI_AIR_ANTIFLICKER },
    };
    fpvos_ui_air *a = &p->air;
    const char *s = p->info, *end = s + p->info_len, *v;
    int listed = 0;
    a->have_info = 1;
    a->flags = a->strips = a->strips_now = 0u;
    a->camera = 0u;
    a->model[0] = a->os[0] = a->version[0] = a->radio_fw[0] = a->sensor[0] = a->radio[0] = a->kernel[0] = a->modes[0] = a->fov[0] = a->camlock[0] = 0;
    while (s < end) {
        const char *eol = memchr(s, '\n', (size_t)(end - s));
        if (!eol) eol = end;
        if ((v = value_of(s, eol, "modes")) || (v = value_of(s, eol, "4x3"))) add_modes(a, v, eol);
        else if ((v = value_of(s, eol, "model"))) copy_value(a->model, sizeof a->model, v, eol, NULL), a->models++;
        else if ((v = value_of(s, eol, "os"))) copy_value(a->os, sizeof a->os, v, eol, NULL);
        else if ((v = value_of(s, eol, "ver"))) copy_value(a->version, sizeof a->version, v, eol, NULL);
        else if ((v = value_of(s, eol, "radiofw"))) copy_value(a->radio_fw, sizeof a->radio_fw, v, eol, NULL);
        else if ((v = value_of(s, eol, "sensor"))) copy_value(a->sensor, sizeof a->sensor, v, eol, NULL);
        else if ((v = value_of(s, eol, "radio"))) copy_value(a->radio, sizeof a->radio, v, eol, NULL);
        else if ((v = value_of(s, eol, "kernel"))) copy_value(a->kernel, sizeof a->kernel, v, eol, NULL);
        else if ((v = value_of(s, eol, "fov"))) copy_value(a->fov, sizeof a->fov, v, eol, NULL);
        else if ((v = value_of(s, eol, "camlock"))) copy_value(a->camlock, sizeof a->camlock, v, eol, NULL);
        else if ((v = value_of(s, eol, "board"))) { /* 482, 472, 4722, 4861 */
            unsigned board = 0u;
            for (; v < eol && *v >= '0' && *v <= '9' && board < 6000u; v++) board = board * 10u + (unsigned)(*v - '0');
            a->board = (uint16_t)board;
        }
        else if ((v = value_of(s, eol, "strips"))) { /* "N/M" */
            const char *m = memchr(v, '/', (size_t)(eol - v));
            if (m && m + 1 < eol && m[1] >= '0' && m[1] <= '9') a->strips = (uint8_t)(m[1] - '0');
            if (v < eol && *v >= '0' && *v <= '9') a->strips_now = (uint8_t)(*v - '0');
        } else if ((v = value_of(s, eol, "cam_ctrl")) || (v = value_of(s, eol, "cam"))) {
            a->camera = camera_of(v, eol);
            listed = 1;
        } else {
            for (size_t i = 0u; i < sizeof flags / sizeof flags[0]; i++)
                if ((v = value_of(s, eol, flags[i].key)) && v < eol && *v == '1') a->flags |= flags[i].flag;
        }
        s = eol + 1;
    }
    /* A P1 Air that lists none applies none */
    if (!listed && !strstr(a->model, "P1 Air")) a->camera = FPVOS_UI_CAM_UNLISTED;
}

/* The settings report: a body of 49 bytes, then {length, tag, value} */
static void take_settings(fpvos_ui_air *a, const uint8_t *pl, size_t len) {
    const uint8_t *b = pl + 1;
    a->have_settings = 1;
    a->ev_x10 = (int8_t)b[9];
    a->scene = b[10];
    a->saturation = b[11];
    a->sharpness = b[12];
    a->awb = (int16_t)((uint16_t)b[13] | (uint16_t)b[14] << 8);
    a->angle = b[15];
    a->width = (uint16_t)((uint16_t)b[17] | (uint16_t)b[18] << 8);
    a->height = (uint16_t)((uint16_t)b[19] | (uint16_t)b[20] << 8);
    a->fps = b[21];
    a->focus = b[22];
    a->image_ratio = b[16];
    a->width1 = (uint16_t)((uint16_t)b[23] | (uint16_t)b[24] << 8);
    a->height1 = (uint16_t)((uint16_t)b[25] | (uint16_t)b[26] << 8);
    a->fps1 = b[27];
    a->flicker = b[44];
    a->strategy = (uint8_t)(b[47] & 0x0fu);
    a->dnr = b[35];
    a->contrast = (uint8_t)(b[47] >> 4);
    for (size_t i = 50u; i + 2u < len; i += pl[i]) {
        if (pl[i] < 3u || i + pl[i] > len) break;
        if (pl[i + 1u] == 0x11u) a->have_prj = 1, a->prj = pl[i + 2u];
        if (pl[i + 1u] == 0x11u && pl[i + 2u] == 7u) a->board = 472u;
        if (pl[i + 1u] == 0x14u) a->have_rf_hw = 1, a->rf_hw = pl[i + 2u];
    }
}

/* up to n bytes of the info message that is on its way */
static size_t info_add(fpvos_ui_parser *p, const uint8_t *d, size_t n) {
    if (n > p->info_want) n = p->info_want;
    memcpy(p->info + p->info_len, d, n);
    p->info_len += n;
    p->info_want -= n;
    if (!p->info_want) take_info(p);
    return n;
}

void fpvos_ui_air_init(fpvos_ui_parser *p) {
    if (!p) return;
    memset(p, 0, sizeof *p);
    p->air.temp_c = AR8030_NO_TEMP;
    p->air.low_power = p->air.camera_off = p->air.encoder = p->air.paused = -1;
    p->air.low_setting = -1;
}

void fpvos_ui_air_push(fpvos_ui_parser *p, const uint8_t *d, size_t n) {
    if (!p || !d) return;
    size_t i = 0u;
    if (p->info_want) { /* the rest of an info message comes first, unless it never came */
        if (n >= 2u && d[0] == 0xfeu && d[1] == 0xa5u) p->info_want = 0u;
        else i = info_add(p, d, n);
    }
    while (i + 11u <= n) {
        if (d[i] != 0xfeu || d[i + 1u] != 0xa5u) {
            i++;
            continue;
        }
        size_t len = (size_t)((uint32_t)d[i + 4u] | ((uint32_t)d[i + 5u] << 8)) >> 4;
        uint8_t type = d[i + 6u];
        if (type == 5u && len >= 34u && i + 21u <= n) {
            int t = (int)(int8_t)d[i + 7u];
            p->air.temp_c = (t == 0 || t == 127) ? AR8030_NO_TEMP : t;
            p->air.power = (uint16_t)((uint16_t)d[i + 15u] | ((uint16_t)d[i + 16u] << 8));
            if (len >= 31u && i + 37u <= n && d[i + 36u] != 0u) {
                float cur = (float)d[i + 36u] / 4.0f;
                p->air.dbm4 = d[i + 36u];
                p->air.dbm = (p->air.dbm != 0.0f) ? (p->air.dbm + (cur - p->air.dbm) / 4.0f) : cur;
            }
            p->air.low_power = (len >= 30u && i + 36u <= n) ? (int8_t)(d[i + 35u] & 1u) : (int8_t)-1;
            p->air.camera_off = (len >= 30u && i + 36u <= n) ? (int8_t)(d[i + 35u] >> 3 & 1u) : (int8_t)-1;
            const int state = len >= 30u && i + 36u <= n;
            p->air.encoder = state ? (int8_t)(d[i + 35u] >> 1 & 1u) : (int8_t)-1;
            p->air.paused = state ? (int8_t)(d[i + 35u] >> 2 & 1u) : (int8_t)-1;
            if (len >= 39u && i + 45u <= n) {
                p->air.no_picture = d[i + 43u];
                p->air.not_sent = d[i + 44u] & 15u;
            }
            p->air.count++;
            i += 7u + len;
        } else if (type == 4u && len >= 16u && i + 22u <= n) {
            p->air.low_setting = (int8_t)(d[i + 21u] & 1u);
            const uint8_t *v = d + i + 6u; /* v[0]: the command */
            const int ka = v[1] == 'K' && v[2] == 'A';
            p->air.features = ka ? v[4] : 0u;
            p->air.have_version = 1;
            p->air.hw = v[5];
            for (size_t k = 0u; k < 3u; k++) p->air.sw[k] = (uint16_t)(v[9u + 2u * k] | v[10u + 2u * k] << 8);
            p->air.chipid = ka ? 0u : (uint32_t)v[1] | (uint32_t)v[2] << 8 | (uint32_t)v[3] << 16 | (uint32_t)v[4] << 24;
            i += 7u + len;
        } else if (type == 3u && len >= 50u && i + 6u + len <= n) {
            take_settings(&p->air, d + i + 6u, len);
            i += 6u + len;
        } else if (type == 0x50u && len <= sizeof p->info) {
            p->info_len = 0u;
            p->info_want = len;
            i += 7u;
            i += info_add(p, d + i, n - i);
        } else if (type == 2u && len && i + 7u + len <= n) {
            /* the length counts the type byte: taking one more puts a 0 into every screen longer than one message */
            p->air.serial_bytes += (uint32_t)(len - 1u);
            for (size_t k = 0u; k + 1u < len; k++) msp_feed_byte(p, d[i + 7u + k]);
            i += 7u + len;
        } else {
            i += 2u;
        }
    }
}

/* the number that ends just left of `end`, in hundredths; -1: none there */
static int osd_number(const uint8_t *row, int end) {
    int i = end;
    while (i > 0 && ((row[i - 1] >= '0' && row[i - 1] <= '9') || row[i - 1] == '.')) i--;
    int v = 0, places = -1, digits = 0;
    for (; i < end; i++) {
        if (row[i] == '.') places = 0;
        else if (places < 2 && v < 1000000) v = v * 10 + (row[i] - '0'), digits++, places += places >= 0;
    }
    for (int k = places < 0 ? 0 : places; k < 2; k++) v *= 10;
    return digits ? v : -1;
}

fpvos_ui_figures fpvos_ui_osd_read(const ar8030_osd_screen *s) {
    fpvos_ui_figures f = { -1, -1, -1, 0 };
    for (int r = 0; r < AR8030_OSD_ROWS; r++) {
        const uint8_t *row = s->cell[r];
        /* the battery warning as fpvOS reads it (kestrel-gnd msp/msp_osd.cpp): its words, or the voltage blinking */
        char line[AR8030_OSD_COLS + 1];
        for (int c = 0; c < AR8030_OSD_COLS; c++) line[c] = row[c] >= 32u && row[c] <= 126u ? (char)row[c] : ' ';
        line[AR8030_OSD_COLS] = 0;
        if (strstr(line, "LAND NOW")) f.warn = 2;
        else if (strstr(line, "LOW BATTERY") && f.warn < 1) f.warn = 1;
        for (int c = 0; c < AR8030_OSD_COLS; c++) {
            if (row[c] == 0x06u) { /* volts */
                const int v = osd_number(row, c);
                if (v >= 0 && v * 10 > f.volt_mv) f.volt_mv = v * 10;
                if (s->attr[r][c] & 0x40u) { /* blinking */
                    const int w = (s->attr[r][c] & 3u) == 3u ? 2 : 1;
                    if (w > f.warn) f.warn = w;
                }
            } else if (row[c] == 0x9au) { /* amps */
                const int v = osd_number(row, c);
                if (v >= 0) f.amps_ca = v;
            } else if (row[c] == 0x7bu) { /* link quality: "99", or "rfmode:99" */
                int v = -1;
                for (int i = c + 1; i < AR8030_OSD_COLS && ((row[i] >= '0' && row[i] <= '9') || row[i] == ':'); i++)
                    v = row[i] == ':' ? -1 : (v < 0 ? 0 : v < 1000 ? v * 10 : v) + (row[i] - '0');
                if (v >= 0) f.rc_lq = v;
            }
        }
    }
    return f;
}
