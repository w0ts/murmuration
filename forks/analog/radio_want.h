/*
 * radio_want.h — the one file that says which receiver may have the goggles' radio.
 *
 * Only the home screen writes run/radio/want. Every receiver mod (our forks of Analog, Raven, fpvOS and OpenOFDM)
 * reads it and does nothing else on its own:
 *
 *   it names me                    run, on that channel
 *   it names somebody else, none   stop, give the radio back to DJI's firmware, release the lock
 *   it is not whole                the last whole one stands (radio_wanted_now). Without one: start nothing, stop nothing
 *
 * Whole: all lines below, of this power-on (the boot id), seq not 0. No file, one that cannot be read or is cut short, and one from
 * before the last restart are not whole: after a power-on nothing runs until the home screen asks for it. Nobody stops a receiver
 * by taking the file away.
 *
 *   boot=<boot id>  seq=<n>  source=<name>  up=<0|1>  channel=<label>  mhz=<n>       one per line
 *
 * up=1: that receiver has been seen running. It is not started again for this request, also not by a UI that has just
 * been started anew and remembers nothing.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef RADIO_WANT_H
#define RADIO_WANT_H

#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define RADIO_WANT_FILE "run/radio/want"    /* under /data/tinkerglass */
#ifndef RADIO_BOOT_ID
#define RADIO_BOOT_ID   "/proc/sys/kernel/random/boot_id"
#endif
#define RADIO_LEFT_FILE "run/radio/left"    /* a receiver writes its name here when it ends because the user said so to it or to
                                             * DJI's menus. One that ends without that has crashed */
#define RADIO_WHY_FILE  "run/radio/why"     /* why it cannot start or go on: seq=<of the request> source=<name> why=<for the screen> */
#define RADIO_WHY_MAX   80
#define RADIO_SCAN      "scan"              /* the channel's name when the receiver is to listen on all of them (run/radio/levels) */
#define RADIO_PROBE     "probe"             /* listen for the paired aircraft only, say so in run/radio/seen, and end */
#define RADIO_FLYING_FILE "run/radio/flying" /* there while an aircraft on DJI's own link is armed */
#define RADIO_NONE      "none"              /* the source's name when DJI's firmware is to have the radio */

typedef struct {
    unsigned seq;                           /* grows with each request, so the same one twice is seen */
    char source[24], channel[16];
    int mhz, up;
} radio_want;

/* A small file as text. Its length, or -1 (missing, unreadable, or too long to be ours). */
static inline long radio_read(const char *path, char *out, size_t cap) {
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return -1;
    const ssize_t n = read(fd, out, cap);
    close(fd);
    if (n < 0 || (size_t)n >= cap) return -1;
    out[n] = 0;
    return (long)n;
}

/* One value of a key=value text: 1, or 0 when the key is missing or its value does not fit. */
static inline int radio_field(const char *text, const char *key, char *out, size_t cap) {
    const size_t k = strlen(key);
    for (const char *p = text; p && *p; p = strchr(p, '\n') ? strchr(p, '\n') + 1 : NULL) {
        if (strncmp(p, key, k) != 0 || p[k] != '=') continue;
        const size_t n = strcspn(p + k + 1, "\n");
        if (n >= cap) return 0;
        memcpy(out, p + k + 1, n);
        out[n] = 0;
        return 1;
    }
    return 0;
}

/* What is wanted now; "none" for everything that is not a whole request of this boot. */
static inline radio_want radio_want_parse(const char *text, const char *boot) {
    const radio_want none = { .source = RADIO_NONE };
    radio_want w = none;
    char b[64], n[16];
    if (!boot[0] || !radio_field(text, "boot", b, sizeof b) || strcmp(b, boot) != 0) return none;
    if (!radio_field(text, "source", w.source, sizeof w.source) || !w.source[0]) return none;
    if (!radio_field(text, "seq", n, sizeof n)) return none;
    w.seq = (unsigned)strtoul(n, NULL, 10);
    if (!radio_field(text, "up", n, sizeof n)) return none;
    w.up = n[0] != '0';
    if (!radio_field(text, "channel", w.channel, sizeof w.channel)) return none;
    const char *const last = strstr(text, "\nmhz=");
    if (!last || !strchr(last + 1, '\n') || !radio_field(text, "mhz", n, sizeof n)) return none;       /* the last line: a file cut short has none */
    w.mhz = atoi(n);
    return w;
}

/* The boot id without its newline; empty when it cannot be read (then nothing is wanted). */
static inline void radio_boot_id(const char *path, char *out, size_t cap) {
    if (radio_read(path, out, cap) < 0) out[0] = 0;
    out[strcspn(out, "\n")] = 0;
}

static inline radio_want radio_want_load(const char *path, const char *boot) {
    char text[512];
    return radio_want_parse(radio_read(path, text, sizeof text) > 0 ? text : "", boot);
}

/* Whole or not at all. 0, or -1 (then the request before it stands). */
static inline int radio_want_store(const char *path, const char *boot, const radio_want *w) {
    char text[512], tmp[512];
    const int n = snprintf(text, sizeof text, "boot=%s\nseq=%u\nsource=%s\nup=%d\nchannel=%s\nmhz=%d\n",
                           boot, w->seq, w->source, w->up, w->channel, w->mhz);
    if (n <= 0 || (size_t)n >= sizeof text || snprintf(tmp, sizeof tmp, "%s.tmp", path) >= (int)sizeof tmp) return -1;
    const int fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    if (fd < 0) return -1;
    const int whole = write(fd, text, (size_t)n) == n;
    if (close(fd) == 0 && whole && rename(tmp, path) == 0) return 0;
    (void)unlink(tmp);
    return -1;
}

#endif /* RADIO_WANT_H */
