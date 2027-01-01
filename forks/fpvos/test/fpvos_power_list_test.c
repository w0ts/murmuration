/*
 * fpvos_power_list_test.c: `channels --power` shows what the session holds, and a choice goes to the session. A real one:
 * fpvos_power_list_test <fpvos_held_session> (test/power/fpvos_held_session.c). Linux only.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#define main channels_main
#include "../channels.c"
#undef main
#undef NDEBUG
#include <assert.h>
#include <signal.h>
#include <sys/stat.h>
#include <sys/wait.h>

static char g_dir[64];
static fpvos_region g_here;
static choices c;
static fpvos_state st;
static fpvos_air_choice k[FPVOS_AIR_LEVELS];

static void put(const char *name, const char *text) {
    char p[160];
    snprintf(p, sizeof p, "%s/%s", g_dir, name);
    FILE *f = fopen(p, "w");
    assert(f && fputs(text, f) >= 0 && fclose(f) == 0);
}

/* Looks until the status is this one, 5 s at most */
static int says(const char *status) {
    for (int i = 0; i < 250; i++) {
        char model[80];
        power_look(&c, &st, k, &g_here, model, sizeof model);
        if (!strcmp(c.status, status)) return 1;
        usleep(20000);
    }
    fprintf(stderr, "\"%s\", not \"%s\"\n", c.status, status);
    return 0;
}

/* The same for the bandwidth */
static int says_width(const char *status, int mhz) {
    for (int i = 0; i < 250; i++) {
        width_look(&c, &st);
        if (!strcmp(c.status, status) && (c.n ? k_width[c.is] : 0) == mhz) return 1;
        usleep(20000);
    }
    fprintf(stderr, "\"%s\" %d, not \"%s\" %d\n", c.status, c.n ? k_width[c.is] : 0, status, mhz);
    return 0;
}

static void picks(int mw) {
    for (int i = 0; i < c.n; i++)
        if (k[i].power == mw) {
            power_pick(&st, k[i].power);
            return;
        }
    assert(!"in the list");
}

/* One press up of the least is not the most: the list of the power ends */
static void ends(void) {
    assert(c.ends);
    assert(stops(1, -1, 4) == 1 && stops(3, 1, 4) == 3 && stops(1, 1, 4) == 2 && stops(3, -1, 4) == 2);
    assert(stops(0, 1, 1) == 0 && stops(0, -1, 1) == 0); /* nothing but the header */
}

int main(int argc, char **argv) {
    char p[160];
    assert(argc == 2);
    snprintf(g_dir, sizeof g_dir, "/tmp/fpvos_list_XXXXXX");
    assert(mkdtemp(g_dir));
    snprintf(p, sizeof p, "%s/run", g_dir), assert(mkdir(p, 0755) == 0 && setenv("TG_RUN_ROOT", p, 1) == 0);
    snprintf(g_run, sizeof g_run, "%s/run/fpvos", g_dir), assert(mkdir(g_run, 0755) == 0);
    snprintf(g_data, sizeof g_data, "%s/own", g_dir), assert(mkdir(g_data, 0755) == 0 && setenv("TG_DATA_DIR", g_data, 1) == 0);
    snprintf(p, sizeof p, "%s/page", g_dir), assert(setenv("FPVOS_SETTINGS", p, 1) == 0);
    put("page", "air_power=Up to 500 mW\n"), put("own/power", "501\n"); /* an older version's: nobody reads it for the list */
    g_here = fpvos_region_of("US");
    assert(says("fpvOS off") && !c.n && c.is == -1);

    fflush(NULL);
    const pid_t pid = fork();
    if (pid == 0) {
        execl(argv[1], argv[1], "session", (char *)NULL);
        _exit(127);
    }
    assert(says("No VTX linked") && !c.n);
    /* the bandwidth is there without an air unit. An older version's page has none: the least that is sure */
    width_look(&c, &st);
    const int first = st.mhz;
    assert(c.n == 4 && says_width("Wider: less range", first));
    const fpvos_state before = st;
    width_pick(&st, 40);
    assert(says_width("Wider: less range", 40));
    width_pick(&st, 5);
    assert(says_width("Wider: less range", 5));
    width_pick(&before, 40); /* over a value that no longer counts */
    assert(says_width("Not accepted by fpvOS", 5));
    fpvos_say_end(&g_say), g_say.is = FPVOS_SAY_IDLE;
    put("run/receiver", "linked 0a1b2c3d");
    assert(says("When armed, as much as the link needs") && c.n > 2 && k[c.is].power == 25);
    ends();
    picks(101);
    assert(says("When armed, as much as the link needs") && k[c.is].power == 101 && st.mw == 101);
    picks(101);
    assert(says("When armed, as much as the link needs") && k[c.is].power == 101); /* once more */
    const fpvos_state was = st;
    picks(25);
    assert(says("When armed, as much as the link needs") && k[c.is].power == 25);
    power_pick(&was, 501); /* over a value that no longer counts */
    assert(says("Not accepted by fpvOS") && k[c.is].power == 25);
    fpvos_state other = was;
    other.air[0] ^= 1u; /* chosen for the unit before this one */
    power_pick(&other, 25);
    assert(says("Changed meanwhile") && k[c.is].power == 25);
    put("run/receiver", "lost"); /* the last one can still be set */
    picks(101);
    assert(says("When armed, as much as the link needs") && st.unit == FPVOS_UNIT_LOST && k[c.is].power == 101);
    g_here = fpvos_region_of("DE");
    assert(says("Region limit") && c.n == 1 && k[c.is].mw == 25);
    char x[8] = "";
    FILE *f = fopen((snprintf(p, sizeof p, "%s/own/power", g_dir), p), "r");
    assert(f && fgets(x, sizeof x, f) && !strcmp(x, "501\n") && fclose(f) == 0);

    int is;
    assert(kill(pid, SIGTERM) == 0 && waitpid(pid, &is, 0) == pid);
    fpvos_say_end(&g_say), g_say.is = FPVOS_SAY_IDLE;
    assert(says("fpvOS off") && !c.n && says_width("fpvOS off", 0));
    snprintf(p, sizeof p, "rm -rf '%s'", g_dir);
    assert(system(p) == 0);
    printf("fpvos_power_list_test: ok\n");
    return 0;
}
