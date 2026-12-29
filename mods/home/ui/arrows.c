/* SPDX-License-Identifier: AGPL-3.0-or-later */
#include "arrows.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "tg_ui.h"

int arrows_claimed(const char *lease, int code) {
    const char *k = strstr(lease, "keys=");
    if (!k) return 0;
    for (char *p = (char *)k + 5; *p >= '0' && *p <= '9'; p += *p == ',') if (strtol(p, &p, 10) == code) return 1;
    return 0;
}

#ifdef TG_HOST          /* the simulator: the name of a key in <root>/press (sim/run.sh, PUSH_UP) */

static int pressed(void) {
    static const struct { const char *name; int key; } NAMES[] = { { "UP", TG_UI_UP }, { "DOWN", TG_UI_DOWN }, { "RIGHT", TG_UI_RIGHT } };
    char p[400], name[16] = "";
    const char *root = getenv("HOME_ROOT");
    snprintf(p, sizeof p, "%s/press", root ? root : "");
    FILE *f = fopen(p, "r");
    if (!f) return TG_UI_NONE;
    if (fscanf(f, "%15s", name) != 1) name[0] = 0;
    fclose(f);
    (void)unlink(p);
    for (size_t i = 0; i < sizeof NAMES / sizeof *NAMES; i++) if (!strcmp(NAMES[i].name, name)) return NAMES[i].key;
    return TG_UI_NONE;
}
void arrows_forget(void) { (void)pressed(); }
int arrows_wait(int ms) {
    const int k = pressed();
    if (k == TG_UI_NONE) usleep((useconds_t)ms * 1000);
    return k;
}

#else

#include <errno.h>
#include <fcntl.h>
#include <linux/input.h>
#include <poll.h>
#include <sys/ioctl.h>

#include "lease.h"
#include "tg_contract.h"
#include "tgc.h"

enum { AGAIN_MS = 2000 /* a device that cannot be opened is tried again then */, DEVICES = 16 };

static int g_fd = -1;               /* stays open: closing one takes the kernel 0.2 s */
static int g_forget;

static const struct { int code, key; } KEYS[] = { { TG_KEY_UP_CODE, TG_UI_UP }, { TG_KEY_DOWN_CODE, TG_UI_DOWN }, { TG_KEY_RIGHT_CODE, TG_UI_RIGHT } };

static int device_open(void) {
    static int64_t next;
    char p[64], name[64];
    if (g_fd >= 0) return 1;
    if (tgc_mono_ms() < next) return 0;
    next = tgc_mono_ms() + AGAIN_MS;
    for (int i = 0; i < DEVICES && g_fd < 0; i++) {     /* by its name: a restart of DJI's UI gives it another number */
        snprintf(p, sizeof p, "%s/event%d", TG_PATH_INPUT_DIR, i);
        const int fd = open(p, O_RDONLY | O_NONBLOCK | O_CLOEXEC);
        memset(name, 0, sizeof name);
        if (fd >= 0 && ioctl(fd, EVIOCGNAME(sizeof name - 1), name) > 0 && !strcmp(name, "omc_keys")) g_fd = fd;
        else if (fd >= 0) close(fd);
    }
    if (g_fd >= 0) return 1;
    snprintf(p, sizeof p, "%s/%s", TG_PATH_INPUT_DIR, TG_KEY_UP_DEV);
    g_fd = open(p, O_RDONLY | O_NONBLOCK | O_CLOEXEC);
    if (g_fd < 0) tgc_log('W', "home", "no arrows over the picture: %s: %s", p, strerror(errno));
    return g_fd >= 0;
}

static int ours(int code) {
    char p[TGC_PATH_MAX], line[160];
    if (access(tgc_join(p, sizeof p, TG_PATH_RUN, TG_FILE_UI_BUSY), F_OK) == 0 || lock_is_held(TG_FILE_POPUP_LOCK) || !lease_is_held()) return 0;
    return lease_read(line, sizeof line) && arrows_claimed(line, code);
}

static int next_key(void) {
    struct input_event ev;
    ssize_t n;
    while ((n = read(g_fd, &ev, sizeof ev)) == (ssize_t)sizeof ev) {
        if (ev.type != EV_KEY || ev.value != 1 || g_forget) continue;
        for (size_t i = 0; i < sizeof KEYS / sizeof *KEYS; i++) if (KEYS[i].code == ev.code && ours(ev.code)) return KEYS[i].key;
    }
    if (n < 0 && errno != EAGAIN && errno != EINTR) { close(g_fd); g_fd = -1; }       /* DJI's UI was started again, and the joystick with it */
    g_forget = 0;
    return TG_UI_NONE;
}

void arrows_forget(void) { g_forget = 1; }

int arrows_wait(int ms) {
    if (!device_open()) { usleep((useconds_t)ms * 1000); return TG_UI_NONE; }
    if (g_forget) (void)next_key();
    struct pollfd p = { g_fd, POLLIN, 0 };
    if (g_fd >= 0 && poll(&p, 1, ms) > 0) {
        if (p.revents & (POLLERR | POLLHUP | POLLNVAL)) { close(g_fd); g_fd = -1; }
        else return next_key();
    }
    return TG_UI_NONE;
}

#endif
