/*
 * radio_listener.h: a program of Home that only listens (not in this source) takes our lock and our note, so that restore_step() gives DJI's
 * radio back should it be killed. It is no session: DJI's interface, its camera view and the home screen's wish are none of its business.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef TG_RADIO_LISTENER_H
#define TG_RADIO_LISTENER_H

#include <dirent.h>

#include "fpvos_session.h"
#include "radio_obey.h"

#define RADIO_LISTENER      "tg_listen"
#define RADIO_LISTENER_FILE "listener"  /* in run/fpvos, this boot's id and our process: this part knows it. Without that it does not start */

/* The program's name as it was started, without its folder: nothing that only has it in its path or its options */
static inline int radio_listener_named(int pid) {
    char path[48], cmd[300];
    snprintf(path, sizeof path, "/proc/%d/cmdline", pid);
    if (radio_read(path, cmd, sizeof cmd) <= 0) return 0;
    const char *slash = strrchr(cmd, '/');
    return !strcmp(slash ? slash + 1 : cmd, RADIO_LISTENER);
}

/* It holds the lock through a file it has open. /proc/locks alone does not say that: it names who took the lock, also when that one is
 * dead and only its receiver still has it, and by then the number may be another program's */
static inline int radio_lock_is_its_own(int pid, const char *lock) {
    char dir[48], path[340], text[1024], want[64];
    struct stat st;
    snprintf(dir, sizeof dir, "/proc/%d/fdinfo", pid);
    DIR *d = stat(lock, &st) == 0 ? opendir(dir) : NULL;
    if (!d) return 0;
    snprintf(want, sizeof want, " %02x:%02x:%lu ", (unsigned)major(st.st_dev), (unsigned)minor(st.st_dev), (unsigned long)st.st_ino);
    int its = 0;
    for (const struct dirent *e; !its && (e = readdir(d)); ) {
        snprintf(path, sizeof path, "%s/%s", dir, e->d_name);
        if (e->d_name[0] == '.' || radio_read(path, text, sizeof text) <= 0) continue;
        const char *line = strstr(text, "lock:");           /* "lock:\t1: FLOCK  ADVISORY  WRITE 1234 fe:01:5678 0 EOF" */
        its = line && strstr(line, "FLOCK") && strstr(line, " WRITE ") && strstr(line, want);
    }
    closedir(d);
    return its;
}

/* Who cannot be told counts as a session, as before */
static inline int radio_session_held(const char *lock) {
    if (!fpvos_lock_held(lock)) return 0;
    const int pid = radio_lock_holder(lock);
    return pid <= 1 || !radio_listener_named(pid) || !radio_lock_is_its_own(pid, lock);
}

static inline int radio_listener_say(const char *path) {
    char boot[64], text[100];
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    if (!boot[0]) return -1;
    snprintf(text, sizeof text, "boot=%s\npid=%d\n", boot, (int)getpid());
    return radio_text_store(path, text);
}

#endif
