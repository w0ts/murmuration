// SPDX-License-Identifier: AGPL-3.0-or-later
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "camera.h"
#include <errno.h>
#include <fcntl.h>
#include <linux/input.h>
#include <poll.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include "camera_view.h"
#include "quickkey.h"
#include "tg_contract.h"

#define LOOK_MS 50

static struct {
    pthread_t th;
    int on, quit;                       /* quit, wants, is: atomic */
    int wants, is;
    char want[300], ack[300], close[300];
} V;

int camera_wants(void) { return __atomic_load_n(&V.wants, __ATOMIC_ACQUIRE); }
void camera_is(int answer) { __atomic_store_n(&V.is, answer, __ATOMIC_RELEASE); }
int camera_answer(void) { return __atomic_load_n(&V.is, __ATOMIC_ACQUIRE); }

/* BACK while the view has the screen: the UI closes it, as a tap would. The lease claims the key then (screen.c) */
static void keys(int fd) {
    struct input_event ev[16];
    const ssize_t n = read(fd, ev, sizeof ev);
    for (ssize_t i = 0; i < n / (ssize_t)sizeof ev[0]; i++) {
        if (ev[i].type != EV_KEY || ev[i].code != TG_KEY_BACK_CODE || ev[i].value != 1) continue;
        if (camera_answer() <= 0 || buttons_taken()) continue;
        const int r = cv_write(V.close, 1);
        fprintf(stderr, "camera view: BACK, it is asked to close%s\n", r == 0 ? "" : " (the request cannot be written)");
    }
}

static void *watch(void *arg) {
    (void)arg;
    char dev[64];
    snprintf(dev, sizeof dev, "/dev/input/%s", TG_KEY_BACK_DEV);
    int fd = open(dev, O_RDONLY | O_NONBLOCK | O_CLOEXEC);
    if (fd < 0) fprintf(stderr, "camera view: %s: %s, only a double tap closes it\n", dev, strerror(errno));
    int said = 0, first = 1;            /* what the file says */
    while (!__atomic_load_n(&V.quit, __ATOMIC_ACQUIRE)) {
        __atomic_store_n(&V.wants, cv_read(V.want), __ATOMIC_RELEASE);
        const int is = camera_answer();
        if ((first || is != said) && cv_write(V.ack, is) == 0) { said = is; first = 0; }
        struct pollfd p = { fd, POLLIN, 0 };        /* (a negative one is not looked at) */
        if (poll(&p, 1, LOOK_MS) <= 0) continue;
        if (p.revents & POLLIN) keys(fd);
        if (p.revents & (POLLERR | POLLHUP | POLLNVAL)) { close(fd); fd = -1; }
    }
    if (fd >= 0) close(fd);
    return NULL;
}

void camera_start(const char *status) {
    const char *e = status ? strrchr(status, '/') : NULL;
    if (!e || V.on) return;
    const int dir = (int)(e + 1 - status);
    snprintf(V.want, sizeof V.want, "%.*s" CAMVIEW_FILE, dir, status);
    snprintf(V.ack, sizeof V.ack, "%.*s" CAMVIEW_ACK, dir, status);
    snprintf(V.close, sizeof V.close, "%.*s" CAMVIEW_CLOSE, dir, status);
    V.wants = cv_read(V.want);          /* the first look is not the thread's: screen_open() asks at once */
    V.on = pthread_create(&V.th, NULL, watch, NULL) == 0;
    if (!V.on) { V.wants = 0; fprintf(stderr, "camera view: no thread, it stays closed\n"); }
}

void camera_stop(void) {
    if (!V.on) return;
    __atomic_store_n(&V.quit, 1, __ATOMIC_RELEASE);
    pthread_join(V.th, NULL);
    V.on = 0;
}
