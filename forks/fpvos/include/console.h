// SPDX-License-Identifier: AGPL-3.0-or-later
/*
 * The answers of the boot loader's console. It ends each with its prompt, "] " on a line of its own. A load asks about 47 times,
 * and waiting for TG_LOAD_QUIET_MS of silence after each prompt was most of a second.
 *
 * quick: the answer is whole once the command's own echo is there and after it a new line with nothing but the prompt. Anything
 * else (no echo, another prompt) waits for the silence, as ever: slower, never wrong.
 */
#ifndef ANALOG_CONSOLE_H
#define ANALOG_CONSOLE_H
#include <poll.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include <unistd.h>

typedef struct { unsigned asked, silent; } console_count;      /* answers, and those that waited for the silence */

static inline int console_whole(const char *out, size_t n, const char *echo) {
    const char *const said = echo && *echo ? strstr(out, echo) : NULL;
    return said && (size_t)(said - out) + strlen(echo) + 3 <= n && !memcmp(out + n - 3, "\n] ", 3);
}

/* Reads until the prompt comes back (after the echo of the command), or ms are over. echo NULL: only the silence counts */
static inline int console_read(int fd, char *out, size_t max, int ms, int quiet_ms, const char *echo, console_count *c, uint64_t (*now)(void)) {
    const uint64_t end = now() + (uint64_t)ms * 1000;
    size_t n = 0;
    c->asked++;
    while (now() < end) {
        struct pollfd p = { .fd = fd, .events = POLLIN };
        if (poll(&p, 1, quiet_ms) <= 0) {
            if (n >= 2 && !memcmp(out + n - 2, "] ", 2)) { c->silent++; return 1; }
            continue;
        }
        const ssize_t k = read(fd, out + n, max - 1 - n);
        if (k > 0) n += (size_t)k;
        out[n] = 0;
        if (k > 0 && console_whole(out, n, echo)) return 1;
        if (n > max - 256) { memmove(out, out + n - 256, 256); n = 256; }
        out[n] = 0;
    }
    return 0;
}
#endif
