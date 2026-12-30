/* The aircraft file: what is read, what is refused, what is written. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "fleet.h"

static int g_n, g_bad;
#define CHECK(x) do { g_n++; if (!(x)) { g_bad++; printf("%s:%d: %s\n", __FILE__, __LINE__, #x); } } while (0)

/* fleet.c's fsync, by run.sh: which kind of thing it made safe, in this order */
static char g_synced[8];
int fsync(int fd);
int fsync(int fd) {
    struct stat st;
    if (fstat(fd, &st) != 0) return -1;
    const size_t n = strlen(g_synced);
    if (n + 1 < sizeof g_synced) g_synced[n] = S_ISDIR(st.st_mode) ? 'd' : 'f';
    return 0;
}

/* What is started after power-on goes along with what is said about that aircraft in Home */
static void last_follows(const fleet *f) {
    craft c = f->c[1];
    snprintf(c.name, sizeof c.name, "whoop");
    fleet g = fleet_with(f, 1, &c);
    CHECK(!strcmp(g.last.name, "whoop") && !strcmp(g.last.channel, "R5"));
    snprintf(c.channel, sizeof c.channel, "F4");
    g = fleet_with(&g, 1, &c);
    CHECK(!strcmp(g.last.channel, "F4"));
    snprintf(g.last.channel, sizeof g.last.channel, "R3");      /* changed in flight: that stays the last one */
    snprintf(c.name, sizeof c.name, "pico");
    g = fleet_with(&g, 1, &c);
    CHECK(!strcmp(g.last.channel, "R3") && !strcmp(g.last.name, "pico"));
    snprintf(c.channel, sizeof c.channel, "E1");                /* chosen in Home after that */
    g = fleet_with(&g, 1, &c);
    CHECK(!strcmp(g.last.channel, "E1"));
    g = fleet_with(f, f->n, &f->c[1]);                          /* a twin, as every new one is at first: nobody knows which of them it was */
    snprintf(c.name, sizeof c.name, "%s", f->c[1].name);
    fleet t = fleet_with(&g, 3, &c);
    CHECK(craft_same(&t.last, &f->last));
    t = fleet_without(&g, 3);
    CHECK(craft_same(&t.last, &f->last));
    g = fleet_with(f, 2, &c);
    CHECK(craft_same(&g.last, &f->last));                       /* another one */
    g = fleet_without(f, 1);
    CHECK(g.has_last && !g.last.name[0] && !strcmp(g.last.channel, "R5"));     /* the receiver is still the last one */
    g = fleet_without(f, 2);
    CHECK(craft_same(&g.last, &f->last));
}

int main(void) {
    char dir[] = "/tmp/fleet-XXXXXX", path[64];
    if (!mkdtemp(dir)) return 1;
    snprintf(path, sizeof path, "%s/aircraft", dir);

    CHECK(fleet_load(path).n == 0 && !fleet_load(path).resume && !fleet_load(path).has_last);
    const fleet f = fleet_parse("resume=1\nlast=analog|R5|Swift 75\nreceiver=open_ofdm|F4|\ncraft=none||mini\ncraft=analog|R5|Swift 75\ncraft=fpvos|CH 15|Martin\n");
    CHECK(f.n == 3 && f.resume && f.has_last && craft_same(&f.last, &f.c[1]));
    CHECK(f.c[0].src == SRC_DJI && !strcmp(f.c[2].channel, "CH 15") && !strcmp(f.receiver[SRC_HDZERO], "F4"));
    CHECK(!strcmp(f.receiver[SRC_ANALOG], "R5"));
    CHECK(f.used[SRC_HDZERO] && !f.used[SRC_ANALOG]);
    CHECK(!fleet_parse("receiver=analog|R5|\n").used[SRC_ANALOG] && fleet_parse("receiver=analog|R5|used\n").used[SRC_ANALOG]);

    /* refused: an unknown source, a channel that source does not have, no name, too long, cut short */
    CHECK(fleet_parse("craft=wifi|R5|x\ncraft=fpvos|R5|x\ncraft=analog|R9|x\ncraft=analog|R5|\ncraft=analog|R5\ncraft=").n == 0);
    CHECK(fleet_parse("craft=analog|R5|a name that is much longer than it can be\n").n == 0);
    CHECK(fleet_parse("craft=analog|R5|a\tb\n").n == 0);
    char many[2000] = "";
    for (int i = 0; i < FLEET_MAX + 5; i++) strcat(many, "craft=analog|R5|x\n");
    CHECK(fleet_parse(many).n == FLEET_MAX);

    last_follows(&f);
    CHECK(fleet_store(path, &f) == 0);
    CHECK(!strcmp(g_synced, "fd"));            /* the new name, too: or a power cut brings the old file back */
    const fleet g = fleet_load(path);
    CHECK(g.n == 3 && g.resume && craft_same(&g.last, &f.last));
    for (int i = 0; i < 3; i++) CHECK(craft_same(&g.c[i], &f.c[i]));
    CHECK(!strcmp(g.receiver[SRC_HDZERO], "F4"));
    CHECK(fleet_store("/nowhere/aircraft", &f) == -1);

    /* what is known about a paired one stays with it; an odd line changes nothing */
    fleet q = f;
    snprintf(q.c[2].id, sizeof q.c[2].id, "a1b2c3d4");
    q.c[2].self = 1;
    q.c[2].later = 1798400000;
    q.c[0].self = 1;
    CHECK(fleet_store(path, &q) == 0);
    const fleet k = fleet_load(path);
    CHECK(!strcmp(k.c[2].id, "a1b2c3d4") && k.c[2].self && k.c[2].later == 1798400000 && !k.c[2].here);
    CHECK(k.c[0].self && !k.c[0].id[0] && !k.c[1].self && !k.c[1].id[0]);
    CHECK(!fleet_parse("paired=1|5|x\ncraft=none||mini\npaired=x\n").c[0].self);

    CHECK(fleet_without(&f, 1).n == 2 && craft_same(&fleet_without(&f, 1).c[1], &f.c[2]) && f.n == 3);
    CHECK(fleet_without(&f, 3).n == 3 && fleet_without(&f, -1).n == 3);
    const fleet m = fleet_first(&f, 2);
    CHECK(craft_same(&m.c[0], &f.c[2]) && craft_same(&m.c[1], &f.c[0]) && craft_same(&m.c[2], &f.c[1]));
    CHECK(fleet_with(&f, 3, &f.c[0]).n == 4 && fleet_with(&f, 4, &f.c[0]).n == 3);
    const fleet full = fleet_parse(many);
    CHECK(fleet_with(&full, FLEET_MAX, &f.c[0]).n == FLEET_MAX);
    for (int i = 0; i < SRC_COUNT; i++) CHECK(i == SRC_DJI || channel_mhz(i, SOURCES[i].usual) > 0);
    for (int s = 1; s < SRC_COUNT; s++) for (int i = 0; i < SOURCES[s].nch; i++)
        CHECK(!SOURCES[s].ch[i].label || (SOURCES[s].ch[i].mhz >= 5470 && SOURCES[s].ch[i].mhz <= 5969));

    /* one Analog, two programs that can receive it; an older file may still name Raven */
    CHECK(!strcmp(fleet_engine(&f, SRC_ANALOG), "analog") && !strcmp(fleet_engine(&f, SRC_FPVOS), "fpvos"));
    const fleet r = fleet_parse("analog=raven\ncraft=raven|F4|old\ncraft=fpvos|CH 15|x\n");
    CHECK(r.n == 2 && r.c[0].src == SRC_ANALOG && !strcmp(r.c[0].channel, "F4"));
    CHECK(!strcmp(fleet_engine(&r, SRC_ANALOG), "raven") && !strcmp(fleet_engine(&r, SRC_FPVOS), "fpvos"));
    CHECK(fleet_store(path, &r) == 0 && fleet_load(path).raven);

    unlink(path);
    rmdir(dir);
    printf("fleet: %d checks, %d failed\n", g_n, g_bad);
    return g_bad != 0;
}
