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

enum { NONE, CHOSEN, TRYING /* in T: by this very start of the UI */, FAILED, GOOD };
static const char *const WORD[] = { "", "chosen", "trying", "failed", "good" };
static const char *const NOTE[TRIAL_COUNT] = { NULL, "background", "background-last-light", "background-dusk", "background-long-exposure",
                                               "background-aurora", "background-stars" };

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static const tg_host *H;
static const tg_display_api *g_display;
typedef struct { int state, tries; trial_id id; char boot[40]; } trial;
static trial T[TRIAL_COUNT];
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
static int note(trial_which w, char *out, int n) {
    char dir[280];
    return folder(dir, sizeof dir) != 0 || snprintf(out, (size_t)n, "%s/%s", dir, NOTE[w]) >= n ? -1 : 0;
}

/* What the note says; state NONE: nothing */
static trial state_read(trial_which w) {
    static const trial NOTHING;
    trial t = NOTHING;
    char p[320], text[300], v[40];
    struct stat st;
    if (note(w, p, sizeof p) != 0 || lstat(p, &st) != 0 || !S_ISREG(st.st_mode) || radio_read(p, text, sizeof text) <= 0) return NOTHING;
    if (!radio_field(text, "bytes", v, sizeof v)) return NOTHING;
    t.id.bytes = strtoull(v, NULL, 10);
    if (!radio_field(text, "sum", v, sizeof v)) return NOTHING;
    t.id.sum = strtoull(v, NULL, 16);
    if (radio_field(text, "tries", v, sizeof v)) t.tries = atoi(v);
    if (!radio_field(text, "boot", t.boot, sizeof t.boot)) t.boot[0] = 0;
    if (!radio_field(text, "state", v, sizeof v)) return NOTHING;
    for (int s = CHOSEN; s <= GOOD; s++) if (!strcmp(v, WORD[s])) t.state = s;
    return t;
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
static int state_store(trial_which w, int state, const trial *t) {
    char dir[280], p[320], fresh[330], text[300];
    if (folder(dir, sizeof dir) != 0 || note(w, p, sizeof p) != 0 || !folder_make(dir)) return 0;
    snprintf(fresh, sizeof fresh, "%s.tmp", p);
    snprintf(text, sizeof text, "state=%s\nbytes=%llu\nsum=%016llx\ntries=%d\nboot=%s\n", WORD[state], t->id.bytes, t->id.sum, t->tries, t->boot);
    if (synced(fresh, O_WRONLY | O_CREAT | O_TRUNC, text) && rename(fresh, p) == 0) return synced(dir, O_RDONLY | O_DIRECTORY, NULL);
    (void)unlink(fresh);
    return 0;
}

/* ---- the try ---- */
void trial_ui(const tg_display_api *display) { g_display = display; }

/* Whether the goggles were off since that try. Not known: they were not, so that the UI does not end again and again */
static int other_boot(const trial *was) {
    char now[40];
    radio_boot_id(RADIO_BOOT_ID, now, sizeof now);
    return now[0] && was->boot[0] && strcmp(now, was->boot);
}

const char *trial_ask(const tg_host *h, trial_which w, const trial_id *id) {
    const char *why = NULL;
    trial *t = &T[w];
    pthread_mutex_lock(&g_mu);
    H = h;
    if (t->state == NONE || !same(&t->id, id)) {
        const trial was = state_read(w);
        const int known = was.state != NONE && same(&was.id, id);
        *t = known ? was : (trial){ .state = CHOSEN, .id = *id };
        if (known && (was.state == TRYING || was.state == FAILED)) {     /* by a UI that ended */
            t->state = CHOSEN;
            if (!other_boot(&was)) {
                why = TRIAL_FAILED;
                if (was.state == TRYING && !state_store(w, FAILED, &was)) TG_LOG(H, TG_WARN, "background: it cannot be noted that a picture failed");
            } else if (was.tries >= TRIAL_MOST) why = TRIAL_NEVER_GOOD;
        } else if (!known && !state_store(w, CHOSEN, t)) why = TRIAL_NO_NOTE;     /* found out here, where the page can be told */
        if (why) t->state = NONE;
    }
    pthread_mutex_unlock(&g_mu);
    return why;
}

void trial_again(const tg_host *h, trial_which but) {
    char p[320];
    pthread_mutex_lock(&g_mu);
    H = h;
    for (trial_which w = TRIAL_OWN; w < TRIAL_COUNT; w++) {
        if (w == but || T[w].state == TRYING) continue;
        const int state = state_read(w).state;
        if ((state == TRYING || state == FAILED) && note(w, p, sizeof p) == 0) { (void)unlink(p); T[w].state = NONE; }
    }
    pthread_mutex_unlock(&g_mu);
}

static int64_t ms_now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}
static void round_done(void *arg) { (void)arg; __atomic_store_n(&g_round, 1, __ATOMIC_RELEASE); }

typedef struct { trial_which w; trial_id id; } tried;

/* 1: that one is good, or no longer the one that is tried */
static int settle(const tried *of) {
    trial *t = &T[of->w];
    pthread_mutex_lock(&g_mu);
    const int mine = t->state == TRYING && same(&t->id, &of->id), done = !mine || state_store(of->w, GOOD, t);
    if (mine && done) { t->state = GOOD; TG_LOG(H, TG_INFO, "background: DJI's UI goes on with %s", NOTE[of->w]); }
    pthread_mutex_unlock(&g_mu);
    return done;
}

/* Waits until the UI's own thread comes round after the picture has been there for a while: one that hangs never does */
static void *watch(void *arg) {
    enum { LOOK_MS = 250, WITHOUT_UI = 3 };
    const tried of = *(tried *)arg;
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
        if (up && settle(&of)) return NULL;
    }
}

int trial_begin(trial_which w) {
    trial *t = &T[w];
    pthread_mutex_lock(&g_mu);
    if (t->state == CHOSEN) {
        pthread_t thread;
        tried *of = malloc(sizeof *of);
        trial now = *t;
        now.tries++;
        radio_boot_id(RADIO_BOOT_ID, now.boot, sizeof now.boot);
        if (of && state_store(w, TRYING, &now)) {
            now.state = TRYING;
            *t = now;
            *of = (tried){ w, now.id };
            if (pthread_create(&thread, NULL, watch, of) == 0) pthread_detach(thread);
            else { free(of); TG_LOG(H, TG_WARN, "background: no thread: the next start will not know that it was good"); }
        } else { free(of); TG_LOG(H, TG_WARN, "background: it cannot be noted that %s is tried: the plain one", NOTE[w]); }
    }
    const int may = t->state == TRYING || t->state == GOOD;
    pthread_mutex_unlock(&g_mu);
    return may;
}
