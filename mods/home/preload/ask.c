/*
 * ask.c: a press in DJI's own menus that needs the radio, while one of our receivers has it: DJI's "Select Aircraft" and its
 * pairing page. The press is held back, Home stops the receiver (or asks, when an aircraft is armed: ui/dji_ask.c), and then the
 * press is done again here. Nothing is held back while no receiver runs.
 *
 * Read in libew_gls.so of fw 01.00.1600; all of these are called through its PLT or GOT, so the names below are asked first:
 *   MxBindableBaseRadioGroupMenuItem_onActivate   OK on a tile: compares OnGetToSetUavType with its own number, then
 *   ..._OnSetToSetUavType(self, i)                remembers i (0x234) and opens the question "switch?"
 *   ..._onCommit(self, dialog)                    its answer; only this one changes the type. Not called = "Cancel"
 *   DeviceVTPairFrequency_OnSetOp(self, op)       every start (1, 3, 5) and end (2, 4, 6) of a pairing from DJI's screen
 *   RemoteControlManager::triggerPairFrequency    a pairing asked for from outside the screen, on another thread. Who asks is
 *                                                 not known for sure: it goes through, and Home is only told
 *
 * The press is forgotten, and the user presses again, as soon as anything says that its page may be gone. DJI's lists and pages
 * stay in memory when they are closed, so that is seen by what closes them:
 *   CoreRoot__DriveKeyboardHitting(root, key, 0, down), ..._DriveMultiTouchHitting(root, down, finger, at)
 *                                                 every button and touch that reaches DJI's UI: any new one counts
 *   MxBindableAbstractMenu_Dismiss, MxBindableMenuController_DismissAllMenus, ..._HideAllMenus(self, hide)
 *                                                 a menu that DJI's UI closes by itself
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dlfcn.h>
#include <stddef.h>
#include <sys/file.h>

#include "ask.h"
#include "firmware.h"
#include "radio.h"
#include "radio_ask.h"
#include "radio_obey.h"
#include "tg_contract.h"
#include "tg_request.h"

#define EXPORT __attribute__((visibility("default")))
#define FILE_ASK    RADIO_ROOT "/" RADIO_ASK_FILE
#define FILE_ANSWER RADIO_ROOT "/" RADIO_ANSWER_FILE
#define HOME_LOCK   RADIO_ROOT "/run/home/lock"
#ifndef ASK_LAUNCH
#define ASK_LAUNCH  TG_PATH_RUN "/" TG_FILE_LAUNCH
#endif
enum { DS_PENDING = 0x234, DS_LENGTH = 0x26c, DIALOG_BUTTON = 0xe38 };
enum { AFTER_MS = 15000 };              /* from Home's go to the repeated press: later it would come out of nowhere */
enum { REPEAT_MS = 1000 };              /* a guess: a button kept down comes again sooner than this */
enum { SETTLE_MS = 3000 };              /* DJI's firmware is back on the radio, and its service has to find it (forks/analog/stock_ui.c) */

static const tg_host *H;
static int g_on;                        /* atomic */
static int g_button;                    /* atomic: a pairing from outside the screen */
static radio_switch g_radio;            /* only its folders are used: who has the radio */
static struct { void *(*object)(void *, void *); void *list, *list_class, *pair, *pair_class; } U;
static struct { radio_ask ask; int arg, commit, posted; int64_t at, free_at, go_at; int replays; } g_held;     /* UI thread only */
static const tg_display_api *g_display;
static int64_t g_now;                   /* of the last ask_step; UI thread */
static __thread int t_press;            /* OK on a tile is being looked at */

static int taken(void) {
    const radio_want w = radio_wanted_now();
    return strcmp(w.source, RADIO_NONE) != 0 || radio_holder(&g_radio) != NULL;
}

static void forget(void) {
    if (g_held.ask.what) { (void)unlink(FILE_ASK); (void)unlink(FILE_ANSWER); }
    g_held.ask.what = DJI_ASK_NOTHING;
}

/* The page of the press may be gone. commit: DJI's own question closes right after its answer, that is not the menu */
static void left(const char *how) {
    if (!g_held.ask.what || g_held.ask.what == DJI_ASK_BUTTON || g_held.replays || (g_held.commit && !g_held.at)) return;
    TG_LOG(H, TG_INFO, "%s: %s, the press is forgotten", radio_ask_name(g_held.ask.what), how);
    forget();
}

/* A Home that has crashed is started again: it finds the request */
static void wake_home(void) {
    char path[TG_REQUEST_PATH];
    const int fd = open(HOME_LOCK, O_RDONLY | O_CLOEXEC);
    const int runs = fd >= 0 && flock(fd, LOCK_SH | LOCK_NB) != 0;
    if (fd >= 0) close(fd);
    if (!runs && tg_request_put(ASK_LAUNCH, "home", "home\n", 5, path, sizeof path) != 0) TG_LOG(H, TG_WARN, "Home does not run and cannot be started: %s", strerror(errno));
}

static void hold(int what, int arg, int commit) {
    static unsigned seq;
    char text[256];
    const radio_ask a = { .what = what, .pid = (int)getpid(), .seq = ++seq };
    (void)unlink(FILE_ANSWER);
    g_held.ask = a;
    g_held.arg = arg;
    g_held.commit = commit;
    g_held.at = g_held.free_at = g_held.go_at = 0;
    if (radio_ask_text(text, sizeof text, g_radio.boot, &a) != 0 || radio_text_store(FILE_ASK, text) != 0) {
        TG_LOG(H, TG_WARN, "a press in DJI's menus is dropped, Home cannot be told: %s", strerror(errno));
        forget();
        return;
    }
    TG_LOG(H, TG_INFO, "%s: a receiver has the radio, Home is asked first", radio_ask_name(what));
    wake_home();
}

static int holds(void) { return __atomic_load_n(&g_on, __ATOMIC_ACQUIRE) && !g_held.replays && taken(); }

/* ---- DJI's calls ---- */

#define REAL(ret, name, ...) static ret (*real)(__VA_ARGS__); if (!real) *(void **)&real = dlsym(RTLD_NEXT, name)

/* DJI's list drops a press on the aircraft it has already. While our receiver runs that one is not connected: it counts */
EXPORT int DuStatusMenuUavSwitchDataSource_OnGetToSetUavType(void *self) {
    REAL(int, "DuStatusMenuUavSwitchDataSource_OnGetToSetUavType", void *);
    if (t_press) { t_press = 0; if (holds()) return -1; }
    return real ? real(self) : -1;
}

EXPORT void MxBindableBaseRadioGroupMenuItem_onActivate(void *self, void *sender) {
    REAL(void, "MxBindableBaseRadioGroupMenuItem_onActivate", void *, void *);
    t_press = 1;
    if (real) real(self, sender);
    t_press = 0;
}

EXPORT void DuStatusMenuUavSwitchDataSource_OnSetToSetUavType(void *self, int index) {
    REAL(void, "DuStatusMenuUavSwitchDataSource_OnSetToSetUavType", void *, int);
    if (holds()) { hold(DJI_ASK_AIRCRAFT, index, 0); return; }
    if (!g_held.replays) forget();      /* another choice, with the radio free */
    if (real) real(self, index);
}

/* The receiver was started while DJI's question was open */
EXPORT void DuStatusMenuUavSwitchDataSource_onCommit(void *self, void *dialog) {
    REAL(void, "DuStatusMenuUavSwitchDataSource_onCommit", void *, void *);
    if (self && dialog && *(const int *)((const char *)dialog + DIALOG_BUTTON) && holds()) {
        hold(DJI_ASK_AIRCRAFT, *(const int *)((const char *)self + DS_PENDING), 1);
        return;
    }
    if (real) real(self, dialog);
}

EXPORT void DeviceVTPairFrequency_OnSetOp(void *self, int op) {
    REAL(void, "DeviceVTPairFrequency_OnSetOp", void *, int);
    const int starts = op == 1 || op == 3 || op == 5;
    if (starts && holds()) { hold(DJI_ASK_PAIR, op, 0); return; }
    if (!g_held.replays && g_held.ask.what == DJI_ASK_PAIR) {
        const int never_began = !starts && taken();
        forget();
        if (never_began) return;        /* the end of a pairing that never began */
    }
    if (real) real(self, op);
}

EXPORT int _ZN20RemoteControlManager20triggerPairFrequencyEv(void *self) {
    REAL(int, "_ZN20RemoteControlManager20triggerPairFrequencyEv", void *);
    __atomic_store_n(&g_button, 1, __ATOMIC_RELEASE);
    return real ? real(self) : -1001;       /* DJI's own number for "failed" */
}

EXPORT int CoreRoot__DriveKeyboardHitting(void *root, int key, unsigned short sign, unsigned char down) {
    REAL(int, "CoreRoot__DriveKeyboardHitting", void *, int, unsigned short, unsigned char);
    /* A button that is kept down comes again and again: the same one, soon, and not let go in between. Its release can be missing
     * (Home came up meanwhile and has the buttons), so after a while it is a new press */
    static struct { int key, down; int64_t at; } last;
    if (down) {
        if (!last.down || last.key != key || g_now - last.at > REPEAT_MS) left("a button");
        last.key = key;
        last.down = 1;
        last.at = g_now;
    } else if (last.key == key) last.down = 0;
    return real ? real(root, key, sign, down) : 0;
}

EXPORT int CoreRoot__DriveMultiTouchHitting(void *root, unsigned char down, int finger, uint64_t at) {
    REAL(int, "CoreRoot__DriveMultiTouchHitting", void *, unsigned char, int, uint64_t);
    if (down) left("a touch");
    return real ? real(root, down, finger, at) : 0;
}

EXPORT void MxBindableAbstractMenu_Dismiss(void *self) {
    REAL(void, "MxBindableAbstractMenu_Dismiss", void *);
    left("a menu was closed");
    if (real) real(self);
}

EXPORT void MxBindableMenuController_DismissAllMenus(void *self) {
    REAL(void, "MxBindableMenuController_DismissAllMenus", void *);
    left("the menus were closed");
    if (real) real(self);
}

EXPORT void MxBindableMenuController_HideAllMenus(void *self, unsigned char hide) {
    REAL(void, "MxBindableMenuController_HideAllMenus", void *, unsigned char);
    if (hide) left("the menus were hidden");
    if (real) real(self, hide);
}

/* ---- afterwards ---- */

/* On the UI's thread between two batches of its signals (ui_post), where DJI's own presses are handled too. Until it runs, the
 * press can be forgotten or another one held */
static void again(void *posted) {
    const unsigned seq = (unsigned)(uintptr_t)posted;
    g_held.posted = 0;
    if (!g_held.ask.what || g_held.ask.seq != seq || taken()) return;
    const int what = g_held.ask.what, arg = g_held.arg;
    forget();
    g_held.replays = 1;
    if (what == DJI_ASK_AIRCRAFT) {
        char *list = U.object(U.list, U.list_class);
        if (list && arg >= 0 && arg < *(const int *)(list + DS_LENGTH)) DuStatusMenuUavSwitchDataSource_OnSetToSetUavType(list, arg);       /* DJI's question; nothing for the one it has */
    } else if (what == DJI_ASK_PAIR) {
        void *pair = U.object(U.pair, U.pair_class);
        if (pair) DeviceVTPairFrequency_OnSetOp(pair, arg);
    }
    g_held.replays = 0;
    TG_LOG(H, TG_INFO, "the radio is DJI's: %s goes on", radio_ask_name(what));
}

void ask_step(int64_t now) {
    if (!__atomic_load_n(&g_on, __ATOMIC_ACQUIRE)) return;
    g_now = now;
    if (__atomic_exchange_n(&g_button, 0, __ATOMIC_ACQ_REL) && !g_held.ask.what && taken()) hold(DJI_ASK_BUTTON, 0, 0);
    if (!g_held.ask.what) return;
    if (!g_held.at) g_held.at = now;
    const radio_ask a = radio_ask_load(FILE_ANSWER, g_radio.boot);
    const int answered = a.what && a.seq == g_held.ask.seq && a.pid == g_held.ask.pid;
    if (answered && !g_held.go_at) g_held.go_at = now;
    if ((answered && (!a.go || g_held.ask.what == DJI_ASK_BUTTON)) || now - g_held.at >= RADIO_ASK_MS) {
        TG_LOG(H, TG_INFO, "%s: %s", radio_ask_name(g_held.ask.what), !answered ? "no answer, dropped" : a.go ? "the receiver has stopped" : "the receiver keeps the radio");
        forget();
        return;
    }
    if (answered && (now - g_held.go_at >= AFTER_MS || strcmp(radio_wanted_now().source, RADIO_NONE) != 0)) {      /* Home says go only when no receiver is wanted any more */
        TG_LOG(H, TG_INFO, "%s: %s, the press is forgotten", radio_ask_name(g_held.ask.what), now - g_held.go_at >= AFTER_MS ? "the radio was not free in time" : "a receiver was started");
        forget();
        return;
    }
    if (!answered || taken()) { g_held.free_at = 0; return; }       /* Home's word is not enough: the radio has to be free */
    if (!g_held.free_at) g_held.free_at = now;
    if (now - g_held.free_at >= SETTLE_MS && !g_held.posted) g_held.posted = g_display->ui_post(again, (void *)(uintptr_t)g_held.ask.seq) == 0;
}

void ask_init(const tg_host *host) {
    H = host;
    static const char *const needs[] = {
        "MxBindableBaseRadioGroupMenuItem_onActivate", "DuStatusMenuUavSwitchDataSource_OnGetToSetUavType", "DuStatusMenuUavSwitchDataSource_OnSetToSetUavType",
        "DuStatusMenuUavSwitchDataSource_onCommit", "DeviceVTPairFrequency_OnSetOp",
        "CoreRoot__DriveKeyboardHitting", "CoreRoot__DriveMultiTouchHitting", "MxBindableAbstractMenu_Dismiss", "MxBindableMenuController_DismissAllMenus", "MxBindableMenuController_HideAllMenus",
    };
    g_display = host->service_get ? host->service_get(TG_SERVICE_DISPLAY, 2) : NULL;
    (void)unlink(FILE_ASK);
    (void)unlink(FILE_ANSWER);
    if (snprintf(g_radio.root, sizeof g_radio.root, "%s", RADIO_ROOT) >= (int)sizeof g_radio.root) return;
    radio_boot_id(RADIO_BOOT_ID, g_radio.boot, sizeof g_radio.boot);
    *(void **)&U.object = dlsym(RTLD_DEFAULT, "EwGetAutoObject");
    U.list = dlsym(RTLD_DEFAULT, "DuStatusMenugUavSwitchDataSource");
    U.list_class = dlsym(RTLD_DEFAULT, "__vmt_DuStatusMenuUavSwitchDataSource");
    U.pair = dlsym(RTLD_DEFAULT, "DeviceVTgPairFrequency");
    U.pair_class = dlsym(RTLD_DEFAULT, "__vmt_DeviceVTPairFrequency");
    int all = firmware_known() && g_display && g_radio.boot[0] && U.object && U.list && U.list_class && U.pair && U.pair_class;
    for (size_t i = 0; i < sizeof needs / sizeof *needs; i++) all = all && dlsym(RTLD_NEXT, needs[i]);
    if (!all) { TG_LOG(H, TG_WARN, "another version of DJI's UI, or no core.display: its aircraft list and pairing do not wait for our receivers"); return; }
    __atomic_store_n(&g_on, 1, __ATOMIC_RELEASE);
}
