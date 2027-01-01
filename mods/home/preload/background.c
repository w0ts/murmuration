/*
 * background.c: the picture behind DJI's menus: one of ours (assets) or the user's own. From tinkerglass
 * (mods/background/background.c, by grom-labs and Zuim), made a part of Home. Where that part is installed too, this does nothing.
 *
 * DJI's UI reads the picture from /system/etc/extern_bitmap when it starts, on a thread of its own, and decodes it in hardware.
 * This wraps open and openat and gives it another file. Nothing of DJI's is written. For a file that is missing the plain one,
 * and DJI's only where that is missing too. The first of DJI's three screensaver pictures is the same whale: a plain one there.
 *
 * It shows at once: the picture's bitmap is one object of the UI. Its Reload asks for the same name again, and the UI paints
 * it when it is there. A picture of the user's, or one of our looks, is looked at first (jpeg_ok.h), and given only as long as it is
 * that very file: one that the decoder cannot take would stop DJI's UI at every start. That it is being tried is noted before the UI opens it the
 * first time (trial.h). `stat` is wrapped too: the picture loader tells files apart by their size and time.
 *
 * Built with -U_FORTIFY_SOURCE, as this has functions of libc. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <dlfcn.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

#include "background.h"
#include "background_choice.h"
#include "give.h"
#include "jpeg_ok.h"
#include "kept.h"
#include "trial.h"

#define EXPORT __attribute__((visibility("default")))
#define PART "background"
#define PICTURE "background_disconnect.jpg"     /* DJI's, and the user's own in the data folder */
#define SAVER "screenprotector_1.jpg"           /* the whale again, 2304x1080 */
enum { PATH_CAP = 400 };

static const tg_host *H;
static const tg_display_api *g_display;
static void *(*g_bitmap)(void *);
static void (*g_reload)(void *);
static int (*g_other_openat)(int, const char *, int, ...);     /* tinkerglass's own part: it may be behind this one, so it is asked */
static int (*g_other_stat)(const char *, struct stat *);
static int g_ready;                             /* atomic: only then is anything given instead */

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static char g_instead[PATH_CAP];                /* the file that is given, "": DJI's */
static char g_plain[PATH_CAP], g_wide[PATH_CAP];        /* set once, before g_ready */
static trial_which g_tried;                     /* it is given only after trial_begin() of this one */
static long long g_stamp;                       /* and which one it was, as it may be replaced */

static int raw_stat(const char *path, struct stat *st) { return (int)syscall(__NR_newfstatat, AT_FDCWD, path, st, 0); }

static long long stamp_of(const char *path) {
    struct stat st;
    if (!path[0] || raw_stat(path, &st) < 0) return 0;
    return (long long)st.st_mtim.tv_sec * 1000000000LL + st.st_mtim.tv_nsec + st.st_size;
}

/* A picture that is tried first, if DJI's decoder may have it. *stamp: of what was looked at */
static int may_have(trial_which w, const char *path, long long *stamp) {
    *stamp = stamp_of(path);
    trial_id id;
    const char *why = jpeg_why(path);
    if (!why && trial_id_of(path, &id) != 0) why = "it cannot be read";
    if (!why && stamp_of(path) != *stamp) why = "it was just being changed";
    if (!why) why = trial_ask(H, w, &id);
    if (!why) return 1;
    TG_LOG(H, TG_WARN, "background: %s: %s: the plain one", path, why);
    given_say("background", "%s", why);
    return 0;
}

/* Which file the setting means now, and its stamp. "", DJI's: only without the plain one */
static long long decide(char out[PATH_CAP], trial_which *tried) {
    long long stamp = 0;
    char v[64] = "", mine[PATH_CAP], dir[256];
    if (kept_get(H, "background", PART, "picture", v, sizeof v) <= 0) v[0] = 0;
    const int have = kept_file(H, PART, PICTURE, mine, sizeof mine), c = bg_decide(v, have);
    out[0] = 0;
    *tried = c == BG_MINE ? TRIAL_OWN : BG_OURS[c].tried;
    given_say("background", GIVEN_OK);
    trial_again(H, *tried);                     /* the user chose something else than those: the next time counts as a new try */
    if (c == BG_MINE) snprintf(out, PATH_CAP, "%s", mine);
    else if ( H->path(TG_PATH_KIND_FILES, NULL, dir, sizeof dir) >= 0) {
        snprintf(out, PATH_CAP, "%s/assets/%s.jpg", dir, BG_OURS[c].slug);
        if (access(out, R_OK) != 0) {
            TG_LOG(H, TG_WARN, "background: %s is not here: the plain one", out);
            given_say("background", "its file is missing");
            out[0] = 0;
        }
    }
    if (out[0] && *tried == TRIAL_NONE) return stamp_of(out);
    if (out[0] && may_have(*tried, out, &stamp)) return stamp;
    *tried = TRIAL_NONE;
    snprintf(out, PATH_CAP, "%s", access(g_plain, R_OK) == 0 ? g_plain : "");
    return stamp_of(out);
}

/* The path to use: `path`, or the one that is given instead of DJI's picture, in alt. opens: it is read now, not only looked at */
static const char *instead(const char *path, char alt[PATH_CAP], int opens) {
    static const char DIR[] = "/etc/extern_bitmap/";
    if (!__atomic_load_n(&g_ready, __ATOMIC_ACQUIRE) || !path || path[0] != '/') return path;
    const char *name = strncmp(path, "/system/", 8) ? path : path + 7;
    if (strncmp(name, DIR, sizeof DIR - 1)) return path;
    name += sizeof DIR - 1;
    if (!strcmp(name, SAVER)) return access(g_wide, R_OK) == 0 ? g_wide : path;
    if (strcmp(name, PICTURE)) return path;
    pthread_mutex_lock(&g_mu);
    memcpy(alt, g_instead, PATH_CAP);
    const long long stamp = g_stamp;
    const trial_which tried = g_tried;
    pthread_mutex_unlock(&g_mu);
    if (alt[0] && access(alt, R_OK) == 0 && stamp_of(alt) == stamp && (tried == TRIAL_NONE || !opens || trial_begin(tried))) return alt;
    return access(g_plain, R_OK) == 0 ? g_plain : path;
}

EXPORT int stat(const char *path, struct stat *st) {
    char alt[PATH_CAP];
    int (*const other)(const char *, struct stat *) = __atomic_load_n(&g_other_stat, __ATOMIC_ACQUIRE);
    if (other) return other(path, st);
    return raw_stat(instead(path, alt, 0), st);
}
EXPORT int stat64(const char *path, struct stat64 *st) { return stat(path, (struct stat *)st); }

static int open_it(int dirfd, const char *path, int flags, va_list ap) {
    char alt[PATH_CAP];
    const int mode = (flags & O_CREAT) || (flags & O_TMPFILE) == O_TMPFILE ? va_arg(ap, int) : 0;
    int (*const other)(int, const char *, int, ...) = __atomic_load_n(&g_other_openat, __ATOMIC_ACQUIRE);
    if (other) return other(dirfd, path, flags, mode);
    return (int)syscall(__NR_openat, dirfd, instead(path, alt, 1), flags, mode);
}

#define OPEN(name, args, dirfd, more) \
    EXPORT int name args { \
        va_list ap; \
        va_start(ap, flags); \
        const int fd = open_it(dirfd, path, flags | (more), ap); \
        va_end(ap); \
        return fd; \
    }
OPEN(open, (const char *path, int flags, ...), AT_FDCWD, 0)
OPEN(open64, (const char *path, int flags, ...), AT_FDCWD, O_LARGEFILE)
OPEN(openat, (int dirfd, const char *path, int flags, ...), dirfd, 0)
OPEN(openat64, (int dirfd, const char *path, int flags, ...), dirfd, O_LARGEFILE)

static void reload_on_ui(void *arg) {
    (void)arg;
    void *bitmap = g_bitmap(NULL);              /* it does not look at what it is given */
    if (bitmap) g_reload(bitmap);
}

/* New settings, or another picture of the user's */
void background_changed(void) {
    char now[PATH_CAP];
    trial_which tried;
    if (!__atomic_load_n(&g_ready, __ATOMIC_ACQUIRE)) return;
    const long long stamp = decide(now, &tried);
    pthread_mutex_lock(&g_mu);
    const int same = !strcmp(now, g_instead) && stamp == g_stamp;
    memcpy(g_instead, now, sizeof g_instead);
    g_stamp = stamp;
    g_tried = tried;
    pthread_mutex_unlock(&g_mu);
    if (same) return;
    TG_LOG(H, TG_INFO, "background: %s", now[0] ? now : "DJI's");
    if (!g_reload || !g_display || g_display->ui_post(reload_on_ui, NULL) < 0)
        TG_LOG(H, TG_WARN, "background: it shows after the next start");
}

/* That part's openat and stat do what this one's would */
static void hand_over(void *other) {
    int (*o)(int, const char *, int, ...);
    int (*s)(const char *, struct stat *);
    *(void **)&o = dlsym(other, "openat");
    *(void **)&s = dlsym(other, "stat");
    if (o != openat) __atomic_store_n(&g_other_openat, o, __ATOMIC_RELEASE);        /* never itself */
    if (s != stat) __atomic_store_n(&g_other_stat, s, __ATOMIC_RELEASE);
    TG_LOG(H, TG_INFO, "background: tinkerglass's own part does it");
}

void background_init(const tg_host *host) {
    H = host;
    void *other = kept_other_acts(H, PART);
    if (other) { given_say("background", GIVEN_OTHER); hand_over(other); return; }
    char dir[256];
    if (H->path(TG_PATH_KIND_FILES, NULL, dir, sizeof dir) >= 0) {
        snprintf(g_plain, sizeof g_plain, "%s/assets/plain.jpg", dir);
        snprintf(g_wide, sizeof g_wide, "%s/assets/plain-wide.jpg", dir);
    }
    g_stamp = decide(g_instead, &g_tried);
    *(void **)&g_bitmap = dlsym(RTLD_DEFAULT, "ZV902Resources_GetBackgroundExternalBitmap");
    *(void **)&g_reload = dlsym(RTLD_DEFAULT, "DuBitmapExternBitmap_Reload");
    if (!g_bitmap) g_reload = NULL;
    g_display = H->service_get(TG_SERVICE_DISPLAY, 2);
    trial_ui(g_display);
    TG_LOG(H, TG_INFO, "background: %s%s", g_instead[0] ? g_instead : "DJI's", g_reload && g_display ? "" : "; a new choice shows after the next start");
    __atomic_store_n(&g_ready, 1, __ATOMIC_RELEASE);
}
