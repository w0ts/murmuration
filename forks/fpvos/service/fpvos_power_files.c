/*
 * fpvos_power_files.c: see fpvos_power_files.h.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <unistd.h>

#include "fpvos_power_files.h"
#include "tg_contract.h"

#define DIR_LINK  "link"
#define DIR_PART  "link.new"
#define TAKEN     "link-taken"
#define LOST      "lost"
#define OLD_UNIT  "unit"
#define OLD_POWER "power"
#define OLD_TEXT  8192
#define PATH_CAP  400

static char g_data[PATH_CAP]; /* set once: the storing thread asks for no variable of the environment */
static int g_closed; /* the folder is there and cannot be used, or could not be made */
static int g_lost;
static fpvos_old g_page_mw, g_page_mhz;

/* ---- paths, and whole files ---- */

static int path_of(char *out, const char *folder, const char *name) {
    const int n = snprintf(out, PATH_CAP, "%s/%s%s%s", g_data, folder, *folder && *name ? "/" : "", name);
    return n > 0 && n < PATH_CAP ? 0 : -1;
}

/* 1: surely nothing there */
static int is_absent(const char *path) {
    struct stat st;
    return lstat(path, &st) != 0 && errno == ENOENT;
}

enum { READ_NONE = -1, READ_BAD = -2 };
/* Its length, READ_NONE: there is none, READ_BAD: too long, no plain file, cannot be read. text always has an end */
static long read_all(const char *path, char *text, size_t cap, int follow) {
    struct stat st;
    size_t n = 0;
    ssize_t r = 1;
    text[0] = 0;
    const int fd = open(path, O_RDONLY | O_CLOEXEC | O_NONBLOCK | (follow ? 0 : O_NOFOLLOW));
    if (fd < 0) return is_absent(path) ? READ_NONE : READ_BAD;
    if (fstat(fd, &st) != 0 || !S_ISREG(st.st_mode)) r = -1;
    while (r > 0 && n < cap) {
        r = read(fd, text + n, cap - n);
        if (r < 0 && errno == EINTR) r = 1;
        else if (r > 0) n += (size_t)r;
    }
    (void)close(fd);
    if (r < 0 || n >= cap) {
        text[0] = 0;
        return READ_BAD;
    }
    text[n] = 0;
    return (long)n;
}

static int sync_dir(const char *folder) {
    char path[PATH_CAP];
    const int fd = path_of(path, folder, "") == 0 ? open(path, O_RDONLY | O_DIRECTORY | O_CLOEXEC) : -1;
    if (fd < 0) return -1;
    const int rc = fsync(fd);
    (void)close(fd);
    return rc == 0 ? 0 : -1;
}

/* Whole or not at all, and there after a power cut */
static int put(const char *folder, const char *name, const char *text, size_t n) {
    char path[PATH_CAP], part[PATH_CAP + 8];
    if (path_of(path, folder, name) != 0) return -1;
    (void)snprintf(part, sizeof part, "%s.new", path);
    const int fd = open(part, O_WRONLY | O_CREAT | O_TRUNC | O_NOFOLLOW | O_CLOEXEC, 0644);
    if (fd < 0) return -1;
    size_t at = 0;
    while (at < n) {
        const ssize_t w = write(fd, text + at, n - at);
        if (w <= 0 && !(w < 0 && errno == EINTR)) break;
        if (w > 0) at += (size_t)w;
    }
    int ok = at == n && fsync(fd) == 0;
    ok &= close(fd) == 0;
    if (ok && rename(part, path) == 0) return sync_dir(folder);
    (void)unlink(part);
    return -1;
}

/* From here on it says nothing any more: empty, or else gone */
static int empty(const char *folder, const char *name) {
    char path[PATH_CAP];
    if (path_of(path, folder, name) != 0) return -1;
    if (is_absent(path)) return 0;
    const int fd = open(path, O_WRONLY | O_TRUNC | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC);
    int ok = fd >= 0 && fsync(fd) == 0;
    if (fd >= 0) ok &= close(fd) == 0;
    if (ok) return 0;
    return unlink(path) == 0 ? sync_dir(folder) : -1;
}

/* ---- the files of older versions ---- */

typedef struct { int is; fpvos_unit_mark mark; } old_mark;

static void old_page(void) {
    static char text[OLD_TEXT];
    char v[64];
    char broken[PATH_CAP];
    const char *set = getenv("FPVOS_SETTINGS"), *path = set && *set ? set : TG_PATH_CONFIG "/fpvos.conf";
    const long n = read_all(path, text, sizeof text, 1);
    const fpvos_old none = { FPVOS_OLD_NONE, 0 }, bad = { FPVOS_OLD_BAD, 0 };
    /* the core has set a damaged page aside and wrote it anew with one setting: what is not in it may have been there */
    const int len = snprintf(broken, sizeof broken, "%s.broken", path), kept = len > 0 && (size_t)len < sizeof broken && is_absent(broken);
    const fpvos_old missing = kept ? none : bad;
    g_page_mw = g_page_mhz = n == READ_NONE ? missing : bad;
    if (n < 0 || !fpvos_old_whole(text, (size_t)n)) return;
    const int power = fpvos_old_value(text, "air_power", v, sizeof v);
    g_page_mw = power > 0 ? fpvos_old_power_word(v) : power ? bad : missing;
    const int width = fpvos_old_value(text, "max_bandwidth", v, sizeof v);
    g_page_mhz = width > 0 ? fpvos_old_width_word(v) : width ? bad : missing;
}

static old_mark old_mark_read(void) {
    char path[PATH_CAP], text[64], same[64];
    old_mark m = { .is = FPVOS_OLD_BAD };
    const long n = path_of(path, "", OLD_UNIT) == 0 ? read_all(path, text, sizeof text, 1) : READ_BAD;
    if (n == READ_NONE) m.is = FPVOS_OLD_NONE;
    if (n < 0) return m;
    fpvos_unit_mark_read(&m.mark, text);
    if (m.mark.known && fpvos_unit_mark_text(&m.mark, same, sizeof same) == (int)n && !strcmp(same, text)) m.is = FPVOS_OLD_SURE;
    return m;
}

static fpvos_old old_list(void) {
    char path[PATH_CAP], text[32];
    const fpvos_old none = { FPVOS_OLD_NONE, 0 }, bad = { FPVOS_OLD_BAD, 0 };
    const long n = path_of(path, "", OLD_POWER) == 0 ? read_all(path, text, sizeof text, 1) : READ_BAD;
    if (n < 2 || text[n - 1] != '\n') return n == READ_NONE ? none : bad;
    if (strlen(text) != (size_t)n) return bad; /* a zero byte in it: not "nothing chosen" */
    text[n - 1] = 0;
    return fpvos_old_number(text);
}

static fpvos_old old_kept(const char *unit) {
    char path[PATH_CAP], name[24], text[1100], v[16];
    const fpvos_old none = { FPVOS_OLD_NONE, 0 }, bad = { FPVOS_OLD_BAD, 0 };
    (void)snprintf(name, sizeof name, OLD_UNIT "-%s", unit);
    const long n = path_of(path, "", name) == 0 ? read_all(path, text, sizeof text, 1) : READ_BAD;
    if (n == READ_NONE) return none;
    if (n < 0 || !fpvos_old_whole(text, (size_t)n)) return bad;
    const int has = fpvos_old_value(text, OLD_POWER, v, sizeof v);
    return has > 0 ? fpvos_old_number(v) : bad; /* without the line it is not whole: the old versions always wrote one, also an empty one */
}

/* The name of a unit's file with this start: its address, or 0 */
static int is_unit(const char *name, const char *start, uint8_t air[4]) {
    char same[9];
    unsigned a[4];
    const size_t k = strlen(start);
    if (strncmp(name, start, k) != 0 || strlen(name) != k + 8u || sscanf(name + k, "%2x%2x%2x%2x", &a[0], &a[1], &a[2], &a[3]) != 4) return 0;
    for (int i = 0; i < 4; i++) air[i] = (uint8_t)a[i];
    fpvos_unit_name(air, same);
    return !strcmp(same, name + k);
}

/* Calls fn for each unit that has a file with this start. -1: the folder cannot be read, or fn failed */
static int each_unit(const char *folder, const char *start, int (*fn)(const uint8_t air[4], void *ctx), void *ctx) {
    char path[PATH_CAP];
    uint8_t air[4];
    int rc = 0;
    DIR *d = path_of(path, folder, "") == 0 ? opendir(path) : NULL;
    if (!d) return -1;
    errno = 0;
    for (struct dirent *e; rc == 0 && (e = readdir(d));) {
        if (is_unit(e->d_name, start, air) && fn(air, ctx) != 0) rc = -1;
        if (rc == 0) errno = 0;
    }
    if (rc == 0 && errno) rc = -1;
    (void)closedir(d);
    return rc;
}

static int put_unit(const char *folder, const uint8_t air[4], const fpvos_held *h) {
    char unit[9], name[24], text[FPVOS_HELD_TEXT];
    fpvos_unit_name(air, unit);
    (void)snprintf(name, sizeof name, "power-%s", unit);
    const int n = fpvos_held_text(h, unit, text, sizeof text);
    return n > 0 ? put(folder, name, text, (size_t)n) : -1;
}

static int put_width(const char *folder, const fpvos_held *h) {
    char text[FPVOS_HELD_TEXT];
    const int n = fpvos_held_text(h, NULL, text, sizeof text);
    return n > 0 ? put(folder, "width", text, (size_t)n) : -1;
}

static int is_one(const uint8_t air[4], void *ctx) { (void)air; (void)ctx; return -1; }

/* What they have for this unit: the page and the list are those of the unit the mark names. *listed: not from the page */
static fpvos_old old_power(const old_mark *m, const uint8_t air[4], int *listed) {
    char unit[9];
    *listed = 1;
    if (m->is != FPVOS_OLD_SURE) return (fpvos_old){ FPVOS_OLD_BAD, 0 };
    fpvos_unit_name(air, unit);
    if (m->mark.changing || memcmp(m->mark.air, air, 4u) != 0) return old_kept(unit);
    const fpvos_old list = old_list();
    if (list.is != FPVOS_OLD_NONE) return list;
    if (each_unit("", OLD_UNIT "-", is_one, NULL) != 0) return (fpvos_old){ FPVOS_OLD_BAD, 0 }; /* units were exchanged: the list may have been lost, and the page is no choice for this one */
    *listed = 0;
    return g_page_mw;
}

/* ---- the takeover ---- */

/* One unit: its picture settings under their new name, and its power if somebody chose one. One that cannot be read is the least */
static int take_unit(const uint8_t air[4], void *ctx) {
    const old_mark *m = ctx;
    char unit[9], from[24], to[24], path[PATH_CAP], text[1100];
    int listed;
    fpvos_unit_name(air, unit);
    (void)snprintf(from, sizeof from, OLD_UNIT "-%s", unit);
    (void)snprintf(to, sizeof to, FPVOS_PICTURE_FILE "-%s", unit);
    const long n = path_of(path, "", from) == 0 ? read_all(path, text, sizeof text, 1) : READ_BAD;
    if (n > 0 && put("", to, text, (size_t)n) != 0) return -1;
    const fpvos_old is = old_power(m, air, &listed);
    if (is.is == FPVOS_OLD_NONE) return 0;
    const fpvos_held h = { .value = is.is == FPVOS_OLD_SURE ? is.value : FPVOS_HELD_LEAST_MW, .before = is.is == FPVOS_OLD_SURE && listed ? is.value : 0,
                           .page = g_page_mw.is == FPVOS_OLD_SURE ? g_page_mw.value : 0 };
    return put_unit(DIR_PART, air, &h);
}

/* There is no mark, but what only comes with one: it was lost, and nobody knows whose the rest is */
static int is_mark_lost(const old_mark *m) {
    char list[PATH_CAP];
    return m->is == FPVOS_OLD_NONE && (path_of(list, "", OLD_POWER) != 0 || !is_absent(list) || each_unit("", OLD_UNIT "-", is_one, NULL) != 0);
}

/* Everything in it, and itself: it has only files */
static int remove_dir(const char *folder) {
    char path[PATH_CAP], file[PATH_CAP];
    if (path_of(path, folder, "") != 0) return -1;
    if (is_absent(path)) return 0;
    DIR *d = opendir(path);
    for (struct dirent *e; d && (e = readdir(d));)
        if (strcmp(e->d_name, ".") != 0 && strcmp(e->d_name, "..") != 0 && path_of(file, folder, e->d_name) == 0) (void)unlink(file);
    if (d) (void)closedir(d);
    return rmdir(path) == 0 || unlink(path) == 0 ? 0 : -1;
}

/* Built beside it, then there as a whole */
static int build(int lost) {
    char part[PATH_CAP], link[PATH_CAP], path[PATH_CAP], text[64];
    if (remove_dir(DIR_PART) != 0 || path_of(part, DIR_PART, "") != 0 || path_of(link, DIR_LINK, "") != 0 || mkdir(part, 0755) != 0) return -1;
    if (lost) {
        if (put(DIR_PART, LOST, "1\n", 2u) != 0) return -1;
    } else {
        old_mark m = old_mark_read();
        if (is_mark_lost(&m)) m.is = FPVOS_OLD_BAD;
        const int unknown = m.is == FPVOS_OLD_BAD; /* nobody knows whose values they are: the least for all, also for one that has no file */
        if (unknown && put(DIR_PART, LOST, "1\n", 2u) != 0) return -1;
        if (each_unit("", OLD_UNIT "-", take_unit, &m) != 0) return -1;
        if (m.is == FPVOS_OLD_SURE && !m.mark.changing && take_unit(m.mark.air, &m) != 0) return -1;
        const fpvos_held w = { .value = g_page_mhz.is == FPVOS_OLD_SURE ? g_page_mhz.value : g_page_mhz.is == FPVOS_OLD_NONE ? FPVOS_HELD_USUAL_MHZ : FPVOS_HELD_LEAST_MHZ,
                               .page = g_page_mhz.is == FPVOS_OLD_SURE ? g_page_mhz.value : 0 };
        if (put_width(DIR_PART, &w) != 0) return -1;
        const long n = path_of(path, "", OLD_UNIT) == 0 ? read_all(path, text, sizeof text, 1) : READ_BAD;
        if (m.is == FPVOS_OLD_SURE && n > 0 && put("", FPVOS_PICTURE_FILE, text, (size_t)n) != 0) return -1; /* the last: with it they count */
    }
    return rename(part, link) == 0 ? sync_dir("") : -1;
}

/* ---- an older version ran in between ---- */

static int compare_unit(const uint8_t air[4], void *ctx) {
    fpvos_held h;
    int listed;
    if (fpvos_files_unit(air, &h) != 1) return 0;
    fpvos_old before = old_power(ctx, air, &listed);
    if (!listed || ((const old_mark *)ctx)->mark.changing) before.is = FPVOS_OLD_NONE; /* the page has its own note; and half an exchange says nothing */
    if (!fpvos_held_compare(&h, before, g_page_mw)) return 0;
    char unit[9];
    fpvos_unit_name(air, unit);
    printf("session: air unit %s: another power was chosen in an older version: %d mW\n", unit, h.value);
    int disk = -1;
    return fpvos_files_store(air, &h, &disk);
}

static int compare_all(void) {
    old_mark m = old_mark_read();
    if (each_unit(DIR_LINK, "power-", compare_unit, &m) != 0) return -1;
    fpvos_held w;
    if (fpvos_files_width(&w) != 1 || !fpvos_held_compare(&w, (fpvos_old){ FPVOS_OLD_NONE, 0 }, g_page_mhz)) return 0;
    printf("session: another bandwidth was chosen in an older version: %d MHz\n", w.value);
    int disk = -1;
    return fpvos_files_store(NULL, &w, &disk);
}

int fpvos_files_begin(void) {
    char link[PATH_CAP], taken[PATH_CAP], lost[PATH_CAP];
    struct stat st;
    g_closed = 1;
    g_lost = 1;
    const char *data = getenv("TG_DATA_DIR");
    (void)snprintf(g_data, sizeof g_data, "%s", data && *data ? data : TG_PATH_DATA "/fpvos");
    old_page();
    if (path_of(link, DIR_LINK, "") != 0 || path_of(taken, TAKEN, "") != 0 || path_of(lost, DIR_LINK, LOST) != 0) return -1;
    const int was = !is_absent(taken);
    if (is_absent(link)) {
        if (build(was) != 0) {
            printf("session: power and bandwidth: no folder for them: %s\n", strerror(errno));
            return -1;
        }
        printf("session: power and bandwidth: %s\n", was ? "their folder was lost: 25 mW and 10 MHz" : "taken over");
    }
    if (lstat(link, &st) != 0 || !S_ISDIR(st.st_mode) || access(link, R_OK | X_OK) != 0) return -1;
    g_closed = 0;
    g_lost = !is_absent(lost);
    if (!was && put("", TAKEN, "1\n", 2u) != 0) printf("session: power and bandwidth: not noted that they were taken over: %s\n", strerror(errno));
    (void)remove_dir(DIR_PART);
    if (compare_all() == 0) return 0;
    printf("session: power and bandwidth: an older version's choice could not be looked at: 25 mW and 10 MHz\n");
    g_closed = 1;
    return -1;
}

/* ---- what counts ---- */

int fpvos_files_unit(const uint8_t air[4], fpvos_held *h) {
    char path[PATH_CAP], unit[9], name[24], text[FPVOS_HELD_TEXT];
    const int page = g_page_mw.is == FPVOS_OLD_SURE ? g_page_mw.value : 0;
    *h = (fpvos_held){ .value = FPVOS_HELD_LEAST_MW, .page = page };
    if (g_closed) return -1;
    fpvos_unit_name(air, unit);
    (void)snprintf(name, sizeof name, "power-%s", unit);
    const long n = path_of(path, DIR_LINK, name) == 0 ? read_all(path, text, sizeof text, 0) : READ_BAD;
    if (n > 0 && fpvos_held_read(text, (size_t)n, unit, h)) return 1;
    /* what an older version has for it was not chosen anew when it is seen again */
    int listed;
    const old_mark m = old_mark_read();
    const fpvos_old before = old_power(&m, air, &listed);
    if (listed && before.is == FPVOS_OLD_SURE) h->before = before.value;
    if (n != READ_NONE) return -1;
    if (g_lost) return 0;
    h->value = page && page < FPVOS_HELD_NOBODY_MW ? page : FPVOS_HELD_NOBODY_MW;
    return 0;
}

int fpvos_files_width(fpvos_held *h) {
    char path[PATH_CAP], text[FPVOS_HELD_TEXT];
    *h = (fpvos_held){ .value = FPVOS_HELD_LEAST_MHZ, .page = g_page_mhz.is == FPVOS_OLD_SURE ? g_page_mhz.value : 0 };
    if (g_closed) return -1;
    const long n = path_of(path, DIR_LINK, "width") == 0 ? read_all(path, text, sizeof text, 0) : READ_BAD;
    if (n > 0 && fpvos_held_read(text, (size_t)n, NULL, h)) return 1;
    return n == READ_NONE ? 0 : -1;
}

int fpvos_files_store(const uint8_t *air, const fpvos_held *h, int *disk) {
    char unit[9], name[24] = "width";
    if (g_closed) return -1;
    if (air) {
        fpvos_unit_name(air, unit);
        (void)snprintf(name, sizeof name, "power-%s", unit);
    }
    if (*disk < 0 || h->value < *disk) *disk = empty(DIR_LINK, name) == 0 ? 0 : -1;
    *disk = -1; /* until it is there */
    if ((air ? put_unit(DIR_LINK, air, h) : put_width(DIR_LINK, h)) != 0) return -1;
    *disk = h->value;
    return 0;
}
