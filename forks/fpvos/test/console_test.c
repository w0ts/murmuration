// SPDX-License-Identifier: AGPL-3.0-or-later
/* The boot loader's console (view/console.h) against a made-up one behind a pipe */
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <time.h>
#include "../include/console.h"

static int failed;
#define CHECK(c) do { if (!(c)) { printf("line %d: %s\n", __LINE__, #c); failed = 1; } } while (0)

static uint64_t now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (uint64_t)t.tv_sec * 1000000u + (uint64_t)t.tv_nsec / 1000u;
}

typedef struct { int fd, gap_ms; const char *part[6]; } said;
static void *speak(void *arg) {
    const said *s = arg;
    for (int i = 0; i < 6 && s->part[i]; i++) {
        usleep((useconds_t)s->gap_ms * 1000);
        CHECK(write(s->fd, s->part[i], strlen(s->part[i])) == (ssize_t)strlen(s->part[i]));
    }
    return NULL;
}

/* 1: whole. quick: without the silence */
static int ask(said s, const char *echo, char *out, size_t max, int *quick) {
    int p[2];
    pthread_t t;
    console_count c = { 0 };
    CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, p) == 0);
    s.fd = p[1];
    out[0] = 0;
    pthread_create(&t, NULL, speak, &s);
    const int r = console_read(p[0], out, max, 600, 60, echo, &c, now);
    pthread_join(t, NULL);
    close(p[0]); close(p[1]);
    CHECK(c.asked == 1);
    *quick = r && !c.silent;
    return r;
}

int main(void) {
    char out[1024];
    int quick;
    /* as it answers, in pieces */
    CHECK(ask((said){ .gap_ms = 5, .part = { "dw 0x", "898 4", "\r\n0x00000898: 0000a625 |%...|\r", "\n]", " " } }, "dw 0x898 4", out, sizeof out, &quick) == 1 && quick);
    CHECK(strstr(out, "0x00000898: 0000a625") != NULL);
    CHECK(ask((said){ .part = { "mw 0x1 0x2\r\n] " } }, "mw 0x1 0x2", out, sizeof out, &quick) == 1 && quick);
    /* a prompt that was still on its way is not the answer */
    CHECK(ask((said){ .gap_ms = 10, .part = { "\r\n] ", "dw 0x4 4\r\n", "0x00000004: 12345678\r\n", "] " } }, "dw 0x4 4", out, sizeof out, &quick) == 1 && quick);
    CHECK(strstr(out, "12345678") != NULL);
    /* "] " in the middle of a line is none either: the rest of the answer comes too */
    CHECK(ask((said){ .gap_ms = 10, .part = { "dw 0x4 4\r\n", "0x00000004: 5d205d20 |] ", "] |\r\n0x8: 1", "\r\n] " } }, "dw 0x4 4", out, sizeof out, &quick) == 1 && quick);
    CHECK(strstr(out, "0x8: 1") != NULL);
    /* no echo, another end, or the way of before: the silence decides */
    CHECK(ask((said){ .part = { "\r\n0x4: 1\r\n] " } }, "dw 0x4 4", out, sizeof out, &quick) == 1 && !quick);
    CHECK(ask((said){ .part = { "dw 0x4 4\r\nlk] " } }, "dw 0x4 4", out, sizeof out, &quick) == 1 && !quick);
    CHECK(ask((said){ .part = { "dw 0x4 4\r\n] " } }, NULL, out, sizeof out, &quick) == 1 && !quick);
    /* none at all */
    CHECK(ask((said){ .part = { "dw 0x4 4\r\n0x4: 1" } }, "dw 0x4 4", out, sizeof out, &quick) == 0);
    /* longer than the room: never past it */
    char lots[901];
    memset(lots, 'x', 900); lots[900] = 0;
    CHECK(ask((said){ .gap_ms = 5, .part = { "dw 0x4 4\r\n", lots, lots, lots, "\r\n] " } }, "dw 0x4 4", out, sizeof out, &quick) == 1);
    CHECK(strlen(out) < sizeof out);
    puts(failed ? "console: FAILED" : "console: ok");
    return failed;
}
