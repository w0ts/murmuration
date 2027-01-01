/*
 * fpvos_power_keep_test.c: who asks for a power or a bandwidth, and what the receiver has then: a real session process, asked over its socket. It hangs
 * (SIGSTOP), dies at any step of a store, and its storage is slow or full.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#define _GNU_SOURCE
#include "faults.h"
#define open   f_open
#define write  f_write
#define fsync  f_fsync
#define rename f_rename
#define unlink f_unlink
#define mkdir  f_mkdir
#define rmdir  f_rmdir
#include "../../service/fpvos_power_files.c"
#undef open
#undef write
#undef fsync
#undef rename
#undef unlink
#undef mkdir
#undef rmdir
#define FPVOS_HELD_SESSION_PART
#include "fpvos_held_session.c"
#include "fpvos_power_ask.h"
#include "setup.h"

#include <poll.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <time.h>

static pid_t g_pid;
static unsigned g_number;

static int64_t now_ms(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000; }

/* ---- the asker ---- */

static int dial(void) {
    struct sockaddr_un at = { .sun_family = AF_UNIX };
    snprintf(at.sun_path, sizeof at.sun_path, "%s/run/fpvos/" FPVOS_ASK_FILE, g_dir);
    const int fd = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
    if (fd >= 0 && connect(fd, (struct sockaddr *)&at, sizeof at) == 0) return fd;
    if (fd >= 0) close(fd);
    return -1;
}
static int ask(const char *line) {
    const int fd = dial();
    if (fd >= 0 && send(fd, line, strlen(line), MSG_NOSIGNAL) < 0) { close(fd); return -1; }
    return fd;
}
/* The next line without its end, "" if there is none in time, "closed" */
static const char *hear(int fd, int ms) {
    static char line[4][FPVOS_ASK_LINE];
    static int at;
    char *l = line[at++ & 3];
    size_t n = 0;
    const int64_t until = now_ms() + ms;
    while (n < FPVOS_ASK_LINE - 1) {
        struct pollfd p = { .fd = fd, .events = POLLIN };
        const int64_t left = until - now_ms();
        if (left <= 0 || poll(&p, 1, (int)left) <= 0) return "";
        if (recv(fd, l + n, 1, 0) <= 0) return "closed";
        if (l[n] == '\n') break;
        n++;
    }
    l[n] = 0;
    return l;
}
/* Both answers as one: "taken saved", "refused other" */
static const char *whole(int fd) {
    static char all[4][80];
    static int at;
    char *a = all[at++ & 3];
    const char *first = hear(fd, 1000), *second = "";
    if (!strcmp(first, "1 taken")) second = hear(fd, 3000);
    snprintf(a, sizeof all[0], "%s%s%s", !strncmp(first, "1 ", 2) ? first + 2 : first, *second ? " " : "", !strncmp(second, "1 ", 2) ? second + 2 : second);
    if (fd >= 0) close(fd);
    return a;
}
static const char *power(const char *unit, int shown, int wanted) {
    char line[FPVOS_ASK_LINE];
    snprintf(line, sizeof line, "1 power 000000aa %u %s %d %d\n", ++g_number, unit, shown, wanted);
    return whole(ask(line));
}
static const char *width(int shown, int wanted) {
    char line[FPVOS_ASK_LINE];
    snprintf(line, sizeof line, "1 width 000000aa %u %d %d\n", ++g_number, shown, wanted);
    return whole(ask(line));
}
static const char *state(void) {
    const char *is = whole(ask("1 get\n"));
    fpvos_state s;
    SAY(strncmp(is, "state ", 6) != 0 || fpvos_state_read(is, &s), "it can be read: %s", is); /* nobody may be there yet */
    return is;
}

/* ---- the session ---- */

static void begin(void) {
    fflush(stdout);
    g_pid = fork();
    if (g_pid == 0) {
        char *av[] = { (char *)"x", (char *)"session", NULL };
        _exit(cmd_session(2, av));
    }
    for (int i = 0; i < 1000; i++, usleep(5000)) if (!strncmp(state(), "state", 5) && strcmp(has("run/word"), "-")) return;
    puts("RED   no session"), g_red++;
}
static int end(int sig) {
    int st = 0;
    if (sig) kill(g_pid, sig), kill(g_pid, SIGCONT);
    waitpid(g_pid, &st, 0);
    file("run/word", NULL), file("run/receiver", NULL);
    return WIFEXITED(st) ? WEXITSTATUS(st) : -WTERMSIG(st);
}
static void hangs(void) { int st; kill(g_pid, SIGSTOP); waitpid(g_pid, &st, WUNTRACED); }
static void wakes(void) { kill(g_pid, SIGCONT); }

/* What the receiver has: "1 0a1b2c3d 501 20", in time */
static const char *word(void) {
    static char w[4][60];
    static int at;
    char unit[9] = "", *o = w[at++ & 3];
    int pid = 0, valid = 0, mw = 0, mhz = 0, kept = 0;
    (void)sscanf(has("run/word"), "%d %d %8s %d %d %d", &pid, &valid, unit, &mw, &mhz, &kept);
    snprintf(o, sizeof w[0], "%d %s %d %d", valid, unit, mw, mhz);
    return o;
}
static int word_is(const char *want) {
    for (int i = 0; i < 400; i++, usleep(5000)) if (!strcmp(word(), want)) return 1;
    return 0;
}
static void linked(const char *unit) {
    char t[32], u[16] = "";
    snprintf(t, sizeof t, "linked %s\n", unit);
    file("run/receiver", t);
    for (int i = 0; i < 400 && strcmp(u, unit); i++, usleep(5000)) { int v = 0; (void)sscanf(has("run/word"), "%*d %d %8s", &v, u); if (!v) u[0] = 0; }
}
static void fresh(void) { anew(); g_number = 0; begin(); }

#define IS(got, want) do { const char *g_ = (got); SAY(!strcmp(g_, want), "%s: \"%s\", not \"%s\"", #got, g_, want); } while (0)
#define WORD(want) SAY(word_is(want), "the receiver has \"%s\", not \"%s\"", word(), want)

/* ---- the cases ---- */

static void choosing(void) {
    fresh();
    IS(state(), "state none - 0 - 20 saved");
    WORD("0 00000000 0 20");
    IS(power(NA, 25, 101), "refused none");
    IS(width(20, 40), "taken saved");
    WORD("0 00000000 0 40");
    linked(NA);
    WORD("1 " NA " 25 40");
    IS(state(), "state linked " NA " 25 never 40 saved");
    IS(power(NA, 25, 501), "taken saved");
    WORD("1 " NA " 501 40");
    IS(state(), "state linked " NA " 501 saved 40 saved");
    IS(power(NA, 25, 1001), "refused changed");
    IS(power(NB, 25, 101), "refused other");
    IS(power(NB, 101, 25), "refused other");
    file("run/receiver", "lost\n");
    for (int i = 0; i < 100 && strncmp(state(), "state lost", 10); i++) usleep(10000);
    IS(state(), "state lost " NA " 501 saved 40 saved");
    WORD("1 " NA " 501 40");
    IS(power(NA, 501, 201), "taken saved");
    linked(NB);
    WORD("1 " NB " 25 40");
    IS(power(NA, 201, 501), "refused other");
    IS(power(NA, 999, 101), "refused form");
    IS(power(NA, 25, 101), "taken saved"); /* lower, for one that is not linked, whatever was shown */
    WORD("1 " NB " 25 40");
    IS(power(NB, 25, 201), "taken saved");
    linked(NA);
    WORD("1 " NA " 101 40");
    IS(width(20, 40), "taken saved"); /* the same */
    IS(width(20, 10), "taken saved");
    IS(width(20, 40), "refused changed");
    SAY(end(SIGTERM) == 0 && access("/dev/null", F_OK) == 0 && dial() < 0, "it ends, and nobody is there any more");
    begin();
    IS(state(), "state none - 0 - 10 saved");
    IS(power(NB, 501, 101), "taken saved"); /* known by its file, before any link */
    linked(NB);
    WORD("1 " NB " 101 10");
    linked(NA);
    WORD("1 " NA " 101 10");
    SAY(!strcmp(has("run/too_many"), "-"), "the receiver has a socket, a pipe or memory of the session");
    end(SIGTERM);
}

static void numbers(void) {
    fresh();
    linked(NA);
    IS(whole(ask("1 power 00000001 5 " NA " 25 501\n")), "taken saved");
    IS(whole(ask("1 power 00000001 5 " NA " 25 501\n")), "taken saved");
    IS(whole(ask("1 power 00000001 5 " NA " 501 25\n")), "refused old");
    IS(whole(ask("1 power 00000001 4 " NA " 501 25\n")), "refused old");
    IS(whole(ask("1 power 00000001 6 " NA " 501 25\n")), "taken saved");
    IS(whole(ask("1 power 00000002 1 " NA " 25 201\n")), "taken saved");
    IS(whole(ask("1 power 00000001 6 " NA " 501 25\n")), "taken saved"); /* the answer was lost: asked again after a later choice */
    WORD("1 " NA " 201 20");
    for (int i = 0; i < 40; i++) { char l[FPVOS_ASK_LINE]; snprintf(l, sizeof l, "1 power %08x 1 " NA " 201 201\n", 256 + i); IS(whole(ask(l)), "taken saved"); }
    WORD("1 " NA " 201 20");
    /* for each unit by itself: in a hang the receiver lowers A, then B, and the later one is read first */
    linked(NB);
    IS(power(NB, 25, 501), "taken saved");
    IS(whole(ask("1 power 00000009 8 " NB " 501 25\n")), "taken saved");
    IS(whole(ask("1 power 00000009 7 " NA " 201 25\n")), "taken saved");
    IS(whole(ask("1 width 00000009 1 20 10\n")), "taken saved");
    IS(whole(ask("1 power 00000009 7 " NB " 25 101\n")), "refused old");
    linked(NA);
    WORD("1 " NA " 25 10");
    end(SIGTERM);
}

static void broken(void) {
    static const char *const bad[] = { "\n", "get\n", "1 get \n", " 1 get\n", "1 get\r\n", "2 get\n", "1 power\n", "1 power 1 1 " NA " 25 501\n", "1 power 00000001 0 " NA " 25 501\n",
        "1 power 00000001 01 " NA " 25 501\n", "1 power 00000001 -1 " NA " 25 501\n", "1 power 00000001 4294967296 " NA " 25 501\n", "1 power 00000001 1 0A1B2C3D 25 501\n",
        "1 power 00000001 1 " NA " 25 502\n", "1 power 00000001 1 " NA " 25 26\n", "1 power 00000001 1 " NA " 25 99999999999\n", "1 power 00000001 1 " NA " 25 501 \n",
        "1 power 00000001 1 " NA " 25 501\nx", "1 power 00000001 1 " NA " 25  501\n", "1 width 00000001 1 20 80\n", "1 width 00000001 1 " NA " 20 40\n",
        "1 power 00000001 1 0a1b2c 25 501\n", "1 power 00000001 1 0a1b2c3d4e 25 501\n",
        "1 get 000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000\n" };
    fresh();
    linked(NA);
    for (size_t i = 0; i < sizeof bad / sizeof bad[0]; i++) SAY(!strcmp(whole(ask(bad[i])), "refused form"), "a broken request, %d", (int)i);
    int idle[40];
    for (int i = 0; i < 40; i++) idle[i] = ask(i & 1 ? "" : "1 pow"); /* they never finish */
    usleep(1500000);
    IS(state(), "state linked " NA " 25 never 20 saved");
    for (int i = 0; i < 40; i++) if (idle[i] >= 0) close(idle[i]);
    srand(7);
    for (int i = 0; i < 300; i++) {
        char l[90] = "1 power 00000001 1 " NA " 25 501\n";
        for (int k = 0; k < 1 + rand() % 3; k++) l[rand() % (int)(strlen(l) - 1)] = (char)(1 + rand() % 255);
        const int fd = ask(l);
        if (fd >= 0) close(fd);
    }
    IS(state(), "state linked " NA " 25 never 20 saved");
    end(SIGTERM);
}

/* The store of the first one has begun: until then the next one would take its place */
static int stores(int fd) {
    IS(hear(fd, 1000), "1 taken");
    for (int i = 0; i < 1000 && !g_f->held; i++) usleep(1000);
    SAY(g_f->held, "nothing is being stored");
    return fd;
}

/* A slow store does not bring back what is over */
static void slow(void) {
    fresh();
    linked(NA);
    g_f->hold = 1;
    const int up = ask("1 power 00000001 1 " NA " 25 501\n");
    (void)stores(up);
    WORD("1 " NA " 501 20");
    IS(state(), "state linked " NA " 501 saving 20 saved");
    const int64_t t0 = now_ms();
    const int down = ask("1 power 00000002 1 " NA " 501 25\n");
    IS(hear(down, 1000), "1 taken");
    SAY(now_ms() - t0 < 300, "answered in %d ms", (int)(now_ms() - t0));
    WORD("1 " NA " 25 20");
    g_f->hold = 0;
    int back = 0;
    for (int i = 0; i < 300; i++, usleep(1000)) back |= strcmp(word(), "1 " NA " 25 20") != 0;
    SAY(!back, "501 was handed over again after 25");
    IS(hear(up, 1000), "1 saved");
    IS(hear(down, 1000), "1 saved");
    close(up), close(down);
    /* one that waits is replaced */
    g_f->hold = 1;
    const int a = stores(ask("1 power 00000001 2 " NA " 25 101\n")), b = ask("1 power 00000002 2 " NA " 101 201\n"), c = ask("1 power 00000003 1 " NA " 201 501\n");
    IS(hear(c, 1000), "1 taken");
    g_f->hold = 0;
    IS(whole(c), "saved");
    IS(whole(a), "saved");
    IS(whole(b), "taken replaced");
    /* and nobody who waits for the storage keeps another one from asking for less */
    g_f->hold = 1;
    int waits[24];
    for (int i = 0; i < 24; i++) {
        char l[FPVOS_ASK_LINE];
        snprintf(l, sizeof l, "1 power %08x 1 " NA " 501 501\n", 100 + i);
        waits[i] = ask(l);
        if (!i) (void)stores(waits[i]);
        else IS(hear(waits[i], 1000), "1 taken");
    }
    IS(hear(waits[0], 200), ""); /* it is being stored, and waits for that */
    IS(hear(waits[1], 1000), "1 replaced"); /* and these have their answer: they take no place */
    IS(hear(waits[22], 1000), "1 replaced");
    const int less = ask("1 power 000000bb 1 " NA " 501 25\n");
    IS(hear(less, 1000), "1 taken");
    WORD("1 " NA " 25 20");
    g_f->hold = 0;
    IS(whole(less), "saved");
    IS(hear(waits[0], 1000), "1 saved");
    for (int i = 0; i < 24; i++) if (waits[i] >= 0) close(waits[i]);
    /* one asker that repeats itself on new connections, and keeps the old ones, fills all places */
    IS(power(NA, 25, 201), "taken saved");
    g_f->hold = 1;
    for (int i = 0; i < 24; i++) {
        waits[i] = ask("1 power 000000cc 1 " NA " 201 201\n");
        if (!i) (void)stores(waits[i]);
        else IS(hear(waits[i], 1000), "1 taken");
    }
    IS(hear(waits[0], 200), "closed");
    const int least = ask("1 power 000000bb 2 " NA " 201 25\n");
    IS(hear(least, 1000), "1 taken");
    WORD("1 " NA " 25 20");
    g_f->hold = 0;
    IS(whole(least), "saved");
    for (int i = 0; i < 24; i++) if (waits[i] >= 0) close(waits[i]);
    end(SIGKILL);
    begin(), linked(NA);
    WORD("1 " NA " 25 20");
    /* it ends while it stores: that is waited for */
    IS(power(NA, 25, 501), "taken saved");
    g_f->hold = 1;
    const int last = ask("1 power 000000bb 3 " NA " 501 101\n");
    (void)stores(last);
    kill(g_pid, SIGTERM);
    usleep(150000);
    g_f->hold = 0;
    IS(hear(last, 1000), "1 saved");
    close(last);
    SAY(end(0) == 0, "it ends");
    begin(), linked(NA);
    WORD("1 " NA " 101 20");
    end(SIGTERM);
}

/* The session hangs, and who asked has given up */
static void late(void) {
    fresh();
    linked(NA);
    IS(power(NA, 25, 201), "taken saved");
    hangs();
    int fd = ask("1 power 00000001 1 " NA " 201 501\n");
    IS(hear(fd, 300), "");
    close(fd);
    fd = ask("1 width 00000001 2 20 5\n"), close(fd);
    wakes();
    usleep(400000);
    WORD("1 " NA " 201 20");
    hangs();
    fd = ask("1 power 00000001 3 " NA " 201 25\n"), close(fd);
    wakes();
    WORD("1 " NA " 25 20");
    IS(power(NA, 25, 201), "taken saved");
    /* "500" waits in the hanging session, then the pilot goes down. Both are there when it wakes, in this order and the other */
    for (int turn = 0; turn < 2; turn++) {
        char up[FPVOS_ASK_LINE], down[FPVOS_ASK_LINE];
        snprintf(up, sizeof up, "1 power 00000005 %d " NA " 201 501\n", turn + 1);
        snprintf(down, sizeof down, "1 power 00000006 %d " NA " 201 25\n", turn + 1);
        hangs();
        const int one = ask(turn ? down : up), two = ask(turn ? up : down);
        wakes();
        IS(whole(two), turn ? "refused changed" : "taken saved");
        close(one);
        WORD("1 " NA " 25 20");
        IS(power(NA, 25, 201), "taken saved");
    }
    /* A is lowered in the hang, B links, A comes back */
    hangs();
    fd = ask("1 power 00000007 1 " NA " 201 25\n");
    file("run/receiver", "linked " NB "\n");
    usleep(50000);
    wakes();
    IS(whole(fd), "taken saved");
    linked(NB), linked(NA);
    WORD("1 " NA " 25 20");
    end(SIGTERM);
}

/* The two cases of the review of v4, and storage that fails */
static void full(void) {
    fresh();
    linked(NA);
    IS(power(NA, 25, 501), "taken saved");
    linked(NB), linked(NA);
    IS(power(NA, 501, 25), "taken saved");
    file("own/unit", "\xff\xff\n"); /* 1: only the old mark is damaged */
    linked(NB), linked(NA);
    WORD("1 " NA " 25 20");
    linked(NB);
    g_f->fail = 1, g_f->on = 1; /* 2: 500 for B while nothing can be written */
    IS(power(NB, 25, 501), "taken notsaved");
    IS(state(), "state linked " NB " 501 notsaved 20 saved");
    for (int i = 0; i < 4; i++) { /* over losses: each its own */
        linked(NA);
        WORD("1 " NA " 25 20");
        linked(NB);
        WORD("1 " NB " 501 20");
    }
    end(SIGTERM);
    faults_clear();
    begin(), linked(NA);
    WORD("1 " NA " 25 20");
    linked(NB);
    WORD("1 " NB " 25 20");
    /* a lower one that cannot be stored: less than before, or the old one, but only when nothing works at all */
    IS(power(NB, 25, 501), "taken saved");
    g_f->fail = g_f->step + 3, g_f->on = 1; /* it can still be emptied */
    IS(power(NB, 501, 101), "taken notsaved");
    WORD("1 " NB " 101 20");
    end(SIGKILL);
    faults_clear();
    begin(), linked(NB);
    WORD("1 " NB " 25 20");
    end(SIGTERM);
}

/* It dies at every step of a lower choice */
static void dies(void) {
    for (int at = 1; at < 9; at++) {
        fresh();
        linked(NA);
        IS(power(NA, 25, 501), "taken saved");
        g_f->die = g_f->step + at;
        const int fd = ask("1 power 00000001 1 " NA " 501 101\n");
        const char *said = whole(fd);
        if (at <= 7) SAY(end(0) == 77, "it did not die at step %d", at); else end(SIGKILL);
        faults_clear();
        begin(), linked(NA);
        const int is = atoi(word() + 11);
        SAY(is == 101 || is == 25 || (is == 501 && at <= 2), "it died before step %d (%s): the next one has %d mW", at, said, is);
        end(SIGTERM);
    }
}

/* Receivers come and go: the same air unit has its power at once */
static void receivers(void) {
    fresh();
    linked(NA);
    IS(power(NA, 25, 501), "taken saved");
    for (int i = 0; i < 6; i++) {
        int was = 0, is = 0;
        (void)sscanf(has("run/word"), "%d", &was);
        file("run/receiver", i == 5 ? "crash\n" : "anew\n");
        for (int j = 0; j < 1000; j++, usleep(2000)) if (sscanf(has("run/word"), "%d", &is) == 1 && is != was) break;
        SAY(is != was && !strcmp(word(), "1 " NA " 501 20"), "receiver %d begins with \"%s\"", i, word());
        SAY(!strncmp(state(), "state lost", 10), "and is linked to none: %s", state());
        linked(NA);
    }
    end(SIGTERM);
}

/* Any order: choices, other units, slow and full storage, a session that dies: against what a model says */
static void any(unsigned seed, int steps) {
    static const int levels[] = { 25, 101, 201, 501 };
    static const char *const names[] = { NA, NB, NC };
    int counts[3] = { 25, 25, 25 }, least[3] = { 25, 25, 25 }, most[3] = { 25, 25, 25 }, cur = 0, wrong = 0;
    fresh();
    srand(seed);
    linked(names[cur]);
    for (int s = 0; s < steps && !wrong; s++) {
        const int does = rand() % 12;
        if (does < 6) {
            const int u = rand() % 4 ? cur : rand() % 3, want = levels[rand() % 4], shown = rand() % 4 ? counts[u] : levels[rand() % 4];
            const char *said = power(names[u], shown, want);
            const int taken = !strncmp(said, "taken", 5);
            if (taken && want > counts[u] && (u != cur || shown != counts[u])) wrong = 1;
            if (!taken && want <= counts[u] && u == cur) wrong = 2;
            if (taken) {
                counts[u] = want;
                if (!strcmp(said, "taken saved")) least[u] = most[u] = want;
                else if (want < most[u]) least[u] = 25; /* not saved: what the file has is not known, but not more than it had */
            }
        } else if (does < 9) {
            cur = rand() % 3;
            linked(names[cur]);
        } else if (does == 9) {
            g_f->fail = rand() % 2 ? g_f->step + 1 + rand() % 7 : 0, g_f->on = rand() % 2;
        } else if (does == 10) {
            char cmd[60];
            snprintf(cmd, sizeof cmd, ": > own/unit-%s; printf '\\377' > own/unit", names[rand() % 3]);
            sh(cmd);
        } else {
            end(SIGKILL);
            faults_clear();
            begin();
            linked(names[cur]);
            for (int u = 0; u < 3; u++) {
                linked(names[u]);
                const int is = atoi(word() + 11);
                if (is < 25 || (is > most[u] && is > counts[u])) wrong = 3;
                counts[u] = least[u] = most[u] = is;
            }
            linked(names[cur]);
        }
        char w[60];
        snprintf(w, sizeof w, "1 %s %d 20", names[cur], counts[cur]);
        if (!wrong && !word_is(w)) wrong = 4;
        if (wrong) SAY(0, "seed %u, step %d: %d: the receiver has \"%s\", the model \"%s\"", seed, s, wrong, word(), w);
    }
    SAY(!wrong, "seed %u", seed);
    end(SIGTERM);
}

int main(int argc, char **argv) {
    signal(SIGTERM, on_signal);
    if (argc > 1 && !strcmp(argv[1], "join")) return stand_in(argc, argv);
    setup();
    const char *only = argc > 1 ? argv[1] : "";
    static const struct { const char *name; void (*fn)(void); } k[] = { { "choosing", choosing }, { "numbers", numbers }, { "broken", broken }, { "slow", slow }, { "late", late },
                                                                      { "full", full }, { "dies", dies }, { "receivers", receivers } };
    for (size_t i = 0; i < sizeof k / sizeof k[0]; i++) if (!*only || !strcmp(only, k[i].name)) printf("-- %s\n", k[i].name), k[i].fn();
    if (!*only || !strcmp(only, "any")) puts("-- any");
    if (!*only || !strcmp(only, "any")) for (unsigned s = 1; s <= 12; s++) any(s, 60);
    anew(), sh("rm -rf own run page"), (void)rmdir(g_dir);
    printf("%d of %d red\n", g_red, g_all);
    return g_red != 0;
}
