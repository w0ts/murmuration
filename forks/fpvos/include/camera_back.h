/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* camera_back.h: Back while DJI's camera view has the screen. The lease claims the key then (video_out.c), so neither DJI's UI nor the
 * home screen gets it; here it is read, as OpenOFDM's viewer does. Not ours while a popup or DJI's own menu is in front. */
#ifndef CAMERA_BACK_H
#define CAMERA_BACK_H
#include <fcntl.h>
#include <linux/input.h>
#include <stdio.h>
#include <sys/file.h>
#include <unistd.h>

#include "tg_contract.h"

#ifndef CAMERA_BACK_DEV
#define CAMERA_BACK_DEV "/dev/input/" TG_KEY_BACK_DEV
#endif

/* run: core.display's folder ($TG_RUN_ROOT) */
static inline int camera_back_taken(const char *run) {
    char p[300];
    snprintf(p, sizeof p, "%.200s/%s", run, TG_FILE_UI_BUSY);
    if (access(p, F_OK) == 0) return 1;
    snprintf(p, sizeof p, "%.200s/%s", run, TG_FILE_POPUP_LOCK);
    const int fd = open(p, O_RDWR | O_CLOEXEC);
    if (fd < 0) return 0;
    const int held = flock(fd, LOCK_SH | LOCK_NB) != 0;
    close(fd);
    return held;
}

/* Each round: on, the view has the screen. *fd is -1 at first. 1: Back was pressed since the last round */
static inline int camera_back(int *fd, int on, const char *run) {
    if (!on) {
        if (*fd >= 0) close(*fd);
        *fd = -1;
        return 0;
    }
    if (*fd < 0 && (*fd = open(CAMERA_BACK_DEV, O_RDONLY | O_NONBLOCK | O_CLOEXEC)) < 0) return 0;
    struct input_event e[16];
    int pressed = 0;
    for (ssize_t n; (n = read(*fd, e, sizeof e)) > 0;)
        for (size_t i = 0; i < (size_t)n / sizeof e[0]; i++) pressed |= e[i].type == EV_KEY && e[i].code == TG_KEY_BACK_CODE && e[i].value == 1;
    return pressed && !camera_back_taken(run);
}

#endif
