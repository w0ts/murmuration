/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* osd_say.h: cc -Iradio test/osd_say_test.c -lpthread && ./a.out */
#include <assert.h>
#include <stdlib.h>
#include <sys/stat.h>
#include "osd_say.h"

static int load(const char *path, char *out, size_t cap) {
    FILE *f = fopen(path, "rb");
    if (!f) return -1;
    const int n = (int)fread(out, 1, cap, f);
    fclose(f);
    return n;
}

int main(void) {
    static osd_say s = OSD_SAY_INIT;
    static char got[4096];
    uint16_t cell[3 * 5];
    char dir[] = "/tmp/osd_sayXXXXXX", path[64], none[64];
    struct stat st;
    assert(mkdtemp(dir));
    snprintf(path, sizeof path, "%s/osd", dir);
    snprintf(none, sizeof none, "%s/no/osd", dir);
    for (int i = 0; i < 15; i++) cell[i] = (uint16_t)(0x100 + 'A' + i);
    assert(osd_say_step(&s, path, "x") == 0 && load(path, got, sizeof got) == -1);      /* nothing yet */
    osd_say_keep(&s, cell, 3, 3, 5, 'B' | 'T' << 8 | 'F' << 16 | (uint32_t)'L' << 24, 1000);
    cell[0] = 'Z';
    osd_say_keep(&s, cell, 3, 3, 5, 0, 1000 + OSD_SAY_MS - 1);                             /* too soon */
    assert(osd_say_step(&s, path, "open_ofdm") == 0);
    const char *head = "source=open_ofdm at=1000 cols=3 rows=3 fc=BTFL\n";
    const int n = load(path, got, sizeof got), h = (int)strlen(head);
    assert(n == h + 18 && !memcmp(got, head, (size_t)h));
    const char want[] = "A\1B\1C\1F\1G\1H\1K\1L\1M\1";                                         /* without what is beside it */
    assert(!memcmp(got + h, want, 18));
    assert(stat(path, &st) == 0 && (st.st_mode & 0777) == 0600);
    osd_say_clear(path);
    assert(osd_say_step(&s, path, "open_ofdm") == 0 && load(path, got, sizeof got) == -1);  /* written once */
    osd_say_keep(&s, cell, 3, 3, 5, 0, 1000 + OSD_SAY_MS);
    assert(osd_say_step(&s, path, "fpvos") == 0 && load(path, got, sizeof got) > 0 && strstr(got, "fc=\nZ"));
    osd_say_keep(&s, cell, 54, 3, 54, 0, 9000);                                           /* no such grid */
    osd_say_keep(&s, cell, 3, 0, 5, 0, 9000);
    assert(!s.fresh);
    osd_say_keep(&s, cell, 3, 3, 5, 0, 9000);
    assert(osd_say_step(&s, none, "fpvos") == -1);
    static uint16_t all[OSD_SAY_ROWS * OSD_SAY_COLS];
    osd_say_keep(&s, all, OSD_SAY_COLS, OSD_SAY_ROWS, OSD_SAY_COLS, 0, 20000);
    assert(osd_say_step(&s, path, "fpvos") == 0 && load(path, got, sizeof got) > 2 * OSD_SAY_ROWS * OSD_SAY_COLS);
    osd_say_clear(path);
    assert(rmdir(dir) == 0);
    puts("osd_say ok");
    return 0;
}
