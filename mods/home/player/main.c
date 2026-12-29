/* main.c: home_player <file> <ms> [<percent>]. The percent: for a replay, less than 0: backwards. Shows a recording and does what is written to it (ui/player.h says what). It ends when
 * that pipe does, so also when Home dies. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#if defined(__linux__)
#include <sys/prctl.h>
#endif

#include "first_to_go.h"
#include "guard.h"
#include "preview.h"
#include "show.h"

enum { SAY_US = 100000, LOOK_US = 500000 /* for an aircraft */, ROOM_US = 3000000 /* so long for a little more memory. Home waits 6 s for the first word */, AGAIN_US = 250000, ENDS_S = 2, OWN_SPEED = 100, FASTEST = 400 };

typedef struct { int go; int64_t seek; int percent, closed, any; } wishes;      /* go: -1, percent: 0 when nothing was asked; only the newest counts */

static volatile sig_atomic_t g_end;
static int g_wake[2] = { -1, -1 };

static int64_t now_us(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000000 + t.tv_nsec / 1000;
}

/* Should the driver not let go, the alarm ends the program all the same */
static void on_end(int sig) {
    const int e = errno;
    (void)sig;
    g_end = 1;
    alarm(ENDS_S);
    if (write(g_wake[1], "x", 1) < 0) errno = e;
    errno = e;
}

static int prepare(void) {
    if (pipe(g_wake) != 0) return -1;
    for (int i = 0; i < 2; i++) { fcntl(g_wake[i], F_SETFL, O_NONBLOCK); fcntl(g_wake[i], F_SETFD, FD_CLOEXEC); }
    fcntl(0, F_SETFL, O_NONBLOCK);
    fcntl(1, F_SETFL, O_NONBLOCK);          /* a Home that does not read must not stop the picture */
    signal(SIGPIPE, SIG_IGN);
    signal(SIGTERM, on_end);
    signal(SIGINT, on_end);
    signal(SIGHUP, on_end);
#if defined(__linux__)
    prctl(PR_SET_PDEATHSIG, SIGTERM);
#endif
    return 0;
}

static int is_speed(int percent) { return percent && percent >= -FASTEST && percent <= FASTEST; }

static void wish(wishes *w, const char *line) {
    if (!strcmp(line, "pause")) w->go = 0;
    else if (!strcmp(line, "go")) w->go = 1;
    else if (!strncmp(line, "seek ", 5)) w->seek = atoll(line + 5);
    else if (!strncmp(line, "speed ", 6) && is_speed(atoi(line + 6))) w->percent = atoi(line + 6);
    else return;
    w->any = 1;
}

static wishes read_wishes(void) {
    static char line[64];
    static size_t have;
    wishes w = { .go = -1, .seek = -1 };
    for (char c;;) {
        const ssize_t n = read(0, &c, 1);
        if (n < 0 && errno == EINTR) continue;
        if (n < 0 && errno == EAGAIN) return w;
        if (n <= 0) { w.closed = 1; return w; }
        if (c != '\n') { if (have < sizeof line - 1) line[have++] = c; continue; }
        line[have] = 0;
        have = 0;
        wish(&w, line);
    }
}

static void tell(const char *text) { if (write(1, text, strlen(text)) < 0 && errno == EPIPE) g_end = 1; }

static void tell_why(const char *why) {
    char s[160];
    fprintf(stderr, "player: %s\n", why);
    snprintf(s, sizeof s, "why %s\n", why);
    tell(s);
}

static void tell_place(const show *w) {
    char s[64];
    const int end = w->ended && w->percent > 0;
    snprintf(s, sizeof s, "at %lld %s\n", (long long)(end ? w->s->us : w->at) / 1000, end ? "end" : w->ended ? "start" : w->goes ? "go" : "pause");
    tell(s);
}

static void wait_for(int64_t us) {
    struct pollfd p[2] = { { .fd = 0, .events = POLLIN }, { .fd = g_wake[0], .events = POLLIN } };
    char b[64];
    if (us > 0) (void)poll(p, 2, (int)((us + 999) / 1000));
    while (read(g_wake[0], b, sizeof b) == (ssize_t)sizeof b) { }
}

/* NULL: it was asked to end */
static const char *play_it(show *w) {
    int64_t said = 0, looked = now_us();
    int measured = 0;
    while (!g_end) {
        const wishes asked = read_wishes();
        int64_t now = now_us();
        if (asked.closed) return NULL;
        if (asked.seek >= 0) show_jump(w, asked.seek * 1000, now);
        if (asked.percent) show_speed(w, asked.percent, now);
        if (asked.go >= 0) show_go(w, asked.go, now);
        const int64_t next = show_step(w, now);
        if (w->why) return w->why;
        if (now - looked >= LOOK_US) {
            const char *why = guard_aircraft();
            if (why) return why;
            looked = now;
        }
        now = now_us();
        if (w->shown && !measured) { guard_say_used("the first picture is shown"); measured = 1; }
        if ((w->shown && now - said >= SAY_US) || asked.any) { tell_place(w); said = now; }
        wait_for(next - now);
    }
    return NULL;
}

/* Backwards it is smoother with more pictures: as many as there is room for */
static void take_more(const source *s) {
    for (int n = PICTURES_BACK; n > PICTURES; n--) {
        out_take_pictures(n);
        if (guard_has(out_needs_kb(s))) return;
    }
    out_take_pictures(PICTURES);
}

/* Home has closed the pipe. Wishes stay in it */
static int is_closed(void) {
    struct pollfd p = { .fd = 0, .events = POLLIN };
    return poll(&p, 1, 0) > 0 && (p.revents & (POLLHUP | POLLERR));
}

/* What is free goes up and down by some MB from one second to the next: when a little is missing it is asked for again. NULL: there is
 * room, or it was asked to end */
static const char *wait_for_room(int need_kb) {
    for (const int64_t until = now_us() + ROOM_US;;) {
        int close = 0;
        const char *why = guard_memory(need_kb, &close);
        if (!why || !close || now_us() >= until) return why;
        struct pollfd end = { .fd = g_wake[0], .events = POLLIN };
        (void)poll(&end, 1, AGAIN_US / 1000);
        if (g_end || is_closed()) { g_end = 1; return NULL; }
        if ((why = guard_aircraft())) return why;
    }
}

static int run(const char *path, int64_t from_us, int percent) {
    source s;
    show w = { .s = NULL };
    const char *why = guard_aircraft();
    if (why || source_open(&s, path, &why) != SOURCE_OK) { tell_why(why); return 1; }
    if (percent) take_more(&s);
    why = wait_for_room(out_needs_kb(&s));
    if (why) tell_why(why);
    if (why || g_end) { source_close(&s); return why != NULL; }
    fprintf(stderr, "player: %d x %d, H.26%d%s, %lld ms, %d pictures\n", s.w, s.h, s.codec == SOURCE_H264 ? 4 : 5, s.reorders ? ", reordered" : "", (long long)s.us / 1000, out_pictures());
    why = "No memory";
    if (show_begin(&w, &s, from_us, percent ? percent : OWN_SPEED, now_us()) == 0 && out_open(&s, g_wake[1], &why) == 0) why = play_it(&w);
    guard_say_used("at the end");
    alarm(ENDS_S);                          /* from here on it ends, also when a driver does not let go */
    out_close();                            /* the screen first */
    if (why) tell_why(why);
    fprintf(stderr, "player: %u shown, %u too late\n", w.shown, w.late);
    if (w.b.rounds) fprintf(stderr, "player: backwards: %u rounds, waited %u times, %.0f pictures a second, groups of %lld, every %d.\n", w.b.rounds, w.b.waits, w.b.speed, (long long)w.b.group, w.b.every);
    show_end(&w);
    source_close(&s);
    return why != NULL;
}

int main(int argc, char **argv) {
    if (argc == 4 && !strcmp(argv[1], "--picture")) {
#if defined(__linux__)
        prctl(PR_SET_PDEATHSIG, SIGTERM);
#endif
        first_to_go();
        _exit(preview_make(argv[2], argv[3]));
    }
    const int percent = argc == 4 ? atoi(argv[3]) : 0;
    if (argc < 3 || argc > 4 || (argc == 4 && !is_speed(percent))) { fprintf(stderr, "home_player <file> <ms> [<percent>], or --picture <file> <picture>\n"); return 2; }
    if (prepare() != 0) { tell_why("The player cannot start"); return 1; }
    first_to_go();
    const int r = run(argv[1], atoll(argv[2]) * 1000, percent);
    fflush(NULL);
    _exit(r);                               /* DJI's libraries must not clean up: that can hang. The kernel frees the decoder */
}
