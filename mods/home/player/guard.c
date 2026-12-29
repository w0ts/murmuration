/* SPDX-License-Identifier: AGPL-3.0-or-later */
#include "guard.h"

#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "status.h"

#ifdef TG_HOST
#define ROOT getenv("HOME_ROOT")
#define BOOT getenv("HOME_BOOT")
#define MEMINFO getenv("PLAYER_MEMINFO")
#define HEAP getenv("PLAYER_HEAP")
#else
#define ROOT "/data/tinkerglass"
#define BOOT "/proc/sys/kernel/random/boot_id"
#define MEMINFO "/proc/meminfo"
#define HEAP "/sys/kernel/debug/ion/heaps/carveout_heap1"
#endif

enum { CLOSE_MB = 12 };

static int read_text(const char *path, char *b, size_t cap) {
    const int fd = path ? open(path, O_RDONLY | O_CLOEXEC) : -1;
    const ssize_t n = fd >= 0 ? read(fd, b, cap - 1) : -1;
    if (fd >= 0) close(fd);
    b[n > 0 ? n : 0] = 0;
    return n > 0;
}

/* -1: nobody can tell */
static long long available_kb(void) {
    char b[4096];
    const char *l = read_text(MEMINFO, b, sizeof b) ? strstr(b, "MemAvailable:") : NULL;
    return l ? atoll(l + strlen("MemAvailable:")) : -1;
}

/* Of the video memory. -1: nobody can tell */
static long long video_kb(void) {
    char b[8192];
    const char *l = read_text(HEAP, b, sizeof b) ? strstr(b, "free size:") : NULL;
    return l ? atoll(l + strlen("free size:")) / 1024 : -1;
}

/* Nobody can tell what is free of the video memory: then the pictures count as ordinary memory, which is too careful */
int guard_has(int need_kb) {
    const long long video = video_kb();
    return video >= 0 ? video >= need_kb + VIDEO_LEAVE_MB * 1024LL : available_kb() >= need_kb + (LEAVE_MB + SPARE_MB) * 1024LL;
}

static const char *look(const char *of, long long left, int need_kb, int leave_mb) {
    static char why[96];
    fprintf(stderr, "player: %lld MB of %s free, %d needed, %d to be left\n", left / 1024, of, need_kb / 1024, leave_mb);
    if (left >= need_kb + leave_mb * 1024LL) return NULL;
    snprintf(why, sizeof why, "Not enough %s: %lld MB are free, %d are needed", of, left / 1024, need_kb / 1024 + leave_mb);
    return why;
}

const char *guard_memory_but(int need_kb, int leave_mb) {
    const long long left = available_kb();
    return left < 0 ? "Nobody can tell how much memory is free" : look("memory", left, need_kb, leave_mb);
}

const char *guard_memory(int need_kb, int *close) {
    const long long video = video_kb(), left = available_kb();
    const int own_kb = video >= 0 ? OWN_MB * 1024 : need_kb;
    const char *why = video >= 0 ? look("picture memory", video, need_kb, VIDEO_LEAVE_MB) : NULL;
    *close = why ? video >= need_kb + (VIDEO_LEAVE_MB - CLOSE_MB) * 1024LL : left >= own_kb + (LEAVE_MB - CLOSE_MB) * 1024LL;
    return why ? why : guard_memory_but(own_kb, LEAVE_MB);
}

/* RssAnon, VmSwap: its own. RssFile: programs and libraries, which the kernel may take back and other programs use too */
void guard_say_used(const char *when) {
    static const char *const WHAT[] = { "RssAnon:", "RssFile:", "RssShmem:", "VmSwap:" };
    char b[4096];
    if (!read_text("/proc/self/status", b, sizeof b)) return;
    fprintf(stderr, "player: %s:", when);
    for (size_t i = 0; i < sizeof WHAT / sizeof *WHAT; i++) {
        const char *l = strstr(b, WHAT[i]);
        if (l) fprintf(stderr, " %s %lld kB", WHAT[i], atoll(l + strlen(WHAT[i])));
    }
    fprintf(stderr, ". %lld MB of memory, %lld MB of picture memory free\n", available_kb() / 1024, video_kb() / 1024);
}

const char *guard_aircraft(void) {
    static int lost = -1;           /* it counts them, 0: none that may be in the air. Home has asked about those from before */
    char path[320], text[512], boot[64];
    snprintf(path, sizeof path, "%s/%s", ROOT ? ROOT : "", DJI_FILE);
    if (!read_text(BOOT, boot, sizeof boot) || !read_text(path, text, sizeof text)) return NULL;
    boot[strcspn(boot, "\n")] = 0;
    const dji_status s = dji_parse(text, boot);
    if (s.linked == 1 || s.armed == 1) return "A DJI aircraft is on. Its picture comes first";
    if (s.lost < 0) return NULL;
    if (lost < 0) lost = s.lost;
    return s.lost && s.lost != lost ? "A DJI aircraft was lost and may be in the air" : NULL;
}
