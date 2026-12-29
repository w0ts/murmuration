/*
 * dji_ours.c: DJI's own link as one more receiver of ours, inside DJI's UI. Two parts, each off until its setting is on:
 *
 *   dji_strip      Home's strip also over DJI's picture. DJI's own bit rate, signal and goggles battery are hidden, each only while
 *                  the strip with the same value is on the screen. Everything else of DJI's stays, every warning above all.
 *   dji_settings   brightness and the defogging fan from our panel, set in the way DJI's shortcut menu sets them.
 *
 * Read in fw 01.00.1600, not tried on goggles yet:
 *   - The values are what DJI's own signs show: the objects behind them, asked in the UI's thread.
 *   - The latency has a sign in DJI's UI, too, but nobody was found that feeds it. DJI's media service tells it to
 *     MediaServiceManager, which only logs it. What part of the way it measures is not known.
 *   - DeviceDisplayBrightness_OnSetLevel and DeviceFanControlState_OnSetLockToMaxSpeedStatus are what the shortcut menu's rows
 *     are tied to. They send a message from a buffer that the whole UI shares, so nobody may call them outside the UI's
 *     thread. DJI's manager sets the display, keeps the value for the next start, and pushes it back to the UI.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dlfcn.h>
#include <pthread.h>
#include <string.h>
#include <time.h>

#include "tg.h"
#include "dji_ours.h"
#include "dji_ours_in.h"
#include "radio_obey.h"

#define EXPORT __attribute__((visibility("default")))
#define FILE_SIGNS RADIO_ROOT "/run/radio/signs"
#define FILE_STRIP RADIO_ROOT "/run/radio/strip"
#define FILE_WISH  RADIO_ROOT "/run/radio/dji_wish"
#define FILE_HAS   RADIO_ROOT "/run/radio/dji_has"

typedef struct { void *object, *class; int (*get)(void *); } value;

static const tg_host *H;
static const tg_display_api *g_display;
static int g_strip, g_settings;                     /* atomic: the two settings */
static int g_can_show, g_can_hide, g_can_set;       /* what this version of DJI's UI has; set once, before the first look */
static value V_kbps, V_quality, V_battery, V_goggles, V_level, V_fan;
static void (*g_set_level)(void *, int), (*g_set_fan)(void *, int);
static void *(*g_auto_object)(void *, void *);
static void (*g_real_latency)(void *, unsigned);

/* Between the UI's thread, the media service's and ours */
static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static struct {
    ours_values values;
    int there;                      /* the values are of a link that has settled */
    int64_t lost;                   /* since when it is gone, while DJI's picture is what the user sees; 0: it is not */
    int others;                     /* a receiver of ours has the radio, or is about to: DJI's link goes for that */
    ours_latency latency;
    int may_hide;                   /* OURS_*: what Home says is in the strip */
    int64_t may_hide_at;
    ours_wish wish;
    unsigned done;                  /* the last wish that was looked at */
    int level, fan, known;
} g;

static int64_t mono_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

/* The media service's thread. MediaServiceManager gives this function to the service by its name, so the service calls ours */
EXPORT void _ZN19MediaServiceManager31onLiveviewDisplayLatencyChangedEPvj(void *self, unsigned us) {
    void (*real)(void *, unsigned) = __atomic_load_n(&g_real_latency, __ATOMIC_ACQUIRE);
    if (!real) {
        *(void **)&real = dlsym(RTLD_NEXT, "_ZN19MediaServiceManager31onLiveviewDisplayLatencyChangedEPvj");
        __atomic_store_n(&g_real_latency, real, __ATOMIC_RELEASE);
    }
    if (__atomic_load_n(&g_strip, __ATOMIC_ACQUIRE)) {
        const int64_t now = mono_ms();
        pthread_mutex_lock(&g_mu);
        g.latency = ours_latency_add(g.latency, us, now);
        pthread_mutex_unlock(&g_mu);
    }
    if (real) real(self, us);
}

/* ---- the UI's thread ---- */

static struct {
    int (*count)(void *);
    void *(*at)(void *, int);
    int (*opacity)(void *);
    void (*set_opacity)(void *, int);
    void *osd;
} U;

static struct { int bit, was; void *class, *view; } g_signs[] = { { .bit = OURS_BITRATE }, { .bit = OURS_LINK }, { .bit = OURS_BATTERY } };
enum { SIGNS = sizeof g_signs / sizeof *g_signs };

static void *child(void *group, const void *class) {
    for (int i = 0, n = group ? U.count(group) : 0; i < n; i++) {
        void *v = U.at(group, i);
        if (v && *(void **)v == class) return v;
    }
    return NULL;
}

/* hide: OURS_*. A view that DJI took away is forgotten, never touched again */
static void hide_step(void *root, int hide) {
    int held = 0;
    for (int i = 0; i < SIGNS; i++) held |= g_signs[i].view != NULL;
    if (!hide && !held) return;
    void *osd = child(root, U.osd);
    for (int i = 0; i < SIGNS; i++) {
        void *v = child(osd, g_signs[i].class);
        if (v != g_signs[i].view) g_signs[i].view = NULL;
        if (!v) continue;
        const int now = U.opacity(v);
        if (hide & g_signs[i].bit) {
            if (!now) continue;                     /* hidden, by us or by DJI */
            g_signs[i].view = v;
            g_signs[i].was = now;                   /* also what DJI has set since */
            U.set_opacity(v, 0);
        } else if (g_signs[i].view) {
            if (!now) U.set_opacity(v, g_signs[i].was);
            g_signs[i].view = NULL;
        }
    }
}

static int get(const value *v) {
    void *o = g_auto_object(v->object, v->class);
    return o ? v->get(o) : -1;
}

static void set(const value *v, void (*to)(void *, int), int what) {
    void *o = g_auto_object(v->object, v->class);
    if (o) to(o, what);                             /* nothing happens when it is so already */
}

static void set_step(void) {
    pthread_mutex_lock(&g_mu);
    const ours_wish w = g.wish;
    g.wish.what = OURS_NOTHING;
    pthread_mutex_unlock(&g_mu);
    if (w.what == OURS_BRIGHTNESS) set(&V_level, g_set_level, w.value);
    if (w.what == OURS_DEFOG) set(&V_fan, g_set_fan, w.value);
    const int level = get(&V_level), fan = get(&V_fan);
    pthread_mutex_lock(&g_mu);
    g.done = w.seq;
    g.level = level;
    g.fan = fan < 0 ? -1 : (fan & 0xff) != 0;       /* it gives a byte */
    g.known = 1;
    pthread_mutex_unlock(&g_mu);
}

void dji_ours_look(void *root, int linked, int type, int64_t now) {
    static int64_t since;
    static ours_loss loss;
    const int strip = g_can_show && __atomic_load_n(&g_strip, __ATOMIC_ACQUIRE);
    if (linked != 1) since = 0;
    else if (!since) since = now;
    const int there = strip && linked == 1 && now - since >= OURS_SETTLE_MS;
    pthread_mutex_lock(&g_mu);
    const int others = g.others;
    pthread_mutex_unlock(&g_mu);
    loss = strip && !others ? ours_loss_step(loss, linked, there, now) : (ours_loss){ 0, 0 };
    const int64_t lost = loss.since && g_display->overlay_shown() ? loss.since : 0;
    ours_values v = { -1, -1, -1, dji_is_air_unit(type) };
    int low = 1;
    if (there) {
        v.kbps = get(&V_kbps);
        v.quality = get(&V_quality);
        v.battery = get(&V_battery);
        low = get(&V_goggles) <= OURS_LOW;
    }
    pthread_mutex_lock(&g_mu);
    g.values = v;
    g.there = there;
    g.lost = lost;
    int hide = there && now - g.may_hide_at < OURS_HIDE_MS ? g.may_hide : 0;
    pthread_mutex_unlock(&g_mu);
    if (low) hide &= ~OURS_BATTERY;
    if (v.quality <= OURS_WEAK) hide &= ~OURS_LINK;
    if (hide && !g_display->overlay_shown()) hide = 0;              /* under DJI's menu the strip is gone: DJI's signs are back */
    if (g_can_hide) hide_step(root, hide);
    if (g_can_set && __atomic_load_n(&g_settings, __ATOMIC_ACQUIRE)) set_step();
}

/* ---- our own thread ---- */

static void may_hide(int which, int64_t now) {
    pthread_mutex_lock(&g_mu);
    g.may_hide = which;
    g.may_hide_at = now;
    pthread_mutex_unlock(&g_mu);
}

static void signs_step(int64_t now) {
    static char was[128];
    static int64_t at;
    char text[128], strip[256], whole[160];
    const int others = strcmp(radio_wanted_now().source, RADIO_NONE) != 0;
    pthread_mutex_lock(&g_mu);
    g.others = others;
    const ours_values v = g.values;
    const int64_t lost = g.lost;
    const int there = g.there, latency = ours_latency_ms(g.latency, now);
    pthread_mutex_unlock(&g_mu);
    /* a receiver of ours that begins takes the radio from DJI: no loss, and the file is that one's */
    const int tell = there || (lost && !others);
    if (!tell) {                    /* the file is left to get old: by now it may be another receiver's */
        was[0] = 0;
        may_hide(0, now);
        return;
    }
    if (there) ours_say(text, sizeof text, &v, latency);
    else snprintf(text, sizeof text, "source=dji\nlost=%lld\n", (long long)lost);
    if (strcmp(text, was) || now - at >= OURS_AGAIN_MS) {
        snprintf(whole, sizeof whole, "%sat=%lld\n", text, (long long)now);
        if (radio_text_store(FILE_SIGNS, whole) == 0) { memcpy(was, text, sizeof was); at = now; }
    }
    const int told = now - at < 2 * OURS_AGAIN_MS;
    may_hide(there && told && radio_read(FILE_STRIP, strip, sizeof strip) > 0 ? ours_shown(strip, &v, now) : 0, now);
}

static int g_wrote;

static void settings_step(const char *boot, int64_t now) {
    static unsigned taken;
    static char was[160];
    char text[256], has[160];
    const ours_wish w = ours_wish_parse(radio_read(FILE_WISH, text, sizeof text) > 0 ? text : "", boot, now);
    pthread_mutex_lock(&g_mu);
    if (w.seq && w.seq != taken) { taken = w.seq; g.wish = w; }
    const int known = g.known, level = g.level, fan = g.fan;
    const unsigned done = g.done;
    pthread_mutex_unlock(&g_mu);
    if (!known) return;
    snprintf(has, sizeof has, "boot=%s\nseq=%u\nbrightness=%d\ndefog=%d\n", boot, done, level, fan);
    if ((strcmp(has, was) || access(FILE_HAS, F_OK) != 0) && radio_text_store(FILE_HAS, has) == 0) { memcpy(was, has, sizeof was); g_wrote = 1; }
}

void dji_ours_step(const char *boot, int64_t now) {
    if (g_can_show && __atomic_load_n(&g_strip, __ATOMIC_ACQUIRE)) signs_step(now);
    if (g_can_set && __atomic_load_n(&g_settings, __ATOMIC_ACQUIRE)) settings_step(boot, now);
    else if (g_wrote) { g_wrote = 0; (void)unlink(FILE_HAS); }      /* Home offers what is in there */
}

static int is_on(const char *key) {
    char v[16];
    return H->cfg_get(NULL, key, v, sizeof v) > 0 && !strcmp(v, "1");
}

void dji_ours_changed(void) {
    const int settings = g_can_set && is_on("dji_settings");
    __atomic_store_n(&g_strip, g_can_show && is_on("dji_strip"), __ATOMIC_RELEASE);
    __atomic_store_n(&g_settings, settings, __ATOMIC_RELEASE);
    if (settings) return;
    (void)unlink(FILE_HAS);                         /* our own thread may be about to write it once more, and removes that */
    pthread_mutex_lock(&g_mu);
    g.wish.what = OURS_NOTHING;
    g.known = 0;
    pthread_mutex_unlock(&g_mu);
}

static int find(void *to, const char *name) {
    void *p = dlsym(RTLD_DEFAULT, name);
    memcpy(to, &p, sizeof p);
    return p != NULL;
}

static int find_value(value *v, const char *object, const char *class, const char *get_name) {
    return find(&v->object, object) & find(&v->class, class) & find(&v->get, get_name);
}

void dji_ours_init(const tg_host *host) {
    H = host;
    g_display = host->service_get ? host->service_get(TG_SERVICE_DISPLAY, 3) : NULL;
    const int object = find(&g_auto_object, "EwGetAutoObject");
    g_can_show = object & (g_display != NULL) &
                 find_value(&V_kbps, "DeviceVTgDebug", "__vmt_DeviceVTDebug", "DeviceVTDebug_OnGetBitRate") &
                 find_value(&V_quality, "DeviceVTgSignalQuality", "__vmt_DeviceVTSignalQuality", "DeviceVTSignalQuality_OnGetDown") &
                 find_value(&V_battery, "DeviceFlycontrolgOsdBatteryPush", "__vmt_DeviceFlycontrolOsdBatteryPush", "DeviceFlycontrolOsdBatteryPush_OnGetBattery") &
                 find_value(&V_goggles, "DeviceMiscgGlassBattery", "__vmt_DeviceMiscGlassBattery", "DeviceMiscGlassBattery_OnGetPercent");
    g_can_hide = g_can_show & find(&U.count, "CoreGroup_CountViews") & find(&U.at, "CoreGroup_GetViewAtIndex") &
                 find(&U.opacity, "CoreGroup_OnGetOpacity") & find(&U.set_opacity, "CoreGroup__OnSetOpacity") & find(&U.osd, "__vmt_DuOSDView") &
                 find(&g_signs[0].class, "__vmt_DuOSDFPVBitRateVertical") & find(&g_signs[1].class, "__vmt_DuOSDHDSignalStrengthGroup") &
                 find(&g_signs[2].class, "__vmt_DuOSDGlassBatteryIndicator");
    g_can_set = object & find_value(&V_level, "DeviceDisplaygBrightness", "__vmt_DeviceDisplayBrightness", "DeviceDisplayBrightness_OnGetLevel") &
                find_value(&V_fan, "DeviceFanControlgState", "__vmt_DeviceFanControlState", "DeviceFanControlState_OnGetLockToMaxSpeedStatus") &
                find(&g_set_level, "DeviceDisplayBrightness_OnSetLevel") & find(&g_set_fan, "DeviceFanControlState_OnSetLockToMaxSpeedStatus");
    if (!g_can_show || !g_can_hide || !g_can_set)
        TG_LOG(H, TG_WARN, "not in this version of DJI's UI:%s%s%s", g_can_show ? "" : " the values of its signs;", g_can_hide ? "" : " the signs to hide;",
               g_can_set ? "" : " brightness and defog;");
    dji_ours_changed();
}
