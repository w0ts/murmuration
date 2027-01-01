/*
 * djinote.c: inside DJI's UI: is a DJI aircraft linked, armed or lost? The base says it in run/radio/dji when mods/home is not
 * there to say it, so that a computer can decide whether it may press or restart. It only reads what DJI's UI knows.
 *
 * With Home's library in this process nothing here runs: one writer. A firmware whose UI cannot be asked gets no file.
 * Looked at four times a second on the UI's thread, written by core.display's own: when it changed, and every 2 s with the time
 * (sdk/tg_dji.h). The time only while run/ is in memory: on flash it is an old word after 10 s, which may warn and not clear.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <errno.h>
#include <link.h>
#include <pthread.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/vfs.h>
#include <time.h>
#include <unistd.h>

#include "tg.h"
#include "tg_dji.h"
#include "tg_sym.h"
#include "tgc.h"
#include "djinote.h"
#include "djinote_in.h"

#define FILE_DJI "radio/dji"
#define IN_MEMORY 0x01021994u                   /* tmpfs, linux/magic.h */
enum { EVERY_MS = 250, SILENT_MS = 2000, AGAIN_MS = 2000 /* as Home's part: sdk/tg_dji.h */ };

static const tg_host *H;
static int g_on;                                /* atomic: ours to say */
static int g_ui = -1, g_motors;                 /* atomic */
static int64_t g_looked;                        /* atomic: the last look */
static pthread_mutex_t g_radio_mu = PTHREAD_MUTEX_INITIALIZER;
static dn_radio g_radio;
static char g_boot[64];
static int g_memory;                            /* run/ is in memory */
static dn_track g_track;                        /* the worker's */
static struct {
    void *(*object)(void *, void *);
    int (*connected)(void *), (*motors)(void *);
    void *status, *status_class;
} U;

/* Goes on while the goggles sleep, on the goggles and on Linux */
static int64_t now_ms(void) { return tgc_mono_ms(); }

/* bool HdvtManager::modemRequestState(uint8_t &): DJI's UI asks the radio with it, on a thread of its own */
__attribute__((visibility("default"))) int _ZN11HdvtManager17modemRequestStateERh(void *self, uint8_t *state) {
    typedef int (*ask_fn)(void *, uint8_t *);
    static ask_fn real;                         /* atomic */
    ask_fn f = __atomic_load_n(&real, __ATOMIC_ACQUIRE);
    if (!f) {
        f = (ask_fn)tg_sym_next("_ZN11HdvtManager17modemRequestStateERh", (const void *)_ZN11HdvtManager17modemRequestStateERh);
        __atomic_store_n(&real, f, __ATOMIC_RELEASE);
    }
    const int r = f ? f(self, state) : 0;
    if (__atomic_load_n(&g_on, __ATOMIC_ACQUIRE)) {
        pthread_mutex_lock(&g_radio_mu);
        g_radio = dn_answer(g_radio, r & 0xff ? *state : -1, now_ms());
        pthread_mutex_unlock(&g_radio_mu);
    }
    return r;
}

void djinote_look(void) {
    static int64_t next;
    if (!__atomic_load_n(&g_on, __ATOMIC_ACQUIRE)) return;
    const int64_t now = now_ms();
    if (now < next) return;
    next = now + EVERY_MS;
    void *s = U.object(U.status, U.status_class);
    __atomic_store_n(&g_ui, s ? (U.connected(s) & 0xff) != 0 : -1, __ATOMIC_RELAXED);
    __atomic_store_n(&g_motors, s && (U.motors(s) & 0xff), __ATOMIC_RELAXED);
    __atomic_store_n(&g_looked, now, __ATOMIC_RELEASE);
}

void djinote_write(void) {
    static int64_t next, said;
    static char was[DN_MOST];
    static int failed;
    char text[DN_MOST], p[TGC_PATH_MAX];
    if (!__atomic_load_n(&g_on, __ATOMIC_ACQUIRE)) return;
    const int64_t now = now_ms();
    if (now < next) return;
    next = now + EVERY_MS;
    const int64_t looked = __atomic_load_n(&g_looked, __ATOMIC_ACQUIRE);
    const int fresh = looked && now - looked < SILENT_MS;      /* a UI that does not go round says nothing about now */
    pthread_mutex_lock(&g_radio_mu);
    const int nobody = dn_nobody(g_radio, now);
    pthread_mutex_unlock(&g_radio_mu);
    g_track = dn_step(g_track, fresh ? __atomic_load_n(&g_ui, __ATOMIC_RELAXED) : -1, __atomic_load_n(&g_motors, __ATOMIC_RELAXED), nobody, now);
    if (!g_track.known) return;
    dn_say(text, g_boot, (int)getpid(), g_track);
    /* a UI that does not go round gets no new time, so its last word grows old */
    if (!strcmp(text, was) && !(g_memory && fresh && now - said >= AGAIN_MS)) return;
    char stamped[DN_MOST + 32];
    snprintf(stamped, sizeof stamped, "%s", text);
    (void)tg_dji_stamp(stamped, sizeof stamped, tg_dji_now_ms());
    if (tgc_write_str(tgc_join(p, sizeof p, TG_PATH_RUN, FILE_DJI), stamped) == 0) { memcpy(was, text, sizeof was); said = now; failed = 0; }
    else if (!failed) { failed = 1; TG_LOG(H, TG_WARN, "%s: %s", FILE_DJI, strerror(errno)); }
}

/* Of the version or a module: .../mods/home/... or .../modules/home/... */
static int is_home(struct dl_phdr_info *i, size_t n, void *arg) {
    (void)n;
    (void)arg;
    return i->dlpi_name && (strstr(i->dlpi_name, "/mods/home/") || strstr(i->dlpi_name, "/modules/home/"));
}

void djinote_init(const tg_host *host) {
    char p[TGC_PATH_MAX], was[512], by[80];
    H = host;
    if (dl_iterate_phdr(is_home, NULL)) return;
    tgc_join(p, sizeof p, TG_PATH_RUN, FILE_DJI);
    *(void **)&U.object = tg_sym("EwGetAutoObject");
    U.status = tg_sym("DuOSDgCommonStatus");
    U.status_class = tg_sym("__vmt_DuOSDCommonStatus");
    *(void **)&U.connected = tg_sym("DuOSDCommonStatus_OnGetIsUavConnectedProp");
    *(void **)&U.motors = tg_sym("DuOSDCommonStatus_OnGetIsMotorUpProp");
    if (tgc_read("/proc/sys/kernel/random/boot_id", g_boot, sizeof g_boot) < 0) g_boot[0] = 0;
    g_boot[strcspn(g_boot, "\n")] = 0;
    if (!U.object || !U.status || !U.status_class || !U.connected || !U.motors || !g_boot[0]) {
        TG_LOG(H, TG_WARN, "this version of DJI's UI does not tell about its link");
        if (unlink(p) < 0 && errno != ENOENT) TG_LOG(H, TG_WARN, "%s: %s", FILE_DJI, strerror(errno));
        return;
    }
    if (tgc_read(p, was, sizeof was) < 0) was[0] = 0;
    snprintf(by, sizeof by, "boot=%s\n", g_boot);
    g_track = dn_begin(strstr(was, by) ? was : "");
    char dir[TGC_PATH_MAX];
    if (mkdir(tgc_join(dir, sizeof dir, TG_PATH_RUN, "radio"), 0771) != 0 && errno != EEXIST) TG_LOG(H, TG_WARN, "run/radio: %s", strerror(errno));
    struct statfs in;
    g_memory = statfs(dir, &in) == 0 && (uint32_t)in.f_type == IN_MEMORY;
    __atomic_store_n(&g_on, 1, __ATOMIC_RELEASE);
}
