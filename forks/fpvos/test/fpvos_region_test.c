/* What a region allows: the air unit's power, and how wide it may send on each channel.
 *   cc -std=c11 -Wall -Wextra -Werror -Iinclude -Igen test/fpvos_region_test.c -o /tmp/fpvos_region_test
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#define _GNU_SOURCE /* mkstemp() */
#undef NDEBUG
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <time.h>

#include "fpvos_channels.h"
#include "fpvos_region.h"
#include "fpvos_tx_pwr.h"

static const char *const k_1w[] = { "US", "CA", "PR", "us" };
static const char *const k_eu[] = { "DE", "FR", "CH", "GB", "NO", "de" };
static const char *const k_least[] = { "CN", "JP", "AU", "XX", "--", "", "D", "\xff\xff", NULL }; /* others, and not known */
#define EACH(i, k) for (size_t i = 0; i < sizeof k / sizeof k[0]; i++)

static void limits(void) {
    EACH(i, k_1w) { const fpvos_region r = fpvos_region_of(k_1w[i]); assert(r.mw == 1000 && r.from == 5725 && r.to == 5850); }
    EACH(i, k_eu) { const fpvos_region r = fpvos_region_of(k_eu[i]); assert(r.mw == 25 && r.from == 5725 && r.to == 5875); }
    EACH(i, k_least) { const fpvos_region r = fpvos_region_of(k_least[i]); assert(r.mw == 25 && r.from == 5725 && r.to == 5850); }
    /* more than 25 mW only where the radio core has DJI's FCC table too */
    for (char a = 'A'; a <= 'Z'; a++) for (char b = 'A'; b <= 'Z'; b++) {
        const char cc[3] = { a, b, 0 };
        const fpvos_region r = fpvos_region_of(cc);
        assert((r.mw > 25) == (fpvos_tx_region_from_cc(cc) == FPVOS_TX_REGION_FCC));
        assert(r.mw >= 25 && r.mw <= 1000 && r.from == 5725 && (r.to == 5850 || r.to == 5875));
    }
}

static void power(void) {
    const fpvos_region us = fpvos_region_of("US"), de = fpvos_region_of("DE"), no = fpvos_region_of(NULL);
    /* "Up to 200 mW" */
    assert(fpvos_region_power(201, &us) == 201);
    assert(fpvos_region_power(201, &de) == 25 && fpvos_region_power(201, &no) == 25);
    /* what was chosen stays where it is allowed */
    static const int own[] = { 25, 100, 101, 150, 151, 200, 201, 316, 317, 400, 401, 500, 501, 1000, 1001 };
    EACH(i, own) assert(fpvos_region_power(own[i], &us) == own[i]);
    assert(fpvos_region_power(2001, &us) == 1001 && fpvos_region_power(4001, &us) == 1001 && fpvos_region_power(4000, &us) == 1000);
    /* never over the limit, never more than asked, also for what is no level: 0 is "as the air unit has it" */
    for (int p = -5; p < 5000; p++) {
        const int a = fpvos_region_power(p, &us), b = fpvos_region_power(p, &de);
        assert(b == 25 && a >= 25 && a <= 1001 && (a <= p || a == 25));
        assert(fpvos_air_level(a) >= 0 && k_fpvos_air[fpvos_air_level(a)].mw <= us.mw);
    }
    assert(fpvos_region_dbm(&de) == 13 && fpvos_region_dbm(&us) == 29);
    /* and what the list for the air unit has */
    fpvos_air_choice k[FPVOS_AIR_LEVELS];
    int n = fpvos_air_offer("GT Pro", 1, 1, k);
    assert(k[n - 1].mw == 4000);
    n = fpvos_region_offer(k, n, &us);
    assert(k[n - 1].mw == 1000);
    n = fpvos_region_offer(k, n, &no);
    assert(n == 1 && k[0].mw == 25);
}

/* What an air unit reports as set, in one that allows 25 mW and one that allows 1 W */
static void over(void) {
    static const struct { int power, de, us; } T[] = {
        { 0, 0, 0 }, { 20, 0, 0 }, { 25, 0, 0 }, { 26, 0, 0 }, { 100, 100, 0 }, { 101, 100, 0 }, { 500, 500, 0 }, { 501, 500, 0 }, { 1000, 1000, 0 }, { 1001, 1000, 0 },
        { 2000, 2000, 2000 }, { 2001, 2000, 2000 }, { 4001, 4000, 4000 },
        { 27, 27, 0 }, { 600, 600, 0 }, { 800, 800, 0 }, { 801, 801, 0 }, { 1002, 1002, 1002 }, { 1200, 1200, 1200 }, { -1, 0, 0 }, /* no level that is known */
    };
    const fpvos_region de = fpvos_region_of("DE"), us = fpvos_region_of("US");
    EACH(i, T) assert(fpvos_region_over(T[i].power, &de) == T[i].de && fpvos_region_over(T[i].power, &us) == T[i].us);
}

static void width(void) {
    static const struct { int mhz, us, de, no; } t[] = { { 5740, 20, 20, 20 }, { 5770, 40, 40, 40 }, { 5805, 40, 40, 40 }, { 5839, 20, 40, 20 } };
    const fpvos_region us = fpvos_region_of("US"), de = fpvos_region_of("DE"), no = fpvos_region_of("--");
    assert(sizeof t / sizeof t[0] == FPVOS_NCH);
    EACH(i, t) {
        assert(fpvos_ch_mhz(FPVOS_CH[i].index) == t[i].mhz);
        assert(fpvos_region_width(40, t[i].mhz, &us) == t[i].us && fpvos_region_width(40, t[i].mhz, &de) == t[i].de && fpvos_region_width(40, t[i].mhz, &no) == t[i].no);
        static const int most[] = { 5, 10, 20, 40 };
        EACH(m, most) {
            const int w = fpvos_region_width(most[m], t[i].mhz, &no);
            assert(w <= most[m] && 2 * t[i].mhz - w >= 2 * no.from && 2 * t[i].mhz + w <= 2 * no.to);
            assert(most[m] == 40 || w == most[m]); /* the narrower ones fit everywhere */
        }
    }
    /* to the MHz */
    assert(fpvos_region_width(40, 5745, &us) == 40 && fpvos_region_width(40, 5744, &us) == 20);
    assert(fpvos_region_width(40, 5830, &us) == 40 && fpvos_region_width(40, 5831, &us) == 20);
    assert(fpvos_region_width(40, 5855, &de) == 40 && fpvos_region_width(40, 5856, &de) == 20);
    assert(fpvos_region_width(40, 5660, &de) == 5 && fpvos_region_width(40, 0, &de) == 5); /* no wide signal outside */
}

static const char *read_as(const char *bytes, size_t n) {
    static char cc[4];
    char f[] = "/tmp/fpvos_region_XXXXXX";
    const int fd = mkstemp(f);
    assert(fd >= 0 && write(fd, bytes, n) == (ssize_t)n && close(fd) == 0);
    const int r = fpvos_region_read(f, cc);
    assert(unlink(f) == 0 && r == (cc[0] ? 0 : -1));
    return cc;
}

static void country(void) {
    char f[0x60] = "SDRH";
    assert(!*read_as(f, sizeof f));      /* nothing in it */
    memcpy(f + 0x52, "US", 2);
    assert(!strcmp(read_as(f, sizeof f), "US"));
    assert(!*read_as(f, 0x53));          /* cut off */
    f[0x53] = '1';
    assert(!*read_as(f, sizeof f));
    memcpy(f + 0x52, "US", 2);
    f[0] = 'X';
    assert(!*read_as(f, sizeof f));      /* not DJI's file */
    char cc[4] = "US";
    assert(fpvos_region_read("/no/such/file", cc) == -1 && !cc[0] && fpvos_region_of(cc).mw == 25);
}

/* Every country there could be: what is in no list has the lowest of both */
static void whole_lists(void) {
    char eu[200] = "", us[64] = "";
    for (int a = 'A'; a <= 'Z'; a++) for (int b = 'A'; b <= 'Z'; b++) {
        const char cc[3] = { (char)a, (char)b, 0 };
        const fpvos_region r = fpvos_region_of(cc);
        char *to = r.mw == 1000 ? us : r.to == 5875 ? eu : NULL;
        if (to) strcat(strcat(to, to[0] ? " " : ""), cc);
        assert(r.from == 5725 && (r.mw == 1000 ? r.to == 5850 : r.mw == 25));
    }
    assert(!strcmp(us, "CA PR US"));
    assert(!strcmp(eu, "AT BE BG CH CY CZ DE DK EE ES FI FR GB GR HR HU IE IS IT LI LT LU LV MT NL NO PL PT RO SE SI SK"));
}

/* As Home writes it (rust/home/src/region.rs): the name, then the file's own number and the second it was written in */
static void put_hand(const char *path, const char *name, long long ino_off, long long at_off) {
    FILE *f = fopen(path, "w");
    struct stat st;
    assert(f && fstat(fileno(f), &st) == 0);
    fprintf(f, "%s\n%lld %lld\n", name, (long long)st.st_ino + ino_off, (long long)time(NULL) + at_off);
    assert(fclose(f) == 0);
}

/* Whatever DJI's file says */
static int lowest(const char *f) {
    static const char *const cc[] = { "US", "DE", "CN", "" };
    int n = 0;
    EACH(i, cc) {
        const fpvos_region r = fpvos_region_here(cc[i], f);
        n += r.mw == 25 && r.from == 5725 && r.to == 5850;
    }
    return n == (int)(sizeof cc / sizeof cc[0]);
}

static void by_hand(void) {
    char dir[] = "/tmp/fpvos_hand_XXXXXX", f[64], g[64], cmd[400];
    assert(mkdtemp(dir));
    snprintf(f, sizeof f, "%s/" FPVOS_REGION_FILE, dir);
    snprintf(g, sizeof g, "%s/copy", dir);
    static const struct { const char *name; int hand, mw, to; } T[] = {
        { "Europe", 1, 25, 5875 }, { "USA and Canada", 1, 1000, 5850 }, { "Other", 1, 25, 5850 },
        { "DJI region file", 0, 25, 5850 }, { "europe", 0, 25, 5850 }, { "Europe ", 0, 25, 5850 }, { "", 0, 25, 5850 }, { "US", 0, 25, 5850 }, /* no such: the lowest */
    };
    EACH(i, T) {
        put_hand(f, T[i].name, 0, 0);
        const fpvos_region r = fpvos_region_here("US", f), e = fpvos_region_here("DE", f);
        assert(!lowest(f) == (T[i].hand && strcmp(T[i].name, "Other")) && r.mw == T[i].mw && r.to == T[i].to && r.from == 5725 && !memcmp(&r, &e, sizeof r));
        assert(!strcmp(fpvos_region_hand(f)->name, T[i].hand ? T[i].name : "region file invalid"));
    }
    /* no file: DJI's counts again, also upwards: that is the default */
    assert(unlink(f) == 0 && !fpvos_region_hand(f) && fpvos_region_here("US", f).mw == 1000 && fpvos_region_here("", f).mw == 25);
    /* another file's number, an old time, one from the future */
    put_hand(f, "USA and Canada", 1, 0);
    assert(lowest(f));
    put_hand(f, "USA and Canada", 0, -3600);
    assert(lowest(f));
    put_hand(f, "USA and Canada", 0, 3600);
    assert(lowest(f));
    /* brought back from a copy, with its times and all, over the old one or beside it */
    put_hand(f, "USA and Canada", 0, 0);
    assert(fpvos_region_here("CN", f).mw == 1000);
    snprintf(cmd, sizeof cmd, "cp -p %s %s && rm %s && cp -p %s %s", f, g, f, g, f);
    assert(system(cmd) == 0 && lowest(f));
    /* damaged */
    static const char *const bad[] = { "USA and Canada", "USA and Canada\n", "USA and Canada\nx y\n", "\n\n\n", "USA and Canada\n1\n" };
    EACH(i, bad) {
        FILE *o = fopen(f, "w");
        assert(o && fputs(bad[i], o) >= 0 && fclose(o) == 0);
        assert(lowest(f));
    }
    FILE *o = fopen(f, "w");
    for (int i = 0; i < 5000; i++) fputc('U', o);
    assert(fclose(o) == 0 && lowest(f));
    assert(unlink(f) == 0 && mkdir(f, 0700) == 0 && lowest(f) && rmdir(f) == 0);
    /* there, and it cannot be read */
    assert(symlink(f, f) == 0 && lowest(f) && unlink(f) == 0);
    (void)unlink(g);
    assert(rmdir(dir) == 0);
}

int main(void) {
    limits();
    power();
    over();
    width();
    country();
    whole_lists();
    by_hand();
    puts("fpvos_region_test: ok");
    return 0;
}
