/* SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "screen.h"

#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <unistd.h>

#include "tg_contract.h"

enum { TRY_MS = 20, TRIES = 50 };       /* a second: a receiver that was just stopped lets go of it */

static int g_fd = -1;
static char g_path[256], g_answer[256];

static int still_named(int fd) {        /* core.display removes a file that nobody holds: it may have been this one */
    struct stat a, b;
    return fstat(fd, &a) == 0 && stat(g_path, &b) == 0 && a.st_dev == b.st_dev && a.st_ino == b.st_ino;
}

static int lock_it(void) {
    for (int i = 0; i < TRIES; i++) {
        const int fd = open(g_path, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
        if (fd < 0) return -1;
        if (flock(fd, LOCK_EX | LOCK_NB) == 0 && still_named(fd)) return fd;
        close(fd);
        usleep(TRY_MS * 1000);
    }
    return -1;
}

static void on_crash(int sig) {
    unlink(g_path);
    signal(sig, SIG_DFL);
    raise(sig);
}

int screen_take(const char **why) {
    static const int CRASHES[] = { SIGSEGV, SIGBUS, SIGABRT, SIGILL, SIGFPE };
    const char *root = getenv("TG_RUN_ROOT");
    char line[96];
    if (!root || !*root) root = TG_PATH_RUN;
    snprintf(g_path, sizeof g_path, "%s/%s", root, TG_FILE_GUI_HIDE);
    snprintf(g_answer, sizeof g_answer, "%s/%s", root, TG_FILE_GUI_HIDDEN);
    *why = "Another program shows a picture";
    if ((g_fd = lock_it()) < 0) return -1;
    for (size_t i = 0; i < sizeof CRASHES / sizeof *CRASHES; i++) signal(CRASHES[i], on_crash);
    /* DJI's UI stays visible: Home's bar is drawn by it. The buttons are Home's.
     * "player": DJI's own signs go meanwhile (preload/clean.h) */
    const int n = snprintf(line, sizeof line, "%d alpha=255 player keys=%d,%d,%d,%d,%d,%d\n", (int)getpid(), TG_KEY_UP_CODE, TG_KEY_DOWN_CODE, TG_KEY_LEFT_CODE,
                           TG_KEY_RIGHT_CODE, TG_KEY_OK_CODE, TG_KEY_BACK_CODE);
    *why = "The screen does not answer";
    if (ftruncate(g_fd, 0) == 0 && pwrite(g_fd, line, (size_t)n, 0) == n)
        for (int i = 0; i < TRIES; i++) {
            if (access(g_answer, F_OK) == 0) return 0;
            usleep(TRY_MS * 1000);
        }
    screen_give_back();
    return -1;
}

void screen_give_back(void) {
    if (g_fd < 0) return;
    unlink(g_path);
    close(g_fd);
    g_fd = -1;
    for (int i = 0; i < TRIES / 2 && access(g_answer, F_OK) == 0; i++) usleep(TRY_MS * 1000);
}
