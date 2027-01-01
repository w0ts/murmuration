/*
 * fpvos_session_heat.h: the session when the goggles were too hot to transmit. Part of fpvos_session.c, which includes it once and has only the calls.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_SESSION_HEAT_H
#define FPVOS_SESSION_HEAT_H

#ifndef FPVOS_SOC_DIR
#define FPVOS_SOC_DIR TG_PATH_SOC_MONITOR
#endif
#ifndef FPVOS_BOOT_ID
#define FPVOS_BOOT_ID "/proc/sys/kernel/random/boot_id"
#endif
#define COOL_MS 5000 /* the radio's own sensors are only looked at with our program on it: not again at once */

static int heat_line(const char *path, char *out, size_t cap) {
    out[0] = 0;
    FILE *f = fopen(path, "re");
    if (!f) return 0;
    const int got = fgets(out, (int)cap, f) != NULL;
    fclose(f);
    out[got ? strcspn(out, "\r\n") : 0u] = 0;
    return out[0] != 0;
}

/* Kept for who comes after this session too: who leaves fpvOS and chooses it again has not cooled the goggles */
static int hot_noted(void) {
    char path[320], boot[64], text[64];
    return heat_line(FPVOS_BOOT_ID, boot, sizeof boot) && fpvos_run_file(path, sizeof path, TG_FPVOS_HOT_FILE) == 0 && heat_line(path, text, sizeof text) &&
           !strcmp(text, boot);
}
int fpvos_was_hot(void) { return getenv(FPVOS_WAS_HOT_ENV) != NULL || hot_noted(); }

int fpvos_hot_note(int hot) {
    char path[320], next[330], boot[64];
    if (fpvos_run_file(path, sizeof path, TG_FPVOS_HOT_FILE) != 0) return -1;
    if (!hot) return unlink(path) == 0 || errno == ENOENT ? 0 : -1;
    snprintf(next, sizeof next, "%s.new", path);
    FILE *f = heat_line(FPVOS_BOOT_ID, boot, sizeof boot) ? fopen(next, "we") : NULL;
    if (f) {
        const int put = fputs(boot, f) >= 0;
        if (fclose(f) == 0 && put && rename(next, path) == 0) return 0;
        (void)unlink(next);
    }
    printf("session: the heat is not noted for the next receiver\n");
    return -1;
}

/* A receiver ended for heat, and none has transmitted since: kept over all that can end the ones after it (a radio that did not start, a crash).
 * Only a link proves that the radio core let one send again; the receiver takes the note back when it sees that. `hot`: the last answer, for a note
 * that cannot be kept */
static int hot_since(int hot, int code) {
    static int unkept;
    const int was = hot_noted() || (hot && unkept);
    hot = code == FPVOS_END_HOT || (was && code != FPVOS_END_LOST && code != FPVOS_END_NO_MODE);
    if (hot != hot_noted()) unkept = fpvos_hot_note(hot) != 0;
    return hot;
}

/* No receiver as long as the goggles are too hot for one. `was`: the last one ended for that. `hot`: hot_since() */
static void cool_wait(int was, int hot) {
    const int64_t t0 = mono_ms();
    int told = 0;
    while (!g_stop && (fpvos_soc_stops(fpvos_soc_hottest(FPVOS_SOC_DIR), 0) || (was && mono_ms() - t0 < COOL_MS))) {
        if (!told++) printf("session: waiting for the goggles to cool down\n");
        fpvos_session_status("amber", "Goggles: high temperature", "Waiting", "Too hot", -1);
        fpvos_keep_turn(POLL_MS);
        if (left()) g_stop = 1;
    }
    if (hot) (void)setenv(FPVOS_WAS_HOT_ENV, "1", 1); /* for the next receiver; the storing thread reads no variable */
    else (void)unsetenv(FPVOS_WAS_HOT_ENV);
}

#endif /* FPVOS_SESSION_HEAT_H */
