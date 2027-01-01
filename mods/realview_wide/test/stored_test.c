/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* A stored "mode=wide" of an earlier version has no effect: rvw.c with a made-up tinkerglass, and a script in the program's place that
 * writes down how it was started.
 *   gcc -D_GNU_SOURCE -I<sdk> -I. -Igen -o t test/stored_test.c -ldl -lpthread && ./t <empty folder> */
#include <assert.h>
#include <stdarg.h>

#include "../rvw.c"

static char g_dir[200];

static int path_of(int kind, const char *mod, char *out, int cap) {
    const char *in = kind == TG_PATH_KIND_FILES ? "files" : kind == TG_PATH_KIND_RUN ? "run" : kind == TG_PATH_KIND_DATA ? "data" : "conf";
    (void)mod;
    return snprintf(out, (size_t)cap, "%s/%s", g_dir, in);
}
static int stored(const char *mod, const char *key, char *out, int cap) {
    (void)mod;
    return snprintf(out, (size_t)cap, "%s", strcmp(key, "mode") ? "" : "wide");
}
static void quiet(char level, const char *part, const char *fmt, ...) { (void)level; (void)part; (void)fmt; }

static const char *in_dir(const char *name) {
    static char path[300];
    snprintf(path, sizeof path, "%s/%s", g_dir, name);
    return path;
}
static void put(const char *name, const char *text, int mode) {
    int fd = open(in_dir(name), O_WRONLY | O_CREAT | O_TRUNC, mode);
    assert(fd >= 0 && write(fd, text, strlen(text)) == (ssize_t)strlen(text));
    close(fd);
}
/* How the program was started, "" when it was not. It is looked for up to `ms` */
static const char *started(int ms) {
    static char text[300];
    ssize_t n = 0;
    for (int i = 0; i <= ms / 20 && n <= 0; i++) {
        int fd = open(in_dir("started"), O_RDONLY);
        if (fd >= 0) {
            n = read(fd, text, sizeof text - 1);
            close(fd);
        }
        if (n <= 0) usleep(20000);
    }
    text[n > 0 ? n : 0] = 0;
    unlink(in_dir("started"));
    return text;
}

int main(int argc, char **argv) {
    assert(argc == 2);
    snprintf(g_dir, sizeof g_dir, "%s", argv[1]);
    static const char *const folders[] = { "files", "files/bin", "run", "data" };
    for (size_t i = 0; i < sizeof folders / sizeof *folders; i++) assert(mkdir(in_dir(folders[i]), 0755) == 0);
    char script[800];
    snprintf(script, sizeof script, "#!/bin/sh\necho \"$*\" >%s/new && mv %s/new %s/started\n", g_dir, g_dir, g_dir);
    put("files/bin/realview_wide", script, 0755);

    static tg_host host;
    host.mod_id = "realview_wide";
    host.path = path_of;
    host.cfg_get = stored;
    host.log = quiet;

    assert(tg_mod_init(&host) == 0);
    assert(!*started(500));                             /* nothing to do: the cameras stay DJI's */

    put("data/soft_room", "", 0644);                    /* the blur wants it, whatever is stored */
    tg_mod_changed(TG_CHANGED_DATA);
    const char *how = started(5000);
    assert(strstr(how, "soft") && !strstr(how, "wide"));

    put("run/applied", "123 wide 456\n", 0644);         /* an earlier version left the cameras wide: they are put back */
    unlink(in_dir("data/soft_room"));
    assert(tg_mod_init(&host) == 0);
    how = started(5000);
    assert(strstr(how, "sharp") && !strstr(how, "wide"));
    puts("stored: ok");
    return 0;
}
