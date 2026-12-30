/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* picture_places.h: whole or not at all, and nothing that goes wrong is more than a missing note.
 * cc -std=gnu11 -Wall -Wextra -Werror -Iinclude -I<tinkerglass>/device/sdk -o t test/picture_places_test.c */
static char g_stat[300], g_boot[300];
#define PLACES_STAT g_stat
#define PLACES_BOOT_ID g_boot
#include <stdio.h>
/* On flash, a rename over an old file may wait for the disk: there must be none any more */
static int g_over;
static int seen_rename(const char *from, const char *to);
#define rename seen_rename
#include "picture_places.h"
#undef rename
#include <sys/stat.h>
#include <sys/wait.h>
static int seen_rename(const char *from, const char *to) { g_over += access(to, F_OK) == 0; return rename(from, to); }

static int fails, checks;
#define CHECK(c) do { checks++; if (!(c)) { printf("FAIL %d: %s\n", __LINE__, #c); fails++; } } while (0)

typedef struct { uint64_t at; uint32_t size; } mem_t;
static int at_of(void *m, uint64_t *at) { *at = ((mem_t *)m)->at; return 0; }
static int size_of(void *m, uint32_t *size) { *size = ((mem_t *)m)->size; return 0; }
static int no_at(void *m, uint64_t *at) { (void)m; (void)at; return -1001; }

static char g_root[] = "/tmp/places_XXXXXX", g_path[300], g_radio[300];
static void put(const char *path, const char *text) {
    FILE *f = fopen(path, "w");
    if (!f || fputs(text, f) < 0 || fclose(f)) exit(2);
}
static const char *note(void) {
    static char text[2048];
    return places_read(g_path, text, sizeof text) == 0 ? text : "";
}
static int is_there(const char *name) {
    char p[620];
    snprintf(p, sizeof p, "%s/%s", g_radio, name);
    return access(p, F_OK) == 0;
}
static void leave(const char *name) {
    char p[620];
    snprintf(p, sizeof p, "%s/%s", g_radio, name);
    put(p, "left\n");
}
/* Killed receivers' notes go when the next one writes its first: only files of exactly that name, and nobody's who lives */
static void sweeps(void *const *all) {
    const pid_t dead = fork(), lives = getppid();
    if (dead == 0) _exit(0);
    if (dead < 0 || waitpid(dead, NULL, 0) != dead) exit(2);
    enum { GONE = 2, STAYS = 10 };
    char n[STAYS][40];
    snprintf(n[0], sizeof n[0], "places-%d", (int)dead);
    snprintf(n[1], sizeof n[1], "places-%d.new", (int)dead);
    snprintf(n[2], sizeof n[2], "places-%d", (int)lives);
    snprintf(n[3], sizeof n[3], "places-%d.new", (int)lives);
    snprintf(n[4], sizeof n[4], "places-%d.old", (int)dead);
    snprintf(n[5], sizeof n[5], "places-0%d", (int)dead);
    snprintf(n[6], sizeof n[6], "places--%d", (int)dead);
    snprintf(n[7], sizeof n[7], "xplaces-%d", (int)dead);
    snprintf(n[8], sizeof n[8], "places-");
    snprintf(n[9], sizeof n[9], "places-99999999999999999999");
    for (int i = 0; i < STAYS; i++) leave(n[i]);
    leave("status");
    CHECK(places_note(at_of, size_of, all, 2) == 0 && *note());
    for (int i = 0; i < STAYS; i++) CHECK(is_there(n[i]) == (i >= GONE));
    CHECK(is_there("status"));
    leave(n[0]);                                                /* only once: a later note may be written while it flies */
    CHECK(places_note(at_of, size_of, all, 2) == 0 && is_there(n[0]));
}
static int is_new_there(void) {
    char p[320];
    snprintf(p, sizeof p, "%s.new", g_path);
    return access(p, F_OK) == 0;
}
#define STAT(name, start) "77 (" name ") S 1 77 77 0 -1 4194560 100 0 0 0 5 6 0 0 -11 0 14 0 " start " 1000 200\n"

int main(void) {
    if (!freopen("/dev/null", "w", stderr) || !mkdtemp(g_root) || setenv("TG_RUN_ROOT", g_root, 1)) return 2;
    snprintf(g_stat, sizeof g_stat, "%s/stat", g_root);
    snprintf(g_boot, sizeof g_boot, "%s/boot", g_root);
    snprintf(g_radio, sizeof g_radio, "%s/radio", g_root);
    snprintf(g_path, sizeof g_path, "%s/radio/places-%d", g_root, (int)getpid());
    put(g_stat, STAT("a_view", "4711"));
    put(g_boot, "this-start\n");
    mem_t m[PLACES_MOST + 1];
    void *all[PLACES_MOST + 1];
    for (int i = 0; i <= PLACES_MOST; i++) { m[i] = (mem_t){ 0xfffff00000000000u + (uint64_t)i * 4096, 4294963200u }; all[i] = &m[i]; }

    if (mkdir(g_radio, 0755)) return 2;
    sweeps(all);
    char away[320];                                             /* no such folder: only no note */
    snprintf(away, sizeof away, "%s.away", g_radio);
    if (rename(g_radio, away)) return 2;
    CHECK(places_note(at_of, size_of, all, 2) == -1);
    places_withdraw();
    if (rename(away, g_radio)) return 2;

    char want[300];
    m[0] = (mem_t){ 0x23554000, 3133440 };
    m[1] = (mem_t){ 0x24000000, 3133440 };
    CHECK(places_note(at_of, size_of, all, 2) == 0 && !is_new_there());
    snprintf(want, sizeof want, "boot=this-start\npid=%d\nstart=4711\nformat=nv12\nat=0x23554000 size=3133440\nat=0x24000000 size=3133440\nend=2\n", (int)getpid());
    CHECK(!strcmp(note(), want));
    CHECK(places_note(at_of, size_of, all, PLACES_MOST) == 0 && strstr(note(), "\nend=32\n"));      /* the longest there is */
    put(g_stat, STAT("a) b (c", "4712"));                       /* a program may be called so */
    CHECK(places_note(at_of, size_of, all, 2) == 0 && strstr(note(), "\nstart=4712\n"));

    /* What is not known for one of them: no note, also not the one before */
#define NONE(...) do { CHECK(places_note(at_of, size_of, all, 2) == 0 && *note()); CHECK(places_note(__VA_ARGS__) == -1 && !*note() && !is_new_there()); } while (0)
    NONE(NULL, size_of, all, 2);
    NONE(at_of, NULL, all, 2);
    NONE(no_at, size_of, all, 2);
    NONE(at_of, size_of, all, 0);
    NONE(at_of, size_of, all, PLACES_MOST + 1);
    void *const hole[] = { &m[0], NULL };
    NONE(at_of, size_of, hole, 2);
    mem_t nowhere = { 0, 4096 }, empty = { 4096, 0 };
    void *const zero[] = { &nowhere }, *const nothing[] = { &empty };
    NONE(at_of, size_of, zero, 1);
    NONE(at_of, size_of, nothing, 1);
    CHECK(places_note(at_of, size_of, all, 2) == 0);
    put(g_stat, "77 (a_view) S 1");
    CHECK(places_note(at_of, size_of, all, 2) == -1 && !*note());
    put(g_stat, STAT("a_view", "4711"));

    char other[300];                                            /* taken away: ours, and only ours */
    snprintf(other, sizeof other, "%s/radio/places-%d9", g_root, (int)getpid());
    put(other, "another one's\n");
    CHECK(places_note(at_of, size_of, all, 2) == 0);
    places_withdraw();
    CHECK(access(g_path, F_OK) != 0 && access(other, F_OK) == 0);
    places_withdraw();

    CHECK(!g_over);
    char cmd[320];
    snprintf(cmd, sizeof cmd, "rm -rf %s", g_root);
    if (system(cmd)) return 2;
    printf("%s (%d checks)\n", fails ? "FAILED" : "picture_places: ok", checks);
    return fails != 0;
}
