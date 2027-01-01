/*
 * setup.h: a data folder as an older version, or this one, has left it. After fpvos_power_files.c.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_POWER_SETUP_H
#define FPVOS_POWER_SETUP_H

#include <stdlib.h>
#include <sys/wait.h>

static char g_dir[80]; /* everything; own/: fpvOS's data, run/fpvos/: its run folder, page: the settings */
static int  g_red, g_all;
static const uint8_t A[4] = { 0x0a, 0x1b, 0x2c, 0x3d }, B[4] = { 0xb0, 1, 2, 3 }, C[4] = { 0xc0, 1, 2, 3 };
#define NA "0a1b2c3d"
#define NB "b0010203"
#define NC "c0010203"

#define SAY(is, ...) do { const int is_ = (is); g_all++; if (!is_) { g_red++; printf("RED   "); printf(__VA_ARGS__); printf("  [line %d]\n", __LINE__); } } while (0)

static void sh(const char *what) {
    char cmd[700];
    snprintf(cmd, sizeof cmd, "cd '%s' && %s", g_dir, what);
    if (system(cmd) != 0) { fprintf(stderr, "setup: %s\n", cmd); exit(2); }
}
/* text NULL: no such file */
static void file(const char *name, const char *text) {
    char p[300];
    snprintf(p, sizeof p, "%s/%s", g_dir, name);
    (void)unlink(p);
    if (!text) return;
    FILE *f = fopen(p, "w");
    if (!f || fputs(text, f) < 0 || fclose(f) != 0) { perror(p); exit(2); }
}
static const char *has(const char *name) {
    static char b[1200];
    char p[300];
    snprintf(p, sizeof p, "%s/%s", g_dir, name);
    FILE *f = fopen(p, "r");
    if (!f) return "-";
    b[fread(b, 1, sizeof b - 1, f)] = 0;
    fclose(f);
    return b;
}
static void anew(void) {
    faults_clear();
    sh("chmod -R u+rwx . 2>/dev/null; rm -rf own run page; mkdir -p own run/fpvos");
}
static void setup(void) {
    char p[300];
    snprintf(g_dir, sizeof g_dir, "%s/heldXXXXXX", getenv("TMPDIR") ? getenv("TMPDIR") : "/tmp");
    if (geteuid() == 0 || !mkdtemp(g_dir)) { puts("not as root: root can read everything"); exit(2); }
    snprintf(p, sizeof p, "%s/own", g_dir), setenv("TG_DATA_DIR", p, 1);
    snprintf(p, sizeof p, "%s/page", g_dir), setenv("FPVOS_SETTINGS", p, 1);
    snprintf(p, sizeof p, "%s/run", g_dir), setenv("TG_RUN_ROOT", p, 1);
    faults_begin();
}

#endif /* FPVOS_POWER_SETUP_H */
