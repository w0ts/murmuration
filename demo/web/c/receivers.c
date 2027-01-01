/* Four made-up receivers for the demo, a step at a time (the simulator has its own: rust/app/examples/sim_receivers.rs). They obey run/radio/want and hold their locks as the real ones do, with
 * short waits.   receivers <root> <boot id file>.   receivers now: prints the line at= for run/radio/dji
 * And they say the file dji.words (sim/run.sh) again and again, as DJI's user interface does.
 * Files in <root>, each for once: crash: the running one lets go by itself; leave: the user ends it in its own menu;
 * tune: the user chooses R3 there. For good: refuse: none can start, and says why; stuck, too: fpvOS says 1 s later in its status file that the goggles need a restart; late: the status comes 2 s late. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <sys/file.h>
#include <sys/stat.h>

#include "radio_rec.h"
#include "tg_dji.h"

#ifndef AIR_ALSO
#define AIR_ALSO 5806    /* MHz: a second picture in the air */
#endif

enum { N = 4, STEP_MS = 50, START_MS = 1500, STOP_MS = 1200, WRITE_STEPS = 10 /* twice a second, as the real one */ };
static const struct { const char *source, *dir, *lock; } RX[N] = {
    { "analog", "data/analog", "service.lock" }, { "raven", "run/twotoz_analog", "view.lock" },
    { "fpvos", "run/fpvos", "view.lock" }, { "open_ofdm", "run/open_ofdm", "view.lock" },
};

/* What is in the air: a picture on R5 and something on F1; the rest is noise */
static int air(int mhz, int turn) {
    static const struct { int mhz, dbm; } tx[] = { { 5806, -45 }, { 5740, -66 } };
    int best = -96 + (mhz * 7 + turn * 5) % 5;
    for (int i = 0; i < 2; i++) {
        const int off = abs(mhz - tx[i].mhz), dbm = tx[i].dbm - off * 2;
        if (off <= 20 && dbm > best) best = dbm + (turn + mhz) % 2;
    }
    return best;
}

/* One more frequency, then the whole file */
static void scan_step(const char *path, int step) {
    enum { COUNT = 40 };
    static const int A[COUNT] = { 5865, 5845, 5825, 5805, 5785, 5765, 5745, 5725, 5733, 5752, 5771, 5790, 5809, 5828, 5847, 5866, 5705, 5685, 5665, 5645,
                                  5885, 5905, 5925, 5945, 5740, 5760, 5780, 5800, 5820, 5840, 5860, 5880, 5658, 5695, 5732, 5769, 5806, 5843, 5917, 5473 };
    char tmp[420];
    snprintf(tmp, sizeof tmp, "%s.tmp", path);
    FILE *f = fopen(tmp, "w");
    if (!f) return;
    for (int i = 0; i < COUNT && i <= step; i++) fprintf(f, "%d %d %d\n", A[i], air(A[i], step / COUNT), abs(A[i] - 5806) <= 1 && step >= COUNT);
    fprintf(f, "now %d\n", A[step % COUNT]);
    fclose(f);
    rename(tmp, path);
}

/* What DJI's user interface says of its link, with the time as it is now */
static void dji_says(const char *root) {
    char p[420], tmp[420], text[512];
    snprintf(p, sizeof p, "%s/dji.words", root);
    if (radio_read(p, text, sizeof text) <= 0 || tg_dji_stamp(text, sizeof text, tg_dji_now_ms()) != 0) return;
    snprintf(tmp, sizeof tmp, "%s/dji.again", root);
    snprintf(p, sizeof p, "%s/run/radio/dji", root);
    FILE *f = fopen(tmp, "w");
    if (!f) return;
    fputs(text, f);
    fclose(f);
    (void)rename(tmp, p);
}

enum { SAY_MS = 1000 };
static char extra[40];          /* the file `says`: one more line, armed=0 or armed=1 */
static int dated = 1;           /* 0, the file `undated`: a receiver from before at= */

/* On R5 it has its picture, elsewhere none. Again and again, or it is an old word */
static void say_status(const char *path, const radio_want *w, int tuned) {
    char tmp[420];
    const int mhz = tuned ? 5732 : w->mhz, near = abs(mhz - 5806) <= 1 || mhz == AIR_ALSO;
    snprintf(tmp, sizeof tmp, "%s.tmp", path);
    FILE *f = fopen(tmp, "w");
    if (!f) return;
    fprintf(f, "source=%s\nchannel=%s\nmhz=%d\nvideo=%d\nsignal=%d\n%s", w->source, tuned ? "R3" : w->channel, mhz, near, near ? 3 : 0, extra);
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    if (dated) fprintf(f, "at=%lld\n", (long long)t.tv_sec * 1000 + t.tv_nsec / 1000000);
    fclose(f);
    rename(tmp, path);
}

static const char *g_root;
static char g_path[420];
static const char *in(const char *name) { snprintf(g_path, sizeof g_path, "%s/%s", g_root, name); return g_path; }
static int once(const char *name) { return unlink(in(name)) == 0; }
static void put(const char *name, const char *text) {
    FILE *f = fopen(in(name), "w");
    if (f) { fputs(text, f); fclose(f); }
}

static char want[400], levels[400], status[400], boot[64];
static int fd[N] = { -1, -1, -1, -1 }, wait[N] = { 0 };
static unsigned served[N] = { 0 };
static int back[N] = { 0 };            /* how long it has been putting DJI's firmware back after a crash */
static int look_ms = 0;                /* how long it has listened */
static int say_in[N] = { 0 };          /* ms until the next status */
static int moved = 0;                  /* it is on R3 */
static int step = 0;
static int stuck_in = 0;               /* ms until fpvOS says so */
static radio_rec rec = { .served = 0 };
static int records = 0;                /* DJI's recorder */
static int dji_in = 2000;              /* ms until DJI's state is said again */
static int screen = -1;                /* the screen that a receiver with a picture borrowed: this file's lock */

/* As on the goggles: the receiver holds gui_hide, core.display answers with gui_hidden. Until then Home says "Starting" */
static void screen_step(int shows) {
    static const char HIDE[] = "data/tinkerglass/run/display/gui_hide", HIDDEN[] = "data/tinkerglass/run/display/gui_hidden";
    if ((screen >= 0) == shows) return;
    if (!shows) {
        unlink(in(HIDE));
        close(screen);
        screen = -1;
        unlink(in(HIDDEN));
        return;
    }
    const int f = open(in(HIDE), O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    if (f < 0) { perror(g_path); return; }
    if (flock(f, LOCK_EX | LOCK_NB) != 0) { close(f); return; }     /* tried again in the next step */
    screen = f;
    dprintf(f, "%d alpha=255 keys=108,103,105\n", (int)getpid());
    put(HIDDEN, "alpha=255\n");
}

void receivers_begin(const char *root, const char *boot_file);
void receivers_begin(const char *root, const char *boot_file) {
    char p[400];
    g_root = root;
    dji_says(root);     /* a page does not wait 2 s for the first word */
    snprintf(want, sizeof want, "%s/" RADIO_WANT_FILE, root);
    snprintf(levels, sizeof levels, "%s/run/radio/levels", root);
    snprintf(status, sizeof status, "%s/run/radio/status", root);
    snprintf(p, sizeof p, "%s/undated", root);
    dated = access(p, F_OK) != 0;
    snprintf(p, sizeof p, "%s/says", root);
    FILE *more = fopen(p, "r");
    if (more) {
        if (!fgets(extra, sizeof extra, more)) extra[0] = 0;
        fclose(more);
    }
    radio_boot_id(boot_file, boot, sizeof boot);
    for (int i = 0; i < N; i++) { snprintf(p, sizeof p, "%s/%s", g_root, RX[i].dir); (void)mkdir(p, 0755); }
}

/* STEP_MS of it. -1: a lock is somebody else's */
int receivers_step(void);
int receivers_step(void) {
        char p[400];
        if ((dji_in -= STEP_MS) <= 0) { dji_says(g_root); dji_in = 2000; }
        const radio_want w = radio_want_load(want, boot);
        int runs = 0;
        for (int i = 0; i < N; i++) runs |= fd[i] >= 0;
        const char *me = "";
        for (int i = 0; i < N; i++) if (fd[i] >= 0) me = RX[i].source;
        if (!runs) records = 0;
        if (radio_rec_step(&rec, me, runs, records)) records = !records;
        const int crashed = runs && once("crash"), left = runs && once("leave"), tuned = runs && once("tune");
        for (int i = 0; i < N; i++) {
            const int mine = !strcmp(w.source, RX[i].source), start = mine && fd[i] < 0 && !w.up && w.seq != served[i], stop = !mine && fd[i] >= 0;
            char note[64], id[72];              /* its firmware is on the radio: a crash leaves it there */
            snprintf(note, sizeof note, "%s/radio", RX[i].dir);
            snprintf(id, sizeof id, "%s\n", boot);
            if ((crashed || left) && fd[i] >= 0) {
                if (left || access(in("given_back"), F_OK) == 0) unlink(in(note));
                if (left) put(RADIO_LEFT_FILE, RX[i].source);
                close(fd[i]);
                fd[i] = -1;
                unlink(status);
                moved = 0;
                continue;
            }
            if (fd[i] >= 0 && mine && tuned) { moved = 1; say_in[i] = STEP_MS; }
            if (fd[i] >= 0 && mine && w.seq != served[i]) {      /* another channel, with the radio it has */
                served[i] = w.seq;
                moved = 0;
                if (strcmp(w.channel, RADIO_SCAN)) say_in[i] = STEP_MS;
            }
            if (fd[i] >= 0 && say_in[i] > 0 && (say_in[i] -= STEP_MS) <= 0) { say_status(status, &w, moved); say_in[i] = SAY_MS; }
            if (start && access(in("refuse"), F_OK) == 0) {
                char why[160];
                snprintf(why, sizeof why, "seq=%u\nsource=%s\nwhy=The radio did not start\n", w.seq, RX[i].source);
                put(RADIO_WHY_FILE, why);
                served[i] = w.seq;
                if (!strcmp(RX[i].source, "fpvos") && access(in("stuck"), F_OK) == 0) stuck_in = 1000;
                continue;
            }
            if (fd[i] >= 0 && mine && !strcmp(w.channel, RADIO_PROBE)) {        /* a look: 1 s, then it ends. The file "air": its id is heard */
                char id[64], mhz[12], text[300];
                if ((look_ms += STEP_MS) < 1000) continue;
                const int there = radio_read(in("air"), id, sizeof id) > 0;
                if (there) id[strcspn(id, "\n")] = 0;
                snprintf(mhz, sizeof mhz, "%d", w.mhz);     /* where it was told to listen */
                snprintf(text, sizeof text, "boot=%s seq=%u source=%s\n%s%s%s%s%send=%s listened_ms=1000\n", boot, w.seq, w.source, there ? "seen id=" : "", there ? id : "",
                         there ? " channel=CH 15 mhz=" : "", there ? mhz : "", there ? " dbm=-60 age_ms=80 state=free name=\n" : "", there ? "ok" : "nothing");
                put("run/radio/seen", text);
                look_ms = 0;
                unlink(in(note));
                close(fd[i]);
                fd[i] = -1;
                continue;
            }
            if (fd[i] >= 0 && mine && !strcmp(w.channel, RADIO_SCAN)) { if (step++ % WRITE_STEPS == WRITE_STEPS - 1) scan_step(levels, step - 1); }
            else if (fd[i] >= 0) step = 0;
            wait[i] = start || stop ? wait[i] + STEP_MS : 0;
            if (start && wait[i] >= START_MS) {
                snprintf(p, sizeof p, "%s/%s/%s", g_root, RX[i].dir, RX[i].lock);
                fd[i] = open(p, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
                if (fd[i] < 0 || flock(fd[i], LOCK_EX | LOCK_NB) != 0) { perror(p); return -1; }
                put(note, id);
                served[i] = w.seq;
                if (strcmp(w.channel, RADIO_SCAN) && strcmp(w.channel, RADIO_PROBE)) say_in[i] = access(in("late"), F_OK) == 0 ? 2000 : STEP_MS;
            } else if (stop && wait[i] >= STOP_MS) { close(fd[i]); fd[i] = -1; unlink(in(note)); unlink(status); }
            else if (!mine && fd[i] < 0 && access(in(note), F_OK) == 0 && (back[i] += STEP_MS) >= STOP_MS) { back[i] = 0; unlink(in(note)); put("gave_back", RX[i].source); }
        }
        int shows = 0;                          /* a scan and a look have no picture */
        for (int i = 0; i < N; i++) shows |= fd[i] >= 0 && !(!strcmp(w.source, RX[i].source) && (!strcmp(w.channel, RADIO_SCAN) || !strcmp(w.channel, RADIO_PROBE)));
        screen_step(shows);
        if (stuck_in > 0 && (stuck_in -= STEP_MS) <= 0) {
            put("run/fpvos/status.new", "tone=red\nvalue=Radio not restored\ndetail=Restart the goggles\nshort=Failed\n");
            snprintf(p, sizeof p, "%s/run/fpvos/status.new", g_root);
            (void)rename(p, in("run/fpvos/status"));
        }
        return 0;
}

#ifndef RECEIVERS_IN_STEPS
int main(int argc, char **argv) {
    const pid_t parent = getppid();
    if (argc == 2 && !strcmp(argv[1], "now")) { printf("at=%lld\n", (long long)tg_dji_now_ms()); return 0; }
    if (argc < 3) return 2;
    receivers_begin(argv[1], argv[2]);
    while (getppid() == parent) {           /* ends with the simulator */
        if (receivers_step() < 0) return 1;
        usleep(STEP_MS * 1000);
    }
    return 0;
}
#endif
