/*
 * DJI's "OTG Wired Connection" setting (Goggles 3 fw 01.00.1600). dji_sys tells the UI once per boot that the setting
 * is available; the UI then enables it and applies the saved value. A session starts the UI after that, so its UI never
 * hears it: the setting stays grey, and one saved as on, which keeps phones from connecting, cannot be turned off.
 *
 * To apply it DJI switches the port off and on (OtgManager setOtgStatus, then dji_sys; measured 2026-12-31: 40 ms after our call the
 * link and ADB were gone, and in one of three loads the computer did not take the goggles again). So it is told only when no cable is
 * there to lose: a phone or a computer that is connected needs no setting. Not either while the port is a host's, with a receiver's
 * stick at it, nor beside an aircraft or a receiver, and once in a session.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef OTGSET_H
#define OTGSET_H

#include <dirent.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include "atstart.h"

#define OTGSET_SYM_INSTANCE "_ZN10OtgManager11getInstanceEv"
#define OTGSET_SYM_STATUS "_ZN10OtgManager15handleOtgStatusE16GLASS_OTG_STATUS"
#define OTGSET_AVAILABLE 0      /* GLASS_OTG_STATUS: the setting can be used */
#define OTGSET_RETRY_MS 1000    /* as dji_sys, while the UI is not ready for it */
#define OTGSET_FILE "display/otg_set"    /* in run/: the session in which the UI took it */
#define OTGSET_APART_MS 15000   /* so long without a break nobody is at the cable: tgd binds USB anew for up to about 10 s with a computer there */
#define OTGSET_PORT "f9100000.usb"      /* the USB-C port's controller; the other one has DJI's own parts */
#define OTGSET_TRIES 60         /* looks for the manager */
#define OTGSET_CALLS 3          /* of DJI's function: that it returns a number is not proven, so its answer may mean nothing */

typedef void *(*otgset_instance_fn)(void);
typedef int (*otgset_status_fn)(void *manager, int status);
typedef struct { int tries, calls, done; long at, apart; } otgset;      /* apart: since when, 0: not */

/* Ours: only in a UI that has every module. In rescue DJI's settings are not to be reached, and nothing more than the menu
 * needs is done there. whole: atstart.h as_whole. */
static inline int otgset_wanted(otgset *s, int whole) {
    if (whole == AS_NO) s->done = 1;
    return whole == AS_YES;
}

/* devices: the kernel's list of what is at the goggles as a host. A root hub counts: it is there only while the port is a host's */
static inline int otgset_is_host(const char *devices) {
    DIR *d = opendir(devices);
    int is = 0;
    for (struct dirent *e; d && !is && (e = readdir(d));) {
        char p[600], to[600];
        snprintf(p, sizeof p, "%s/%s", devices, e->d_name);
        const ssize_t n = readlink(p, to, sizeof to - 1);
        to[n > 0 ? n : 0] = 0;
        is = strstr(to, OTGSET_PORT) != NULL;
    }
    if (d) closedir(d);
    return is;
}

/* state: what the port says of itself, "" when it cannot be read. 1: nobody has been there for OTGSET_APART_MS */
static inline int otgset_apart(otgset *s, long now, const char *state, int host) {
    if (host || strncmp(state, "DISCONNECTED", 12)) s->apart = 0;
    else if (!s->apart) s->apart = now ? now : 1;
    return s->apart && now - s->apart >= OTGSET_APART_MS;
}

/* instance() creates the manager: without dji_sys' message nothing else does. Returns 1 when the UI took the status,
 * -1 when this gives up, else 0. */
static inline int otgset_step(otgset *s, long now, otgset_instance_fn instance, otgset_status_fn status) {
    if (s->done || (s->tries && now - s->at < OTGSET_RETRY_MS)) return 0;
    s->at = now;
    s->tries++;
    void *manager = instance && status ? instance() : NULL;
    if (manager) {
        s->calls++;
        if (status(manager, OTGSET_AVAILABLE) == 0) { s->done = 1; return 1; }
    }
    if (s->calls < OTGSET_CALLS && s->tries < OTGSET_TRIES) return 0;
    s->done = 1;
    return -1;
}

#endif
