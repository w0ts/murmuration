/*
 * fpvos_unit_test.c — whose settings the page holds, and what is put away for which air unit.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#undef NDEBUG
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "fpvos_unit.h"

static const uint8_t A[4] = { 0xe5, 0x2e, 0xd7, 0x90 }, B[4] = { 0x01, 0x02, 0x0a, 0xff };

static void mark(void) {
    fpvos_unit_mark m;
    char t[40];
    static const char *const none[] = { "", "\n", "zz", "e52ed7" };
    for (size_t i = 0; i < sizeof none / sizeof none[0]; i++) {
        fpvos_unit_mark_read(&m, none[i]);
        assert(!m.known && !m.changing && fpvos_unit_step(&m, A) == FPVOS_UNIT_TAKE);
    }
    m = (fpvos_unit_mark){ .known = 1 };
    memcpy(m.air, A, 4u);
    assert(fpvos_unit_mark_text(&m, t, sizeof t) > 0 && !strcmp(t, "e52ed790\n"));
    fpvos_unit_mark_read(&m, t);
    assert(m.known && !m.changing && fpvos_unit_step(&m, A) == FPVOS_UNIT_SAME && fpvos_unit_step(&m, B) == FPVOS_UNIT_SWAP);
    m.changing = 1;
    memcpy(m.next, B, 4u);
    assert(fpvos_unit_mark_text(&m, t, sizeof t) > 0 && !strcmp(t, "e52ed790 01020aff\n"));
    fpvos_unit_mark_read(&m, t); /* switched off halfway: the page is nobody's, whoever links now */
    assert(m.changing && !memcmp(m.next, B, 4u) && fpvos_unit_step(&m, A) == FPVOS_UNIT_LOAD && fpvos_unit_step(&m, B) == FPVOS_UNIT_LOAD);
    fpvos_unit_mark_read(&m, "e52ed790 0102"); /* a mark cut short */
    assert(fpvos_unit_step(&m, A) == FPVOS_UNIT_LOAD);
    assert(fpvos_unit_mark_text(&m, t, 9u) == -1);
}

static void values(void) {
    fpvos_unit u, v;
    fpvos_unit_usual(&u);
    fpvos_unit_line(&u, "rotate=180 degrees\n");
    fpvos_unit_line(&u, "ev=+0.3\r\n");
    fpvos_unit_line(&u, "power=501");
    fpvos_unit_line(&u, "video=1280x720@90\n");
    fpvos_unit_line(&u, "max_bitrate=8 Mbps\n");  /* belongs to all of them */
    fpvos_unit_line(&u, "scene=\n");
    fpvos_unit_line(&u, "sharpness=much too long to be a value\n");
    fpvos_unit_line(&u, "rotat=Off\n");
    fpvos_unit_line(&u, "nothing");
    fpvos_unit_usual(&v);
    for (size_t i = 0; i < FPVOS_UNIT_KEYS; i++) {
        char p[64];
        assert(fpvos_unit_pair(&u, i, p, sizeof p) > 0);
        fpvos_unit_line(&v, p);
        const char *key = k_fpvos_unit[i].key;
        assert(!strcmp(u.value[i], !strcmp(key, "rotate") ? "180 degrees" : !strcmp(key, "ev") ? "+0.3" : k_fpvos_unit[i].usual));
    }
    assert(!strcmp(u.file[0], "501") && !strcmp(u.file[1], "1280x720@90") && !v.file[0][0] && !v.file[1][0]);
    for (size_t i = 0; i < FPVOS_UNIT_KEYS; i++) assert(!strcmp(u.value[i], v.value[i]));
}

/* The list of the bench settings has them (docs/bench-settings.md), with these defaults */
static void manifest(const char *path) {
    static char all[65536];
    FILE *f = fopen(path, "r");
    assert(f);
    all[fread(all, 1, sizeof all - 1u, f)] = 0;
    fclose(f);
    for (size_t i = 0; i < FPVOS_UNIT_KEYS; i++) {
        char k[64], d[64], n[64];
        snprintf(k, sizeof k, "\n    \"%s\": {", k_fpvos_unit[i].key);
        snprintf(d, sizeof d, "\"default\": \"%s\"", k_fpvos_unit[i].usual);
        snprintf(n, sizeof n, "\"default\": %s,", k_fpvos_unit[i].usual);
        const char *at = strstr(all, k);
        assert(at);
        const char *def = strstr(at, "\"default\"");
        assert(def && (!strncmp(def, d, strlen(d)) || !strncmp(def, n, strlen(n))));
    }
}

int main(int argc, char **argv) {
    mark();
    values();
    manifest(argc > 1 ? argv[1] : "docs/bench-settings.json");
    printf("fpvos_unit_test: OK\n");
    return 0;
}
