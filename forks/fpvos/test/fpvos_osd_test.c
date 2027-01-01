/*
 * fpvos_osd_test.c — an OSD screen on its way into DJI's overlay: the socket between fpvos_view and the preload, and
 * the events for DisplayPortProcess, taken by a stand-in with the rules of the stock one (fw 01.00.1600).
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#undef NDEBUG
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "displayport_feed.h"
#include "fpvos_osd_link.h"

/* ---- DisplayPortProcess: what the disassembly shows ---- */
static struct {
    uint8_t cell[20][53], page[20][53], shown[20][53], shown_page[20][53];
    uint32_t last_seq;
    int open, cleared, draws, errors;
} D;

static int process(void *client, void *event) {
    (void)client;
    const uint8_t *e = event;
    uint16_t seq;
    uint32_t len;
    memcpy(&seq, e + 12, 2);
    memcpy(&len, e + 16, 4);
    const uint8_t *m = e + 20;
    if (!len) { D.errors++; return -1003; }
    if ((uint32_t)seq - D.last_seq >= 2u) D.cleared = 0; /* a gap: nothing until the next clear */
    D.last_seq = seq;
    switch (m[0]) {
    case 0: D.open = 1; break;
    case 1: D.open = 0; break;
    case 2:
        memset(D.cell, 0, sizeof D.cell);
        memset(D.page, 0, sizeof D.page);
        D.cleared = 1;
        break;
    case 3: {
        if (!D.cleared) break;
        if (len < 4) { D.errors++; break; }
        uint32_t n = len - 4 < 32 ? len - 4 : 32;
        if (len - 4 > 32) D.errors++;
        for (uint32_t i = 0; i < n; i++) {
            if (m[1] >= 20 || m[2] + i >= 53) { D.errors++; break; } /* (the stock one goes on in the next row) */
            D.cell[m[1]][m[2] + i] = m[4 + i];
            D.page[m[1]][m[2] + i] = m[3] & 3;
        }
        break;
    }
    case 4:
        if (!D.cleared) break;
        memcpy(D.shown, D.cell, sizeof D.cell);
        memcpy(D.shown_page, D.page, sizeof D.page);
        D.draws++;
        break;
    default: D.errors++;
    }
    return 0;
}

static void check(const uint8_t cell[20][53], const uint8_t page[20][53]) {
    for (int r = 0; r < 20; r++)
        for (int c = 0; c < 53; c++) {
            const int blank = cell[r][c] == 0 || cell[r][c] == ' ';
            assert(D.shown[r][c] == (blank ? 0 : cell[r][c]));
            if (!blank) assert(D.shown_page[r][c] == page[r][c]);
        }
}

static void test_feed(void) {
    static uint8_t cell[20][53], page[20][53];
    D.last_seq = 40000; /* an O4 air unit was there before */
    memset(cell, 'X', sizeof cell); /* full rows: longer than one write, and the last cell of all */
    dp_screen(process, cell, page);
    assert(D.open && D.draws == 1);
    check(cell, page);

    srand(1);
    for (int k = 0; k < 200; k++) {
        for (int i = 0; i < 20 * 53; i++) {
            (&cell[0][0])[i] = rand() % 3 ? (uint8_t)rand() : 0;
            (&page[0][0])[i] = rand() % 8 ? 0 : (uint8_t)(rand() & 3);
        }
        dp_screen(process, cell, page);
        assert(D.draws == k + 2);
        check(cell, page);
    }
    dp_command(process, DP_RELEASE);
    assert(!D.open && D.errors == 0);
}

static int bound(const char *path) {
    struct sockaddr_un a = { .sun_family = AF_UNIX };
    snprintf(a.sun_path, sizeof a.sun_path, "%s", path);
    int s = socket(AF_UNIX, SOCK_DGRAM, 0);
    assert(s >= 0 && bind(s, (struct sockaddr *)&a, sizeof a) == 0);
    return s;
}

static ssize_t take(int s, fpvos_osd_msg *m) { return recv(s, m, sizeof *m, MSG_DONTWAIT); }

static void test_link(void) {
    char root[] = "/tmp/fpvos_osd_XXXXXX", dir[64], path[80];
    assert(mkdtemp(root));
    snprintf(dir, sizeof dir, "%s/fpvos", root);
    snprintf(path, sizeof path, "%s/" TG_OSD_UI_SOCKET_FILE, dir);
    assert(mkdir(dir, 0700) == 0);

    static fpvos_osd_link l;
    static fpvos_osd_msg m;
    static ar8030_osd_screen s;
    s.cell[2][5] = 'F';
    s.attr[2][5] = 0x42; /* blinking, page 2 */
    assert(fpvos_osd_link_open(&l, root) == 0);
    fpvos_osd_link_screen(&l, &s);           /* nobody there */
    assert(fpvos_osd_link_say(&l, 3, 200) == 0);
    assert(fpvos_osd_link_tick(&l, 3192, 80) == 0);

    int in = bound(path);
    assert(fpvos_osd_link_tick(&l, 3192, 80) == 0);    /* there, but had no screen */
    assert(take(in, &m) < 0);
    assert(fpvos_osd_link_say(&l, 3, 200) == 1);       /* a message goes without */
    assert(take(in, &m) == (ssize_t)FPVOS_OSD_HEADER && m.type == FPVOS_OSD_SAY && m.kbps == 3 && m.quality == 200);
    assert(fpvos_osd_link_armed(&l, -1) == 1);         /* so does this */
    assert(take(in, &m) == (ssize_t)FPVOS_OSD_HEADER && m.type == FPVOS_OSD_ARMED && m.kbps == -1);
    assert(fpvos_osd_link_tone(&l, 4) == 1);           /* and this */
    assert(take(in, &m) == (ssize_t)FPVOS_OSD_HEADER && m.type == FPVOS_OSD_TONE && m.kbps == 4);
    fpvos_osd_link_screen(&l, &s);
    assert(take(in, &m) == (ssize_t)sizeof m && m.magic == FPVOS_OSD_MAGIC && m.type == FPVOS_OSD_SCREEN);
    assert(m.cell[2][5] == 'F' && m.page[2][5] == 2);
    fpvos_osd_link_screen(&l, &s);           /* the same again */
    assert(take(in, &m) < 0);
    s.cell[2][6] = 'P';
    fpvos_osd_link_screen(&l, &s);
    assert(take(in, &m) == (ssize_t)sizeof m && m.cell[2][6] == 'P');
    assert(fpvos_osd_link_tick(&l, 3192, 80) == 1);
    assert(take(in, &m) == (ssize_t)FPVOS_OSD_HEADER && m.type == FPVOS_OSD_ALIVE);
    assert(m.kbps == 3192 && m.quality == 80);

    close(in);                               /* the UI restarts */
    unlink(path);
    assert(fpvos_osd_link_tick(&l, 3192, 80) == 0);
    in = bound(path);
    fpvos_osd_link_screen(&l, &s);           /* the same screen, but new to this one */
    assert(take(in, &m) == (ssize_t)sizeof m && fpvos_osd_link_tick(&l, 3192, 80) == 1);
    assert(take(in, &m) == (ssize_t)FPVOS_OSD_HEADER);
    fpvos_osd_link_close(&l);
    assert(take(in, &m) == (ssize_t)FPVOS_OSD_HEADER && m.type == FPVOS_OSD_BYE);
    close(in);
    unlink(path);
    rmdir(dir);
    rmdir(root);
}

/* The flight controller's bytes as the air unit sends them: at most 172 a message, after the type byte, which the length counts; then a 0 and the
 * checksum. A message of the flight controller's runs on into the next one. Returns the bytes. */
static int g_fe; /* checksums of 0xfe, which also begins a message: wrong ones, but of a message that is whole in its packet nobody asks */
static size_t air_wire(uint8_t *out, const uint8_t *d, size_t n) {
    size_t w = 0;
    for (size_t at = 0; at < n;) {
        const size_t k = n - at < 172u ? n - at : 172u, len = k + 1u;
        uint8_t *m = out + w;
        m[0] = 0xfe, m[1] = 0xa5, m[3] = (uint8_t)at, m[4] = (uint8_t)(len << 4), m[5] = (uint8_t)(len >> 4), m[6] = 2;
        m[2] = (uint8_t)(m[3] + m[4] + m[5]);
        memcpy(m + 7, d + at, k);
        m[7 + k] = 0;
        const uint32_t crc = ar8030_crc32c_raw(m, 8u + k);
        for (int i = 0; i < 4; i++) m[8 + k + (size_t)i] = g_fe ? 0xfe : (uint8_t)(crc >> 8 * i);
        w += 12u + k;
        at += k;
    }
    return w;
}

static uint8_t dvb_s2(const uint8_t *d, size_t n) {
    uint8_t c = 0;
    while (n--) {
        c ^= *d++;
        for (int b = 0; b < 8; b++) c = (uint8_t)(c & 0x80u ? (c << 1) ^ 0xd5 : c << 1);
    }
    return c;
}

/* `rows` rows of twenty letters, the first of them `first` */
#define SCREEN_MOST (8 + 3 + 20 * 24 + 1)
#define WIRE_MOST   (SCREEN_MOST + 12 * 3)
static size_t screen_msg(uint8_t *m, int rows, char first) {
    size_t n = 8u;
    m[0] = '$', m[1] = 'X', m[2] = '>', m[3] = 0, m[4] = 182, m[5] = 0;
    m[n++] = 0x35, m[n++] = 1, m[n++] = 0;
    for (int r = 0; r < rows; r++) {
        m[n++] = 24, m[n++] = (uint8_t)r, m[n++] = 3, m[n++] = 0;
        memset(m + n, first + r, 20);
        n += 20;
    }
    m[6] = (uint8_t)(n - 8u), m[7] = (uint8_t)((n - 8u) >> 8);
    m[n] = dvb_s2(m + 3, n - 3u);
    return n + 1u;
}

/* A screen longer than one message, with each message whole in its packet. */
static void test_long_screen(void) {
    static ar8030_osd_parser p;
    static uint8_t m[SCREEN_MOST], w[WIRE_MOST];
    ar8030_osd_init(&p);
    for (int rows = 1; rows <= 20; rows++) {
        const size_t n = air_wire(w, m, screen_msg(m, rows, 'A'));
        const uint64_t before = p.screen.count;
        for (size_t at = 0; at < n; at += 184u) (void)ar8030_osd_push(&p, w + at, n - at < 184u ? n - at : 184u);
        assert(p.screen.count == before + 1u);
        assert(p.screen.cell[0][3] == 'A' && p.screen.cell[rows - 1][22] == 'A' + rows - 1 && !p.screen.cell[rows - 1][23]);
    }
}

/* The radio cuts the same bytes into packets anywhere: a message goes on in the next one. (g3-ascent edb4dabb, wdunn001) */
static void test_cut_screen(void) {
    static ar8030_osd_parser p;
    static uint8_t m[SCREEN_MOST], w[WIRE_MOST];
    const size_t n = air_wire(w, m, screen_msg(m, 18, 'A'));
    for (size_t cut = 1; cut < n; cut++) {
        ar8030_osd_init(&p);
        int fresh = ar8030_osd_push(&p, w, cut);
        fresh |= ar8030_osd_push(&p, w + cut, n - cut);
        assert(fresh == 1 && p.screen.count == 1u);
        assert(p.screen.cell[0][3] == 'A' && p.screen.cell[17][22] == 'R');
    }
    for (size_t piece = 1; piece < 300u; piece++) { /* and into many */
        ar8030_osd_init(&p);
        for (int k = 0; k < 3; k++)
            for (size_t at = 0; at < n; at += piece) (void)ar8030_osd_push(&p, w + at, n - at < piece ? n - at : piece);
        assert(p.screen.count == 3u && p.screen.cell[17][22] == 'R');
    }
    /* the rest got lost, and another message comes: the screen goes, nothing of it gets into the next */
    ar8030_osd_init(&p);
    assert(ar8030_osd_push(&p, w, 100) == 0);
    assert(ar8030_osd_push(&p, w, n) == 1 && p.screen.count == 1u && p.screen.cell[17][22] == 'R');
}

/* What only looks like a message's beginning, too long for any or with nothing in it, hides nothing behind it, and is not kept */
static void test_false_start(void) {
    static ar8030_osd_parser p;
    static uint8_t d[AR8030_INFO_MAX + 50];
    for (size_t len = 0; len < 4096u; len = len ? len + 1u : 1142u)
        for (size_t n = AR8030_INFO_MAX - 2u; n <= AR8030_INFO_MAX + 2u; n++) {
            if (len && 7u + len <= n) continue; /* whole */
            ar8030_osd_init(&p);
            memset(d, 0, sizeof d);
            d[0] = 0xfe, d[1] = 0xa5, d[4] = (uint8_t)(len << 4), d[5] = (uint8_t)(len >> 4), d[6] = 2;
            d[2] = (uint8_t)(d[4] + d[5]);
            uint8_t *report = d + 20;
            report[0] = 0xfe, report[1] = 0xa5, report[4] = (uint8_t)(39u << 4), report[5] = 39u >> 4, report[6] = 5;
            (void)ar8030_osd_push(&p, d, n);
            assert(p.air.count == 1u && !p.cut_len);
            (void)ar8030_osd_push(&p, d + 100, 1);
            assert(!p.cut_len);
        }
}

/* Packets get lost, and the screens differ: one is shown as it was sent or not at all, not a part of one with a part of another. (With
 * the end of one lost and the beginning of the next only the flight controller's 8 bits of checksum are left: 1 of 40000 may pass.) The number of a
 * screen stands in each of its rows. */
static void test_lost(void) {
    static ar8030_osd_parser p;
    static uint8_t m[SCREEN_MOST], w[WIRE_MOST], s[2 * WIRE_MOST];
    for (int rows = 5; rows <= 20; rows += 5) {
        size_t have = 0;
        unsigned mixed = 0;
        ar8030_osd_init(&p);
        srand(3);
        for (unsigned k = 0; k < 40000u; k++) {
            size_t n = screen_msg(m, rows, 'A') - 1u;
            for (int r = 0; r < rows; r++) memcpy(m + 11 + r * 24 + 4, &k, sizeof k);
            m[n] = dvb_s2(m + 3, n - 3u);
            n = air_wire(w, m, n + 1u);
            memcpy(s + have, w, n);
            have += n;
            size_t at = 0;
            for (; have - at >= 200u; at += 200u) {
                if (rand() % 100 < 15 || !ar8030_osd_push(&p, s + at, 200u)) continue;
                for (int r = 1; r < rows; r++)
                    if (memcmp(&p.screen.cell[r][3], &p.screen.cell[0][3], sizeof k)) { mixed++; break; }
            }
            memmove(s, s + at, have -= at);
        }
        printf("lost packets, %d rows: %u of 40000 screens, %u mixed\n", rows, (unsigned)p.screen.count, mixed);
        assert(mixed <= 1u && p.screen.count > 10000u);
    }
}

/* Damaged and lost packets: nothing outside of the buffers (with the sanitizers), and the next whole screens show */
static void test_damage(void) {
    static ar8030_osd_parser p;
    static uint8_t m[SCREEN_MOST], w[WIRE_MOST], x[WIRE_MOST];
    ar8030_osd_init(&p);
    srand(7);
    for (int k = 0; k < 20000; k++) {
        const size_t n = air_wire(w, m, screen_msg(m, 1 + rand() % 20, 'A'));
        memcpy(x, w, n);
        for (int f = rand() % 4; f; f--) x[(size_t)rand() % n] = (uint8_t)rand();
        for (size_t at = 0; at < n;) {
            size_t take = 1u + (size_t)rand() % 300u;
            if (take > n - at) take = n - at;
            if (rand() % 5) (void)ar8030_osd_push(&p, x + at, take);
            at += take;
        }
        assert(p.msp_len <= sizeof p.msp_buf && p.cut_len <= sizeof p.cut && p.info_len <= sizeof p.info);
        if (k % 100) continue;
        /* a damaged length may ask for as much as the buffer holds */
        const size_t good = air_wire(w, m, screen_msg(m, 18, 'a'));
        const uint64_t before = p.screen.count;
        int tries = 0;
        do (void)ar8030_osd_push(&p, w, good); while (p.screen.count == before && ++tries < 40);
        assert(tries < 40);
    }
}

int main(void) {
    for (int i = 0; i < 2; i++) {
        g_fe = i;
        test_long_screen();
    }
    g_fe = 0;
    test_cut_screen();
    test_false_start();
    test_lost();
    test_damage();
    test_feed();
    test_link();
    printf("fpvos_osd_test: ok\n");
    return 0;
}
