// SPDX-License-Identifier: AGPL-3.0-or-later
/* For slow_storage.rs, LD_PRELOAD: a storage that takes SLOW_MS for each sync */
#include <stdlib.h>
#include <sys/syscall.h>
#include <unistd.h>
int fsync(int fd) {
    const char *ms = getenv("SLOW_MS");
    if (ms) usleep((useconds_t)atoi(ms) * 1000);
    return (int)syscall(SYS_fsync, fd);
}
