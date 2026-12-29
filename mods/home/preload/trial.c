/* trial.c: trial.h. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "trial.h"
#include "../radio/radio_obey.h"

enum { NONE, CHOSEN, TRYING /* by this very start of the UI */, GOOD };
static const char *const WORD[] = { "", "chosen", "trying", "good" };

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static const tg_host *H;
static const tg_display_api *g_display;
static struct { int state; trial_id id; } T;
static int g_round;                             /* atomic: the UI's own thread was here */

static int same(const trial_id *a, const trial_id *b) { return a->bytes == b->bytes && a->sum == b->sum; }

int trial_id_of(const char *path, trial_id *id) {
    static unsigned char part[65536];           /* init and changes only, one at a time */
    *id = (trial_id){ 0, 0xcbf29ce484222325u }; /* FNV-1a */
    FILE *f = fopen(path, "re");
    if (!f) return -1;
    for (size_t n; (n = fread(part, 1, sizeof part, f)) > 0; id->bytes += n)
        for (size_t i = 0; i < n; i++) id->sum = (id->sum ^ part[i]) * 0x100000001b3u;
    const int bad = ferror(f);
    fclose(f);
    return bad ? -1 : 0;
}

/* ---- the note ---- */
static int folder(char *out, int n) {
    char data[256];
    return H->path(TG_PATH_KIND_DATA, NULL, data, sizeof data) < 0 || snprintf(out, (size_t)n, "%s/tried", data) >= n ? -1 : 0;
}
static int note(char *out, int n) {
    char dir[280];
    return folder(dir, sizeof dir) != 0 || snprintf(out, (size_t)n, "%s/background", dir) >= n ? -1 : 0;
}

static int state_read(trial_id *id) {
    char p[300], text[200], v[40];
    struct stat st;
    *id = (trial_id){ 0, 0 };
    if (note(p, sizeof p) != 0 || lstat(p, &st) != 0 || !S_ISREG(st.st_mode) || radio_read(p, text, sizeof text) <= 0) return NONE;
    if (!radio_field(text, "bytes", v, sizeof v)) return NONE;
    id->bytes = strtoull(v, NULL, 10);
    if (!radio_field(text, "sum", v, sizeof v)) return NONE;
    id->sum = strtoull(v, NULL, 16);
    if (!radio_field(text, "state", v, sizeof v)) return NONE;
    for (int s = CHOSEN; s <= GOOD; s++) if (!strcmp(v, WORD[s])) return s;
    return NONE;
}

static int synced(const char *path, int flags, const char *text) {
    const int fd = open(path, flags | O_CLOEXEC | O_NOFOLLOW, 0644);
    if (fd < 0) return 0;
    const size_t n = text ? strlen(text) : 0;
    const int good = (!text || write(fd, text, n) == (ssize_t)n) && fsync(fd) == 0;
    return close(fd) == 0 && good;
}

static int folder_make(const char *dir) {
    char above[280];
    if (access(dir, F_OK) == 0) return 1;
    snprintf(above, sizeof above, "%s", dir);
    *strrchr(above, '/') = 0;
    if (mkdir(above, 0771) != 0 && errno != EEXIST) return 0;
    if (mkdir(dir, 0771) != 0 && errno != EEXIST) return 0;
    return synced(above, O_RDONLY | O_DIRECTORY, NULL);
}

/* 1: it is on the disk, also when the power goes now */
static int state_store(int state, const trial_id *id) {
    char dir[280], p[300], fresh[310], text[200];
    if (folder(dir, sizeof dir) != 0 || note(p, sizeof p) != 0 || !folder_make(dir)) return 0;
    snprintf(fresh, sizeof fresh, "%s.tmp", p);
    snprintf(text, sizeof text, "state=%s\nbytes=%llu\nsum=%016llx\n", WORD[state], id->bytes, id->sum);
    if (synced(fresh, O_WRONLY | O_CREAT | O_TRUNC, text) && rename(fresh, p) == 0) return synced(dir, O_RDONLY | O_DIRECTORY, NULL);
    (void)unlink(fresh);
    return 0;
}

/* ---- the try ---- */
void trial_ui(const tg_display_api *display) { g_display = display; }

const char *trial_ask(const tg_host *h, const trial_id *id) {
    const char *why = NULL;
    trial_id was;
    pthread_mutex_lock(&g_mu);
    H = h;
    if (T.state == NONE || !same(&T.id, id)) {
        const int state = state_read(&was), known = state != NONE && same(&was, id);
        T.id = *id;
        T.state = known ? state : CHOSEN;
        if (T.state == TRYING) { T.state = NONE; why = TRIAL_FAILED; }        /* by a UI that ended */
        else if (!known && !state_store(CHOSEN, id)) { T.state = NONE; why = TRIAL_NO_NOTE; }     /* found out here, where the page can be told */
    }
    pthread_mutex_unlock(&g_mu);
    return why;
}

void trial_again(const tg_host *h) {
    char p[300];
    trial_id was;
    pthread_mutex_lock(&g_mu);
    H = h;
    if (T.state != TRYING && state_read(&was) == TRYING && note(p, sizeof p) == 0) (void)unlink(p);
    pthread_mutex_unlock(&g_mu);
}

static int64_t ms_now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}
static void round_done(void *arg) { (void)arg; __atomic_store_n(&g_round, 1, __ATOMIC_RELEASE); }

/* 1: that one is good, or no longer the one that is tried */
static int settle(const trial_id *id) {
    pthread_mutex_lock(&g_mu);
    const int mine = T.state == TRYING && same(&T.id, id), done = !mine || state_store(GOOD, id);
    if (mine && done) { T.state = GOOD; TG_LOG(H, TG_INFO, "background: DJI's UI goes on with the user's own picture"); }
    pthread_mutex_unlock(&g_mu);
    return done;
}

/* Waits until the UI's own thread comes round after the picture has been there for a while: one that hangs never does */
static void *watch(void *arg) {
    enum { LOOK_MS = 250, WITHOUT_UI = 3 };
    const trial_id id = *(trial_id *)arg;
    const int64_t from = ms_now();
    int asked = 0;
    free(arg);
    for (;;) {
        usleep(LOOK_MS * 1000);
        const int64_t gone = ms_now() - from;
        if (gone < TRIAL_HEALTHY_MS) continue;
        if (g_display && !asked) {
            __atomic_store_n(&g_round, 0, __ATOMIC_RELEASE);
            asked = g_display->ui_post(round_done, NULL) == 0;
        }
        const int up = g_display ? asked && __atomic_load_n(&g_round, __ATOMIC_ACQUIRE) : gone >= WITHOUT_UI * (int64_t)TRIAL_HEALTHY_MS;
        if (up && settle(&id)) return NULL;
    }
}

int trial_begin(void) {
    pthread_mutex_lock(&g_mu);
    if (T.state == CHOSEN) {
        pthread_t t;
        trial_id *id = malloc(sizeof *id);
        if (id && state_store(TRYING, &T.id)) {
            T.state = TRYING;
            *id = T.id;
            if (pthread_create(&t, NULL, watch, id) == 0) pthread_detach(t);
            else { free(id); TG_LOG(H, TG_WARN, "background: no thread: the next start will not know that it was good"); }
        } else { free(id); TG_LOG(H, TG_WARN, "background: it cannot be noted that the user's own picture is tried: DJI's stays"); }
    }
    const int may = T.state == TRYING || T.state == GOOD;
    pthread_mutex_unlock(&g_mu);
    return may;
}
