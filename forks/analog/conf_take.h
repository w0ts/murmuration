// SPDX-License-Identifier: AGPL-3.0-or-later
/* analog.conf before it is written again (channels.c, quickbar.c): its good lines, and its lock. One that cannot be read is not
 * written over; of a damaged one there is a copy beside it first (beside.h). */
#ifndef ANALOG_CONF_TAKE_H
#define ANALOG_CONF_TAKE_H
#include <errno.h>
#include <fcntl.h>
#include <string.h>
#include <unistd.h>

#include "conf_lines.h"
#include "files_lock.h"
#include "tgc.h"

static inline int conf_lines_said(const char *path, char *text, size_t size)
{
    char copy[512];
    const int rc = conf_lines(path, text, size, copy, sizeof copy);
    if (rc > 0 && *copy) tgc_log('W', "analog", "%s was damaged, a copy is in %s", path, copy);
    return rc < 0 ? -1 : 0;
}

/* The lock (close it after the write) and the lines, or -1. The copy is made before the lock is taken: analog.cmd has the same
 * one, and the picture's program is not to wait for the flash. Under it the copy is there already */
static inline int conf_take(const char *path, char *text, size_t size)
{
    if (conf_lines_said(path, text, size) != 0) return -1;
    const int lock = files_lock(path);
    if (lock < 0 || conf_lines_said(path, text, size) == 0) return lock;
    close(lock);
    return -1;
}
#endif
