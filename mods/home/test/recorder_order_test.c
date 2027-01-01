/* recorder_order_test: who gets the Record key, and that DJI's recorder is never pressed by two. The parts are libraries, preloaded and
 * started in the order given, as tinkerglass's loader does it in DJI's UI, with DJI's own (made-up) one behind them.
 *   recorder_order_test <folder> <who has the picture> <who records> <late: ms before the last part starts> <part>... <dji>
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dlfcn.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "radio_rec.h"
#include "tg.h"

static int g_bad;
static const char *g_case = "";
#define CHECK(x) do { if (!(x)) { g_bad++; printf("  %s, line %d: %s (starts %d, stops %d)\n", g_case, __LINE__, #x, *D.starts, *D.stops); } } while (0)

static struct { int *starts, *stops, *wrong, *keys, *state, *source; void (*up)(void); } D;
static char g_log[20000];
static struct { char name[32]; const void *api; } g_svc[8];

static void h_log(char level, const char *who, const char *fmt, ...) {
    char t[300];
    va_list a;
    (void)level; (void)who;
    va_start(a, fmt); vsnprintf(t, sizeof t, fmt, a); va_end(a);
    if (strlen(g_log) + strlen(t) + 2 < sizeof g_log) strcat(strcat(g_log, t), "\n");
}
static int h_path(int kind, const char *mod, char *out, int n) {
    return snprintf(out, (size_t)n, RADIO_ROOT "/%s/%s", kind == TG_PATH_KIND_RUN ? "run" : "data", mod ? mod : "fpvos");
}
static int h_register(const char *name, int version, const void *api) {
    (void)version;
    for (int i = 0; i < 8; i++) if (!g_svc[i].api) { snprintf(g_svc[i].name, sizeof g_svc[i].name, "%s", name); __atomic_store_n(&g_svc[i].api, api, __ATOMIC_RELEASE); return 0; }
    return -1;
}
static const void *h_get(const char *name, int version) {
    (void)version;
    for (int i = 0; i < 8; i++) { const void *a = __atomic_load_n(&g_svc[i].api, __ATOMIC_ACQUIRE); if (a && !strcmp(g_svc[i].name, name)) return a; }
    return NULL;
}
static const tg_host HOST = { .sdk = "1", .mod_id = "t", .log = h_log, .path = h_path, .service_register = h_register, .service_get = h_get };

static void *lib(const char *path) {
    void *h = dlopen(path, RTLD_NOW | RTLD_GLOBAL);
    if (!h) { printf("%s\n", dlerror()); exit(2); }
    return h;
}
static void key(void) {                 /* DJI's UI calls the first one there is */
    static void (*f)(void *, _Bool, unsigned char);
    if (!f) *(void **)&f = dlsym(RTLD_DEFAULT, "_ZN11GlassCoolie27handleRecordCaptureKeyEventEbh");
    f(NULL, 0, 2);
}
static void ms(int n) { usleep((useconds_t)n * 1000); }
static void ask(const char *who, int on) {
    static unsigned seq = 100;
    char t[200];
    snprintf(t, sizeof t, "boot=b1\nseq=%u\nsource=%s\non=%d\n", ++seq, who, on);
    if (radio_text_store(RADIO_ROOT "/" RADIO_RECORD_FILE, t) != 0) { perror("record"); exit(2); }
}

int main(int argc, char **argv) {
    if (argc < 6) return 2;
    const char *who = argv[1], *by = argv[2];
    const int late = atoi(argv[3]), parts = argc - 5;
    void *h[8], *d, *mine = NULL;
    static char name[600];
    for (int i = 0, n = 0; i < argc - 1 && n < 500; i++) n += snprintf(name + n, sizeof name - (size_t)n, "%s ", strrchr(argv[i], '/') ? strrchr(argv[i], '/') + 1 : argv[i]);
    g_case = name;
    (void)mkdir(RADIO_ROOT, 0755); (void)mkdir(RADIO_ROOT "/run", 0755); (void)mkdir(RADIO_ROOT "/run/radio", 0755); (void)mkdir(RADIO_ROOT "/run/fpvos", 0755);
    (void)mkdir(RADIO_ROOT "/run/menu", 0755); (void)mkdir(RADIO_ROOT "/data", 0755); (void)mkdir(RADIO_ROOT "/home", 0755);
    (void)unlink(RADIO_ROOT "/data/home/recorder.owed");
    if (radio_text_store(RADIO_BOOT_ID, "b1\n") != 0) { perror(RADIO_BOOT_ID); return 2; }
    for (int i = 0; i < parts; i++) h[i] = lib(argv[4 + i]);
    d = lib(argv[argc - 1]);
    D.starts = dlsym(d, "dji_starts"); D.stops = dlsym(d, "dji_stops"); D.wrong = dlsym(d, "dji_wrong"); D.keys = dlsym(d, "dji_keys");
    D.state = dlsym(d, "dji_state"); D.source = dlsym(d, "dji_source"); *(void **)&D.up = dlsym(d, "dji_up");
    D.up();
    *D.source = 0;                      /* Home puts it right, the old ones here do not: it shows who was there */
    for (int i = 0; i < parts; i++) {
        void (*init)(const tg_host *);
        void (*picture)(int);
        *(void **)&init = dlsym(h[i], "part_init"); *(void **)&picture = dlsym(h[i], "part_picture");
        const char *file = strrchr(argv[4 + i], '/');        /* a folder may be called anything, "/var/folders" has "old" in it */
        if (strstr(file ? file : argv[4 + i], who)) { mine = h[i]; if (late) picture(1); }
        if (late && i == parts - 1) ms(late);
        init(&HOST);
    }
    void (*picture)(int);
    int (*shows)(void);
    *(void **)&picture = dlsym(mine, "part_picture"); *(void **)&shows = dlsym(mine, "part_shows");
    const int homes = !strcmp(by, "home");
    const char *me = strstr(who, "old") && !strstr(who, "fpvos") ? "old" : "fpvos";

    const int bar = homes || !strcmp(me, "old");        /* Home's bar asks Home's recorder. fpvOS alone has no bar: the key it is */

    if (!late) { key(); ms(600); CHECK(*D.keys == 1 && !*D.starts); }       /* no picture: DJI's */
    picture(1);
    ms(900);
    const int keys = *D.keys;
    key(); ms(700);
    CHECK(*D.starts == 1 && *D.stops == 0 && shows());
    CHECK((*D.source == 1) == homes && (strstr(g_log, "recording: start for") != NULL) == homes);
    key(); ms(700);
    CHECK(*D.starts == 1 && *D.stops == 1 && !shows());
    if (bar) ask(me, 1); else key();
    ms(3200);               /* Home's bar; the last file is waited for first, for 2.5 s */
    CHECK(*D.starts == 2 && *D.stops == 1);
    if (bar) ask(me, 0); else key();
    ms(700);
    CHECK(*D.starts == 2 && *D.stops == 2);
    for (int i = 0; i < 40; i++) { key(); ms(i * 7 % 60); }                 /* somebody nervous */
    ms(3500);
    if (*D.state != 3) { key(); ms(3500); }
    CHECK(*D.state == 3);
    picture(0);                         /* and it ends with the picture */
    ms(1000);
    CHECK(*D.state == 1 && *D.starts == *D.stops && *D.keys == keys);
    key(); ms(300);
    CHECK(*D.keys == keys + 1 && *D.wrong == 0 && *D.starts == *D.stops);
    printf("  %s: %d starts, %d stops, %d at the wrong time: %s\n", name + strcspn(name, " ") + 1, *D.starts, *D.stops, *D.wrong, g_bad ? "FAILED" : "ok");
    fflush(stdout);
    _exit(g_bad != 0);                  /* the parts' threads run on */
}
