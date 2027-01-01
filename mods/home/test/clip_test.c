/* DJI's question for its last background clip: when it is answered from memory, and when never. SPDX-License-Identifier: AGPL-3.0-or-later */
#include "../preload/clip.c"

#include <stdio.h>
#include <utime.h>

static int g_bad, g_asked, g_answer;
static char g_clip[16] = "7.mov";
#define CHECK(x) do { if (!(x)) { g_bad++; printf("%s:%d: %s\n", __FILE__, __LINE__, #x); } } while (0)

static void no_log(char level, const char *mod, const char *fmt, ...) { (void)level; (void)mod; (void)fmt; }

static void put(const char *name, const char *text) {
    char p[300];
    snprintf(p, sizeof p, CLIP_DIR "/%s", name);
    FILE *f = fopen(p, "w");
    if (f) { fputs(text, f); fclose(f); }
}

static int during;              /* a clip changes while the server decodes */
static int server(void *handle, void *param) {
    (void)handle;
    g_asked++;
    if (during) put("7.mov", "another, longer");
    if (!g_answer) strcpy((char *)param + 0x54, g_clip);
    return g_answer;
}

static int64_t now = 1000;
static int lost;
static uint8_t q[CLIP_PARAM];
/* DJI asks a second later, and our look at the link was a moment ago. How often the server was asked */
static int ask_of(uint32_t mask, uint32_t id, void *handle, int linked) {
    const int before = g_asked;
    memset(q, 0, sizeof q);
    memcpy(q, &mask, 4);
    memcpy(q + 4, &id, 4);
    now += 1000;
    clip_look(linked, lost, now - 100);
    CHECK(clip_ask(server, handle, q, now) == g_answer);
    CHECK(g_answer || !strcmp((char *)q + 0x54, g_clip));
    return g_asked - before;
}
static int a, b;
static int ask(void) { return ask_of(0x10, 1, &a, 0); }

static void keeps(void) {
    CHECK(ask() == 1);
    for (int i = 0; i < 200; i++) CHECK(ask() == 0);
}

int main(void) {
    const tg_host host = { .log = no_log };
    put("6.mov", "six");
    put("7.mov", "seven");
    CHECK(ask() == 1 && ask() == 1);                                    /* before the firmware is known */
    clip_init(&host);
    keeps();

    /* other questions, the other recorder */
    CHECK(ask_of(0x40, 0, &a, 0) == 1 && ask_of(0x40, 1, &a, 0) == 1 && ask_of(0x10, 0, &a, 0) == 1 && ask() == 0);
    CHECK(ask_of(0x10, 1, &b, 0) == 1 && ask() == 1);                   /* another handle */

    /* an aircraft, and nobody knows */
    CHECK(ask() == 0 && ask_of(0x10, 1, &a, 1) == 1 && ask_of(0x10, 1, &a, 1) == 1 && ask() == 1 && ask() == 0);
    CHECK(ask_of(0x10, 1, &a, -1) == 1 && ask() == 1 && ask() == 0);
    lost = 1;                                                           /* no link, and one is out there */
    CHECK(ask() == 1 && ask() == 1);
    lost = 0;
    CHECK(ask() == 1 && ask() == 0);
    now += 3000;                                                        /* DJI's UI does not look any more */
    memcpy(q, &(uint32_t[]){ 0x10, 1 }, 8);
    int before = g_asked;
    CHECK(clip_ask(server, &a, q, now) == 0 && g_asked == before + 1);

    /* a new clip, one that is written over, one that is deleted: the new answer at once */
    keeps();
    put("8.mov", "eight"); strcpy(g_clip, "8.mov");
    keeps();
    put("7.mov", "seven!"); strcpy(g_clip, "7.mov");
    keeps();
    CHECK(utime(CLIP_DIR "/7.mov", &(struct utimbuf){ 5, 5 }) == 0);    /* as long as before */
    keeps();
    CHECK(unlink(CLIP_DIR "/8.mov") == 0);
    keeps();
    during = 1;
    CHECK(unlink(CLIP_DIR "/6.mov") == 0 && ask() == 1);
    during = 0;
    CHECK(ask() == 1 && ask() == 0);                                    /* it was of the clip before */

    /* that recorder ran, five minutes */
    now += CLIP_GAP_MS;
    CHECK(ask() == 1 && ask() == 0);
    int n = 0;
    for (int i = 0; i < 600; i++) n += ask();
    CHECK(n == 1 || n == 2);

    /* no clip: no answer that could be kept */
    unlink(CLIP_DIR "/7.mov");
    g_answer = -1007;
    CHECK(ask() == 1 && ask() == 1);
    g_answer = 0;
    CHECK(ask() == 1 && ask() == 0);

    /* the way back, and the folder is gone */
    FILE *f = fopen(RADIO_ROOT "/data/home/" CLIP_OFF, "w");
    CHECK(f && fclose(f) == 0);
    CHECK(ask() == 1 && ask() == 1);
    unlink(RADIO_ROOT "/data/home/" CLIP_OFF);
    CHECK(ask() == 1 && ask() == 0);
    CHECK(rmdir(CLIP_DIR) == 0 && ask() == 1 && ask() == 1);
    printf(g_bad ? "%d failed\n" : "clip ok\n", g_bad);
    return g_bad != 0;
}
