/*
 * plugin.c: a small plugin that keeps Murmuration's rules. It shows how much room is left on the goggles' own storage.
 * Try it: sh site/guide/plugin/try.sh
 *
 *   off                 no thread, no open file, no status
 *   on                  one thread. It looks every 10 seconds, and writes its status only when that changes
 *   a receiver runs     it waits
 *
 * It is made with tinkerglass' tg.h and tg_status.h. Yours to change: TG_MOD, the settings in mod.json, free_mb() and look().
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <sys/statvfs.h>
#include <unistd.h>

#include "radio_want.h"
#include "tg.h"
#include "tg_status.h"

TG_MOD("freespace");

#ifndef LOOK_MS     /* try.sh looks more often */
#define LOOK_MS 10000
#endif

static const tg_host *H;
static char g_data[256], g_status[300], g_want[300];

static pthread_mutex_t g_lock = PTHREAD_MUTEX_INITIALIZER; /* for all below */
static int g_on, g_runs;
static long g_warn_mb;
static int g_wake[2];       /* open while the thread runs: a byte wakes it */

/* Megabytes, or -1 */
static long free_mb(void) {
#ifdef MADE_UP_MB           /* try.sh has a made-up storage: a number in a file */
    char text[32];
    return radio_read(MADE_UP_MB, text, sizeof text) > 0 ? atol(text) : -1;
#else
    struct statvfs v;
    return statvfs(g_data, &v) == 0 ? (long)((unsigned long long)v.f_bavail * v.f_frsize / 1000000) : -1;
#endif
}

/* Home writes which receiver it wants before that starts */
static int receiver_runs(void) {
    char boot[64];
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    return strcmp(radio_want_load(g_want, boot).source, RADIO_NONE) != 0;
}

/* said: the status as it was written last. Nothing new, nothing written */
static void say(char *said, size_t cap, const char *tone, const char *value, const char *detail) {
    char text[400];
    const int n = tg_status_self(text, sizeof text);
    if (n < 0 || (size_t)n >= sizeof text) return;
    (void)snprintf(text + n, sizeof text - (size_t)n, "tone=%s\nvalue=%s\ndetail=%s\n", tone, value, detail);
    if (strcmp(text, said) == 0) return;
    if (tg_status_store(g_status, text) == 0) (void)snprintf(said, cap, "%s", text);
    else TG_LOG(H, TG_WARN, "status not written");
}

static void look(char *said, size_t cap, long warn_mb) {
    if (receiver_runs()) { say(said, cap, "grey", "Waiting", "Receiver on"); return; }
    const long mb = free_mb();
    if (mb < 0) { say(said, cap, "red", "Storage not readable", ""); return; }
    char value[48];
    (void)snprintf(value, sizeof value, "%ld.%ld GB free", mb / 1000, mb % 1000 / 100);
    say(said, cap, mb < warn_mb ? "amber" : "green", value, mb < warn_mb ? "Storage almost full" : "");
}

static void *watch(void *none) {
    (void)none;
    char said[400] = "";
    pthread_mutex_lock(&g_lock);
    while (g_on) {
        const long warn_mb = g_warn_mb;
        struct pollfd wake = { .fd = g_wake[0], .events = POLLIN };
        pthread_mutex_unlock(&g_lock);          /* never held while it works or waits */
        look(said, sizeof said, warn_mb);
        char byte;
        if (poll(&wake, 1, LOOK_MS) > 0) (void)!read(wake.fd, &byte, 1);
        pthread_mutex_lock(&g_lock);
    }
    (void)unlink(g_status);
    close(g_wake[0]);
    close(g_wake[1]);
    g_runs = 0;
    pthread_mutex_unlock(&g_lock);
    TG_LOG(H, TG_INFO, "off");
    return NULL;
}

/* With g_lock */
static int start(void) {
    pthread_t thread;
    if (pipe(g_wake) != 0) return -1;
    for (int i = 0; i < 2; i++) (void)fcntl(g_wake[i], F_SETFD, FD_CLOEXEC);
    if (pthread_create(&thread, NULL, watch, NULL) != 0) { close(g_wake[0]); close(g_wake[1]); return -1; }
    (void)pthread_detach(thread);
    g_runs = 1;
    return 0;
}

static long warn_from(const char *choice) {
    return strcmp(choice, "500 MB") == 0 ? 500 : strcmp(choice, "2 GB") == 0 ? 2000 : 1000;
}

/* tinkerglass has checked the values against mod.json already: an unknown one comes as the default */
static void settings(void) {
    char on[8] = "0", warn[16] = "1 GB";
    const int known = H->cfg_get(NULL, "on", on, sizeof on) > 0 && H->cfg_get(NULL, "warn", warn, sizeof warn) > 0;
    pthread_mutex_lock(&g_lock);
    g_on = known && on[0] == '1';
    g_warn_mb = warn_from(warn);
    if (g_runs) (void)!write(g_wake[1], "", 1);
    else if (g_on) {
        const int ok = start() == 0;
        TG_LOG(H, ok ? TG_INFO : TG_ERROR, ok ? "on" : "no thread");
    }
    pthread_mutex_unlock(&g_lock);
}

/* Called by tinkerglass' loader a moment after a setting was changed, on a thread of its own: be quick, others wait behind you */
__attribute__((visibility("default"))) void tg_mod_changed(int what) {
    if (what & TG_CHANGED_CONFIG) settings();
}

__attribute__((visibility("default"))) int tg_mod_init(const tg_host *host) {
    char run[256], radio[256];
    H = host;
    if (H->path(TG_PATH_KIND_DATA, NULL, g_data, sizeof g_data) <= 0 || H->path(TG_PATH_KIND_RUN, NULL, run, sizeof run) <= 0 ||
        H->path(TG_PATH_KIND_RUN, "radio", radio, sizeof radio) <= 0) return -1;
    (void)snprintf(g_status, sizeof g_status, "%s/" TG_HOME_STATUS, run);
    (void)snprintf(g_want, sizeof g_want, "%s/want", radio);
    (void)unlink(g_status);     /* a crash may have left one */
    settings();
    return 0;
}
