/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * owner.h: who may have the bridge, and with it the screen.
 *
 * The goggles' services (AirPlay, PC display) start the bridge themselves, with TG_OWNER=<name>. The name goes into the lock
 * file, below the pid. Such a bridge is never pushed away by another one, and never pushes one away: who comes second ends,
 * and the service says who has the screen (os/plugins/screen/src/guard.rs reads the name).
 *
 * Every other start (tinkerglass' menu, a PC, a shell) asks the service first, by its program:
 *     tinkerglass_plugins pcdisplay --ask <options>
 * The service knows the rules about aircraft and starts the bridge. This one waits for that, because core.link takes the end
 * of the only process with this file for a failed launch.
 *
 * This program belongs to the service: it never shows a picture by itself, also not when nobody answers. Only a build with
 * -DPCDISPLAY_ALONE, for a package without the services, goes on alone, and then WITHOUT the rules about aircraft.
 *
 * OWNER_PAIR: which service it fits. The service refuses another one, and so does the packing (host/core/src/together.ts looks
 * for the text in both programs). Another number whenever one of the two changes what it expects of the other.
 */
#ifndef PCDISPLAY_OWNER_H
#define PCDISPLAY_OWNER_H

#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/wait.h>
#include <poll.h>
#include <unistd.h>

#include "tg_module.h"

#define OWNER_ARGS_MAX 32
#define OWNER_NOBODY 3                  /* its exit status: there is no such service */
/* in the same version as this file, or the module on /data that brings the services (tg_module.h) */
#define OWNER_SERVICES "screencast"
#define OWNER_PLUGINS "bin/tinkerglass_plugins"
#define OWNER_PAIR "tg-pcdisplay-pair=1"          /* os/plugins/pcdisplay/src/lib.rs has the same */

/* A file of the services: next to ours, <version>/mods/pcdisplay/bin/pcdisplay_bridge, or their module's. 0, or -1: not there. */
static int owner_file(char *out, size_t n, const char *name) {
    char self[512];
    ssize_t k = readlink("/proc/self/exe", self, sizeof self - 1);
    if (k <= 0) return -1;
    self[k] = 0;
    for (int up = 0; up < 3; up++) {
        char *slash = strrchr(self, '/');
        if (!slash) return -1;
        *slash = 0;
    }
    int r = snprintf(out, n, "%s/" OWNER_SERVICES "/%s", self, name);
    if (r > 0 && (size_t)r < n && access(out, F_OK) == 0) return 0;
    return access(tg_module_file(out, n, TG_PATH_CURRENT, TG_PATH_RUN, OWNER_SERVICES, name), F_OK) == 0 ? 0 : -1;
}

static void owner_exec(const char *program, int argc, char **argv, const char *log) {
    char *args[OWNER_ARGS_MAX + 4] = { (char *)program, (char *)"pcdisplay", (char *)"--ask" };
    for (int i = 1; i < argc; i++) args[i + 2] = argv[i];
    int fd = open(log, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    if (fd >= 0) dup2(fd, STDERR_FILENO);
    setenv("TG_PAIR", OWNER_PAIR, 1);
    execv(program, args);
    _exit(127);
}

/* Nobody answered. */
static int owner_nobody(void) {
#ifdef PCDISPLAY_ALONE
    return -1;
#else
    fprintf(stderr, "PC display belongs to the services, and they do not answer: not without them\n");
    return 1;
#endif
}

/* The exit status for this process; -1: go on, as the service's own or as a package without it. Before anything is touched
 * or started. */
static int owner_ask(int argc, char **argv, const char *log) {
    char program[600];
    const char *owner = getenv("TG_OWNER");
    if (owner && *owner) return -1;
#ifdef PCDISPLAY_ALONE
    if (!getenv("TG_LAUNCHED_BY")) return -1;
#endif
    if (owner_file(program, sizeof program, OWNER_PLUGINS) < 0) return owner_nobody();
    if (argc > OWNER_ARGS_MAX) return 1;
    pid_t pid = fork();
    if (pid < 0) return 1;
    if (pid == 0) owner_exec(program, argc, argv, log);
    int status;
    while (waitpid(pid, &status, 0) < 0) if (errno != EINTR) return 1;
    if (!WIFEXITED(status)) return 1;
    return WEXITSTATUS(status) == OWNER_NOBODY ? owner_nobody() : WEXITSTATUS(status);
}

static int owner_wait(int fd, int times) {
    for (int i = 0; i < times; i++) {
        if (flock(fd, LOCK_EX | LOCK_NB) == 0) return 1;
        poll(NULL, 0, 100);
    }
    return 0;
}

/* Is it a bridge? The number in the file may be of one that ended long ago, and belong to anybody by now. */
static int owner_is_bridge(pid_t pid) {
    char at[32], its[512], own[512];
    snprintf(at, sizeof at, "/proc/%d/exe", (int)pid);
    ssize_t a = readlink(at, its, sizeof its - 1), b = readlink("/proc/self/exe", own, sizeof own - 1);
    if (pid <= 1 || pid == getpid() || a <= 0 || b <= 0) return 0;
    its[a] = own[b] = 0;
    its[strcspn(its, " ")] = 0;         /* " (deleted)": an older version's */
    const char *x = strrchr(its, '/'), *y = strrchr(own, '/');
    return x && y && !strcmp(x, y);
}

/* Another bridge has the lock. 1: it is ours now. */
static int owner_push(int fd, const char *owner) {
    char text[96] = {0};
    (void)!pread(fd, text, sizeof text - 1, 0);
    pid_t old = (pid_t)atoi(text);
    const char *line = strchr(text, '\n');
    if (owner || (line && line[1])) {
        /* it may just be on its way out */
        if (owner_wait(fd, 20)) return 1;
        const int named = line && line[1];
        fprintf(stderr, "the screen belongs to %.*s (pid %d)\n", named ? (int)strcspn(line + 1, "\n") : 14, named ? line + 1 : "another bridge", (int)old);
        return 0;
    }
    /* it has the lock, but may not have said who it is yet */
    for (int i = 0; i < 20 && !owner_is_bridge(old); i++) {
        if (owner_wait(fd, 1)) return 1;
        memset(text, 0, sizeof text);
        (void)!pread(fd, text, sizeof text - 1, 0);
        if ((line = strchr(text, '\n')) && line[1]) return 0;     /* a service's */
        old = (pid_t)atoi(text);
    }
    if (!owner_is_bridge(old)) return 0;
    fprintf(stderr, "another bridge (pid %d) is running: asking it to exit\n", (int)old);
    kill(old, SIGTERM);
    if (owner_wait(fd, 50)) return 1;
    if (!owner_is_bridge(old)) return owner_wait(fd, 1);
    kill(old, SIGKILL);                 /* its hub subscription ends with its socket */
    return owner_wait(fd, 30);
}

/* Takes the lock and says whose it is. 1: from another bridge, 0: it was free, -1: it stays with the other one. */
static int owner_lock(int fd) {
    const char *owner = getenv("TG_OWNER");
    if (owner && !*owner) owner = NULL;
    int pushed = 0;
    if (flock(fd, LOCK_EX | LOCK_NB) < 0) {
        if (!owner_push(fd, owner)) return -1;
        pushed = 1;
    }
    (void)!ftruncate(fd, 0);            /* nobody reads the number of the one before */
    char text[96];
    int n = owner ? snprintf(text, sizeof text, "%d\n%.60s\n", (int)getpid(), owner)
                  : snprintf(text, sizeof text, "%d\n", (int)getpid());
    (void)!pwrite(fd, text, (size_t)n, 0);
    return pushed;
}

#endif
