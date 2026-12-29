// SPDX-License-Identifier: AGPL-3.0-or-later
/* What is relied on, where it comes from and what happens without it: netmod.h */
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <unistd.h>

#include "netmod.h"
#include "owner.h"
#include "tg_backpack_contract.h"
#include "tg_contract.h"
#include "tg_status.h"

void netmod_dir(const char *run, char *out, size_t n) { snprintf(out, n, "%s/../" TG_NETWORK_MOD, run); }

static void state_file(const char *run, const char *suffix, char *out, size_t n) {
    char dir[256];
    netmod_dir(run, dir, sizeof dir);
    snprintf(out, n, "%s/" TG_BACKPACK_RADIO_NETWORK_STATE_FILE "%s", dir, suffix);
}

/* The Network of tinkerglass' own services holds run/wifi.lock from its start to its end, and waits for it when it starts */
static int g_wifi_lock = -1;
static int wifi_lock(const char *run) {
    char p[320];
    snprintf(p, sizeof p, "%s/../wifi.lock", run);
    return open(p, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
}

static int service_active(const char *run) {
    if (g_wifi_lock >= 0) return 0;                     /* it is ours just now */
    const int fd = wifi_lock(run);
    if (fd < 0) return errno != ENOENT;
    const int held = owner_flock(fd, 0) != 0;
    close(fd);
    return held;
}

int netmod_active(const char *run) {
    char p[320], text[1024];
    if (service_active(run)) return 1;
    state_file(run, "", p, sizeof p);
    const int fd = open(p, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return errno != ENOENT;
    const ssize_t n = read(fd, text, sizeof text - 1);
    close(fd);
    if (n < 0) return 1;
    text[n] = 0;
    tg_status s;
    tg_status_parse(text, &s);
    if (s.pid > 0 && s.start) return tg_status_writer_alive(&s);
    static const char *const holder[] = { TG_NETWORK_MOD, NULL };
    return owner_process(holder);
}

static int g_state_lock = -1;

int netmod_hold(const char *run, int ms) {
    char dir[256], p[320];
    if (g_wifi_lock < 0) g_wifi_lock = wifi_lock(run);
    if (g_wifi_lock >= 0 && owner_flock(g_wifi_lock, ms)) { netmod_release(); return -1; }
    netmod_dir(run, dir, sizeof dir);
    if (access(dir, F_OK)) return 0;                    /* nothing is created where there is no Network */
    state_file(run, ".lock", p, sizeof p);
    if (g_state_lock < 0) g_state_lock = open(p, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    if (g_state_lock < 0) return 0;                     /* Network could not open it either */
    if (owner_flock(g_state_lock, ms) == 0) return 0;
    netmod_release();
    return -1;
}

void netmod_release(void) {
    if (g_state_lock >= 0) close(g_state_lock);
    g_state_lock = -1;
    if (g_wifi_lock >= 0) close(g_wifi_lock);
    g_wifi_lock = -1;
}
