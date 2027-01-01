/*
 * fpvos_power_say.c: see fpvos_power_say.h.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <errno.h>
#include <fcntl.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <time.h>
#include <unistd.h>

#include "fpvos_power_say.h"
#include "fpvos_session.h"

/* Who asks: another number for each program, never 0 */
static uint32_t say_asker(void) {
    static uint32_t id;
    uint32_t was = __atomic_load_n(&id, __ATOMIC_RELAXED), now = 0u;
    if (was) return was;
    struct timespec t = { 0 };
    const int fd = open("/dev/urandom", O_RDONLY | O_CLOEXEC);
    if (fd < 0 || read(fd, &now, sizeof now) != (ssize_t)sizeof now) {
        (void)clock_gettime(CLOCK_MONOTONIC, &t);
        now = (uint32_t)getpid() << 16 ^ (uint32_t)t.tv_nsec ^ (uint32_t)t.tv_sec;
    }
    if (fd >= 0) (void)close(fd);
    now |= !now;
    return __atomic_compare_exchange_n(&id, &was, now, 0, __ATOMIC_RELAXED, __ATOMIC_RELAXED) ? now : was;
}

/* And its choices count up */
static uint32_t say_number(void) {
    static uint32_t last;
    return __atomic_add_fetch(&last, 1u, __ATOMIC_RELAXED);
}

void fpvos_say_end(fpvos_say *s) {
    if (s->fd) (void)close(s->fd - 1);
    s->fd = 0;
}

static int say_done(fpvos_say *s, int is) {
    fpvos_say_end(s);
    return s->is = is;
}

/* 1: said, 0: later (as many wait there as can), -1: nobody is there */
static int say_connect(fpvos_say *s) {
    struct sockaddr_un at = { .sun_family = AF_UNIX };
    char line[FPVOS_ASK_LINE];
    const int len = fpvos_ask_text(&s->ask, line, sizeof line);
    if (len < 0 || fpvos_run_file(at.sun_path, sizeof at.sun_path, FPVOS_ASK_FILE) != 0) return -1;
    const int fd = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0);
    if (fd < 0) return -1;
    if (connect(fd, (struct sockaddr *)&at, sizeof at) == 0 && send(fd, line, (size_t)len, MSG_NOSIGNAL) == len) {
        s->fd = fd + 1;
        return 1;
    }
    const int later = errno == EAGAIN || errno == EINTR;
    (void)close(fd);
    return later ? 0 : -1;
}

void fpvos_say_begin(fpvos_say *s, const fpvos_ask *ask, int64_t now_ms) {
    fpvos_say_end(s);
    *s = (fpvos_say){ .is = FPVOS_SAY_ASKED, .since = now_ms, .ask = *ask };
    s->ask.asker = say_asker();
    s->ask.number = say_number();
    (void)fpvos_say_step(s, now_ms);
}

/* One whole answer. "replaced": a later choice counts, and that one is stored */
static void say_heard(fpvos_say *s, const char *line) {
    if (s->ask.what == FPVOS_ASK_GET) (void)say_done(s, !strncmp(line, "1 ", 2u) && fpvos_state_read(line + 2, &s->state) ? FPVOS_SAY_SAVED : FPVOS_SAY_NOT_TAKEN);
    else if (s->is != FPVOS_SAY_ASKED) (void)say_done(s, !strcmp(line, "1 saved") || !strcmp(line, "1 replaced") ? FPVOS_SAY_SAVED : FPVOS_SAY_NOT_SAVED);
    else if (!strcmp(line, "1 taken")) s->is = FPVOS_SAY_TAKEN;
    else (void)say_done(s, !strcmp(line, "1 refused none") ? FPVOS_SAY_NO_UNIT : !strcmp(line, "1 refused other") ? FPVOS_SAY_OTHER : FPVOS_SAY_NOT_TAKEN);
}

static void say_lines(fpvos_say *s) {
    for (char *end; fpvos_say_runs(s) && (end = memchr(s->line, '\n', s->n)) != NULL;) {
        char one[sizeof s->line];
        const size_t len = (size_t)(end - s->line);
        memcpy(one, s->line, len);
        one[len] = 0;
        s->n -= len + 1u;
        memmove(s->line, end + 1, s->n);
        say_heard(s, one);
    }
}

int fpvos_say_step(fpvos_say *s, int64_t now_ms) {
    if (!fpvos_say_runs(s)) return s->is;
    if (!s->fd) {
        const int r = say_connect(s);
        if (r < 0) return say_done(s, FPVOS_SAY_NOBODY);
        if (!r) return now_ms - s->since >= FPVOS_SAY_FIRST_MS ? say_done(s, FPVOS_SAY_NOT_TAKEN) : s->is;
    }
    const ssize_t n = recv(s->fd - 1, s->line + s->n, sizeof s->line - s->n, MSG_DONTWAIT);
    int ends = n == 0 || (n < 0 && errno != EAGAIN && errno != EINTR);
    if (n > 0) s->n += (size_t)n;
    say_lines(s);
    if (!fpvos_say_runs(s)) return s->is;
    ends |= s->n == sizeof s->line || now_ms - s->since >= (s->is == FPVOS_SAY_ASKED ? FPVOS_SAY_FIRST_MS : FPVOS_SAY_SAVED_MS);
    return ends ? say_done(s, s->is == FPVOS_SAY_ASKED ? FPVOS_SAY_NOT_TAKEN : FPVOS_SAY_NOT_SAVED) : s->is;
}
