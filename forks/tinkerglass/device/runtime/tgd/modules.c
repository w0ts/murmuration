/* See modules.h. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "session.h"

#define ROOT TGC_PATH_MODULES
#define TRIES "module_tries"            /* in state/: "<digit> <SHA-256 of `set`>", so that it counts for that set only */
#define TRIES_SIZE 67
#define EACH 2                          /* tries of a set: the power may have gone during the first */
#define USED_UP 8                       /* also for a count that cannot be read */
#define CHOSEN 9                        /* somebody wants the base alone */
#define API_FILE "api"
#define MAX_MODULES 24                  /* each brings at most a few libraries: IDX_MAX_PRELOAD */
#define SET_MAX 8192
#define LIST_MAX 65536                  /* what every reader of the settings has room for */

enum { ALONE, SET, GOOD };
static const char *const NAMES[] = { "the base alone", "the chosen modules", "the last modules that worked" };

typedef struct {
    char name[IDX_TOKEN], dir[IDX_TOKEN + 16], sha[65];
    char why[200];                      /* why it does not run, "" when it does */
    int listed;                         /* x is there */
    idx_t x;
    idx_apis a;
} module;

static struct {
    int unread;                         /* errno of a module that is there and cannot be read, 0 for none */
    char missed[IDX_TOKEN], missed_why[200];   /* the first that was chosen and does not run */
    int back, taken, broken, which, counted, same, ended, n, run;     /* ended: modules_did_not_last */
    long before;                        /* tries before this start */
    char hash[65];                      /* of `set`, as it was read */
    char set[SET_MAX], good[SET_MAX];   /* as they were read, "" for none that can be used */
    idx_apis base;
    module *m;                          /* MAX_MODULES */
} g;

static void rootf(char *out, size_t n, const char *name) { tgc_join(out, n, ROOT, name); }

static void leave_out(module *m, const char *fmt, ...) __attribute__((format(printf, 2, 3)));
static void leave_out(module *m, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(m->why, sizeof m->why, fmt, ap);
    va_end(ap);
    tgc_log('W', "tgd", "module %s %s is left out: %s", m->name, m->dir, m->why);
}

/* ---- the set ---------------------------------------------------------------- */

static int same_name(const module *m, int n, const char *name) {
    for (int i = 0; i < n; i++) if (!strcmp(m[i].name, name)) return 1;
    return 0;
}

/* The modules in `text`: how many, or -1 when it is not whole. m: MAX_MODULES of them. */
static int set_parse(const char *text, module *m) {
    static char copy[SET_MAX];
    char *save = NULL;
    int n = 0, end = 0;
    snprintf(copy, sizeof copy, "%s", text);
    char *line = strtok_r(copy, "\n", &save);
    if (!line || strcmp(line, "tinkerglass-set 1")) return -1;
    while ((line = strtok_r(NULL, "\n", &save))) {
        char name[IDX_TOKEN], dir[IDX_TOKEN + 16], sha[65], more;
        if (end) return -1;
        if (!strcmp(line, "end")) { end = 1; continue; }
        if (n == MAX_MODULES || sscanf(line, "module %63s %79s %64s %c", name, dir, sha, &more) != 3) return -1;
        if (name[0] == '.' || !tgc_valid_token(name, sizeof name - 1) || dir[0] != 'v' || !tgc_valid_token(dir, sizeof dir - 1) ||
            strlen(sha) != 64 || same_name(m, n, name)) return -1;
        memset(&m[n], 0, sizeof m[n]);
        snprintf(m[n].name, sizeof m[n].name, "%s", name);
        snprintf(m[n].dir, sizeof m[n].dir, "%s", dir);
        snprintf(m[n].sha, sizeof m[n].sha, "%s", sha);
        n++;
    }
    return end ? n : -1;
}

static void hash_of(const char *text, size_t l, char hex[65]) {
    tgc_sha256 c;
    uint8_t out[32];
    tgc_sha256_init(&c);
    tgc_sha256_update(&c, text, l);
    tgc_sha256_final(&c, out);
    for (int i = 0; i < 32; i++) snprintf(hex + 2 * i, 3, "%02x", out[i]);
}

/* The bytes of a file in ROOT, 0 when it is not there, -1 when it cannot be used. Nothing that could hold the start up: a file only. */
static long file_read(const char *file, char *out) {
    char p[TGC_PATH_MAX];
    struct stat st;
    rootf(p, sizeof p, file);
    out[0] = 0;
    int fd = open(p, O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK);
    if (fd < 0) return errno == ENOENT ? 0 : -1;
    long l = fstat(fd, &st) == 0 && S_ISREG(st.st_mode) && st.st_size < SET_MAX ? 0 : -1;
    for (ssize_t r = 1; l >= 0 && r > 0 && l < SET_MAX - 1;) {
        r = read(fd, out + l, (size_t)(SET_MAX - 1 - l));
        l = r < 0 ? -1 : l + r;
    }
    close(fd);
    out[l > 0 ? l : 0] = 0;
    return l == 0 ? -1 : l;
}

/* hex: of what is there, whole or not. NULL: not wanted. */
static void set_read(const char *file, char *out, char *hex) {
    long l = file_read(file, out);
    if (hex) hash_of(out, l > 0 ? (size_t)l : 0, hex);
    if (!l || (l > 0 && strlen(out) == (size_t)l && set_parse(out, g.m) >= 0)) return;
    tgc_log('E', "tgd", "modules: %s is not whole", file);
    g.broken = 1;
    out[0] = 0;
}

/* On disk before anything goes on: its folder as well. */
static int set_write(const char *file, const char *text) {
    char p[TGC_PATH_MAX], dir[TGC_PATH_MAX];
    rootf(p, sizeof p, file);
    P(dir, ROOT);
    if (!fail_here("set-write") && tgc_write_str(p, text) == 0 && tgc_fsync_dir(dir) == 0) return 0;
    tgc_log('E', "tgd", "modules: cannot write %s: %s", file, strerror(errno));
    return -1;
}

/* ---- the tries -------------------------------------------------------------- */

static long tries(void) {
    char p[TGC_PATH_MAX], text[TRIES_SIZE + 2];
    statef(p, sizeof p, TRIES);
    if (access(p, F_OK) < 0 && errno == ENOENT) return 0;
    if (tgc_read(p, text, sizeof text) != TRIES_SIZE || text[0] < '0' || text[0] > '9' || text[1] != ' ' || text[TRIES_SIZE - 1] != '\n') return USED_UP;
    text[TRIES_SIZE - 1] = 0;
    return strcmp(text + 2, g.hash) ? 0 : text[0] - '0';     /* it was another set's */
}

/* No room for a new file: over the old one, as count_write does. */
static int write_over(const char *p, const char *text) {
    struct stat st;
    int fd = open(p, O_WRONLY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK);
    int ok = fd >= 0 && fstat(fd, &st) == 0 && S_ISREG(st.st_mode) && st.st_size == TRIES_SIZE && pwrite(fd, text, TRIES_SIZE, 0) == TRIES_SIZE && fsync(fd) == 0;
    if (fd >= 0) close(fd);
    return ok ? 0 : -1;
}

static int tries_write(long v) {
    char p[TGC_PATH_MAX], dir[TGC_PATH_MAX], text[TRIES_SIZE + 1];
    statef(p, sizeof p, TRIES);
    P(dir, TG_PATH_STATE);
    snprintf(text, sizeof text, "%c %s\n", (char)('0' + v), g.hash);
    if (fail_here("module-count")) return -1;
    if (!fail_here("module-count-room") && tgc_write_str(p, text) == 0) return tgc_fsync_dir(dir);
    return write_over(p, text);
}

static long tries_of_set(void) { return g.set[0] ? EACH : 0; }

static int which(long t) {
    if (t < tries_of_set()) return SET;
    return g.good[0] && !g.same && t < tries_of_set() + EACH ? GOOD : ALONE;
}

int modules_taken(const idx_t *x) {
    if (!idx_find(x, API_FILE)) return 0;
    for (int i = 0; i < x->nfiles; i++)
        if (!strncmp(x->files[i].path, "mods/", 5)) {
            tgc_log('E', "tgd", "no modules: the version has %s itself", x->files[i].path);
            return 0;
        }
    return 1;
}

void modules_look(const idx_t *x) {
    if (!modules_taken(x)) return;
    if (!g.m && !(g.m = calloc(MAX_MODULES, sizeof *g.m))) { tgc_log('E', "tgd", "no modules: out of memory"); return; }
    g.taken = 1;
    set_read("set", g.set, g.hash);
    set_read("set.good", g.good, NULL);
    g.same = !strcmp(g.set, g.good);
    g.before = tries();
}

int modules_stored(void) { return g.taken && (g.set[0] || g.good[0] || g.broken); }
int modules_failed(void) { return g.taken && g.before > 0 && g.before != CHOSEN; }
int modules_used_up(void) { return modules_stored() && g.before != CHOSEN && which(g.before) == ALONE; }

int modules_choose(int count) {
    if (!modules_stored()) return 0;
    g.which = which(g.before);
    if (g.which != ALONE && count) {
        if (tries_write(g.before + 1) < 0) {
            tgc_log('E', "tgd", "cannot count a try of the modules: the base alone");
            g.which = ALONE;
        } else {
            g.counted = 1;
            cut_here("modules-counted");
        }
    }
    tgc_log(g.which == SET ? 'I' : 'W', "tgd", "modules: %s (%ld failed%s)", NAMES[g.which], g.before == CHOSEN ? 0 : g.before, g.before == CHOSEN ? ", as chosen" : "");
    return g.which != ALONE;
}

void modules_give_back(void) {
    if (!g.counted) return;
    g.counted = 0;
    if (tries_write(g.before) < 0) tgc_log('E', "tgd", "cannot give the modules' try back: it counts as a failed one");
}

void modules_keep_count(void) { g.counted = 0; }

int modules_again(void) { return modules_stored() ? tries_write(0) : 0; }
int modules_alone(void) { return modules_stored() ? tries_write(CHOSEN) : 0; }

/* `set` is still what this start read: a host may have written another one meanwhile. */
static int set_unchanged(void) {
    static char now[SET_MAX];
    char hex[65];
    long l = file_read("set", now);
    hash_of(now, l > 0 ? (size_t)l : 0, hex);
    return !strcmp(hex, g.hash);
}

/* Healthy is not yet good: a screen that ends some time later was healthy each time, and would never be left. But the starts before it that
 * were cut short count no longer. Not after modules_did_not_last: the screen may go on, and that start stays a failed one. */
void modules_healthy(void) {
    if (g.which == ALONE) return;
    if (!set_unchanged()) { g.counted = 0; return; }       /* the new one has its own tries */
    g.counted = 0;
    if (g.which == SET) {
        if (!g.ended && tries_write(0) < 0) tgc_log('E', "tgd", "modules: healthy, but the failed starts before cannot be taken back");
        return;
    }
    /* The good one has all its tries as long as `set` is still the other; the good one as `set` is another set, and starts at 0. */
    if (tries_write(tries_of_set()) < 0) return;
    cut_here("modules-back");
    if (set_write("set", g.good) < 0) return;
    cut_here("modules-back-set");
    tgc_log('W', "tgd", "modules: back to the last ones that worked");
    snprintf(g.set, sizeof g.set, "%s", g.good);
    hash_of(g.set, strlen(g.set), g.hash);
    g.which = SET;
    g.same = 1;
    g.before = 0;
    if (tries_write(0) < 0) tgc_log('W', "tgd", "modules: the same set, chosen again, has no tries left until this can be written");
}

void modules_lasted(void) {
    if (g.which != SET || !set_unchanged()) return;
    /* the count first: cut off after it, the set just has its tries again */
    if (tries_write(0) < 0) return;
    g.before = 0;
    cut_here("modules-good");
    if (g.run == g.n && !g.same && set_write("set.good", g.set) == 0) g.same = 1;
}

void modules_did_not_last(void) {
    if (g.which != SET || g.before >= USED_UP || !set_unchanged()) return;
    g.ended = 1;
    if (tries_write(g.before + 1) < 0) { tgc_log('E', "tgd", "modules: cannot count a start that did not last"); return; }
    tgc_log('W', "tgd", "modules: healthy, but the screen did not last: a failed start (%ld)", g.before + 1);
}

/* ---- the check -------------------------------------------------------------- */

/* It is there and cannot be read: not damaged, and nothing can be said about it. That start fails. */
static void gone_or_unread(module *m, const char *what) {
    const int err = errno;
    if (err != ENOENT && err != ENOTDIR && err != ELOOP) {
        g.unread = err ? err : EIO;
        leave_out(m, "cannot be read: %s: %s", what, strerror(g.unread));
    } else leave_out(m, "damaged: %s is missing", what);
}

/* Every folder on the way from ROOT to p: a real one, ours, and nobody else may write there. */
static int folders_ours(const char *p) {
    char at[TGC_PATH_MAX], root[TGC_PATH_MAX];
    struct stat st;
    P(root, ROOT);
    snprintf(at, sizeof at, "%s", p);
    for (char *end = at + strlen(root); end; end = strchr(end + 1, '/')) {
        const char was = *end;
        *end = 0;
        int ok = lstat(at, &st) == 0 && S_ISDIR(st.st_mode) && st.st_uid == geteuid() && !(st.st_mode & 022);
        *end = was;
        if (!ok) return 0;
        if (!was) break;
    }
    return 1;
}

static void check_files(module *m, const char *dir) {
    for (int i = 0; i < m->x.nfiles; i++) {
        const idx_file *f = &m->x.files[i];
        char p[TGC_PATH_MAX], hex[65];
        struct stat st;
        long long size;
        if (snprintf(p, sizeof p, "%s/%s", dir, f->path) >= (int)sizeof p) { leave_out(m, "damaged: the path of %s is too long", f->path); return; }
        if (lstat(p, &st) < 0) { gone_or_unread(m, f->path); return; }
        if (!S_ISREG(st.st_mode)) { leave_out(m, "damaged: %s is no file", f->path); return; }
        if (!folders_ours(p)) { leave_out(m, "damaged: the folder of %s is not as it was made", f->path); return; }
        if ((st.st_mode & 0777) != f->mode) { leave_out(m, "damaged: %s has another mode", f->path); return; }
        if (fail_here("module-read") || (st.st_size == f->size && tgc_sha256_file(p, hex, &size) < 0)) { gone_or_unread(m, f->path); return; }
        if (st.st_size != f->size || strcmp(hex, f->sha)) {
            leave_out(m, "damaged: %s has other content", f->path);
            return;
        }
    }
}

static void check(module *m) {
    char dir[TGC_PATH_MAX], p[TGC_PATH_MAX], hex[65], own[IDX_TOKEN + 16], err[160];
    char rel[IDX_TOKEN * 2 + 32];
    struct stat st;
    snprintf(rel, sizeof rel, "%s/%s", m->name, m->dir);
    rootf(dir, sizeof dir, rel);
    snprintf(p, sizeof p, "%s/list", dir);
    if (lstat(dir, &st) < 0) {
        if (errno == ENOENT || errno == ENOTDIR) leave_out(m, "missing");
        else gone_or_unread(m, "its folder");
        return;
    }
    if (!S_ISDIR(st.st_mode)) { leave_out(m, "missing"); return; }
    if (lstat(p, &st) < 0) { gone_or_unread(m, "its list"); return; }
    if (!S_ISREG(st.st_mode)) { leave_out(m, "damaged: its list is no file"); return; }
    if (!folders_ours(p)) { leave_out(m, "damaged: its folder is not as it was made"); return; }
    if (tgc_sha256_file(p, hex, NULL) < 0) { gone_or_unread(m, "its list"); return; }
    if (strcmp(hex, m->sha)) { leave_out(m, "damaged: its list has other content"); return; }
    if (idx_load_module(&m->x, &m->a, p, err, sizeof err) < 0) { leave_out(m, "damaged: its list: %s", err); return; }
    m->listed = 1;
    idx_dirname(&m->x, own, sizeof own);
    if (strcmp(own, m->dir)) { leave_out(m, "damaged: its list is of %s", own); return; }
    int start = 0;
    for (int i = 0; i < m->a.nneeds; i++) start |= !strcmp(m->a.needs[i].name, "start");
    if (!start) { leave_out(m, "it does not say which base it needs"); return; }
    check_files(m, dir);
}

static void read_base(void) {
    char p[TGC_PATH_MAX], text[512], *save = NULL;
    memset(&g.base, 0, sizeof g.base);
    PJ(p, TG_PATH_CURRENT, API_FILE);
    if (tgc_read(p, text, sizeof text) < 0) return;
    for (char *l = strtok_r(text, "\n", &save); l && g.base.noffers < IDX_MAX_APIS; l = strtok_r(NULL, "\n", &save)) {
        char *tok[5], *s2 = NULL;
        int n = 0;
        for (char *t = strtok_r(l, " ", &s2); t && n < 5; t = strtok_r(NULL, " ", &s2)) tok[n++] = t;
        if (n == 4 && !strcmp(tok[0], "offers") && idx_api_parse(tok + 1, 3, &g.base.offers[g.base.noffers]) == 0) g.base.noffers++;
    }
}

static int offered(const idx_apis *a, const idx_api *need) {
    for (int i = 0; i < a->noffers; i++)
        if (!strcmp(a->offers[i].name, need->name) && a->offers[i].oldest <= need->number && need->number <= a->offers[i].number) return 1;
    return 0;
}

static const idx_api *unmet(const module *m) {
    for (int i = 0; i < m->a.nneeds; i++) {
        int ok = offered(&g.base, &m->a.needs[i]);
        for (int k = 0; !ok && k < g.n; k++) ok = !g.m[k].why[0] && offered(&g.m[k].a, &m->a.needs[i]);
        if (!ok) return &m->a.needs[i];
    }
    return NULL;
}

static int has_dir(const idx_t *x, const char *dir) {
    for (int i = 0; i < x->ndirs; i++) if (!strcmp(x->dirs[i], dir)) return 1;
    return 0;
}

/* The base loads this library of the module `core` already, by its own name: modules_path says whose it is, and its place in the order stays */
static int base_loads(const idx_t *x, const module *m, const char *lib) {
    char own[IDX_TOKEN * 4];
    if (strcmp(m->name, TGC_MODULE_CORE)) return 0;
    snprintf(own, sizeof own, TGC_MODULE_CORE "/%s", lib);
    for (int i = 0; i < x->npreload; i++) if (!strcmp(x->preload[i], own)) return 1;
    return 0;
}

static idx_mod *mod_in(idx_t *x, const char *id) {
    for (int i = 0; i < x->nmods; i++) if (!strcmp(x->mods[i].id, id)) return &x->mods[i];
    return &x->mods[x->nmods++];
}

/* The module's records, as if the base had them: its files are named mods/<name>/..., which modules_path turns into where they are. 0; -1: no room, x is as before. */
static int join(idx_t *x, const module *m) {
    const idx_t *a = &m->x;
    const size_t room = sizeof x->files[0].path - strlen("mods//") - strlen(m->name);
    if (x->nfiles + a->nfiles > IDX_MAX_FILES || x->npreload + a->npreload > IDX_MAX_PRELOAD || x->nmods + a->nmods > IDX_MAX_MODS ||
        x->ndirs + a->ndirs > IDX_MAX_MODS) return -1;
    for (int i = 0; i < a->nfiles; i++) if (strlen(a->files[i].path) >= room) return -1;
    for (int i = 0; i < a->nfiles; i++) {
        idx_file *f = &x->files[x->nfiles++];
        *f = a->files[i];
        snprintf(f->path, sizeof f->path, "mods/%s/%s", m->name, a->files[i].path);
    }
    for (int i = 0; i < a->npreload; i++)
        if (!base_loads(x, m, a->preload[i])) snprintf(x->preload[x->npreload++], sizeof x->preload[0], "mods/%s/%s", m->name, a->preload[i]);
    for (int i = 0; i < a->nmods; i++) *mod_in(x, a->mods[i].id) = a->mods[i];
    for (int i = 0; i < a->ndirs; i++) if (!has_dir(x, a->dirs[i])) memcpy(x->dirs[x->ndirs++], a->dirs[i], sizeof x->dirs[0]);
    return 0;
}

/* Leaves out what is not satisfied, and then what needed that, until nothing changes. */
static void settle(void) {
    for (int again = 1; again;) {
        again = 0;
        for (int i = 0; i < g.n; i++) {
            const idx_api *need = g.m[i].why[0] ? NULL : unmet(&g.m[i]);
            if (!need) continue;
            leave_out(&g.m[i], "needs %s %d", need->name, need->number);
            again = 1;
        }
    }
}

/* The set `from`, joined to the base's index x: 1 when all of it runs. */
static int load(idx_t *x, int from) {
    const idx_t base = *x;              /* its files' memory is x's: only the counts go back */
    g.run = 0;
    g.n = set_parse(from == SET ? g.set : g.good, g.m);
    if (g.n < 0) g.n = 0;               /* it was whole a moment ago */
    for (int i = 0; i < g.n; i++) check(&g.m[i]);
    settle();
    /* one that finds no room goes, and what needed it: then all of it once more, from the base alone */
    for (int i = 0; i < g.n; i++) {
        if (g.m[i].why[0] || join(x, &g.m[i]) == 0) continue;
        leave_out(&g.m[i], "too many files or libraries");
        settle();
        *x = base;
        i = -1;
    }
    for (int i = 0; i < g.n; i++) {
        g.run += !g.m[i].why[0];
        if (g.m[i].listed) idx_free(&g.m[i].x);
    }
    return g.run == g.n;
}

int modules_load(idx_t *x) {
    if (g.which == ALONE) return 0;
    int64_t from = tgc_mono_ms();
    const idx_t base = *x;
    read_base();
    int all = load(x, g.which);
    for (int i = 0; !all && i < g.n; i++) {
        if (!g.m[i].why[0]) continue;
        snprintf(g.missed, sizeof g.missed, "%s", g.m[i].name);
        snprintf(g.missed_why, sizeof g.missed_why, "%s", g.m[i].why);
        break;
    }
    if (g.unread) return -1;
    if (!all && g.which == SET && g.good[0] && !g.same) {
        *x = base;
        if (load(x, GOOD)) {
            tgc_log('W', "tgd", "modules: the chosen ones are not whole: the last ones that worked");
            g.which = GOOD;
            g.back = 1;
        } else {
            *x = base;
            load(x, SET);               /* neither is whole: what there is of the chosen ones */
        }
    }
    if (g.unread) return -1;
    tgc_log(g.run == g.n ? 'I' : 'E', "tgd", "modules: %d of %d run, checked in %lld ms", g.run, g.n, (long long)(tgc_mono_ms() - from));
    return 0;
}

const char *modules_missed(const char **why, int *instead) {
    *why = g.missed_why;
    *instead = g.back;
    return g.missed[0] ? g.missed : NULL;
}

int modules_run(void) { return g.run > 0; }

/* ---- their folders --------------------------------------------------------- */

/* See modules.h. 0: the version's own. */
int modules_path(const char *rel, char *out, size_t n) {
    const int core = !strncmp(rel, TGC_MODULE_CORE "/", strlen(TGC_MODULE_CORE "/"));
    if (core ? !strcmp(rel, TG_FILE_LINK) : strncmp(rel, "mods/", 5) != 0) return 0;
    const char *name = core ? rel : rel + 5, *rest = strchr(name, '/');
    if (!rest) return 0;
    const size_t len = (size_t)(rest - name);
    for (int i = 0; i < g.n; i++) {
        char at[TGC_PATH_MAX];
        if (g.m[i].why[0] || strlen(g.m[i].name) != len || strncmp(g.m[i].name, name, len)) continue;
        snprintf(at, sizeof at, "%s/%s%s", g.m[i].name, g.m[i].dir, rest);
        rootf(out, n, at);
        return !core || access(out, F_OK) == 0;
    }
    return 0;
}

/* ---- their menu and settings ----------------------------------------------- */

/* "<word>\t<name>\t..." of the settings, "<name>.<n>\t..." of the menu: a line of this module's own, not one for a neighbour or the core.
 * The module `core` has several ids: core.<x> */
static int own_line(const char *line, const char *name, int menu) {
    const size_t l = strlen(name);
    const char *id = menu ? line : strchr(line, '\t');
    if (!id) return 0;
    if (!menu) id++;
    return !strncmp(id, name, l) && (menu || !strcmp(name, TGC_MODULE_CORE) ? id[l] == '.' : id[l] == '\t' || !id[l]);
}

/* The module `core` has its own lines for what it brings anew: the base's go */
static void drop_core(char *all, int menu) {
    char *to = all;
    for (char *line = all, *next; *line; line = next) {
        const size_t l = strcspn(line, "\n");
        char id[256];
        next = line + l + (line[l] == '\n');
        snprintf(id, sizeof id, "%.*s", (int)l, line);
        if (own_line(id, TGC_MODULE_CORE, menu)) continue;
        memmove(to, line, (size_t)(next - line));
        to += next - line;
    }
    *to = 0;
}

/* The base's list and, behind it, that of each module that runs, as one file for all who read it (tgc_modules_list). 0; -1: not written.
 * A module without a list has none; one whose lines find no room is not in it, as readers take LIST_MAX and no more. */
static int join_list(const char *file) {
    static char all[LIST_MAX], own[LIST_MAX];
    char p[TGC_PATH_MAX], name[64], rel[IDX_TOKEN + 32];
    snprintf(name, sizeof name, "%s.%s", TGC_FILE_MODULES, file);
    runf(p, sizeof p, name);
    if (unlink(p) < 0 && errno != ENOENT) return -1;            /* an earlier session's */
    if (!modules_run()) return 0;
    char from[TGC_PATH_MAX], *save = NULL;
    PJ(from, TG_PATH_CURRENT, file);
    if (tgc_read(from, all, sizeof all) < 0) all[0] = 0;
    for (int i = 0; i < g.n; i++) {
        snprintf(rel, sizeof rel, "mods/%s/%s", g.m[i].name, file);
        if (g.m[i].why[0] || !modules_path(rel, from, sizeof from) || access(from, F_OK) != 0) continue;
        if (!strcmp(g.m[i].name, TGC_MODULE_CORE)) drop_core(all, !strcmp(file, TG_FILE_MENU));
        const size_t had = strlen(all);
        size_t l = had;
        if (tgc_read(from, own, sizeof own) < 0) return -1;     /* it was there and whole a moment ago */
        for (char *line = strtok_r(own, "\n", &save); line && l < sizeof all; line = strtok_r(NULL, "\n", &save))
            if (own_line(line, g.m[i].name, !strcmp(file, TG_FILE_MENU))) l += (size_t)snprintf(all + l, sizeof all - l, "%s\n", line);
        if (l < sizeof all) continue;
        all[had] = 0;
        tgc_log('E', "tgd", "module %s: no room for its %s", g.m[i].name, file);
    }
    return fail_here("modules-lists") ? -1 : tgc_write_str(p, all);
}

int modules_report(void) {
    static char text[MAX_MODULES * 400];
    static const char *const word[] = { "alone", "set", "good" };
    char p[TGC_PATH_MAX];
    size_t l = (size_t)snprintf(text, sizeof text, "tinkerglass-modules 1\nran %s\n", word[g.which]);
    for (int i = 0; i < g.n && l < sizeof text; i++)
        l += (size_t)snprintf(text + l, sizeof text - l, "module %s %s %s\n", g.m[i].name, g.m[i].dir, g.m[i].why[0] ? g.m[i].why : "runs");
    runf(p, sizeof p, TGC_FILE_MODULES);
    unlink(p);                          /* an earlier session's would send programs to the wrong folders */
    if (join_list(TG_FILE_MENU) < 0 || join_list(TG_FILE_SETTINGS) < 0) {
        tgc_log('E', "tgd", "cannot write the modules' menu and settings: %s", strerror(errno));
        return g.run ? -1 : 0;
    }
    if (!fail_here("modules-report") && tgc_write_str(p, text) == 0) { cut_here("modules-named"); return 0; }
    tgc_log('E', "tgd", "cannot write %s: %s", p, strerror(errno));
    return g.run ? -1 : 0;
}
