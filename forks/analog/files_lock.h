// SPDX-License-Identifier: AGPL-3.0-or-later
/* One lock for whoever changes analog.cmd or analog.conf: the UI, the channel list and the service. Without it the
 * service can take a command file away under a writer, and two writers of the conf lose one's change. */
#ifndef ANALOG_FILES_LOCK_H
#define ANALOG_FILES_LOCK_H
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <unistd.h>

#include "conf_lines.h"
#include "mode_now.h"

/* path: any file in the analog dir or beside analog.cmd (now_dir.h). out: `name` beside analog.cmd */
static inline void files_now(const char *path, const char *name, char *out, size_t size)
{
    static const char DATA[] = "/data/analog", NOW[] = "/run/analog";
    const char *slash = strrchr(path, '/');
    const int dir = slash ? (int)(slash - path) : 1, data = (int)sizeof DATA - 1, moved = slash && dir >= data && !strncmp(slash - data, DATA, sizeof DATA - 1);
    snprintf(out, size, "%.*s%s/%s", moved ? dir - data : dir, slash ? path : ".", moved ? NOW : "", name);
}

/* One lock for both folders, where a full storage does not matter. The lock's fd (close it to let go), or -1 after half a second. */
static inline int files_lock(const char *path)
{
    char p[512];
    files_now(path, "files.lock", p, sizeof p);
    const int fd = open(p, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    if (fd < 0) return -1;
    for (int i = 0; i < 50; i++) {
        if (flock(fd, LOCK_EX | LOCK_NB) == 0) return fd;
        usleep(10000);
    }
    close(fd);
    return -1;
}

/* A conf that could not be read may start empty only if there is none: else its other keys would be lost */
static inline int files_missing(const char *path) { return access(path, F_OK) != 0 && errno == ENOENT; }

static inline int files_replace(const char *path, const char *data, size_t n)
{
    char tmp[512];
    int k = snprintf(tmp, sizeof tmp, "%s.tmp", path);
    if (k < 0 || (size_t)k >= sizeof tmp) return -1;
    int fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    if (fd < 0) return -1;
    int ok = write(fd, data, n) == (ssize_t)n;
    if (close(fd) == 0 && ok && rename(tmp, path) == 0) return 0;
    unlink(tmp);
    return -1;
}

/* The same for analog.conf, and a power cut leaves the old one or the new one: it is on the storage before it gets the name.
 * That takes a moment: not from where a picture is drawn */
static inline int conf_replace(const char *path, const char *data, size_t n)
{
    char tmp[512], dir[512];
    const char *const slash = strrchr(path, '/');
    int k = snprintf(tmp, sizeof tmp, "%s.tmp", path);
    if (k < 0 || (size_t)k >= sizeof tmp) return -1;
    snprintf(dir, sizeof dir, "%.*s", slash ? (int)(slash - path) : 1, slash ? path : ".");
    int fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    if (fd < 0) return -1;
    const int ok = write(fd, data, n) == (ssize_t)n && fsync(fd) == 0;
    if (close(fd) != 0 || !ok || rename(tmp, path) != 0) { unlink(tmp); return -1; }
    fd = open(dir, O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    if (fd >= 0) { (void)fsync(fd); close(fd); }        /* the file is there, only its name may not outlast a power cut */
    return 0;
}

/* Before the lock is taken: of a damaged one the copy is made here, on slow flash, and who waits for the lock does not wait for it.
 * 1: there is one now, `copy` is its name */
static inline int conf_spare(const char *path, char *copy, size_t size)
{
    char text[8192];
    return conf_lines(path, text, sizeof text, copy, size) > 0 && *copy;
}

/* Under the lock, before a change: of a damaged one only the good lines are left. 0: it is whole or not there; -1: leave it alone */
static inline int conf_mend(const char *path)
{
    char text[8192], copy[512];
    const int rc = conf_lines(path, text, sizeof text - 1, copy, sizeof copy);
    if (rc <= 0) return rc;
    size_t n = strlen(text);
    if (n && text[n - 1] != '\n') text[n++] = '\n';
    return conf_replace(path, text, n);
}

/* mode=1 in analog.conf, as an older Analog left it: its digit becomes 0 where it stands. No new file, so it also works with a full
 * storage, and of a damaged one nothing is lost. 1: there was one, 0: none, -1: there may be one */
static inline int conf_mode_clear(const char *path, int look_only)
{
    char text[16384];
    const int fd = open(path, (look_only ? O_RDONLY : O_RDWR) | O_CLOEXEC);
    if (fd < 0) return errno == ENOENT ? 0 : -1;
    const ssize_t n = pread(fd, text, sizeof text, 0);
    int rc = n < 0 ? -1 : 0;
    for (ssize_t at = 0; at + 5 < n; at++) {
        if ((at && text[at - 1] != '\n') || memcmp(text + at, "mode=", 5) != 0) continue;
        for (at += 5; at < n && text[at] != '\n'; at++) {
            if (text[at] < '1' || text[at] > '9') continue;
            if (rc == 0) rc = 1;
            if (!look_only && pwrite(fd, "0", 1, at) != 1) rc = -1;
        }
    }
    if (rc == 1 && !look_only && fsync(fd) != 0) rc = -1;
    close(fd);
    return rc;
}

/* conf: analog.conf; the file of mode_now.h is where its lock is */
static inline int files_is_on(const char *conf)
{
    char on[512];
    files_now(conf, MODE_NOW_FILE, on, sizeof on);
    return mode_is_on(on);
}

/* Under the lock: only the file of mode_now.h */
static inline int files_on_locked(const char *conf, int analog)
{
    char on[512], boot[64];
    files_now(conf, MODE_NOW_FILE, on, sizeof on);
    if (!analog) return unlink(on) == 0 || errno == ENOENT ? 0 : -1;
    if (mode_is_on(on)) return 0;
    mode_line(MODE_BOOT_ID, boot, sizeof boot);
    return boot[0] ? files_replace(on, boot, strlen(boot)) : -1;
}

/* On or off, under the lock, and nothing on flash that says on. 0, -1 */
static inline int files_mode_locked(const char *conf, int analog)
{
    const int on = files_on_locked(conf, analog);
    return conf_mode_clear(conf, 0) < 0 ? -1 : on;
}

static inline int files_mode(const char *conf, int analog)
{
    const int lock = files_lock(conf);
    if (lock < 0) return -1;
    const int rc = files_mode_locked(conf, analog);
    close(lock);
    return rc;
}

/* There while an O4 aircraft is armed (entry.c): nobody takes the radio then */
#define FILES_FLYING "flying"

/* One whole line, or the file as it was: 0, -1. The order of the lines is the order of the choices, so who chose last is noted with
 * them (mode_now.h). 1: sent, but there was no room for the home screen's note */
static inline int cmd_append_by(const char *path, const char *line, int home)
{
    char b[128], note[512];
    const int n = snprintf(b, sizeof b, "%s\n", line);
    if (n <= 0 || n >= (int)sizeof b) return -1;
    const int lock = files_lock(path);
    if (lock < 0) return -1;
    const int fd = open(path, O_WRONLY | O_APPEND | O_CREAT | O_CLOEXEC, 0644);
    struct stat st;
    int ok = fd >= 0 && fstat(fd, &st) == 0;
    if (ok && write(fd, b, (size_t)n) != n) {
        ok = 0;
        if (ftruncate(fd, st.st_size) != 0) unlink(path);       /* half a line would spoil the next one */
    }
    if (fd >= 0) close(fd);
    int unnoted = 0;
    if (ok && !strncmp(line, "set-mode analog", 15)) {
        files_now(path, HOME_NOW_FILE, note, sizeof note);
        if (home) unnoted = files_replace(note, "1", 1) != 0;
        else home_not_last(note);
    }
    close(lock);
    return ok ? unnoted : -1;
}
static inline int cmd_append(const char *path, const char *line) { return cmd_append_by(path, line, 0); }
#endif
