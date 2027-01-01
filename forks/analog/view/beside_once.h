/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * beside_once.h: scan_beside=0 leaves Analog's settings, once. Only our own bench has ever written it, before the scan beside the picture was
 * on as delivered, and nobody sees the setting: whoever has it there would never get the scan. A 0 that is written later stays: it is
 * the way back. The mark beside the settings says that it was done.
 */
#ifndef TG_ANALOG_BESIDE_ONCE_H
#define TG_ANALOG_BESIDE_ONCE_H
#include "../files_lock.h"

#define BESIDE_ONCE "scan_beside.once"
#define BESIDE_LINE "scan_beside=0"

/* The text without these lines: how long it is then */
static inline size_t beside_drop(char *t, size_t n)
{
    size_t used = 0;
    for (size_t i = 0; i < n;) {
        const char *const nl = memchr(t + i, '\n', n - i);
        const size_t whole = nl ? (size_t)(nl - (t + i)) + 1 : n - i;
        const size_t len = whole - (nl != NULL) - (nl && whole > 1 && nl[-1] == '\r');
        if (len != sizeof BESIDE_LINE - 1 || memcmp(t + i, BESIDE_LINE, len)) { memmove(t + used, t + i, whole); used += whole; }
        i += whole;
    }
    return used;
}

/* config: the folder of the settings, with their lock (tgc_cfg_set). 1: it was there and is gone, 0: nothing to do, -1: not done, again at the next start */
static inline int beside_once(const char *config, const char *conf)
{
    char mark[320], path[320], lock[320], t[8192];
    snprintf(mark, sizeof mark, "%s/" BESIDE_ONCE, config);
    snprintf(path, sizeof path, "%s/%s", config, conf);
    snprintf(lock, sizeof lock, "%s/.lock", config);
    if (access(mark, F_OK) == 0) return 0;
    const int fd = open(lock, O_RDONLY | O_CREAT | O_CLOEXEC, 0644);
    if (fd < 0) return -1;
    int held = 0, rc = -1;
    for (int i = 0; i < 50 && !(held = flock(fd, LOCK_EX | LOCK_NB) == 0); i++) usleep(10000);
    if (held) {
        FILE *const f = fopen(path, "re");
        if (f) {
            const size_t n = fread(t, 1, sizeof t, f);
            const int whole = !ferror(f) && n < sizeof t;
            fclose(f);
            const size_t left = whole ? beside_drop(t, n) : 0;
            if (whole) rc = left == n ? 0 : files_replace(path, t, left) == 0 ? 1 : -1;
        } else if (errno == ENOENT) rc = 0;
        if (rc >= 0 && files_replace(mark, "", 0) != 0) rc = -1;
    }
    close(fd);
    return rc;
}
#endif
