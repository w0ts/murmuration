/* Host test of a receiver's side: when it starts, when it stops, what it keeps of its settings. Run: test/run.sh
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include <sys/stat.h>

#define RADIO_ROOT     "."              /* the test's folder: we go there */
#define RADIO_BOOT_ID  "obey-boot"
#define RADIO_HOME_DIR "obey-home"
#define RADIO_HOME_MARK "obey-by-home"
#include "../radio/radio_obey.h"

static int g_failed, g_checks;
#define CHECK(x) do { g_checks++; if (!(x)) { g_failed++; printf("  FAILED line %d: %s\n", __LINE__, #x); } } while (0)

static void put(const char *path, const char *text) { if (radio_text_store(path, text) != 0) { perror(path); exit(2); } }
static int says(const char *path, const char *text) {
    char t[200];
    return radio_read(path, t, sizeof t) >= 0 && !strcmp(t, text);
}

/* How it ended, for the home screen; nothing at all without one */
static void the_end_is_told(void) {
    const radio_want w = { .seq = 7, .source = "raven", .channel = "R5", .mhz = 5806 };
    (void)mkdir("run", 0755);
    (void)mkdir("run/radio", 0755);
    put(RADIO_BOOT_ID, "b1\n");
    CHECK(radio_want_store(RADIO_WANT_FILE, "b1", &w) == 0);
    CHECK(radio_left_say("raven") == 0 && radio_why_say("raven", "x") == 0);
    CHECK(access(RADIO_LEFT_FILE, F_OK) != 0 && access(RADIO_WHY_FILE, F_OK) != 0);
    CHECK(mkdir(RADIO_HOME_DIR, 0755) == 0 && radio_managed());
    CHECK(radio_left_say("raven") == 0 && says(RADIO_LEFT_FILE, "raven"));
    CHECK(radio_why_say("analog", "not asked for") == 0 && access(RADIO_WHY_FILE, F_OK) != 0);
    CHECK(radio_why_say("raven", "The radio did not start") == 0 && radio_why_say("raven", "and then this") == 0);
    CHECK(says(RADIO_WHY_FILE, "seq=7\nsource=raven\nwhy=The radio did not start\n"));       /* the first one stands */
    radio_want next = w;
    next.seq = 8;
    CHECK(radio_want_store(RADIO_WANT_FILE, "b1", &next) == 0);
    CHECK(radio_why_say("raven", "Another try: 123456789 123456789 123456789 123456789 123456789 123456789 123456789 123456789") == 0);
    char t[200], why[RADIO_WHY_MAX];
    CHECK(radio_read(RADIO_WHY_FILE, t, sizeof t) > 0 && radio_field(t, "why", why, sizeof why) && strlen(why) == RADIO_WHY_MAX - 1);
    (void)rmdir(RADIO_HOME_DIR);
}

/* want.txt: the same table as for Home and for fpvOS. Beside this file */
static void the_table(void) {
    char path[400], line[700], text[700], is[8];
    int cases = 0;
    snprintf(path, sizeof path, "%.*swant.txt", (int)(strlen(__FILE__) - strlen("obey_test.c")), __FILE__);
    FILE *const f = fopen(path, "r");
    CHECK(f);
    while (f && fgets(line, sizeof line, f)) {
        if (line[0] == '#' || sscanf(line, "%7s", is) != 1) continue;
        line[strcspn(line, "\n")] = 0;
        char *out = text;
        for (const char *p = line + (strlen(line) < 6 ? strlen(line) : 6); *p; p++) {
            if (p[0] == '\\' && p[1] == 'n') { *out++ = '\n'; p++; }
            else *out++ = *p;
        }
        *out = 0;
        const radio_want w = radio_want_parse(text, "b1");
        const char *const reads = !w.seq ? "not" : strcmp(w.source, "fpvos") ? "other" : strcmp(w.channel, RADIO_PROBE) ? "ours" : "look";
        cases++;
        if (strcmp(reads, is)) { CHECK(!"it reads as the others do"); printf("  %s, not %s\n", reads, line); }
    }
    CHECK(cases >= 39 && f && fclose(f) == 0);
}

/* The last whole request of this power-on stands, for the thread that has read it */
static void what_stands(void) {
    const radio_want w = { .seq = 20, .source = "raven", .channel = "R5", .mhz = 5806 }, none = { .seq = 21, .source = RADIO_NONE };
    CHECK(unlink(RADIO_WANT_FILE) == 0);
    CHECK(radio_want_store(RADIO_WANT_FILE, "b1", &w) == 0 && radio_wanted_now().seq == 20);
    static const char *const not[] = { "", "boot=b1\nseq=21\nsource=none\nup=0\nchannel=\n", "boot=b2\nseq=21\nsource=none\nup=0\nchannel=\nmhz=0\n",
                                       "seq=21\nsource=none\nup=0\nchannel=\nmhz=0\n", "boot=b1\nseq=21\nsource=none\nup=0\nchannel=\nmhz=58", "boot=b1\nseq=0\nsource=none\nup=0\nchannel=\nmhz=0\n" };
    for (size_t i = 0; i < sizeof not / sizeof *not; i++) {
        put(RADIO_WANT_FILE, not[i]);
        CHECK(radio_wanted_now().seq == 20 && radio_is_wanted("raven") && !radio_is_unwanted("raven") && radio_is_unwanted("fpvos"));
    }
    CHECK(unlink(RADIO_WANT_FILE) == 0 && radio_is_wanted("raven"));
    CHECK(radio_want_store(RADIO_WANT_FILE, "b1", &none) == 0);
    CHECK(unlink(RADIO_BOOT_ID) == 0 && radio_is_wanted("raven"));                  /* no id: it cannot be told that this one is of now */
    put(RADIO_BOOT_ID, "b1\n");
    CHECK(radio_is_unwanted("raven") && radio_wanted_now().seq == 21);              /* the pilot's stop */
}

int main(int argc, char **argv) {
    if (argc != 2 || chdir(argv[1]) != 0) return 2;
    const radio_want none = { .seq = 1, .source = RADIO_NONE }, mine = { .seq = 2, .source = "raven", .channel = "R5", .mhz = 5806 },
                     again = { .seq = 4, .source = "raven", .channel = "R5", .mhz = 5806 }, other = { .seq = 5, .source = "fpvos" };
    radio_obey o = { 0 };
    CHECK(radio_obey_step(&o, &none, "raven", 0, 1000) == RADIO_DO_NOTHING);        /* power-on */
    CHECK(radio_obey_step(&o, &mine, "raven", 0, 1100) == RADIO_DO_START);
    CHECK(radio_obey_step(&o, &mine, "raven", 0, 1200) == RADIO_DO_NOTHING);        /* on its way: not twice */
    CHECK(radio_obey_step(&o, &mine, "raven", 1, 3000) == RADIO_DO_NOTHING);
    CHECK(radio_obey_step(&o, &mine, "raven", 0, 9000) == RADIO_DO_NOTHING);        /* BACK: it stays ended */
    CHECK(radio_obey_step(&o, &again, "raven", 0, 9100) == RADIO_DO_START);         /* the same channel, chosen anew */
    CHECK(radio_obey_step(&o, &other, "raven", 1, 10000) == RADIO_DO_STOP);
    CHECK(radio_obey_step(&o, &other, "raven", 1, 10250) == RADIO_DO_NOTHING);
    CHECK(radio_obey_step(&o, &other, "raven", 1, 10000 + RADIO_AGAIN_MS) == RADIO_DO_STOP);
    CHECK(radio_obey_step(&o, &other, "raven", 0, 16000) == RADIO_DO_NOTHING);
    CHECK(radio_obey_step(&o, &none, "raven", 1, 16100) == RADIO_DO_STOP);          /* started by something else */
    const radio_want unknown = { .source = RADIO_NONE };                            /* nobody can tell: neither a stop nor a start */
    CHECK(radio_obey_step(&o, &unknown, "raven", 1, 30000) == RADIO_DO_NOTHING && radio_obey_step(&o, &unknown, "raven", 0, 30100) == RADIO_DO_NOTHING);
    radio_gap gap = { 0 };
    put(RADIO_HOME_MARK, "");
    CHECK(!radio_give_back(&gap, &unknown, "raven", 0, 1, 0, 1000) && !radio_give_back(&gap, &unknown, "raven", 0, 1, 0, RADIO_KEEP_MS));
    CHECK(radio_give_back(&gap, &unknown, "raven", 0, 1, 0, 1000 + RADIO_KEEP_MS) == 1);       /* not for ever */
    CHECK(unlink(RADIO_HOME_MARK) == 0);
    o = (radio_obey){ 0 };                                                          /* DJI's UI started again in flight */
    CHECK(radio_obey_step(&o, &again, "raven", 1, 100) == RADIO_DO_CHANGE);         /* it runs (a scan): once, to the new channel */
    CHECK(radio_obey_step(&o, &again, "raven", 1, 200) == RADIO_DO_NOTHING);
    radio_want quick = again;                                                       /* "up" before we saw the request */
    quick.seq++;
    quick.up = 1;
    CHECK(radio_obey_step(&o, &quick, "raven", 1, 300) == RADIO_DO_CHANGE);
    CHECK(radio_obey_step(&o, &quick, "raven", 1, 400) == RADIO_DO_NOTHING);
    o = (radio_obey){ 0 };                                                          /* DJI's UI started again: it goes on */
    CHECK(radio_obey_step(&o, &quick, "raven", 1, 500) == RADIO_DO_NOTHING);
    radio_want served = again;
    served.up = 1;
    o = (radio_obey){ 0 };                                                          /* it ended, then DJI's UI started again */
    CHECK(radio_obey_step(&o, &served, "raven", 0, 300) == RADIO_DO_NOTHING);

    char out[256], path[300], text[256];
    const char *const kv[][2] = { { "channel", "4" }, { "mode", "1" } };
    CHECK(radio_conf_merge(out, sizeof out, "mode=0\nchannels=7\nchannel=1\n\nhud=on", kv, 2) > 0);
    CHECK(!strcmp(out, "channel=4\nmode=1\nchannels=7\nhud=on\n"));
    CHECK(radio_conf_merge(out, 20, "a-long-line-that-does-not-fit=1\n", kv, 2) == -1);
    snprintf(path, sizeof path, "%s/a.conf", argv[1]);
    CHECK(radio_conf_set(path, kv, 2) == 0 && radio_read(path, text, sizeof text) > 0 && !strcmp(text, "channel=4\nmode=1\n"));
    CHECK(radio_conf_set(argv[1], kv, 2) == -1);                                    /* unreadable: left alone */
    CHECK(radio_managed() == 0);
    put(RADIO_HOME_MARK, "");                                                       /* Home runs it, and is not there: nothing starts */
    CHECK(radio_managed() == 1 && unlink(RADIO_HOME_MARK) == 0 && radio_managed() == 0);
    the_end_is_told();
    what_stands();
    the_table();
    printf("obey: %d checks, %d failed\n", g_checks, g_failed);
    return g_failed != 0;
}
