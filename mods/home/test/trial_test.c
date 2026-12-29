/*
 * trial.c with a made-up UI of DJI's that ends, hangs or goes on with the user's own picture, and jpeg_ok.h with damaged
 * tables. Each start of the UI is a process. On Linux only (given.sh).   trial_test <empty folder> <Home's assets>
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

#include "background.h"
#include "give.h"
#include "jpeg_ok.h"
#include "trial.h"

static int bad, all_checks;
#define CHECK(x) do { all_checks++; if (!(x)) { bad++; printf("line %d: %s\n", __LINE__, #x); } } while (0)
#define DJIS "/system/etc/extern_bitmap/background_disconnect.jpg"
#define NOTE "data-home/tried/background"
enum { DIES = 1, HANGS, LIVES, SHORT /* ends in order, before it is known to be good */, LATER /* never opens it */, AWAY /* the user picks another meanwhile */ };
enum { GOT_PLAIN, GOT_OWN, WRONG_ORDER, SAYS_NOTHING, NOT_GOOD, GOT_NONE, DIED };

static char dir[200], g_choice[64] = "My picture";
static int g_hangs, g_syncs, g_sync_fails;
static unsigned char pic[600000];
static size_t pic_n;

int fsync(int fd) {                             /* in place of libc's */
    if (g_sync_fails) { errno = EIO; return -1; }
    g_syncs++;
    return (int)syscall(SYS_fsync, fd);
}
static char *at(const char *name) { static char p[4][300]; static int i; i = (i + 1) & 3; snprintf(p[i], sizeof p[i], "%s/%s", dir, name); return p[i]; }
static void put(const char *name, const void *b, size_t n) {
    FILE *f = fopen(at(name), "w");
    if (!f || fwrite(b, 1, n, f) != n || fclose(f) != 0) { perror(name); exit(2); }
}
static int has(const char *name, const char *want) {
    char b[1000] = "";
    FILE *f = fopen(at(name), "r");
    if (!f) return 0;
    b[fread(b, 1, sizeof b - 1, f)] = 0;
    fclose(f);
    return strstr(b, want) != NULL;
}
static int cfg_get(const char *mod, const char *key, char *out, int n) { return mod || strcmp(key, "background") ? -1 : snprintf(out, (size_t)n, "%s", g_choice); }
static int path(int kind, const char *mod, char *out, int n) {
    return snprintf(out, (size_t)n, "%s/%s-%s", dir, kind == TG_PATH_KIND_CONFIG ? "conf" : kind == TG_PATH_KIND_DATA ? "data" : "files", mod ? mod : "home");
}
static void logs(char level, const char *mod, const char *fmt, ...) { (void)level; (void)mod; (void)fmt; }
static int ui_post(void (*fn)(void *), void *arg) { if (!g_hangs) fn(arg); return 0; }
static const tg_display_api display = { .ui_post = ui_post };
static const void *service(const char *name, int version) { (void)version; return strcmp(name, TG_SERVICE_DISPLAY) ? NULL : &display; }

static int wait_good(void) {
    for (int i = 0; i < 60; i++) { if (has(NOTE, "state=good")) return 1; usleep(50000); }
    return 0;
}
static void ui(int how) {
    static tg_host host = { .cfg_get = cfg_get, .path = path, .log = logs, .service_get = service };
    struct stat st;
    g_hangs = how == HANGS;
    background_init(&host);
    if (given_write(at("given"), "abc") != 0) _exit(SAYS_NOTHING);
    if (how == LATER) _exit(GOT_PLAIN);
    (void)stat(DJIS, &st);                      /* as the picture loader does first */
    const int was_good = has(NOTE, "state=good"), before = g_syncs, fd = open(DJIS, O_RDONLY);
    struct stat got, plain;
    if (fd < 0) _exit(GOT_NONE);
    if (fstat(fd, &got) == 0 && stat(at("files-home/assets/plain.jpg"), &plain) == 0 && got.st_ino == plain.st_ino) _exit(GOT_PLAIN);
    if (!was_good && (!has(NOTE, "state=trying") || g_syncs < before + 2)) _exit(WRONG_ORDER);      /* the note and its folder */
    if (how == DIES) abort();
    if (how == HANGS) { usleep(3 * TRIAL_HEALTHY_MS * 1000); abort(); }
    if (how == SHORT) _exit(GOT_OWN);
    background_changed();                       /* some other setting, while it is being tried */
    if (how == AWAY) { snprintf(g_choice, sizeof g_choice, "Stars"); background_changed(); }
    _exit(wait_good() ? GOT_OWN : NOT_GOOD);
}
static int start(int how) {
    int s = 0;
    fflush(NULL);
    const pid_t pid = fork();
    if (pid == 0) { const struct rlimit none = { 0, 0 }; (void)setrlimit(RLIMIT_CORE, &none); ui(how); }
    if (waitpid(pid, &s, 0) != pid) exit(2);
    return WIFSIGNALED(s) ? DIED : WEXITSTATUS(s);
}
static void own(int last) { pic[pic_n - 3] = (unsigned char)last; put("data-home/background_disconnect.jpg", pic, pic_n); }     /* another picture each */
static void choose(const char *what) { snprintf(g_choice, sizeof g_choice, "%s", what); }
#define FAILED "background=" TRIAL_FAILED "\n"

static void tries(void) {
    own(1);
    CHECK(start(DIES) == DIED && has(NOTE, "state=trying"));
    CHECK(start(DIES) == GOT_PLAIN && has("given", FAILED));             /* it starts, with the plain one */
    CHECK(start(LIVES) == GOT_PLAIN && has("given", FAILED));            /* and stays so */
    choose("DJI picture");
    CHECK(start(LIVES) == GOT_PLAIN && has("given", "background=ok\n"));
    choose("My picture");
    CHECK(start(DIES) == DIED);                                         /* the user wanted to try again */
    CHECK(start(DIES) == GOT_PLAIN);
    own(2);
    CHECK(start(LIVES) == GOT_OWN && has(NOTE, "state=good") && has("given", "background=ok\n"));       /* another file is another try */
    struct stat a, b;
    CHECK(stat(at(NOTE), &a) == 0 && start(LIVES) == GOT_OWN && stat(at(NOTE), &b) == 0 && a.st_ino == b.st_ino);     /* nothing is written any more */
    own(3);
    CHECK(start(HANGS) == DIED && start(LIVES) == GOT_PLAIN);            /* its thread goes on, the UI does not */
    own(4);
    CHECK(start(SHORT) == GOT_OWN && start(LIVES) == GOT_PLAIN);         /* switched off at once: nobody knows */
    own(5);
    CHECK(start(LATER) == GOT_PLAIN && has(NOTE, "state=chosen") && start(LIVES) == GOT_OWN);    /* it was never opened: no failure */
    own(6);
    CHECK(start(AWAY) == GOT_OWN && has(NOTE, "state=good"));
    choose("My picture");
}

/* Whatever the note is, DJI's UI starts */
static void odd_notes(void) {
    static const char *const ODD[] = { "", "state=trying\n", "state=trying\nbytes=1\nsum=2\n", "\xff\xff\xff\xff", "state=what\nbytes=5\nsum=1\n" };
    own(7);
    for (size_t i = 0; i < sizeof ODD / sizeof *ODD; i++) { put(NOTE, ODD[i], strlen(ODD[i])); CHECK(start(SHORT) == GOT_OWN); }
    static char large[100000];
    put(NOTE, large, sizeof large); CHECK(start(SHORT) == GOT_OWN);
    CHECK(unlink(at(NOTE)) == 0 && mkfifo(at(NOTE), 0600) == 0 && start(SHORT) == GOT_OWN);
    CHECK(unlink(at(NOTE)) == 0 && mkdir(at(NOTE), 0700) == 0 && start(DIES) == GOT_PLAIN && has("given", "background=" TRIAL_NO_NOTE));
    CHECK(rmdir(at(NOTE)) == 0 && rmdir(at("data-home/tried")) == 0);
    put("data-home/tried", "x", 1); CHECK(start(DIES) == GOT_PLAIN);
    CHECK(unlink(at("data-home/tried")) == 0);
    g_sync_fails = 1; CHECK(start(DIES) == GOT_PLAIN && has("given", "background=" TRIAL_NO_NOTE)); g_sync_fails = 0;
    CHECK(start(LIVES) == GOT_OWN);
}

/* ---- jpeg_ok.h ---- */
static long find(int kind) {
    for (size_t i = 2; i + 4 < pic_n; i += 2 + (size_t)(pic[i + 2] << 8 | pic[i + 3])) if (pic[i] == 0xff && pic[i + 1] == kind) return (long)i + 4;
    printf("no segment %02x\n", kind);
    exit(2);
}
static const char *with(long at_byte, int v) {
    const unsigned char was = pic[at_byte];
    pic[at_byte] = (unsigned char)v;
    put("one.jpg", pic, pic_n);
    pic[at_byte] = was;
    return jpeg_why(at("one.jpg"));
}
static int damaged(long at_byte, int v) { const char *why = with(at_byte, v); return why && !strcmp(why, JPEG_BROKEN); }
static void tables(void) {
    const long q = find(0xdb), h = find(0xc4), f = find(0xc0), s = find(0xda);
    CHECK(!with(0, 0xff));                      /* as it is */
    CHECK(damaged(q, 4) && damaged(q, 0x10) && damaged(q + 5, 0) && damaged(q - 1, pic[q - 1] - 1));
    CHECK(damaged(h, 0x20) && damaged(h, 2) && damaged(h + 1, 3) && damaged(h + 16, 255) && damaged(h + 17, 12) && damaged(h + 8, pic[h + 8] + 1));
    CHECK(damaged(f + 8, 3) && damaged(f + 9, pic[f + 6]));
    CHECK(damaged(s, 1) && damaged(s + 1, 9) && damaged(s + 2, 0x22) && damaged(s + 7, 1) && damaged(s + 8, 62) && damaged(s + 9, 1));
    CHECK(damaged(s + 5000, 0xff) || pic[s + 5001] == 0);
    int head = 0, whole = 0;
    enum { N = 2000 };
    srand(1);
    for (int i = 0; i < N; i++) { const long p = 2 + rand() % (s + 8); head += with(p, pic[p] ^ (1 << rand() % 8)) == NULL; }
    for (int i = 0; i < N; i++) { const long p = (long)((size_t)rand() % pic_n); whole += with(p, pic[p] ^ (1 << rand() % 8)) == NULL; }
    printf("one bit wrong, still taken: %d of %d in the head and the tables, %d of %d anywhere\n", head, N, whole, N);
}

int main(int argc, char **argv) {
    char p[400];
    if (argc < 3) return 2;
    snprintf(dir, sizeof dir, "%s", argv[1]);
    snprintf(p, sizeof p, "%s/stars.jpg", argv[2]);
    FILE *f = fopen(p, "r");
    if (!f || !(pic_n = fread(pic, 1, sizeof pic, f)) || fclose(f) != 0) return 2;
    snprintf(p, sizeof p, "cd '%s' && mkdir data-home files-home && cp -R '%s' files-home/assets", dir, argv[2]);
    if (system(p) != 0) return 2;
    tables();
    tries();
    odd_notes();
    printf("trial: %d checks, %d failed\n", all_checks, bad);
    return bad != 0;
}
