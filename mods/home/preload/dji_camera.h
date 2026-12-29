/*
 * dji_camera.h: the camera of a DJI aircraft from our Down panel (dji_camera.c). Pure, so a host test can drive it.
 *
 *   run/radio/dji_camera_wish   Home's, while the panel is open: boot= open=<until> seq= until= and one <key>=<row>
 *   run/radio/dji_camera        ours, while it is open: boot= seq=<the last wish that was looked at>, and for each setting that the
 *                               aircraft has: <key>=<row that is set, or -1> <key>.all=<name>|<name>|...  <key>.locked=1, at=
 *
 * The rows and their names are DJI's own, for this aircraft at this moment. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_DJI_CAMERA_H
#define HOME_DJI_CAMERA_H

#include "dji_ours.h"

typedef enum { CAM_MODE, CAM_EV, CAM_ISO, CAM_SHUTTER, CAM_WB, CAM_EIS, CAM_SHARP, CAMS } cam_what;
/* `item`: its number in DJI's list of what an aircraft can do (DuAbilitySetManagementG, module 1). -1: not in there */
static const struct { const char *key; int item; } CAM[CAMS] = { { "mode", 8 }, { "ev", 10 }, { "iso", 0 }, { "shutter", 5 }, { "wb", -1 }, { "eis", 12 }, { "sharp", 2 } };
enum {
    CAM_ROWS = 100,         /* DJI's longest list has 53 */
    CAM_NAMES = 900,
    CAM_TEXT = 4000,        /* Home reads 4095 */
    CAM_MANUAL = 2,         /* DJI's number of that exposure mode */
    CAM_REC_BEGINS = 2, CAM_REC_ENDS = 4,       /* DJI locks its rows then */
    CAM_WB_AUTO = 1, CAM_WB_LEAST = 20, CAM_WB_MOST = 100,     /* hundreds of kelvin: DJI's rows, without what this aircraft leaves out */
};

typedef struct { int row, rows, locked; char names[CAM_NAMES]; } cam_list;      /* rows 0: the aircraft does not have it */
typedef struct { int what, row; unsigned seq; int64_t open; } cam_wish;         /* what -1: none */

static inline cam_wish cam_wish_parse(const char *text, const char *boot, int64_t now) {
    cam_wish w = { -1, 0, 0, 0 };
    char b[64];
    if (!boot[0] || !radio_field(text, "boot", b, sizeof b) || strcmp(b, boot)) return w;
    const int64_t open = ours_number(text, "open", 0), seq = ours_number(text, "seq", 0), until = ours_number(text, "until", 0);
    if (open > now && open - now <= OURS_WISH_MS) w.open = open;
    if (seq <= 0 || seq > INT32_MAX) return w;
    w.seq = (unsigned)seq;
    if (now >= until || until - now > OURS_WISH_MS) return w;
    for (int i = 0; i < CAMS; i++) {
        const int64_t row = ours_number(text, CAM[i].key, -1);
        if (row < 0 || row >= CAM_ROWS) continue;
        if (w.what >= 0) { w.what = -1; break; }        /* two at once: neither */
        w.what = i;
        w.row = (int)row;
    }
    return w;
}

/* As DJI's menu locks its rows, and nothing that may start the picture again in flight. `armed`: 1, 0, -1 */
static inline int cam_locked(cam_what what, int mode, int record, int armed) {
    if (record == CAM_REC_BEGINS || record == CAM_REC_ENDS) return 1;
    switch (what) {
    case CAM_ISO: case CAM_SHUTTER: return mode != CAM_MANUAL;
    case CAM_EV: return mode == CAM_MANUAL;
    case CAM_EIS: return armed != 0;
    default: return 0;
    }
}

/* One more name. DJI's strings are UTF-16 and end with 0; a bar or a line's end in one would be ours. 0: no more room */
static inline int cam_name(char *names, size_t cap, int first, const unsigned short *s) {
    size_t n = strlen(names);
    if (n + 2 >= cap) return 0;
    if (!first) names[n++] = '|';
    for (int i = 0; s && s[i] && i < 24; i++) {
        const unsigned c = s[i];
        if (c < 32 || c == '|' || (c >= 0xd800 && c < 0xe000)) continue;
        if (n + 4 >= cap) { names[n] = 0; return 0; }
        if (c < 0x80) names[n++] = (char)c;
        else if (c < 0x800) { names[n++] = (char)(0xc0 | c >> 6); names[n++] = (char)(0x80 | (c & 63)); }
        else { names[n++] = (char)(0xe0 | c >> 12); names[n++] = (char)(0x80 | (c >> 6 & 63)); names[n++] = (char)(0x80 | (c & 63)); }
    }
    names[n] = 0;
    return 1;
}

/* Whether this row of the list is still called so. `now`: its name alone */
static inline int cam_is_named(const char *names, int row, const char *now) {
    while (row-- > 0) {
        names = strchr(names, '|');
        if (!names) return 0;
        names++;
    }
    const size_t n = strcspn(names, "|");
    return strlen(now) == n && !memcmp(names, now, n);
}

/* Without boot= and at=. A setting that has no room is left out whole */
static inline void cam_say(char *out, size_t cap, const cam_list *all, unsigned seq) {
    int n = snprintf(out, cap, "seq=%u\n", seq);
    for (int i = 0; i < CAMS; i++) {
        const cam_list *l = &all[i];
        const char *k = CAM[i].key;
        if (l->rows <= 0 || (size_t)n + strlen(l->names) + 64 >= cap) continue;
        n += snprintf(out + n, cap - (size_t)n, "%s=%d\n%s.all=%s\n", k, l->row, k, l->names);
        if (l->locked) n += snprintf(out + n, cap - (size_t)n, "%s.locked=1\n", k);
    }
}

#endif
