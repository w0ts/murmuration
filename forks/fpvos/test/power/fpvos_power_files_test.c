/*
 * fpvos_power_files_test.c: the files of power and bandwidth: what is damaged, what older versions left, an end of the power at every step, and
 * storage that fails at every step. The rule everywhere: never more than somebody chose for this air unit last.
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
#include "setup.h"

static int mw(const uint8_t air[4]) { fpvos_held h; (void)fpvos_files_unit(air, &h); return h.value; }
static int mhz(void) { fpvos_held h; (void)fpvos_files_width(&h); return h.value; }
static int begin(void) { const int rc = fpvos_files_begin(); fflush(stdout); return rc; }
static int save(const uint8_t *air, int value) { /* as the session does: what it knows of the file */
    fpvos_held h;
    int disk = (air ? fpvos_files_unit(air, &h) : fpvos_files_width(&h)) == 1 ? h.value : -1;
    h.value = value;
    return fpvos_files_store(air, &h, &disk);
}

#define PAGE(p, w) "air_power=" p "\nmax_bandwidth=" w "\n"
#define KEPT(p) "rotate=On\nscene=Race\npower=" p "\nvideo=\n"

static void words(void) {
    fpvos_held_word w = { .valid = 1, .air = { 0xff, 0xfe, 1, 0 }, .mw = 4001, .mhz = 40, .kept = FPVOS_KEPT_NOT }, is = fpvos_held_unpack(fpvos_held_pack(&w));
    SAY(!memcmp(&w, &is, sizeof w), "the word comes back as it was");
    SAY(fpvos_held_power(&is, w.air) == 4001 && fpvos_held_power(&is, A) == 0, "its power is for its own unit only");
    is = fpvos_held_unpack(0);
    const uint8_t zero[4] = { 0 };
    SAY(!is.valid && fpvos_held_power(&is, zero) == 0 && fpvos_held_width(&is) == 10, "no word: no power, also for a unit 00000000, and 10 MHz");
    is = fpvos_held_unpack(1ull << 53 | (uint64_t)300 << 32);
    SAY(!is.valid, "a power there is not");
}

static void text(void) {
    char t[FPVOS_HELD_TEXT], u[FPVOS_HELD_TEXT];
    const fpvos_held h = { 501, 201, 0 };
    fpvos_held is;
    const int n = fpvos_held_text(&h, NA, t, sizeof t);
    SAY(fpvos_held_read(t, (size_t)n, NA, &is) && is.value == 501 && is.before == 201 && !is.page, "a file as written is read");
    SAY(!fpvos_held_read(t, (size_t)n, NB, &is), "another unit's file is none");
    int more = 0;
    for (int i = 0; i < n; i++) { /* cut, and each bit of each byte */
        memcpy(u, t, sizeof u), u[i] = 0;
        more += fpvos_held_read(u, (size_t)i, NA, &is);
        for (int b = 0; b < 8; b++) {
            memcpy(u, t, sizeof u), u[i] ^= (char)(1 << b);
            if (fpvos_held_read(u, (size_t)n, NA, &is) && is.value > 501) more++;
        }
    }
    SAY(!more, "%d damaged ones are read as a file, or as more power", more);
}

typedef struct { const char *name, *page, *list, *mark, *a, *b; int want_a, want_b, want_mhz; } old_case;
static const old_case k_old[] = {
    { "nothing there", NULL, NULL, NULL, NULL, NULL, 25, 25, 20 },
    { "page only (0.5.0), chosen", PAGE("100 mW", "40 MHz"), NULL, NULL, NULL, NULL, 25, 25, 40 },
    { "A's list", PAGE("Up to 200 mW", "20 MHz"), "501\n", NA "\n", NULL, NULL, 501, 25, 20 },
    { "A's page, no list", PAGE("Up to 200 mW", "5 MHz"), NULL, NA "\n", NULL, NULL, 201, 25, 5 },
    { "A back at 25, its old kept file still says 501", PAGE("Up to 200 mW", "20 MHz"), "25\n", NA "\n", KEPT("501"), KEPT("201"), 25, 201, 20 },
    { "the same, the mark damaged", PAGE("Up to 200 mW", "20 MHz"), "25\n", "\xff\xff\xff\n", KEPT("501"), KEPT("201"), 25, 25, 20 },
    { "the same, the mark empty", PAGE("Up to 200 mW", "20 MHz"), "25\n", "", KEPT("501"), KEPT("201"), 25, 25, 20 },
    { "the same, the mark gone", PAGE("Up to 200 mW", "20 MHz"), "25\n", NULL, KEPT("501"), KEPT("201"), 25, 25, 20 },
    { "the mark cut", PAGE("Up to 200 mW", "20 MHz"), "501\n", "0a1b2c3d", NULL, KEPT("201"), 25, 25, 20 },
    { "half an exchange from A to B", PAGE("Up to 500 mW", "20 MHz"), "501\n", NA " " NB "\n", KEPT("101"), KEPT("201"), 101, 201, 20 },
    { "nobody chose for A", "tones=1\n", NULL, NA "\n", NULL, KEPT(""), 25, 25, 20 },
    { "the list damaged", PAGE("Up to 500 mW", "20 MHz"), "5x1\n", NA "\n", KEPT("501"), KEPT("201"), 25, 201, 20 },
    { "the list empty", PAGE("Up to 500 mW", "20 MHz"), "", NA "\n", NULL, NULL, 25, 25, 20 },
    { "the page damaged", "air_power=Up to 500 mW\nrubbish\n", NULL, NA "\n", NULL, KEPT("201"), 25, 201, 10 },
    { "the page empty", "", NULL, NA "\n", NULL, NULL, 25, 25, 10 },
    { "the page cut", "max_bandwidth=40 MHz", "501\n", NA "\n", NULL, NULL, 501, 25, 10 },
    { "a word the page never had", PAGE("Up to 1000 mW", "20 MHz"), NULL, NA "\n", NULL, NULL, 25, 25, 20 },
    { "a byte that no page has, in another line", PAGE("Up to 500 mW", "20 MHz") "x=a\001b\n", NULL, NA "\n", NULL, KEPT("201"), 25, 201, 10 },
    { "the same with 0xff", PAGE("Up to 500 mW", "20 MHz") "x=a\377b\n", NULL, NA "\n", NULL, KEPT("201"), 25, 201, 10 },
    { "two lines for one", "air_power=25 mW\nair_power=Up to 500 mW\nmax_bandwidth=5 MHz\nmax_bandwidth=40 MHz\n", NULL, NA "\n", NULL, NULL, 25, 25, 10 },
    { "B's kept file cut", PAGE("25 mW", "20 MHz"), NULL, NA "\n", NULL, "power=501", 25, 25, 20 },
    { "B's kept file without its power", PAGE("25 mW", "20 MHz"), NULL, NA "\n", NULL, "rotate=On\n", 25, 25, 20 },
    { "the page says Keep", PAGE("Keep", "20 MHz"), NULL, NA "\n", NULL, NULL, 25, 25, 20 },
    { "no list, but a kept file: it was lost", PAGE("Up to 500 mW", "5 MHz"), NULL, NA "\n", NULL, KEPT("101"), 25, 101, 5 },
    { "the same, and the kept file is A's own", PAGE("Up to 500 mW", "5 MHz"), NULL, NA "\n", KEPT("501"), NULL, 25, 25, 5 },
};
static void old_files(const old_case *c) {
    anew();
    file("page", c->page), file("own/power", c->list), file("own/unit", c->mark), file("own/unit-" NA, c->a), file("own/unit-" NB, c->b);
}

static void takeover(void) {
    for (size_t i = 0; i < sizeof k_old / sizeof k_old[0]; i++) {
        const old_case *c = &k_old[i];
        old_files(c);
        const int rc = begin();
        SAY(rc == 0 && mw(A) == c->want_a && mw(B) == c->want_b && mw(C) == 25 && mhz() == c->want_mhz, "taken over, %s: %d, A %d, B %d, C %d mW, %d MHz", c->name, rc, mw(A), mw(B), mw(C), mhz());
        SAY(!strcmp(has("own/power"), c->list ? c->list : "-") && !strcmp(has("own/unit"), c->mark ? c->mark : "-") && !strcmp(has("page"), c->page ? c->page : "-"), "%s: the old files are as they were", c->name);
        /* the picture's settings go along */
        SAY(!c->b || !strcmp(has("own/picture-" NB), c->b), "%s: B's picture settings", c->name);
        /* and again: nothing changes, whatever happens to the old mark */
        for (int j = 0; j < 3; j++) {
            file("own/unit", j == 1 ? "\xff\n" : j == 2 ? NULL : c->mark);
            SAY(begin() == 0 && mw(A) == c->want_a && mw(B) == c->want_b && mhz() == c->want_mhz, "%s: once more (%d): A %d, B %d", c->name, j, mw(A), mw(B));
        }
    }
}

static int is_lost(void) { return strcmp(has("own/link/lost"), "-") != 0; }

/* What is surely not whole must not count as "nobody chose anything": then the page would count, or FPVOS_HELD_NOBODY_MW */
static void not_nobody(void) {
    for (int at = 0; at < 4; at++) {
        old_files(&k_old[2]);
        file("page", PAGE("Up to 500 mW", "20 MHz")), file("own/power", "101\n");
        char cmd[120];
        snprintf(cmd, sizeof cmd, "printf '\\000' | dd of=own/power bs=1 seek=%d conv=notrunc 2>/dev/null", at);
        sh(cmd);
        SAY(begin() == 0 && mw(A) == 25, "a zero byte in the list at %d: %d mW", at, mw(A));
    }
    old_files(&k_old[2]);
    file("own/unit-" NB, "rotate=On\nscene=Race\n");
    SAY(begin() == 0 && mw(B) == 25 && !is_lost() && mw(C) == FPVOS_HELD_NOBODY_MW, "B's kept file without its power: B %d, C %d mW", mw(B), mw(C));
    static const struct { const char *name, *list, *kept; int lost; } k[] = {
        { "nothing", NULL, NULL, 0 }, { "a list", "101\n", NULL, 1 }, { "an empty list", "", NULL, 1 }, { "a kept file", NULL, KEPT("201"), 1 }, { "both", "101\n", KEPT("201"), 1 } };
    for (size_t i = 0; i < sizeof k / sizeof k[0]; i++) {
        old_files(&k_old[0]);
        file("own/power", k[i].list), file("own/unit-" NB, k[i].kept);
        const int rc = begin(), nobody = k[i].lost ? 25 : FPVOS_HELD_NOBODY_MW;
        SAY(rc == 0 && is_lost() == k[i].lost && mw(A) == nobody && mw(C) == nobody, "no mark, but %s: lost %d, A %d, C %d mW", k[i].name, is_lost(), mw(A), mw(C));
    }
}

/* The power goes before each step of the takeover: then it is there as a whole, or done anew */
static void takeover_cut(void) {
    const old_case *c = &k_old[4];
    int steps = 0;
    for (int at = 1;; at++) {
        old_files(c);
        g_f->die = at;
        const pid_t pid = fork();
        if (pid == 0) _exit(begin() == 0 ? 0 : 1);
        int st;
        waitpid(pid, &st, 0);
        faults_clear();
        SAY(begin() == 0 && mw(A) == 25 && mw(B) == 201 && mhz() == 20 && !strcmp(has("own/picture"), NA "\n"), "the power goes before step %d of the takeover: A %d, B %d mW, %d MHz", at, mw(A), mw(B), mhz());
        SAY(strcmp(has("own/link-taken"), "-") && access(getenv("TG_DATA_DIR"), F_OK) == 0, "step %d: noted as taken over", at);
        if (WEXITSTATUS(st) != 77) break;
        steps = at;
    }
    SAY(steps > 15, "the takeover has only %d steps", steps);
    for (int on = 0; on < 2; on++)
        for (int at = 1; at <= steps; at++) {
            old_files(c);
            g_f->fail = at, g_f->on = on;
            const int rc = begin(), a = mw(A), b = mw(B);
            SAY(a == 25 && (b == 201 || b == 25) && (rc == 0 || b == 25), "step %d of the takeover fails%s: %d, A %d, B %d", at, on ? " and all after" : "", rc, a, b);
            faults_clear();
            SAY(begin() == 0 && mw(A) == 25 && mw(B) == 201 && mhz() == 20, "and the next start (%d): A %d, B %d, %d MHz", at, mw(A), mw(B), mhz());
        }
}

static void folder(void) {
    old_files(&k_old[4]);
    SAY(begin() == 0 && save(A, 501) == 0 && mw(A) == 501, "A has 501");
    sh("rm -r own/link");
    SAY(begin() == 0 && mw(A) == 25 && mw(B) == 25 && mhz() == 10, "link/ lost: A %d, B %d mW, %d MHz", mw(A), mw(B), mhz());
    SAY(save(B, 201) == 0 && begin() == 0 && mw(B) == 201 && mw(A) == 25, "and goes on");
    sh("chmod 0 own/link");
    SAY(begin() != 0 && mw(B) == 25 && mhz() == 10 && save(B, 101) != 0, "link/ cannot be read: 25 mW, and nothing is saved");
    sh("chmod 700 own/link");
    SAY(begin() == 0 && mw(B) == 201, "and can again");
    sh("rm -r own/link && echo x > own/link");
    SAY(begin() != 0 && mw(B) == 25, "link/ is a file");
    old_files(&k_old[4]);
    sh("mkdir -p own/link.new && echo x > own/link.new/power-" NA);
    SAY(begin() == 0 && mw(A) == 25 && mw(B) == 201 && access("own/link.new", F_OK) != 0, "a half one from before");
}

static void damaged(void) {
    static const char *const how[] = { ": > %s", "printf 'fpvos-link 1\\nunit=" NA "\\npower=501' > %s", "rm %s && mkdir %s", "rm %s && ln -s /nowhere %s", "rm %s && ln -s ../../good %s",
                                       "rm %s && mkfifo %s", "chmod 0 %s", "head -c 5000 /dev/zero > %s", "cp own/link/power-" NB " %s", "printf x >> %s" };
    for (size_t i = 0; i < sizeof how / sizeof how[0]; i++)
        for (int width = 0; width < 2; width++) {
            char cmd[300];
            const char *f = width ? "own/link/width" : "own/link/power-" NA;
            old_files(&k_old[2]);
            (void)begin(), (void)save(B, 501), (void)save(NULL, 40);
            sh(width ? "cp own/link/width good" : "cp own/link/power-" NA " good");
            snprintf(cmd, sizeof cmd, how[i], f, f);
            sh(cmd);
            SAY((width ? mhz() == 10 : mw(A) == 25) && mw(B) == 501, "%s: A %d, B %d mW, %d MHz", cmd, mw(A), mw(B), mhz());
            SAY(begin() == 0 && (width ? mhz() == 10 : mw(A) == 25) && mw(B) == 501, "%s, next start: A %d mW, %d MHz", cmd, mw(A), mhz());
        }
}

/* Down and up, with an end or a failure at each step: never more than the old value and the new one allow, and after a "saved" the new one */
static void store_steps(const uint8_t *air, int from, int to) {
    const int least = air ? 25 : 10;
    int steps = 0;
    for (int kind = 0; kind < 3; kind++) /* the power goes; one step fails; all from there on */
        for (int at = 1; kind == 0 || at <= steps; at++) {
            old_files(&k_old[0]);
            (void)begin(), (void)save(air, from);
            int st = 0, rc = -1;
            faults_clear();
            if (kind) {
                g_f->fail = at, g_f->on = kind == 2;
                rc = save(air, to);
            } else {
                g_f->die = at;
                const pid_t pid = fork();
                if (pid == 0) _exit(save(air, to) == 0 ? 0 : 1);
                waitpid(pid, &st, 0);
                if (WEXITSTATUS(st) != 77) rc = WEXITSTATUS(st) == 0 ? 0 : -1;
            }
            const int began = g_f->step; /* how far it came: from the first step that did something */
            char trace[64];
            snprintf(trace, sizeof trace, "%.60s", (const char *)g_f->trace);
            faults_clear();
            (void)begin();
            const int is = air ? mw(air) : mhz();
            const int old_may = to > from || (kind == 0 ? at <= 2 : kind == 2 && at == 1); /* lower: only before anything was emptied, or when nothing works at all */
            SAY(rc == 0 ? is == to : is == to || is == least || (is == from && old_may), "%d to %d, %s step %d (%s): %s, next start %d", from, to, kind == 0 ? "the power goes before" : kind == 1 ? "only this fails:" : "fails from", at, trace,
                rc == 0 ? "saved" : "not saved", is);
            (void)began;
            if (kind == 0 && WEXITSTATUS(st) != 77) { steps = at - 1; break; }
        }
    SAY(steps >= 5, "%d to %d has only %d steps", from, to, steps);
}

static void order(void) {
    old_files(&k_old[0]);
    (void)begin(), (void)save(A, 501);
    faults_clear();
    (void)save(A, 25);
    SAY(!strcmp((const char *)g_f->trace, "tsnwsrd"), "lower: emptied, fsync, new, write, fsync, rename, fsync of the folder: %s", (const char *)g_f->trace);
    faults_clear();
    (void)save(A, 201);
    SAY(!strcmp((const char *)g_f->trace, "nwsrd"), "higher: %s", (const char *)g_f->trace);
}

/* The old file can be deleted, but neither emptied nor written anew */
static void only_deleting(void) {
    old_files(&k_old[0]);
    (void)begin(), (void)save(A, 501);
    strcpy((char *)g_f->kinds, "tw");
    const int rc = save(A, 101);
    faults_clear();
    SAY(rc != 0 && begin() == 0 && mw(A) == 25, "501 to 101, it can only be deleted: %d, next start %d", rc, mw(A));
}

/* The page was damaged, and the core saved another setting before we were there: it is whole then, but the two lines are gone */
static void broken_page(void) {
    static const struct { const char *page; int mhz; } k[] = { { "max_mcs=MCS 0\n", 10 }, { NULL, 10 }, { "max_mcs=MCS 0\nmax_bandwidth=40 MHz\n", 40 } };
    for (int i = 0; i < 3; i++) for (int broken = 0; broken < 2; broken++) {
        old_files(&k_old[0]);
        file("page", k[i].page), file("page.broken", broken ? "air_pow" : NULL);
        SAY(begin() == 0 && mhz() == (broken || i == 2 ? k[i].mhz : 20), "a page without the lines, %s one set aside: %d MHz", broken ? "with" : "without", mhz());
    }
    file("page.broken", NULL);
}

/* 27 and 0.5.0 between two starts */
static void in_between(void) {
    old_files(&k_old[4]); /* A 25 in the list, B 201 kept, page 201 */
    (void)begin(), (void)save(A, 501);
    int same = 1;
    for (int i = 0; i < 10; i++) same &= begin() == 0 && mw(A) == 501 && mw(B) == 201;
    SAY(same, "nobody chose anything there: A %d, B %d", mw(A), mw(B));
    /* 27 meets B, then A, then B: the values change their files */
    file("own/unit-" NA, KEPT("25")), file("own/power", "201\n"), file("own/unit", NB "\n");
    SAY(begin() == 0 && mw(A) == 501 && mw(B) == 201, "27 has exchanged A for B: A %d, B %d", mw(A), mw(B));
    file("own/unit-" NB, KEPT("201")), file("own/power", "25\n"), file("own/unit", NA "\n");
    SAY(begin() == 0 && mw(A) == 501 && mw(B) == 201, "and back: A %d, B %d", mw(A), mw(B));
    /* chosen in 27, for A */
    file("own/power", "101\n");
    SAY(begin() == 0 && mw(A) == 101 && mw(B) == 201, "27: 101 for A: A %d, B %d", mw(A), mw(B));
    (void)save(A, 501);
    SAY(begin() == 0 && begin() == 0 && mw(A) == 501, "and only once: A %d", mw(A));
    file("own/power", "2001\n");
    SAY(begin() == 0 && mw(A) == 501, "more there is not more here: A %d", mw(A));
    /* 0.5.0 writes the page only, also when a list's file is there */
    file("page", PAGE("25 mW", "20 MHz"));
    SAY(begin() == 0 && mw(A) == 25 && mw(B) == 25, "0.5.0: 25 on the page: A %d, B %d", mw(A), mw(B));
    (void)save(A, 201);
    SAY(begin() == 0 && mw(A) == 201, "and only once: A %d", mw(A));
    file("page", PAGE("Keep", "20 MHz"));
    SAY(begin() == 0 && mw(A) == 201, "Keep is no power: A %d", mw(A));
    file("page", PAGE("25 mW", "5 MHz"));
    SAY(begin() == 0 && mw(A) == 201 && mhz() == 5, "back to the same: nothing new, and 5 MHz: A %d, %d MHz", mw(A), mhz());
    file("page", "x\n");
    SAY(begin() == 0 && mw(A) == 201 && mhz() == 5, "the page damaged: A %d, %d MHz", mw(A), mhz());
    file("page", NULL), file("own/unit", NULL), file("own/power", NULL);
    SAY(begin() == 0 && mw(A) == 201 && mhz() == 5, "everything old gone: A %d", mw(A));
    /* a unit 27 knew before we did */
    old_files(&k_old[0]);
    (void)begin();
    file("page", PAGE("Up to 200 mW", "20 MHz")), file("own/power", "201\n"), file("own/unit", NC "\n");
    SAY(begin() == 0 && mw(C) == 25, "C chosen in 27 later: %d", mw(C));
    (void)save(C, 501);
    SAY(begin() == 0 && mw(C) == 501, "chosen here after that: C %d", mw(C));
    /* half an exchange says nothing */
    file("own/unit-" NC, KEPT("25")), file("own/unit", NC " " NB "\n");
    SAY(begin() == 0 && mw(C) == 501, "27 went off in the middle of an exchange: C %d", mw(C));
}

/* If the answer to decision A is another one: only who was never chosen for has it. What is lowered, lost or damaged has the least */
static void nobody(void) {
    old_files(&k_old[1]);
    SAY(begin() == 0 && mw(A) == 100 && mw(B) == 100, "nobody chose: at most what 0.5.0's page says: %d", mw(A));
    old_files(&k_old[0]);
    SAY(begin() == 0 && mw(A) == FPVOS_HELD_NOBODY_MW, "nobody chose, no page: %d", mw(A));
    old_files(&k_old[5]);
    SAY(begin() == 0 && mw(A) == 25 && mw(B) == 25 && mw(C) == 25, "the mark damaged: %d %d %d", mw(A), mw(B), mw(C));
    old_files(&k_old[0]);
    (void)begin(), (void)save(A, 501), sh("rm -r own/link");
    SAY(begin() == 0 && mw(A) == 25 && mw(C) == 25, "link/ lost: %d %d", mw(A), mw(C));
    damaged();
    store_steps(A, 501, 25), store_steps(A, 501, 101), store_steps(A, 25, 501);
}

int main(void) {
    setup();
    if (FPVOS_HELD_NOBODY_MW != 25) {
        nobody(), not_nobody(), anew(), sh("rm -rf own run page good"), (void)rmdir(g_dir);
        printf("nobody's power is %d mW: %d of %d red\n", FPVOS_HELD_NOBODY_MW, g_red, g_all);
        return g_red != 0;
    }
    words(), text(), takeover(), not_nobody(), takeover_cut(), folder(), damaged(), order(), only_deleting(), broken_page();
    store_steps(A, 501, 25), store_steps(A, 25, 501), store_steps(A, 501, 101), store_steps(NULL, 40, 5), store_steps(NULL, 10, 40);
    in_between();
    anew(), sh("rm -rf own run page good");
    if (rmdir(g_dir) != 0) perror(g_dir);
    printf("%d of %d red\n", g_red, g_all);
    return g_red != 0;
}
