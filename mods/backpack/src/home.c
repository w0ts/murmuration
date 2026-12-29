// SPDX-License-Identifier: AGPL-3.0-or-later
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>

#include "home.h"

#define FRESH_MS 1500           /* the link's word comes every 240 ms */
#define STEADY_MS 3000
#define ANOTHER_MS 10000
#define ELEMENT 32               /* in the frame: the vendor element (espnow.c) */
#define CALL 29                 /* "TG", then what the sender signed */

static unsigned g_calls;
unsigned home_calls(void) { return g_calls; }

static struct sockaddr_un g_to = { .sun_family = AF_UNIX };

void home_start(const char *run) { snprintf(g_to.sun_path, sizeof g_to.sun_path, "%s/../home/drone.sock", run); }

static void tell(const void *what, size_t n) {
    const int fd = socket(AF_UNIX, SOCK_DGRAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0);
    if (fd < 0) return;
    /* nobody there: Home offers nothing now. Full: the next one says the same */
    if (sendto(fd, what, n, MSG_NOSIGNAL, (const struct sockaddr *)&g_to, sizeof g_to) < 0) { /* not kept for later */ }
    close(fd);
}

void link_take(link_t_ *l, int quality, long long now) {
    l->heard = now;
    if (quality == 0) { l->none = 1; return; }
    const int before = l->linked != 0;
    if (!before || now - l->linked >= ANOTHER_MS) l->number++;
    if (!before || l->none || now - l->linked > FRESH_MS) l->since = now;
    l->linked = now;
    l->none = 0;
}

int link_now(const link_t_ *l, long long now) {
    if (!l->heard || now - l->heard > FRESH_MS) return LINK_UNKNOWN;
    if (l->none) return LINK_OFF;
    return now - l->since >= STEADY_MS ? LINK_ON : LINK_UNKNOWN;
}

void home_link(const link_t_ *l, long long now) {
    char text[32];
    const int state = link_now(l, now);
    const int n = state == LINK_ON ? snprintf(text, sizeof text, "elrs on %u", l->number)
                                   : snprintf(text, sizeof text, state == LINK_OFF ? "elrs off" : "elrs unknown");
    tell(text, (size_t)n);
}

int home_frame(const uint8_t *f) {
    static const uint8_t everyone[6] = { 0xff, 0xff, 0xff, 0xff, 0xff, 0xff }, vendor[] = { 0xdd, 5 + CALL, 0x18, 0xfe, 0x34, 4 };
    const uint8_t *e = f + ELEMENT, *call = e + 7;
    if (f[0] != 0xd0 || memcmp(f + 4, everyone, 6) || memcmp(e, vendor, sizeof vendor) || memcmp(call, "TG", 2)) return 0;
    g_calls++;
    tell(call, CALL);
    return 1;
}

void home_take(const uint8_t *frame) { home_frame(frame); }
