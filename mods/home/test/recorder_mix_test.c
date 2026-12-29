/* recorder_mix_test: all receivers in one UI, as on the goggles: each has the picture in turn, with Home's recorder beside them. One
 * press is one start, by whom it should be; what was changed of DJI's is back before the next one has it.
 *   recorder_mix_test <dji> <part>:<1 Home records for it, 0 it does itself, - no receiver>...      in load order, preloaded so;
 * MOVED: what config/home_records says
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dlfcn.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "radio_rec.h"
#include "tg.h"

enum { PARTS = 8 };
typedef struct { char name[40]; int homes; void *h; void (*picture)(int); int (*shows)(void); } part;
static struct { int *starts, *stops, *wrong, *keys, *state, *source, *lag; uint32_t *num; void (*up)(void); int (*look)(void *); } D;
static int g_bad, g_homes;
#define CHECK(x) do { if (!(x)) { g_bad++; printf("  %s, line %d: %s (starts %d, stops %d, wrong %d, source %d, rate %u)\n", p->name, __LINE__, #x, *D.starts, *D.stops, *D.wrong, *D.source, *D.num); } } while (0)

static void h_log(char level, const char *who, const char *fmt, ...) {
    char t[400];
    va_list a;
    (void)level; (void)who;
    va_start(a, fmt); vsnprintf(t, sizeof t, fmt, a); va_end(a);
    if (strstr(t, "recording: start for")) __atomic_add_fetch(&g_homes, 1, __ATOMIC_ACQ_REL);
    if (getenv("VERBOSE")) printf("    %s\n", t);
}
static int h_path(int kind, const char *mod, char *out, int n) {
    return snprintf(out, (size_t)n, RADIO_ROOT "/%s/%s", kind == TG_PATH_KIND_RUN ? "run" : kind == TG_PATH_KIND_CONFIG ? "config" : "data", mod ? mod : "fpvos");
}
static int h_cfg(const char *mod, const char *key, char *out, int n) { (void)mod; return snprintf(out, (size_t)n, "%s", !strcmp(key, "rec_all") ? "1" : ""); }
static const void *g_api, *g_ask;
static int h_register(const char *name, int version, const void *api) { (void)version; __atomic_store_n(strcmp(name, "home.recorder") ? &g_ask : &g_api, api, __ATOMIC_RELEASE); return 0; }
static const void *h_get(const char *name, int version) { (void)version; return !strcmp(name, "home.recorder") ? __atomic_load_n(&g_api, __ATOMIC_ACQUIRE) : !strcmp(name, "home.recorder.ask") ? __atomic_load_n(&g_ask, __ATOMIC_ACQUIRE) : NULL; }
static const tg_host HOST = { .sdk = "1", .mod_id = "t", .log = h_log, .path = h_path, .cfg_get = h_cfg, .service_register = h_register, .service_get = h_get };

static void ms(int n) { usleep((useconds_t)n * 1000); }
static void key(void) {
    static void (*f)(void *, _Bool, unsigned char);
    if (!f) *(void **)&f = dlsym(RTLD_DEFAULT, "_ZN11GlassCoolie27handleRecordCaptureKeyEventEbh");
    f(NULL, 0, 2);
}
static int state(void) { return D.look(NULL); }
static int until(int want, int most) { for (; most > 0 && state() != want; most -= 50) ms(50); return state() == want; }

static void turn(const part *p) {
    const int s = *D.starts, e = *D.stops, homes = g_homes, keys = *D.keys;
    p->picture(1);
    ms(4000);                           /* HDZero looks at nothing for 2 s, Analog sets the source first */
    CHECK(*D.starts == s);
    key();
    CHECK(until(3, 4000) && *D.starts == s + 1 && *D.stops == e && p->shows());
    CHECK(g_homes - homes == p->homes && *D.keys == keys);
    ms(1200);
    key();
    CHECK(until(1, 6000) && *D.starts == s + 1 && *D.stops == e + 1);
    ms(3500);
    CHECK(*D.starts == s + 1);
    for (int i = 0; i < 30; i++) { key(); ms(40 + i * 37 % 300); }
    ms(6000);
    if (state() != 3) { key(); CHECK(until(3, 6000)); }
    ms(600);
    p->picture(0);                      /* it ends while it records */
    CHECK(until(1, 6000) && *D.starts == *D.stops && !*D.wrong && *D.keys == keys);
    CHECK((g_homes - homes == *D.starts - s) == p->homes || *D.starts == s);
}

int main(int argc, char **argv) {
    static part P[PARTS];
    int n = 0, last = -1;
    for (const char *const *d = (const char *const[]){ "", "/run", "/run/radio", "/run/fpvos", "/run/menu", "/data", "/config", "/home", NULL }; *d; d++) {
        char dir[300];
        snprintf(dir, sizeof dir, RADIO_ROOT "%s", *d);
        (void)mkdir(dir, 0755);
    }
    if (argc < 3 || radio_text_store(RADIO_BOOT_ID, "b1\n") != 0) return 2;
    if (getenv("MOVED") && radio_text_store(RADIO_ROOT "/config/home_records", getenv("MOVED")) != 0) return 2;
    void *d = dlopen(argv[1], RTLD_NOW | RTLD_NOLOAD);
    if (!d) { puts(dlerror()); return 2; }
    D.starts = dlsym(d, "dji_starts"); D.stops = dlsym(d, "dji_stops"); D.wrong = dlsym(d, "dji_wrong"); D.keys = dlsym(d, "dji_keys");
    D.source = dlsym(d, "dji_source"); D.num = dlsym(d, "dji_num"); D.lag = dlsym(d, "dji_lag");
    *(void **)&D.up = dlsym(d, "dji_up"); *(void **)&D.look = dlsym(d, "_ZN13RecordManager11getRecStateEv");
    D.up();
    *D.source = 0;
    *D.lag = 300;
    setvbuf(stdout, NULL, _IOLBF, 0);
    for (int i = 2; i < argc && n < PARTS; i++) {
        char path[400];
        void (*init)(const tg_host *);
        const char *c = strrchr(argv[i], ':');
        snprintf(path, sizeof path, "%.*s", (int)(c - argv[i]), argv[i]);
        void *h = dlopen(path, RTLD_NOW | RTLD_NOLOAD);
        if (!h) { printf("%s: %s\n", path, dlerror()); return 2; }
        *(void **)&init = dlsym(h, "part_init");
        init(&HOST);
        if (c[1] == '-') continue;
        snprintf(P[n].name, sizeof P[n].name, "%.39s", strrchr(path, '/') + 1);
        P[n].homes = c[1] == '1';
        *(void **)&P[n].picture = dlsym(h, "part_picture"); *(void **)&P[n].shows = dlsym(h, "part_shows");
        n++;
    }
    ms(1000);
    int order[PARTS * PARTS + 1], turns = 0;    /* each right after each other one: 0 1 0 2 0 3 1 2 1 3 2 3 0 */
    for (int i = 0; i < n; i++) for (int j = i + 1; j < n; j++) { order[turns++] = i; order[turns++] = j; }
    order[turns++] = 0;
    for (int i = 0; i < turns; i++) {
        const part *p = &P[order[i]];
        const int bad = g_bad, s = *D.starts;
        last = (int)(p - P);
        turn(p);
        for (int k = 0; k < 600 && (*D.source != 0 || *D.num != 3932160) && *D.num != 50u << 16; k++) ms(50);        /* files are waited for: 20 s */
        CHECK(*D.source == 0 && (*D.num == 3932160 || *D.num == 50u << 16));
        printf("  %s: %d starts, %s: %s\n", p->name, *D.starts - s, p->homes ? "Home's" : "its own", g_bad == bad ? "ok" : "FAILED");
    }
    const part *p = &P[last];
    const int k = *D.keys, s = *D.starts;
    key(); ms(600);
    CHECK(*D.keys == k + 1 && *D.starts == s && !*D.wrong);     /* nobody's picture: DJI's */
    printf("  all together: %d starts, %d stops, %d at the wrong time: %s\n", *D.starts, *D.stops, *D.wrong, g_bad ? "FAILED" : "ok");
    _exit(g_bad != 0);
}
