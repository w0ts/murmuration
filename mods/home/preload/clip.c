/*
 * clip.c: clip.h.
 *
 * With a DJI aircraft the goggles record the last seconds in the background. While that recorder rests, RecordManager::bgRecTask asks
 * dji_media_server each second for its last clip. The server keeps no answer: it opens the clips in /mnt/media_rw/emulated and decodes
 * some of each. On these goggles that is one thread at two thirds of a core, all the time; the same thread stood still as soon as Analog
 * answered the question for it (2026-12-30, /proc). The receivers keep the answer while they run (clip_poll.c), this
 * does it when none of them does.
 *
 * The answer is kept for as long as those files are the same: names, sizes, times. A new clip, one deleted, a card that was formatted:
 * asked again. Never with an aircraft of DJI's, or when nobody knows; that recorder may run then. DJI's Replay reads the clips itself.
 * Another firmware: nothing is kept.
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dirent.h>
#include <dlfcn.h>
#include <fcntl.h>
#include <pthread.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "clip.h"
#include "firmware.h"
#include "radio_obey.h"

#ifndef CLIP_DIR
#define CLIP_DIR "/mnt/media_rw/emulated"
#endif

enum {
    CLIP_PARAM = 600,           /* media_rec_param (rec_dji.c): mask, id, then what the server fills in */
    CLIP_MASK = 0x10,           /* the clip's path and that it can be played */
    CLIP_RECORDER = 1,          /* the one in the background */
    CLIP_GAP_MS = 10000,        /* DJI asks each second, and not while that recorder runs */
    CLIP_OLD_MS = 300000,       /* asked again in any case */
    CLIP_LOOK_MS = 2000,        /* what is known of the link is older: nobody knows */
};
typedef int (*clip_get)(void *, void *);

static const tg_host *g_host;   /* atomic */
static int64_t g_free;          /* atomic: no aircraft was linked then. 0: one is, or nobody knows */
static struct {
    pthread_mutex_t lock;
    int known, told;
    void *handle;
    int64_t since, last;
    uint64_t files;
    uint8_t answer[CLIP_PARAM];
} K = { .lock = PTHREAD_MUTEX_INITIALIZER };

static uint64_t mix(uint64_t sum, const void *data, size_t n) {
    const uint8_t *p = data;
    while (n--) sum = (sum ^ *p++) * 0x100000001b3ull;
    return sum;
}

/* One number for all that lies there. 0: it cannot be read */
static uint64_t files(void) {
    DIR *d = opendir(CLIP_DIR);
    uint64_t all = 1;
    if (!d) return 0;
    for (const struct dirent *e; (e = readdir(d));) {
        struct stat s;
        if (!strcmp(e->d_name, "..")) continue;
        if (fstatat(dirfd(d), e->d_name, &s, AT_SYMLINK_NOFOLLOW) != 0) { all = 0; break; }
#ifdef __APPLE__
        const struct timespec at = s.st_mtimespec;
#else
        const struct timespec at = s.st_mtim;
#endif
        const int64_t what[] = { (int64_t)s.st_ino, (int64_t)s.st_size, (int64_t)at.tv_sec, (int64_t)at.tv_nsec };
        all += mix(mix(0xcbf29ce484222325ull, e->d_name, strlen(e->d_name)), what, sizeof what);        /* in whatever order */
    }
    closedir(d);
    return all;
}

static int is_free(int64_t now) {
    const int64_t at = __atomic_load_n(&g_free, __ATOMIC_ACQUIRE);
    return at && now - at < CLIP_LOOK_MS && access(RADIO_ROOT "/data/home/" CLIP_OFF, F_OK) != 0;
}

static void forget(void) {
    pthread_mutex_lock(&K.lock);
    K.known = 0;
    pthread_mutex_unlock(&K.lock);
}

static int clip_ask(clip_get real, void *handle, void *param, int64_t now) {
    const tg_host *h = __atomic_load_n(&g_host, __ATOMIC_ACQUIRE);
    uint32_t head[2];
    if (!h || !param) return real(handle, param);
    memcpy(head, param, sizeof head);
    if (head[0] != CLIP_MASK || head[1] != CLIP_RECORDER) return real(handle, param);
    const uint64_t there = is_free(now) ? files() : 0;
    if (!there) {
        forget();
        return real(handle, param);
    }
    pthread_mutex_lock(&K.lock);
    const int kept = K.known && K.handle == handle && K.files == there && now - K.last <= CLIP_GAP_MS && now - K.since < CLIP_OLD_MS;
    if (kept) { memcpy(param, K.answer, sizeof K.answer); K.last = now; }
    else K.known = 0;
    pthread_mutex_unlock(&K.lock);
    if (kept) return 0;

    const int r = real(handle, param);          /* not under the lock: it takes a second */
    if (r || files() != there) return r;
    pthread_mutex_lock(&K.lock);
    memcpy(K.answer, param, sizeof K.answer);
    K.handle = handle; K.files = there; K.since = K.last = now; K.known = 1;
    const int told = K.told;
    K.told = 1;
    pthread_mutex_unlock(&K.lock);
    if (!told) TG_LOG(h, TG_INFO, "the last background clip: its answer is kept while no DJI drone is linked");
    return 0;
}

__attribute__((visibility("default")))
int media_recorder_get_param(void *handle, void *param) {
    static clip_get found;                      /* at the first call: the UI's children have this loaded, too */
    clip_get real = __atomic_load_n(&found, __ATOMIC_ACQUIRE);
    struct timespec t;
    if (!real) {
        *(void **)&real = dlsym(RTLD_NEXT, "media_recorder_get_param");
        if (!real) return -1;
        __atomic_store_n(&found, real, __ATOMIC_RELEASE);
    }
    clock_gettime(CLOCK_MONOTONIC, &t);
    return clip_ask(real, handle, param, (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000);
}

void clip_look(int linked, int lost, int64_t now) { __atomic_store_n(&g_free, linked == 0 && !lost ? now : 0, __ATOMIC_RELEASE); }

void clip_init(const tg_host *host) {
    if (firmware_known()) __atomic_store_n(&g_host, host, __ATOMIC_RELEASE);
}
