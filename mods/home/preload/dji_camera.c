/*
 * dji_camera.c: exposure, ISO, shutter, white balance, stabilisation and sharpness of a DJI aircraft's camera, from our Down panel.
 * Off until its setting (dji_camera) is on, and nothing is asked of DJI's UI unless that panel is open.
 *
 * Read in fw 01.00.1600, not tried on goggles yet. It goes the way of DJI's own menu rows (DuMenuItemsCamera...WithAbilitySet):
 *   - which rows there are, what they are called and which value each stands for comes from DuAbilitySetManagementG. DJI fills it from
 *     what the aircraft says it can do.
 *   - a row is set with the setter that DJI's row is tied to. It only sends the wish to the aircraft. What DJI's UI, and so we,
 *     take for set changes when the aircraft says so: a refusal is a value that stays.
 *   - DJI's UI logs each question about a row. So the names are asked once for each time that the panel opens, a few in each look.
 *
 * All of it in the UI's thread: the setters send from a buffer that the whole UI shares.
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dlfcn.h>
#include <pthread.h>
#include <string.h>

#include "tg.h"
#include "dji_camera.h"
#include "dji_ours_in.h"
#include "radio_obey.h"

#define FILE_WISH RADIO_ROOT "/run/radio/dji_camera_wish"
#define FILE_HAS  RADIO_ROOT "/run/radio/dji_camera"
enum { CAMERA = 1, NAMES_A_LOOK = 24 };

typedef struct { void *object, *class; int (*get)(void *); void (*set)(void *, int); } value;

static const tg_host *H;
static int g_on, g_can;                     /* atomic; set once */
static value V[CAMS], V_temp, V_record;
static void *(*g_auto_object)(void *, void *);
static struct {
    void *object, *class;
    int (*rows)(void *, unsigned short, unsigned short);
    int (*row_of)(void *, unsigned short, unsigned short, int);
    int (*value_of)(void *, unsigned short, unsigned short, int);
    const unsigned short *(*name)(void *, unsigned short, unsigned short, int, unsigned char);
    unsigned char (*valid)(void *, unsigned short, unsigned short);
} A;

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static struct { cam_wish wish; int armed, known; char text[CAM_TEXT]; } g = { .wish = { .what = -1 }, .armed = -1 };

/* ---- the UI's thread ---- */

static struct { cam_list all[CAMS]; int what, row; char names[CAM_NAMES]; unsigned done; int open; } U;    /* what, row: the names go on there */

static int get(const value *v) {
    void *o = g_auto_object(v->object, v->class);
    return o ? v->get(o) : -1;
}

static void set(const value *v, int to) {
    void *o = g_auto_object(v->object, v->class);
    if (o) v->set(o, to);
}

static int rows_of(void *a, int what) {
    if (what == CAM_WB) return CAM_WB_MOST - CAM_WB_LEAST + 2;
    if (!A.valid(a, CAMERA, (unsigned short)CAM[what].item)) return 0;
    const int n = A.rows(a, CAMERA, (unsigned short)CAM[what].item);
    return n > 0 && n <= CAM_ROWS ? n : 0;
}

static int row_now(void *a, int what, int rows) {
    if (what != CAM_WB) {
        const int row = A.row_of(a, CAMERA, (unsigned short)CAM[what].item, get(&V[what]));
        return row >= 0 && row < rows ? row : -1;
    }
    if (get(&V[CAM_WB]) == CAM_WB_AUTO) return 0;
    const int t = get(&V_temp);
    return t >= CAM_WB_LEAST && t <= CAM_WB_MOST ? t - CAM_WB_LEAST + 1 : -1;
}

static int add_name(void *a, int what, int row) {
    if (what != CAM_WB) return cam_name(U.names, sizeof U.names, row == 0, A.name(a, CAMERA, (unsigned short)CAM[what].item, row, 0));
    char s[12];
    unsigned short w[12];
    snprintf(s, sizeof s, row ? "%d00 K" : "Auto", CAM_WB_LEAST + row - 1);
    for (int i = 0; i < (int)sizeof s; i++) w[i] = (unsigned char)s[i];
    return cam_name(U.names, sizeof U.names, row == 0, w);
}

/* A few names of a list that is being asked for. The old ones stay until it is whole */
static void names_step(void *a) {
    for (int left = NAMES_A_LOOK; left > 0 && U.what < CAMS; left--) {
        cam_list *l = &U.all[U.what];
        const int rows = U.row ? l->rows : rows_of(a, U.what);
        if (!U.row) { l->rows = rows; U.names[0] = 0; }
        if (rows && !add_name(a, U.what, U.row)) l->rows = 0;       /* no room: better not there than cut */
        if (l->rows && ++U.row < l->rows) continue;
        memcpy(l->names, U.names, sizeof l->names);
        U.what++;
        U.row = 0;
    }
}

/* The list is DJI's of this moment, and may have changed since its names were asked. The value that the row stands for, if it is still
 * the row that the user saw */
static int still_there(void *a, int what, int row, int *value) {
    const unsigned short item = (unsigned short)CAM[what].item;
    char name[64] = "";
    if (rows_of(a, what) != U.all[what].rows) return 0;
    *value = A.value_of(a, CAMERA, item, row);
    if (A.row_of(a, CAMERA, item, *value) != row) return 0;
    return cam_name(name, sizeof name, 1, A.name(a, CAMERA, item, row, 0)) && cam_is_named(U.all[what].names, row, name);
}

/* Nothing of the last time that the panel was open counts: neither its lists nor what was locked then */
static void wish_step(void *a, const cam_wish *w, int mode, int record, int armed) {
    int value;
    if (w->what < 0 || w->what >= U.what || w->row >= U.all[w->what].rows || cam_locked((cam_what)w->what, mode, record, armed)) return;
    if (w->what == CAM_WB) {
        if (w->row) set(&V_temp, CAM_WB_LEAST + w->row - 1);
        else set(&V[CAM_WB], CAM_WB_AUTO);
        return;
    }
    if (still_there(a, w->what, w->row, &value)) set(&V[w->what], value);
    else U.what = U.row = 0;                        /* all names again */
}

void dji_camera_look(int linked, int64_t now) {
    if (!g_can || !__atomic_load_n(&g_on, __ATOMIC_ACQUIRE)) return;
    pthread_mutex_lock(&g_mu);
    const cam_wish w = g.wish;
    const int armed = g.armed;
    g.wish.what = -1;
    pthread_mutex_unlock(&g_mu);
    const int open = linked == 1 && now < w.open;
    void *a = open ? g_auto_object(A.object, A.class) : NULL;
    if (!a) {
        U.open = 0;
        pthread_mutex_lock(&g_mu);
        g.known = 0;                                /* what is known is of an aircraft that may be gone */
        pthread_mutex_unlock(&g_mu);
        return;
    }
    if (!U.open) { U.open = 1; U.what = U.row = 0; }
    if (U.what < CAMS) names_step(a);
    const int mode = get(&V[CAM_MODE]), record = get(&V_record);
    for (int i = 0; i < CAMS; i++) {
        /* the one whose names are still coming has the rows of the last time, or none */
        if (!U.all[i].rows || i >= U.what) continue;
        U.all[i].row = row_now(a, i, U.all[i].rows);
        U.all[i].locked = cam_locked((cam_what)i, mode, record, armed);
    }
    if (w.seq != U.done) { wish_step(a, &w, mode, record, armed); U.done = w.seq; }
    if (U.what < CAMS) return;
    static char text[CAM_TEXT];
    cam_say(text, sizeof text, U.all, U.done);
    pthread_mutex_lock(&g_mu);
    memcpy(g.text, text, sizeof g.text);
    g.known = 1;
    pthread_mutex_unlock(&g_mu);
}

/* ---- our own thread ---- */

void dji_camera_step(const char *boot, int armed, int64_t now) {
    static char text[CAM_TEXT], was[CAM_TEXT], whole[CAM_TEXT + 160];
    static int64_t at;
    static unsigned taken;
    static int wrote;
    char wish[256];
    if (!g_can || !__atomic_load_n(&g_on, __ATOMIC_ACQUIRE)) {
        if (wrote) { wrote = 0; was[0] = 0; (void)unlink(FILE_HAS); }
        return;
    }
    const cam_wish w = cam_wish_parse(radio_read(FILE_WISH, wish, sizeof wish) > 0 ? wish : "", boot, now);
    pthread_mutex_lock(&g_mu);
    g.armed = armed;
    g.wish.open = w.open;
    if (w.seq && w.seq != taken) { taken = w.seq; g.wish = w; }
    if (!w.open) g.known = 0;
    const int known = g.known;
    if (known) memcpy(text, g.text, sizeof text);
    pthread_mutex_unlock(&g_mu);
    if (!known || (!strcmp(text, was) && now - at < OURS_AGAIN_MS)) return;
    snprintf(whole, sizeof whole, "boot=%s\n%sat=%lld\n", boot, text, (long long)now);
    if (radio_text_store(FILE_HAS, whole) == 0) { memcpy(was, text, sizeof was); at = now; wrote = 1; }
}

void dji_camera_changed(void) {
    char v[16];
    const int on = g_can && H->cfg_get(NULL, "dji_camera", v, sizeof v) > 0 && !strcmp(v, "1");
    __atomic_store_n(&g_on, on, __ATOMIC_RELEASE);
    if (on) return;
    (void)unlink(FILE_HAS);                         /* our own thread may be about to write it once more, and removes that */
    pthread_mutex_lock(&g_mu);
    g.wish.what = -1;
    g.known = 0;
    pthread_mutex_unlock(&g_mu);
}

static int find(void *to, const char *name) {
    void *p = dlsym(RTLD_DEFAULT, name);
    memcpy(to, &p, sizeof p);
    return p != NULL;
}

static int find_value(value *v, const char *object, const char *class, const char *get_name, const char *set_name) {
    return find(&v->object, object) & find(&v->class, class) & find(&v->get, get_name) & (!set_name || find(&v->set, set_name));
}

void dji_camera_init(const tg_host *host) {
    static const char EXPOSURE[] = "DeviceCameragExposure", EXPOSURE_CLASS[] = "__vmt_DeviceCameraExposure";
    static const char COLOR[] = "DeviceCameragColor", COLOR_CLASS[] = "__vmt_DeviceCameraColor";
    H = host;
    g_can = find(&g_auto_object, "EwGetAutoObject") & find(&A.object, "DuAbilitySetManagementg") & find(&A.class, "__vmt_DuAbilitySetManagementG") &
            find(&A.rows, "DuAbilitySetManagementG_GetRunningDynamicAbilitySize") & find(&A.row_of, "DuAbilitySetManagementG_GetRunningUIIndex") &
            find(&A.value_of, "DuAbilitySetManagementG_GetRunningNativeIndex") & find(&A.name, "DuAbilitySetManagementG_GetShownStringOfUIIndex") &
            find(&A.valid, "DuAbilitySetManagementG_CheckItemValidity") &
            find_value(&V[CAM_MODE], EXPOSURE, EXPOSURE_CLASS, "DeviceCameraExposure_OnGetAeMode", "DeviceCameraExposure_OnSetAeMode") &
            find_value(&V[CAM_EV], EXPOSURE, EXPOSURE_CLASS, "DeviceCameraExposure_OnGetEv", "DeviceCameraExposure_OnSetEv") &
            find_value(&V[CAM_ISO], EXPOSURE, EXPOSURE_CLASS, "DeviceCameraExposure_OnGetIso", "DeviceCameraExposure_OnSetIso") &
            find_value(&V[CAM_SHUTTER], EXPOSURE, EXPOSURE_CLASS, "DeviceCameraExposure_OnGetShutterSpeed", "DeviceCameraExposure_OnSetShutterSpeed") &
            find_value(&V[CAM_WB], COLOR, COLOR_CLASS, "DeviceCameraColor_OnGetWhiteBalanceMode", "DeviceCameraColor_OnSetWhiteBalanceMode") &
            find_value(&V_temp, COLOR, COLOR_CLASS, "DeviceCameraColor_OnGetColorTemp", "DeviceCameraColor_OnSetColorTemp") &
            find_value(&V[CAM_EIS], "DeviceCameragEis", "__vmt_DeviceCameraEis", "DeviceCameraEis_OnGetStatus", "DeviceCameraEis_OnSetStatus") &
            find_value(&V[CAM_SHARP], "DeviceCameragSharpness", "__vmt_DeviceCameraSharpness", "DeviceCameraSharpness_OnGetValue", "DeviceCameraSharpness_OnSetValue") &
            find_value(&V_record, "DeviceCameragRecord", "__vmt_DeviceCameraRecord", "DeviceCameraRecord_OnGetStatus", NULL);
    if (!g_can) TG_LOG(H, TG_WARN, "not in this version of DJI's UI: the aircraft's camera settings");
    dji_camera_changed();
}
