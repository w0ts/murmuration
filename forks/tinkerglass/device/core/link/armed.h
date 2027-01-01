// SPDX-License-Identifier: AGPL-3.0-or-later
/* Is a drone surely armed? Then a computer neither installs nor reloads: both end the receiver. Only words that count in Home count here
 * (rust/home: armed.rs, radio_wish.rs, link.rs), and none that is older: ELRS Backpack's, fpvOS's own, DJI's. Not known is not armed.
 * Stop, start, switch, revert and rollback never ask: they lead back after a failed start. Nor is anything refused while no session runs:
 * there is no receiver to end then, and a way back that has stopped it (base/back.mts) must not end half way. */
#pragma once
#include "link_internal.h"
#include "tg_dji.h"

/* The clock of ELRS Backpack's word (mods/backpack/src/clock.c) and of fpvOS's, which Home writes (rust/ui/src/tg.rs). It stands still
 * while the goggles sleep; that of DJI's word goes on (sdk/tg_dji.h), and so does tgc_mono_ms() */
static inline int64_t armed_awake_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

/* The value of the line `key`=; 0 when there is none */
static inline int armed_line(const char *text, const char *key, char *out, size_t n) {
    const size_t k = strlen(key);
    for (const char *l = text; l && *l; l = strchr(l, '\n') ? strchr(l, '\n') + 1 : NULL)
        if (!strncmp(l, key, k) && l[k] == '=') return snprintf(out, n, "%.*s", (int)strcspn(l + k + 1, "\n"), l + k + 1) > 0;
    return 0;
}

/* 1 or 0 as this file of the radio's says, -1: nothing that counts. It has to be of this start, or of `source`.
 * `now_ms`: its writer's clock */
static inline int armed_says(const char *file, const char *source, int old_ms, int64_t (*now_ms)(void)) {
    char p[TGC_PATH_MAX], text[1024], is[64], of[64] = "";
    if (tgc_read(tgc_join(p, sizeof p, TG_PATH_RUN "/radio", file), text, sizeof text) <= 0) return -1;
    if (source) snprintf(of, sizeof of, "%s", source);
    else if (tgc_read(tgc_path(p, sizeof p, "/proc/sys/kernel/random/boot_id"), of, sizeof of) <= 0) return -1;
    of[strcspn(of, "\n")] = 0;
    if (!armed_line(text, source ? "source" : "boot", is, sizeof is) || strcmp(is, of)) return -1;
    if (armed_line(text, "pid", is, sizeof is) && (atoi(is) <= 0 || (kill(atoi(is), 0) < 0 && errno == ESRCH))) return -1;
    const long long age = armed_line(text, "at", is, sizeof is) ? now_ms() - atoll(is) : old_ms;
    if (age < -1000 || age >= old_ms || !armed_line(text, "armed", is, sizeof is)) return -1;
    return !strcmp(is, "1") ? 1 : !strcmp(is, "0") ? 0 : -1;
}

/* 1: refused, and nothing was done. fpvOS speaks of the very drone that it receives: its "disarmed" stands, whatever the radio has */
static inline int refused_armed(response *r) {
    if (!tgc_session_running()) return 0;
    const int own = armed_says("status", "fpvos", 5000, armed_awake_ms);
    if (own != 1 && armed_says("dji", NULL, TG_DJI_OLD_MS, tg_dji_now_ms) != 1 &&
        (own == 0 || armed_says("backpack.arm", NULL, 10000, armed_awake_ms) != 1)) return 0;
    set_msg(r, tinkerglass_control_v1_Code_CODE_BUSY, "Drone armed");
    lg('W', "refused: drone armed");
    return 1;
}
