/*
 * play.c: for try.sh. It loads a plugin on a computer as tinkerglass' loader does on the goggles: tg_mod_init once, then
 * tg_mod_changed when the settings file or the data folder changes. Settings are read by tinkerglass' own code, runtime/common/tgc.c.
 *
 *   TG_ROOT=<folder> play <plugin.so> <id>      until it is ended. What the plugin logs comes out here
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <dlfcn.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "tg.h"
#include "tgc.h"

static const char *g_id;

__attribute__((format(printf, 3, 4))) static void say(char level, const char *who, const char *format, ...) {
    char line[512];
    va_list all;
    va_start(all, format);
    (void)vsnprintf(line, sizeof line, format, all);
    va_end(all);
    printf("%c %s: %s\n", level, who, line);
}

static int path(int kind, const char *id, char *out, int n) {
    char text[TGC_PATH_MAX];
    if (!id) id = g_id;
    switch (kind) {
    case TG_PATH_KIND_RUN: snprintf(text, sizeof text, "%s/%s", TG_PATH_RUN, id); break;
    case TG_PATH_KIND_DATA: snprintf(text, sizeof text, "%s/%s", TG_PATH_DATA, id); break;
    case TG_PATH_KIND_CONFIG: snprintf(text, sizeof text, "%s/%s.conf", TG_PATH_CONFIG, id); break;
    case TG_PATH_KIND_FILES: snprintf(text, sizeof text, "/vendor/tinkerglass/current/mods/%s", id); break;
    default: return -1;
    }
    tgc_path(out, (size_t)n, text);
    return (int)strlen(out);
}

static int get(const char *id, const char *key, char *out, int n) { return n > 0 ? tgc_cfg_get(id ? id : g_id, key, out, (size_t)n) : -1; }

static int get_many(const char *id, int count, const char *const *keys, char *const *out, int n) {
    return n > 0 ? tgc_cfg_get_many(id ? id : g_id, count, keys, out, (size_t)n) : -1;
}

/* No menu and no display on a computer: a plugin has to cope without, as it has to on goggles without them */
static int add(const char *name, int version, const void *api) { (void)name, (void)version, (void)api; return 0; }
static const void *service(const char *name, int version) { (void)name, (void)version; return NULL; }

static long long stamp(int kind) {
    char file[TGC_PATH_MAX];
    struct stat is;
    if (path(kind, NULL, file, sizeof file) < 0 || stat(file, &is) != 0) return 0;
    return (long long)is.st_ino * 1000003 + is.st_size * 7919 + (long long)is.st_mtim.tv_sec * 1000000000 + is.st_mtim.tv_nsec;
}

int main(int n, char **arg) {
    if (n != 3) return 2;
    g_id = arg[2];
    setvbuf(stdout, NULL, _IOLBF, 0);
    void *const plugin = dlopen(arg[1], RTLD_NOW | RTLD_GLOBAL);
    if (!plugin) { printf("%s\n", dlerror()); return 1; }
    const char *const id = dlsym(plugin, "tg_mod_id");
    int (*const init)(const tg_host *) = (int (*)(const tg_host *))dlsym(plugin, "tg_mod_init");
    void (*const changed)(int) = (void (*)(int))dlsym(plugin, "tg_mod_changed");
    if (!id || !init) { puts("TG_MOD or tg_mod_init is missing, or not visible"); return 1; }
    if (strcmp(id, g_id) != 0) { printf("TG_MOD says %s, mod.json says %s\n", id, g_id); return 1; }
    static tg_host host;
    host = (tg_host){ .sdk = TG_SDK_VERSION, .mod_id = g_id, .log = say, .cfg_get = get, .path = path, .service_register = add,
                      .service_get = service, .cfg_get_many = get_many };
    long long config = stamp(TG_PATH_KIND_CONFIG), data = stamp(TG_PATH_KIND_DATA);
    if (init(&host) < 0) { puts("tg_mod_init failed"); return 1; }
    puts("loaded");
    for (;;) {
        usleep(100000);     /* the real one looks twice a second */
        const long long c = stamp(TG_PATH_KIND_CONFIG), d = stamp(TG_PATH_KIND_DATA);
        const int what = (c != config ? TG_CHANGED_CONFIG : 0) | (d != data ? TG_CHANGED_DATA : 0);
        config = c;
        data = d;
        if (what && changed) changed(what);
    }
}
