/*
 * dji.c: inside DJI's UI: what DJI's own link has, for the home screen. It only reads what DJI's UI knows; it changes nothing
 * (a press that has to wait for our receiver: ask.c).
 *
 *   run/radio/dji       boot= pid= linked=1|0|-1 armed=1|0|-1 lost=<n> aloft=<n> losses=<n> unit=1|0 owes=<n> type=<DJI's number> aircraft=<name> signal=0..4
 *                       id=<which one> heard=1 at=<ms since power-on> a line each; -1: not known (dji_say.h). Written anew every 2 s,
 *                       in memory (dji_keep.h): an old at= means that nobody looks any more (tg_dji.h)
 *   run/radio/seen.dji  the same aircraft as a paired one that was seen (ui/seen.h), once its serial number is known
 *   run/radio/flying    there while the linked aircraft has its motors on, and up to 10 s after its link was lost
 *
 * heard: DJI's radio itself said that nobody is linked, twice; without it the word is DJI's UI's, which begins with it.
 * unit, owes: only for DJI's UI itself, when it is started again.
 * The type is the one chosen in Select Aircraft: a model, not one device. Which device it is comes from its serial number,
 * which is written nowhere, also not in the log: only a hash of it is (dji_id.h).
 * Looked at four times a second on the UI's thread, written by our own.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dlfcn.h>
#include <pthread.h>
#include <stdint.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>

#include "tg.h"
#include "tg_dji.h"
#include "radio_obey.h"
#include "dji_id.h"
#include "dji_keep.h"
#include "dji_say.h"
#include "dji_ours_in.h"
#include "ask.h"
#include "background.h"
#include "clip.h"
#include "give.h"
#include "osd_fonts.h"
#include "recorder_in.h"
#include "sound.h"

TG_MOD("home");

#define EXPORT __attribute__((visibility("default")))
#define FILE_FLYING RADIO_ROOT "/" RADIO_FLYING_FILE
#define FILE_SEEN   RADIO_ROOT "/run/radio/seen.dji"
#define FILE_ANSWERED RADIO_ROOT "/run/radio/answered"
#define DIR_KEY     RADIO_ROOT "/data/home"
#define FILE_KEY    DIR_KEY "/id.key"
#define FILE_START  DIR_KEY "/started"        /* the start of the goggles that was already heard */
enum { DS_SELECTED = 0x230, DS_TABLE = 0x238, DS_LENGTH = 0x26c, EVERY_MS = 250, SAY_MS = 2000, SILENT_MS = 2000, HEARD_MS = 1600, TWICE_MS = 400, RADIO_LINKED = 4, RADIO_NO_LINK = 6 };     /* mods/aircraft_list, fw 01.00.1600 */

static const tg_host *H;
static int g_ready, g_linked = -1, g_motors, g_type, g_quality = -1;     /* atomic */
static int64_t g_heard;                                                  /* atomic: DJI's radio last answered that nobody is linked */
static int64_t g_same;                                                   /* atomic: it answers the same since */
static int g_link = -1, g_lost, g_aloft;                                          /* atomic: what the worker makes of it */
static int64_t g_looked;                                                 /* atomic: the last look */
static struct {
    void *(*object)(void *, void *);
    int (*connected)(void *), (*motors)(void *);
    void *status, *status_class, *list, *list_class;
    const char *(*sn)(void);        /* libapp_util: DJI's copy of the serial number, and whether it is there. They send nothing */
    int (*sn_there)(void);
} U;

int dji_link(int *lost) {
    *lost = __atomic_load_n(&g_lost, __ATOMIC_ACQUIRE);
    return __atomic_load_n(&g_link, __ATOMIC_ACQUIRE);
}

static int64_t mono_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

/* Goes on while the goggles sleep */
static int64_t since_on_ms(void) { return tg_dji_now_ms(); }

/* Only on the thread that asks the radio. answer: -1: none, or any state but "no aircraft": it begins again */
static void same_step(int answer, int64_t now) {
    static int was = -1;
    static int64_t at;
    if (!now) answer = -1;
    if (answer < 0 || answer != was || now - at >= HEARD_MS) __atomic_store_n(&g_same, now, __ATOMIC_RELEASE);
    was = answer;
    at = now;
}

/* bool HdvtManager::modemRequestState(uint8_t &): DJI's UI asks the radio with it, every 0.5 s, on a thread of its own. When there is
 * no answer it gives false, and DJI's UI goes on saying what was so before: only here it can be seen (fw 01.00.1600; read, not measured) */
EXPORT int _ZN11HdvtManager17modemRequestStateERh(void *self, uint8_t *state) {
    static int (*real)(void *, uint8_t *);
    if (!real) *(void **)&real = dlsym(RTLD_NEXT, "_ZN11HdvtManager17modemRequestStateERh");
    const int r = real ? real(self, state) : 0;
    const int answer = r & 0xff ? *state : -1;
    if (answer >= 0) {
        const int64_t now = answer == RADIO_LINKED ? 0 : since_on_ms();
        same_step(answer == RADIO_NO_LINK ? answer : -1, answer == RADIO_NO_LINK ? now : 0);
        __atomic_store_n(&g_heard, now, __ATOMIC_RELEASE);
    } else same_step(-1, 0);
    return r;
}

/* The same "nobody is linked" at least twice, the last a moment ago */
static int heard_twice(int64_t now) {
    const int64_t since = __atomic_load_n(&g_same, __ATOMIC_ACQUIRE), heard = __atomic_load_n(&g_heard, __ATOMIC_ACQUIRE);
    return since && heard - since >= TWICE_MS && now - heard < HEARD_MS;
}

static void look(void *root) {
    static int64_t next;
    const int64_t now = mono_ms();
    if (now < next) return;
    next = now + EVERY_MS;
    ask_step(now);
    void *s = U.object(U.status, U.status_class);
    __atomic_store_n(&g_linked, s ? (U.connected(s) & 0xff) != 0 : -1, __ATOMIC_RELAXED);
    __atomic_store_n(&g_motors, s && (U.motors(s) & 0xff), __ATOMIC_RELAXED);
    const char *d = U.list && U.list_class ? U.object(U.list, U.list_class) : NULL;
    const int i = d ? *(const int *)(d + DS_SELECTED) : -1, n = d ? *(const int *)(d + DS_LENGTH) : 0;
    __atomic_store_n(&g_looked, now, __ATOMIC_RELEASE);
    __atomic_store_n(&g_type, i >= 0 && i < n && n <= 13 ? ((const int *)(d + DS_TABLE))[i] : 0, __ATOMIC_RELAXED);
    dji_ours_look(root, __atomic_load_n(&g_linked, __ATOMIC_RELAXED), __atomic_load_n(&g_type, __ATOMIC_RELAXED), now);
    clean_look(root, __atomic_load_n(&g_linked, __ATOMIC_RELAXED), now);
    clip_look(__atomic_load_n(&g_linked, __ATOMIC_RELAXED), __atomic_load_n(&g_aloft, __ATOMIC_ACQUIRE), now);
}

/* Every round of the UI's loop */
EXPORT int CoreRoot__DoesNeedUpdate(void *root) {
    static int (*real)(void *);
    if (!real) *(void **)&real = dlsym(RTLD_NEXT, "CoreRoot__DoesNeedUpdate");
    if (root && __atomic_load_n(&g_ready, __ATOMIC_ACQUIRE)) look(root);
    return real ? real(root) : 0;
}

#define QUALITY(name) \
    EXPORT int name(int value) { \
        static int (*real)(int); \
        if (!real) *(void **)&real = dlsym(RTLD_NEXT, #name); \
        __atomic_store_n(&g_quality, value, __ATOMIC_RELAXED); \
        return real ? real(value) : -1; \
    }
QUALITY(DeviceVTSignalQualityDown_Push)
QUALITY(DeviceVTSignalQualityDown_PushData)

static void flying_step(int armed) {
    static int was;
    if (armed == was) return;
    if (armed ? radio_text_store(FILE_FLYING, "1\n") != 0 : unlink(FILE_FLYING) != 0 && errno != ENOENT) return;     /* again in the next round */
    was = armed;
}

static dji_track track_begin(const char *boot) {
    char text[DJI_SAY_MOST], v[12];
    int linked = 0, armed = 0, lost = 0, aloft = 0, losses = 0, unit = 0, owes = 0, was = 0;
    if (!dji_kept(text, sizeof text, boot)) return dji_track_again(0, 0, 0, 0, 0);
    if (radio_field(text, "lost", v, sizeof v)) lost = atoi(v);
    if (radio_field(text, "armed", v, sizeof v)) armed = atoi(v);
    if (radio_field(text, "aloft", v, sizeof v)) aloft = atoi(v);
    if (radio_field(text, "losses", v, sizeof v)) losses = atoi(v);
    if (radio_field(text, "linked", v, sizeof v)) linked = atoi(v);
    if (radio_field(text, "unit", v, sizeof v)) unit = atoi(v);
    if (radio_field(text, "owes", v, sizeof v)) owes = atoi(v);
    if (radio_field(text, "was", v, sizeof v)) was = atoi(v);
    return dji_track_was(dji_track_aloft(dji_track_again(linked, lost, losses, unit, owes), armed, aloft), linked, was);
}

/* The loss that the user has answered for (Home's ui/ground.h). 0: none */
static int answered(const char *boot) {
    char text[128], by[64], v[12];
    if (radio_read(FILE_ANSWERED, text, sizeof text) <= 0 || !radio_field(text, "boot", by, sizeof by) || strcmp(by, boot)) return 0;
    return radio_field(text, "lost", v, sizeof v) ? atoi(v) : 0;
}

/* DJI's text at this moment, "" when it has none. Its flag is set after the text was written, so it is asked for first */
static void sn_read(char out[DJI_SN_CAP]) {
    out[0] = 0;
    if (!(U.sn_there() & 0xff)) return;
    const char *s = U.sn();
    if (!s) return;
    __atomic_thread_fence(__ATOMIC_ACQUIRE);
    for (int i = 0; i < DJI_SN_CAP; i++) if (!(out[i] = ((const volatile char *)s)[i])) return;
    out[0] = 0;                         /* no end: not a number */
}

/* Which aircraft is linked, "" while nobody knows */
static void id_step(int linked, char id[DJI_ID_CAP]) {
    static dji_sn sn;
    static uint8_t key[DJI_KEY_BYTES];
    static int asked, keyed;            /* DJI makes the object behind its functions at the first link: not asked before */
    char now[DJI_SN_CAP] = "";
    asked |= linked == 1;
    if (!U.sn || !U.sn_there || !asked) return;
    sn_read(now);
    sn = dji_sn_step(sn, linked, now);
    if (!sn.known) { id[0] = 0; return; }
    if (id[0] || keyed < 0) return;
    if (!keyed) {
        if (mkdir(DIR_KEY, 0771) != 0 && errno != EEXIST) TG_LOG(H, TG_WARN, "data/home: %s", strerror(errno));
        keyed = dji_key_load(FILE_KEY, key) == 0 ? 1 : -1;
        if (keyed < 0) { TG_LOG(H, TG_WARN, "DJI aircraft are not told apart: no secret: %s", strerror(errno)); return; }
    }
    dji_id_of(key, sn.was, id);
}

static void seen_step(const char *boot, const char *id) {
    static char said[DJI_ID_CAP] = "-";
    char text[256];
    if (!strcmp(id, said)) return;
    dji_seen_say(text, sizeof text, boot, id);
    if (radio_text_store(FILE_SEEN, text) == 0) memcpy(said, id, sizeof said);      /* or again in the next round */
}

/* The start sound: once after the goggles were switched on, when the UI has gone round for a while. Not again when DJI's UI
 * starts again by itself, and not with an aircraft: it may be flying */
static void start_step(const char *boot, int fresh, int linked) {
    enum { ROUNDS = 2000 / EVERY_MS };
    static int rounds;
    char was[64] = "";
    if (rounds > ROUNDS || !boot[0] || !fresh || ++rounds <= ROUNDS) return;
    if (mkdir(DIR_KEY, 0771) != 0 && errno != EEXIST) return;
    if (radio_read(FILE_START, was, sizeof was) > 0 && !strcmp(was, boot)) return;
    if (radio_text_store(FILE_START, boot) == 0 && linked != 1) sound_started();
}

static void *worker(void *arg) {
    char boot[64], text[DJI_SAY_MOST], id[DJI_ID_CAP] = "", id_said[DJI_ID_CAP] = "";
    int failed = 0;
    int64_t at = 0;
    (void)arg;
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    dji_track t = track_begin(boot), said = { .linked = -2 };
    const int place = dji_place();
    if (place != DJI_IN_RUN) TG_LOG(H, TG_WARN, "run is on flash: what is said about DJI's link lies %s", place == DJI_IN_RAM ? "in " DJI_DIR_RAM : "there too, and is soon too old to be believed");
    for (;; usleep(EVERY_MS * 1000)) {
        const int64_t now = mono_ms();      /* a UI that does not go round says nothing about now */
        const int fresh = now - __atomic_load_n(&g_looked, __ATOMIC_ACQUIRE) < SILENT_MS;
        t = dji_track_step(t, fresh ? __atomic_load_n(&g_linked, __ATOMIC_RELAXED) : -1, __atomic_load_n(&g_motors, __ATOMIC_RELAXED), now);
        const int64_t up = since_on_ms(), heard = __atomic_load_n(&g_heard, __ATOMIC_ACQUIRE);
        t = dji_track_wait(t, __atomic_load_n(&g_type, __ATOMIC_RELAXED), heard && up - heard < HEARD_MS, t.lost || t.owes ? answered(boot) : 0, up);
        t.heard = heard_twice(up);
        __atomic_store_n(&g_lost, t.lost, __ATOMIC_RELEASE);
        __atomic_store_n(&g_aloft, t.aloft, __ATOMIC_RELEASE);
        __atomic_store_n(&g_link, t.linked, __ATOMIC_RELEASE);
        flying_step(t.armed == 1);
        dji_ours_step(boot, now);
        clean_step(now);
        start_step(boot, fresh, t.linked);
        id_step(t.linked, id);
        seen_step(boot, id);
        dji_say(text, sizeof text, boot, (int)getpid(), &t, __atomic_load_n(&g_type, __ATOMIC_RELAXED), __atomic_load_n(&g_quality, __ATOMIC_RELAXED), id);
        /* readers must see that somebody still looks: every SAY_MS, whether it changed or not, and at once after sleep, which counts for
         * them. What could not be written is not tried again before that either */
        const int changed = t.linked != said.linked || t.armed != said.armed || t.lost != said.lost || t.aloft != said.aloft || t.unit != said.unit || t.owes != said.owes || t.heard != said.heard || strcmp(id, id_said);
        if ((!changed || failed) && up - at < SAY_MS) continue;
        at = up;
        if (tg_dji_stamp(text, sizeof text, up) != 0 && !failed) TG_LOG(H, TG_WARN, "no room for the time in what is said about DJI's link");
        if (dji_keep(place, text, changed) == 0) { memcpy(id_said, id, sizeof id_said); said = t; failed = 0; }
        else if (!failed) { failed = 1; TG_LOG(H, TG_WARN, "the home screen is not told about DJI's link: %s", strerror(errno)); }
    }
    return NULL;
}

/* What the settings' pages say about it */
static void tell_pages(void) {
    char boot[64];
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    if (given_write(RADIO_ROOT "/" GIVEN_FILE, boot) != 0) TG_LOG(H, TG_WARN, "the pages are not told what is in use: %s", strerror(errno));
}

EXPORT void tg_mod_changed(int what) {
    if (what & TG_CHANGED_CONFIG) { sound_changed(); dji_ours_changed(); }
    if (!(what & (TG_CHANGED_CONFIG | TG_CHANGED_DATA))) return;
    background_changed();
    osd_fonts_changed();
    tell_pages();
}

EXPORT int tg_mod_init(const tg_host *host) {
    pthread_t t;
    H = host;
    sound_init(host);
    background_init(host);
    osd_fonts_init(host);
    if (mkdir(RADIO_ROOT "/run/radio", 0771) != 0 && errno != EEXIST) TG_LOG(H, TG_WARN, "run/radio: %s", strerror(errno));
    tell_pages();
    recorder_init(host);
    (void)unlink(FILE_FLYING);
    (void)unlink(FILE_SEEN);
    *(void **)&U.object = dlsym(RTLD_DEFAULT, "EwGetAutoObject");
    U.status = dlsym(RTLD_DEFAULT, "DuOSDgCommonStatus");
    U.status_class = dlsym(RTLD_DEFAULT, "__vmt_DuOSDCommonStatus");
    *(void **)&U.connected = dlsym(RTLD_DEFAULT, "DuOSDCommonStatus_OnGetIsUavConnectedProp");
    *(void **)&U.motors = dlsym(RTLD_DEFAULT, "DuOSDCommonStatus_OnGetIsMotorUpProp");
    U.list = dlsym(RTLD_DEFAULT, "DuStatusMenugUavSwitchDataSource");
    U.list_class = dlsym(RTLD_DEFAULT, "__vmt_DuStatusMenuUavSwitchDataSource");
    *(void **)&U.sn = dlsym(RTLD_DEFAULT, "get_uav_sn");
    *(void **)&U.sn_there = dlsym(RTLD_DEFAULT, "get_uav_sn_got_flag");
    if (!U.sn || !U.sn_there) TG_LOG(H, TG_WARN, "this version of DJI's UI does not tell which aircraft is linked");
    if (!U.object || !U.status || !U.status_class || !U.connected || !U.motors) {
        TG_LOG(H, TG_WARN, "this version of DJI's UI does not tell about its link");
        (void)unlink(FILE_DJI);
        return 0;                       /* the home screen shows DJI without it */
    }
    ask_init(host);
    dji_ours_init(host);
    clean_init(host);
    clip_init(host);
    if (pthread_create(&t, NULL, worker, NULL) != 0) { TG_LOG(H, TG_WARN, "no thread"); (void)unlink(FILE_DJI); return 0; }
    pthread_detach(t);
    __atomic_store_n(&g_ready, 1, __ATOMIC_RELEASE);
    return 0;
}
