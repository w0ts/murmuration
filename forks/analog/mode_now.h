// SPDX-License-Identifier: AGPL-3.0-or-later
/* Is Analog on? A file beside analog.cmd (now_dir.h) says so, with the id of this power-on in it: after off and on it means
 * nothing, on flash too. analog.conf never says it: an older Analog, installed, reads mode=1 there and starts its receiver by itself
 * at the next power-on. Also in mods/backpack/src, which reads it. */
#ifndef ANALOG_MODE_NOW_H
#define ANALOG_MODE_NOW_H
#include <fcntl.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
#define MODE_NOW_FILE "analog.on"
/* Beside it. Not empty: the home screen chose the channel last, and it is not in analog.conf yet. Any other choice empties it: of the list,
 * the quick bar or the Backpack, also one for the channel that the conf still has */
#define HOME_NOW_FILE "analog.home"
#ifndef MODE_BOOT_ID            /* a test has its own */
#define MODE_BOOT_ID "/proc/sys/kernel/random/boot_id"
#endif

/* The first line; empty when there is none */
static inline void mode_line(const char *path, char *out, size_t size)
{
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    const ssize_t n = fd < 0 ? 0 : read(fd, out, size - 1);
    if (fd >= 0) close(fd);
    out[n > 0 ? n : 0] = 0;
    out[strcspn(out, "\n")] = 0;
}

static inline int home_was_last(const char *path) { struct stat st; return stat(path, &st) == 0 && st.st_size > 0; }
static inline void home_not_last(const char *path) { if (truncate(path, 0) != 0) { /* there is none */ } }

static inline int mode_is_on(const char *path)
{
    char boot[64], said[64];
    mode_line(MODE_BOOT_ID, boot, sizeof boot);
    mode_line(path, said, sizeof said);
    return boot[0] && !strcmp(boot, said);
}
#endif
