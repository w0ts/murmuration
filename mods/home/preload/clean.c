/*
 * clean.c: one clean picture. While a receiver of ours or our player has the screen, DJI's own signs over it are hidden, inside
 * DJI's UI. All come back when that program ends or crashes, and with a DJI aircraft that is linked.
 *
 * The receivers hide most of DJI's signs themselves, by the opacity of each. They leave the goggles' own: the centre point, the
 * lines, the frame, what is left on the goggles' card, the battery. Two that hide the same view could each keep the other's 0 as
 * the value to give back, and DJI's sign would never come back. So for a receiver nothing here is a view that it touches itself:
 * only the images and lines that it leaves, and the contents of the card's and the battery's groups. For the player it is DJI's
 * layers as a whole. A 0 is never kept as the value to give back.
 *
 * Only opacity is used: whether a view is visible is DJI's own state, and none of DJI's settings is changed. DJI's notes are a
 * layer of their own and stay (heat, an empty battery), but for two over the player: "Connecting to DJI O4 Air Unit" and
 * "Connection failed ...". A DJI recording's sign stays over a receiver.
 *
 * DJI's tips go, too, but not for HDZero, whose own part sees to the groups beside DJI's signs. So does the sign of the goggles' own
 * recorder while the recording is in our strip.
 *
 * Read in fw 01.00.1600, not tried on goggles yet. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dlfcn.h>
#include <stdint.h>
#include <string.h>
#include <unistd.h>

#include "tg.h"
#include "tg_contract.h"
#include "clean.h"
#include "dji_ours_in.h"
#include "radio_obey.h"

#define EXPORT __attribute__((visibility("default")))
#define FILE_LINE   RADIO_ROOT "/run/" TG_FILE_GUI_HIDE
#define FILE_HELD   RADIO_ROOT "/run/" TG_FILE_GUI_HIDDEN
#define FILE_STRIP  RADIO_ROOT "/run/radio/strip"
enum { ANCESTOR = 0x10, IMAGE_OPACITY = 0x8c, NOTE_KIND = 0x80, NOTE_CODE = 0x84 };     /* libew_gls.so, fw 01.00.1600 */

static struct {
    int (*count)(void *);
    void *(*at)(void *, int);
    int (*opacity)(void *), (*percent)(void *);
    void (*set_opacity)(void *, int), (*image_opacity)(void *, int), (*set_visible)(void *, unsigned char);
    void *(*object)(void *, void *);
    void (*capsule_event)(void *, void *), (*toast_event)(void *, void *);
    void *osd, *oa, *group, *image, *lines, *frame, *battery, *record, *indicators, *card, *notes, *capsule, *toast;
    void *level, *level_class;
    void *tips, *recorder;              /* NULL: not in this version, and left alone */
} U;
static int g_can;                       /* set once, before the first look */
static int g_what;                      /* atomic: CLEAN_*, by our own thread */
static int64_t g_what_at;               /* atomic */

/* ---- the UI's thread ---- */

/* A view that is not on the screen now is not touched, but stays in here: DJI may put it back */
enum { MOST = 64 };
static struct { void *view, *class; int was, hide; } g_held[MOST];
static int g_n;
static int g_notes;                     /* the two notes are dropped */

static void *class_of(void *o) { return o ? *(void **)o : NULL; }

static int is_a(void *o, const void *class) {
    for (void *c = class_of(o); c; c = *(void **)((char *)c + ANCESTOR)) if (c == class) return 1;
    return 0;
}

static void *child(void *group, const void *class) {
    for (int i = 0, n = group ? U.count(group) : 0; i < n; i++) {
        void *v = U.at(group, i);
        if (v && class_of(v) == class) return v;
    }
    return NULL;
}

static void one(void *v, int hide) {
    const int image = v && is_a(v, U.image);
    if (!v || (!image && !is_a(v, U.group))) return;                /* gestures and the like: nothing drawn */
    int i = 0;
    while (i < g_n && (g_held[i].view != v || g_held[i].class != class_of(v))) i++;
    const int now = image ? *(const int32_t *)((const char *)v + IMAGE_OPACITY) : U.opacity(v);
    void (*set)(void *, int) = image ? U.image_opacity : U.set_opacity;
    if (hide) {
        if (!now || (i == g_n && g_n == MOST)) return;              /* hidden, by us or by DJI */
        if (i == g_n) g_n++;
        g_held[i].view = v;
        g_held[i].class = class_of(v);
        g_held[i].was = now;                                        /* also what DJI has set since */
        set(v, 0);
    } else if (i < g_n) {
        if (!now) set(v, g_held[i].was);
        g_held[i] = g_held[--g_n];
    }
}

static void contents(void *group, int hide) {
    for (int i = 0, n = group ? U.count(group) : 0; i < n; i++) one(U.at(group, i), hide);
}

static int is_note(const void *n, int kind, int code) {
    return n && *(const int32_t *)((const char *)n + NOTE_KIND) == kind && *(const int32_t *)((const char *)n + NOTE_CODE) == code;
}

EXPORT void DuNotificationViewCapsule_UpdateCaption(void *self, void *note) {
    static void (*real)(void *, void *);
    if (!real) *(void **)&real = dlsym(RTLD_NEXT, "DuNotificationViewCapsule_UpdateCaption");
    if (g_notes && is_note(note, 6, 16)) U.set_visible(self, 0);    /* "Connecting to DJI O4 Air Unit" */
    else if (real) real(self, note);
}

EXPORT void DuNotificationViewToast_PopUpWithNotification(void *self, void *note) {
    static void (*real)(void *, void *);
    if (!real) *(void **)&real = dlsym(RTLD_NEXT, "DuNotificationViewToast_PopUpWithNotification");
    if (real) real(self, g_notes && is_note(note, 8, 12) ? NULL : note);    /* "Connection failed. Try to link ...": as with none */
}

/* Those that are up now look again */
static void notes_step(void *root, int drop) {
    void *notes = drop != g_notes ? child(root, U.notes) : NULL;
    if (!notes) return;
    g_notes = drop;
    void *c = child(notes, U.capsule), *t = child(notes, U.toast);
    if (c) U.capsule_event(c, c);
    if (t) U.toast_event(t, t);
}

void clean_look(void *root, int linked, int64_t now) {
    if (!g_can) return;
    int what = __atomic_load_n(&g_what, __ATOMIC_ACQUIRE);
    if (now - __atomic_load_n(&g_what_at, __ATOMIC_ACQUIRE) >= CLEAN_FRESH_MS) what = 0;
    if (what) {
        void *level = U.object(U.level, U.level_class);
        what = clean_now(what, linked, level ? U.percent(level) : -1);
    }
    notes_step(root, linked == 0 && __atomic_load_n(&g_what, __ATOMIC_RELAXED) & CLEAN_ALL && what);
    if (!what && !g_n) return;
    if (U.tips) one(child(root, U.tips), what & CLEAN_TIPS);
    void *osd = child(root, U.osd);
    if (!osd) return;
    for (int i = 0, n = U.count(osd); i < n; i++) {
        void *v = U.at(osd, i);
        const void *class = class_of(v);
        if (class == U.image || class == U.lines || class == U.frame) one(v, what & CLEAN_SIGNS);
    }
    void *signs = child(child(osd, U.record), U.indicators);
    for (int i = 0, n = signs ? U.count(signs) : 0; i < n; i++) {   /* the goggles' card and the aircraft's */
        void *v = U.at(signs, i);
        if (class_of(v) == U.card) contents(v, what & CLEAN_SIGNS);
    }
    contents(child(osd, U.battery), what & CLEAN_BATTERY);
    if (U.recorder) one(child(osd, U.recorder), what & CLEAN_RECORDING);
    one(osd, what & CLEAN_ALL);
    one(child(root, U.oa), what & CLEAN_ALL);
}

/* ---- our own thread ---- */

void clean_step(int64_t now) {
    if (!g_can) return;
    char line[160], strip[256];
    const int held = access(FILE_HELD, F_OK) == 0 && radio_read(FILE_LINE, line, sizeof line) > 0;
    if (!held || radio_read(FILE_STRIP, strip, sizeof strip) <= 0) strip[0] = 0;
    const __typeof__(radio_wanted_now()) wanted = radio_wanted_now();
    const char *const source = wanted.source;
    const int receiver = held && strcmp(source, RADIO_NONE) != 0;
    __atomic_store_n(&g_what, clean_what(held ? line : NULL, receiver, source, strip, now), __ATOMIC_RELEASE);
    __atomic_store_n(&g_what_at, now, __ATOMIC_RELEASE);
}

static int find(void *to, const char *name) {
    void *p = dlsym(RTLD_DEFAULT, name);
    memcpy(to, &p, sizeof p);
    return p != NULL;
}

void clean_init(const tg_host *host) {
    g_can = find(&U.count, "CoreGroup_CountViews") & find(&U.at, "CoreGroup_GetViewAtIndex") & find(&U.opacity, "CoreGroup_OnGetOpacity") &
            find(&U.set_opacity, "CoreGroup__OnSetOpacity") & find(&U.image_opacity, "ViewsImage_OnSetOpacity") &
            find(&U.set_visible, "CoreGroup__OnSetVisible") & find(&U.object, "EwGetAutoObject") &
            find(&U.percent, "DeviceMiscGlassBattery_OnGetPercent") & find(&U.level, "DeviceMiscgGlassBattery") & find(&U.level_class, "__vmt_DeviceMiscGlassBattery") &
            find(&U.capsule_event, "DuNotificationViewCapsule_onEvent") & find(&U.toast_event, "DuNotificationViewToast_onEvent") &
            find(&U.osd, "__vmt_DuOSDView") & find(&U.oa, "__vmt_DuOSDOALayer") & find(&U.group, "__vmt_CoreGroup") & find(&U.image, "__vmt_ViewsImage") &
            find(&U.lines, "__vmt_DuOSDAuxiliaryLineView") & find(&U.frame, "__vmt_DuSafetyFrameSafetyFrameView") &
            find(&U.battery, "__vmt_DuOSDGlassBatteryIndicator") & find(&U.record, "__vmt_DuOSDRecordAndCapture") &
            find(&U.indicators, "__vmt_DuOSDRecordIndicators") & find(&U.card, "__vmt_DuOSDSDStateGroup") & find(&U.notes, "__vmt_DuNotificationViewView") &
            find(&U.capsule, "__vmt_DuNotificationViewCapsule") & find(&U.toast, "__vmt_DuNotificationViewToast");
    (void)find(&U.tips, "__vmt_DuNoviceGuidanceBubbleHintController");
    (void)find(&U.recorder, "__vmt_DuOSDScreenRecordIcon");
    if (!g_can) TG_LOG(host, TG_WARN, "this version of DJI's UI has other signs: they stay over our pictures");
}
