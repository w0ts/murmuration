/*
 * The bypass key at power-on: used at all, and still in use some seconds later?
 *
 * EVIOCGKEY reads the held state, but under enforcing dji_services may only use
 * EVIOCGVERSION/EVIOCGNAME on these nodes (labeled `device`, an ioctl allowlist), and they have no
 * autorepeat (EV=3). So any event of the key counts too: a tap, or the release of a key that was held
 * since power-on; and "still in use" is a press without its release, or taps that go on.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef BYPASS_H
#define BYPASS_H

#include <dirent.h>
#include <fcntl.h>
#include <limits.h>
#include <linux/input.h>
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <unistd.h>

#include "tgc.h"

#define BYPASS_DEVS 16
#define BYPASS_TAP_GAP_MS 1000     /* no tap for this long: it is over */
#define BYPASS_BITS (sizeof(long) * 8)

typedef struct {
    int fd, readable;              /* readable: EVIOCGKEY works; tried once, so a denial is logged once */
    int down;
} bypass_dev;

/* The key's state on one device now; 1 when it was used since the last look. */
static int bypass_look(bypass_dev *d, int code) {
    unsigned long state[(KEY_MAX + BYPASS_BITS) / BYPASS_BITS];
    struct input_event ev;
    int used = 0;
    while (read(d->fd, &ev, sizeof ev) == (ssize_t)sizeof ev)
        if (ev.type == EV_KEY && ev.code == code) { used = 1; d->down = ev.value != 0; }
    if (!d->readable) return used;
    memset(state, 0, sizeof state);
    if (ioctl(d->fd, EVIOCGKEY(sizeof state), state) < 0) { d->readable = 0; return used; }
    d->down = (int)((state[(size_t)code / BYPASS_BITS] >> ((size_t)code % BYPASS_BITS)) & 1);
    return used || d->down;
}

static int bypass_open(const char *input_dir, bypass_dev *dev) {
    int n = 0;
    DIR *d = opendir(input_dir);
    if (!d) return -1;
    struct dirent *e;
    while (n < BYPASS_DEVS && (e = readdir(d))) {
        if (strncmp(e->d_name, "event", 5) != 0) continue;
        char p[PATH_MAX];
        snprintf(p, sizeof p, "%s/%s", input_dir, e->d_name);
        int fd = open(p, O_RDONLY | O_CLOEXEC | O_NONBLOCK);
        if (fd >= 0) dev[n++] = (bypass_dev){ .fd = fd, .readable = 1 };
    }
    closedir(d);
    return n;
}

/* 0: not used within window_ms. 1: used. 2: used, and still held or tapped still_ms after the first
 * use (0: not asked, the first use ends it). */
static int bypass_watch(const char *input_dir, int code, long window_ms, long still_ms) {
    bypass_dev dev[BYPASS_DEVS];
    const int n = bypass_open(input_dir, dev);
    if (n < 0) return 0;
    int64_t start = tgc_mono_ms(), first = -1, last = 0;
    int r;
    for (;;) {
        int used = 0, down = 0;
        for (int i = 0; i < n; i++) { used |= bypass_look(&dev[i], code); down |= dev[i].down; }
        int64_t now = tgc_mono_ms();
        if (used || down) last = now;
        if (used && first < 0) first = now;
        r = first >= 0;
        if (first < 0 ? now - start >= window_ms : still_ms <= 0 || now - last >= BYPASS_TAP_GAP_MS) break;
        if (first >= 0 && now - first >= still_ms) { r = 2; break; }
        tgc_sleep_ms(50);
    }
    for (int i = 0; i < n; i++) close(dev[i].fd);
    return r;
}

#endif
