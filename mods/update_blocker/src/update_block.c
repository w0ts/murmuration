/*
 * update_block: stops DJI's update service while the setting is on.
 *
 * init starts and stops dji_upgrade on the property dji.upgrade_service (/system/etc/init/
 * dji_upgrade.rc). DJI's boot script sets it to 1 at every power-on, so nothing here outlives a
 * restart. policy.h decides when it is safe.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <string.h>
#include <sys/system_properties.h>
#include <time.h>
#include <unistd.h>

#include "chips.h"
#include "policy.h"
#include "spoof.h"
#include "tg.h"
#include "tg_status.h"

TG_MOD("tfourj_update_blocker");

#define SWITCH "dji.upgrade_service"
#define ADDRESS " @/duss/mb/0x1c05"

static const tg_host *H;
static atomic_int g_block;
static char g_status[256];

static const struct {
    const char *tone, *value, *detail;
} VIEW[] = {
    [UB_ALLOWED] = { "grey", "Updates allowed", "Reporting the real version to apps" },
    [UB_BLOCKED] = { "green", "Updates blocked", "Reporting no version to apps" },
    [UB_WAITING] = { "blue", "Waiting", "DJI updater not ready" },
    [UB_BUSY] = { "amber", "Not blocked", "Update active or just ended" },
    [UB_UNKNOWN] = { "amber", "Not blocked", "Updater state unknown" },
    [UB_FAILED] = { "red", "Switch failed", "Restart the goggles" },
};

static void read_setting(void) {
    char v[8] = "";
    const int n = H->cfg_get(NULL, "block", v, sizeof v);
    atomic_store(&g_block, ub_wanted(n, v));
}

static void show(ub_state s, const char *detail) {
    char text[256];
    int n = tg_status_self(text, sizeof text);
    if (!*g_status || n < 0 || (size_t)n >= sizeof text) return;
    snprintf(text + n, sizeof text - n, "tone=%s\nvalue=%s\ndetail=%s\n", VIEW[s].tone, VIEW[s].value,
             detail ? detail : VIEW[s].detail);
    if (tg_status_store(g_status, text) < 0) TG_LOG(H, TG_WARN, "cannot write the status");
}

/* The stand-in for the updater (spoof.c) must let go of its address first: the updater
 * takes it once, when it starts. */
static int address_taken(void) {
    char line[512];
    int taken = 0;
    FILE *f = fopen("/proc/net/unix", "re");
    if (!f) return 0;
    while (!taken && fgets(line, sizeof line, f)) {
        line[strcspn(line, "\n")] = 0;
        size_t n = strlen(line), m = strlen(ADDRESS);
        taken = n > m && !strcmp(line + n - m, ADDRESS);
    }
    fclose(f);
    return taken;
}

static void *watch(void *arg) {
    (void)arg;
    ub_memory memory;
    ub_reset(&memory, 0);
    ub_chips chips;
    ub_chips_init(&chips);
    int were_busy = 0, log_said = -1;
    int shown = -1;
    const char *shown_detail = NULL;
    for (;; sleep(1)) {
        char service[PROP_VALUE_MAX] = "", enabled[PROP_VALUE_MAX] = "";
        char status[PROP_VALUE_MAX] = "", device[PROP_VALUE_MAX] = "";
        __system_property_get("init.svc.dji_upgrade", service);
        __system_property_get(SWITCH, enabled);
        __system_property_get("dji.prop.upgrade_status", status);
        __system_property_get("dji.prop.device_upgrade_status", device);
        struct timespec t;
        clock_gettime(CLOCK_BOOTTIME, &t);

        int block = atomic_load(&g_block);
        int taken = !block && !strcmp(service, "stopped") && address_taken();
        const int looks = block && !strcmp(service, "running");
        if (!looks) ub_chips_close(&chips);
        const int busy = looks && ub_chips_busy(&chips, UB_LOG, t.tv_sec);
        if (looks && ub_chips_news(&chips, &log_said)) {
            TG_LOG(H, log_said ? TG_INFO : TG_WARN, UB_LOG ": %s", log_said ? "opened" : "cannot be opened, chips not seen");
        }
        if (busy != were_busy) TG_LOG(H, TG_INFO, "chips: %s", busy ? "checked or updated" : "at rest");
        were_busy = busy;
        ub_input in = { block, t.tv_sec, service, enabled, status, device, taken, busy };
        ub_state state;
        ub_action action = ub_step(&memory, &in, &state);
        if (action != UB_NONE) {
            int rc = __system_property_set(SWITCH, action == UB_START ? "1" : "0");
            TG_LOG(H, rc ? TG_WARN : TG_INFO, "%s dji_upgrade%s", action == UB_START ? "start" : "stop",
                   rc ? ": the switch was refused" : "");
        }
        const char *detail = state == UB_BLOCKED ? spoof_detail() : NULL;
        if ((int)state != shown || detail != shown_detail) {
            TG_LOG(H, TG_INFO, "%s (block=%d service=%s status=%s device=%s)", VIEW[state].value, in.block,
                   service, status, device);
            show(state, detail);
            shown = (int)state;
            shown_detail = detail;
        }
    }
    return NULL;
}

__attribute__((visibility("default"))) void tg_mod_changed(int what) {
    if (!H || what != TG_CHANGED_CONFIG) return;
    read_setting();
    spoof_changed();
}

__attribute__((visibility("default"))) int tg_mod_init(const tg_host *host) {
    H = host;
    char run[200];
    if (H->path(TG_PATH_KIND_RUN, NULL, run, sizeof run) > 0) {
        snprintf(g_status, sizeof g_status, "%s/" TG_HOME_STATUS, run);
    }
    read_setting();
    spoof_init(host);
    pthread_t thread;
    if (pthread_create(&thread, NULL, watch, NULL) != 0) {
        TG_LOG(H, TG_ERROR, "cannot start the watcher");
        return 0;
    }
    pthread_detach(thread);
    return 0;
}
