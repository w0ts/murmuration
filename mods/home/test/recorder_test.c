/* recorder_test: the recorder for all receivers (preload/recorder.c), round by round with a clock of its own, a made-up DJI
 * (recorder_lib.c) and a card that is a folder: what is done to DJI's recorder, what is given back, what is said, and the
 * files' times. Run by recorder.sh. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <math.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <time.h>
#include <unistd.h>

static int64_t g_ms = 1000000;
static int test_clock(clockid_t c, struct timespec *t) {
    *t = (struct timespec){ g_ms / 1000 + (c == CLOCK_REALTIME ? 1700000000 : 0), g_ms % 1000 * 1000000 };
    return 0;
}
static long long g_free_mb = 50000;            /* on the card */
static int test_statvfs(const char *path, struct statvfs *v) {
    *v = (struct statvfs){ .f_frsize = 4096, .f_bavail = (fsblkcnt_t)(g_free_mb * 1000000 / 4096) };
    return access(path, F_OK);
}
#define clock_gettime test_clock
#define statvfs(p, v) test_statvfs(p, v)
static int g_link, g_link_lost;                 /* DJI's own link: 1 an aircraft, 0 none, -1 nobody knows; a loss that may be in the air */
#include "../preload/recorder_in.h"
int dji_link(int *lost) { *lost = g_link_lost; return g_link; }
static int g_reads;                             /* of a movie */
#define MOVTIME_PREAD(fd, b, n, at) (g_reads++, pread(fd, b, n, at))
static int g_noted, g_unnoted;                  /* writes into a movie with a note of them, and without */
static int g_no_write;                          /* a card with a fault: 1 nothing is written, 2 nothing after the first piece, 3 not the first piece */
static ssize_t test_pwrite(int fd, const void *b, size_t n, off_t at) {
    if (g_no_write == 1) return -1;
    if (g_no_write == 2) g_no_write = 1;
    if (g_no_write == 3) { g_no_write = 0; return -1; }
    if (access(RADIO_ROOT "/data/home/recorder.times", F_OK) == 0) g_noted++; else g_unnoted++;
    return pwrite(fd, b, n, at);
}
#define MOVTIME_PWRITE test_pwrite
#define FILE_PANEL RADIO_ROOT "/panel"
#include "../preload/movtime.c"
#include "../preload/recorder.c"
#include "../preload/rec_files.c"

extern int dji_asked, dji_state, dji_starts, dji_stops, dji_wrong, dji_keys, dji_active, dji_no_start, dji_no_stop, dji_slow, dji_hangs, dji_no_rate,
    dji_no_source, dji_source, dji_every, dji_every_later;
extern int dji_fibs;
extern uint32_t dji_num, dji_den;
void dji_up(void);

static int g_n, g_bad;
#define CHECK(x) do { g_n++; if (!(x)) { g_bad++; printf("%s:%d: %s\n", __FILE__, __LINE__, #x); } } while (0)

static char g_log[60000];
static void h_log(char level, const char *who, const char *fmt, ...) {
    va_list a;
    (void)level; (void)who;
    const size_t n = strlen(g_log);
    va_start(a, fmt); vsnprintf(g_log + n, sizeof g_log - n, fmt, a); va_end(a);
}
static const tg_host HOST = { .sdk = "1", .mod_id = "home", .log = h_log };

/* ---- the made-up receiver, key and card ---- */
static recorder_picture g_fp = { .me = "fpvos", .slowest_us = 11800 };
static recorder_picture g_an = { .me = "analog", .num = 60000, .den = 1001 };
static recorder_picture g_hd = { .me = "open_ofdm", .num = 60, .den = 1 };      /* it keeps Record, and asks */
static const recorder_picture *g_who;           /* speaks each round; NULL: silent */
static void rounds(double s) {
    for (int i = 0; i < (int)(s * 4 + 0.5); i++) {
        if (g_who) CHECK((g_who == &g_hd ? ASK.api : API).picture(g_who) == 0);
        round_step(g_ms);
        g_ms += 250;
    }
}
static void on(recorder_picture *p, int is) { p->on = is; g_who = p; }
static void key(void) { _ZN11GlassCoolie27handleRecordCaptureKeyEventEbh(NULL, 0, 2); }
static int file_has(const char *name, const char *what) {
    char p[300], t[500];
    snprintf(p, sizeof p, RADIO_ROOT "/%s", name);
    return radio_read(p, t, sizeof t) > 0 && strstr(t, what) != NULL;
}
static int file_is(const char *name) { char p[300]; snprintf(p, sizeof p, RADIO_ROOT "/%s", name); return access(p, F_OK) == 0; }
static int same(double a, double b) { return fabs(a - b) < 0.011; }

static void b32(FILE *f, uint32_t v) { const uint8_t b[4] = { (uint8_t)(v >> 24), (uint8_t)(v >> 16), (uint8_t)(v >> 8), (uint8_t)v }; fwrite(b, 1, 4, f); }
static void boxh(FILE *f, uint32_t n, const char *t) { b32(f, n); fwrite(t, 1, 4, f); }
static void nul(FILE *f, int n) { while (n-- > 0) fputc(0, f); }
/* As DJI's: `entries` of 7 frames 20 ms apart and one of `gap` slots; made now */
static void movie(const char *name, int entries, uint32_t gap) {
    char p[300];
    snprintf(p, sizeof p, REC_DCIM "/%s", name);
    FILE *f = fopen(p, "wb");
    if (!f) { perror(p); exit(2); }
    const uint32_t n = (uint32_t)entries * 2, frames = (uint32_t)entries * 8, ticks = (uint32_t)entries * (7000 + 1000 * gap);
    const uint32_t stts = 16 + 8 * n, stbl = 8 + stts + 20, minf = 8 + stbl, mdia = 8 + 32 + 33 + minf, trak = 8 + 92 + 36 + mdia;
    boxh(f, 12, "ftyp"); fwrite("qt  ", 1, 4, f);
    boxh(f, 108, "mdat"); nul(f, 100);
    boxh(f, 8 + 108 + trak, "moov");
    boxh(f, 108, "mvhd"); b32(f, 0); b32(f, (uint32_t)(g_ms / 1000 + 1700000000 + MAC_EPOCH)); b32(f, 0); b32(f, 50000); b32(f, ticks); nul(f, 80);
    boxh(f, trak, "trak");
    boxh(f, 92, "tkhd"); nul(f, 20); b32(f, ticks); nul(f, 60);
    boxh(f, 36, "edts"); boxh(f, 28, "elst"); b32(f, 0); b32(f, 1); b32(f, ticks); b32(f, 0); b32(f, 0x10000);
    boxh(f, mdia, "mdia");
    boxh(f, 32, "mdhd"); b32(f, 0); b32(f, 0); b32(f, 0); b32(f, 50000); b32(f, ticks); b32(f, 0);
    boxh(f, 33, "hdlr"); b32(f, 0); b32(f, 0); fwrite("vide", 1, 4, f); nul(f, 13);
    boxh(f, minf, "minf"); boxh(f, stbl, "stbl");
    boxh(f, stts, "stts"); b32(f, 0); b32(f, n);
    for (int i = 0; i < entries; i++) { b32(f, 7); b32(f, 1000); b32(f, 1); b32(f, 1000 * gap); }
    boxh(f, 20, "stsz"); b32(f, 0); b32(f, 1000); b32(f, frames);
    fclose(f);
}
static double secs(const char *name) {
    movtime_t m = { .seconds = -1 };
    const int fd = movie_open(name, O_RDONLY);
    if (fd < 0 || movtime_read(fd, &m)) m.seconds = -1;
    if (fd >= 0) close(fd);
    return m.seconds;
}
static void card_out(void) { CHECK(system("rm -rf '" REC_CARD "'") == 0); }

/* DJI's UI ends: what the next one finds is DJI's service as it is, and the files */
static void ui_again(void) {
    memset(&W, 0, sizeof W);
    memset(&In, 0, sizeof In);
    g_on = g_runs = g_keys = 0;
    g_who = NULL;
    begin();
}
static void fresh(void) {
    card_out();
    (void)mkdir(REC_CARD, 0755); (void)mkdir(REC_DCIM, 0755); (void)mkdir(REC_DCIM "/100MEDIA", 0755);
    (void)unlink(FILE_OWED); (void)unlink(RADIO_ROOT "/" RADIO_RECORD_FILE); (void)unlink(RADIO_ROOT "/" RADIO_RECORDING_FILE);
    dji_state = 1; dji_starts = dji_stops = dji_wrong = dji_keys = dji_no_start = dji_no_stop = dji_slow = dji_hangs = 0;
    dji_fibs = dji_no_rate = dji_no_source = dji_every = dji_every_later = 0;
    g_link = g_link_lost = 0; g_free_mb = 50000;
    dji_active = -1; dji_source = 1; dji_num = 3932160; dji_den = 65536;
    g_an.hold = 0; g_an.num = 60000; g_an.den = 1001;
    g_log[0] = 0;
    ui_again();
}
/* Fresh, with this one's picture; and with a recording that has run for 3 s */
static void with(recorder_picture *p) { fresh(); on(p, 1); rounds(1); }
static void recording(recorder_picture *p) { with(p); key(); rounds(3); CHECK(dji_starts == 1 && dji_state == 3); }
#define OWED "data/home/recorder.owed"

/* ---- */
static void nobody_asks(void) {         /* no receiver, or one with a recorder of its own: hands off */
    fresh();
    dji_source = 0;
    dji_asked = 0;
    key();
    CHECK(DuQuickBarRecordCaptureItem_configFrameNumber(NULL) == 5);
    DuQuickBarRecordCaptureItem_onTap(NULL, NULL);
    DuQuickBarRecordCaptureItem_OnSetActive(NULL, 1);
    CHECK(dji_keys == 2 && dji_active == 1);
    dji_state = 3;
    rounds(3);
    dji_state = 1;
    rounds(8);
    CHECK(!dji_asked && !dji_starts && !dji_stops && dji_source == 0 && dji_num == 3932160 && !dji_every && !g_log[0]);
    CHECK(!file_is(RADIO_RECORDING_FILE) && !file_is(OWED));
}

static void djis_own(void) {            /* our panel over a DJI aircraft's picture: DJI's recorder, and nothing else of it */
    fresh();
    g_link = 1;
    const int before = dji_starts;
    CHECK(system("rm -f " FILE_PANEL " " RADIO_ROOT "/run/radio/recording") == 0);
    round_step(g_ms);
    CHECK(access(RADIO_ROOT "/run/radio/recording", F_OK) != 0);
    CHECK(system("touch " FILE_PANEL) == 0);
    round_step(g_ms);
    CHECK(W.djis == 1 && dji_starts == before);
    char text[200];
    snprintf(text, sizeof text, "boot=%s\nseq=%u\nsource=dji\non=1\n", W.boot, W.served + 1);
    CHECK(radio_text_store(RADIO_ROOT "/" RADIO_RECORD_FILE, text) == 0);
    round_step(g_ms);
    round_step(g_ms);
    CHECK(dji_starts == before + 1 && !W.owed.source && !W.owed.every);
    g_link = 0;
    CHECK(system("rm " FILE_PANEL) == 0);
    round_step(g_ms);
    CHECK(W.djis == 0 && access(RADIO_ROOT "/run/radio/recording", F_OK) != 0);
}

static void a_press(void) {
    fresh();
    dji_source = 0;
    on(&g_fp, 1);
    rounds(1);
    CHECK(file_has(RADIO_RECORDING_FILE, "source=fpvos\non=0\n") && !API.runs() && dji_source == 0);     /* the source only for a recording */
    CHECK(DuQuickBarRecordCaptureItem_configFrameNumber(NULL) == 0);
    key();
    CHECK(!dji_starts);                         /* the key leaves a note, nothing more */
    rounds(0.5);
    CHECK(dji_starts == 1 && API.runs() && dji_source == 1 && !dji_every && dji_num == 3932160 && !dji_keys);
    CHECK(file_has(RADIO_RECORDING_FILE, "on=1") && file_has(OWED, "runs=1") && file_has(OWED, "source=1"));
    DuQuickBarRecordCaptureItem_OnSetActive(NULL, 0);
    CHECK(dji_active == 1);
    _ZN11GlassCoolie27handleRecordCaptureKeyEventEbh(NULL, 1, 2);               /* long; motors */
    _ZN11GlassCoolie27handleRecordCaptureKeyEventEbh(NULL, 0, 4);
    _ZN11GlassCoolie27handleRecordCaptureKeyEventEbh(NULL, 0, 5);
    rounds(1);
    CHECK(!dji_stops && !dji_keys);
    DuQuickBarRecordCaptureItem_onTap(NULL, NULL);
    rounds(0.25);
    CHECK(dji_stops == 1 && !API.runs() && !dji_keys && dji_source == 1);
    key(); key();                               /* on and off again: nothing */
    rounds(0.25);
    CHECK(dji_starts == 1 && dji_stops == 1);
    rounds(25);                                 /* no file came: given up */
    on(&g_fp, 0);
    rounds(1);
    CHECK(dji_source == 0 && !file_is(OWED) && !file_is(RADIO_RECORDING_FILE) && !dji_wrong);
}

static void home_ask(unsigned seq, const char *who, int is) {
    char t[200];
    snprintf(t, sizeof t, "boot=b1\nseq=%u\nsource=%s\non=%d\n", seq, who, is);
    CHECK(radio_text_store(RADIO_ROOT "/" RADIO_RECORD_FILE, t) == 0);
}
static void homes_bar(void) {
    fresh();
    home_ask(4, "fpvos", 1);                    /* before the picture came */
    on(&g_fp, 1);
    rounds(1);
    CHECK(!dji_starts);
    home_ask(5, "analog", 1);
    rounds(1);
    CHECK(!dji_starts);
    home_ask(6, "fpvos", 1);
    rounds(1);
    CHECK(dji_starts == 1 && dji_state == 3);
    home_ask(7, "fpvos", 1);                    /* it does already */
    rounds(1);
    CHECK(dji_starts == 1 && !dji_stops);
    home_ask(8, "fpvos", 0);
    rounds(1);
    CHECK(dji_stops == 1 && !dji_wrong);
}

static void locked_panel(void) {                /* Analog's way: the camera's rate, every picture, and all of it back */
    with(&g_an);
    key(); rounds(1);
    CHECK(dji_starts == 1 && dji_num == 60000 && dji_den == 1001 && dji_every == 1);
    CHECK(file_has(OWED, "num=3932160\nden=65536\nour_num=60000\nour_den=1001\nevery=1"));
    rounds(2);
    movie("100MEDIA/DJI_0001.MOV", 75, 2);      /* 600 frames */
    rounds(7.3);
    key(); rounds(0.25);
    CHECK(dji_stops == 1 && dji_every == 1);
    rounds(3);
    CHECK(dji_num == 3932160 && dji_den == 65536 && !dji_every && !file_is(OWED));
    CHECK(same(secs("100MEDIA/DJI_0001.MOV"), 600 * 1001 / 60000.0));
    dji_no_rate = 1;                            /* not taken: at DJI's own, every second picture */
    key(); rounds(1);
    CHECK(dji_starts == 2 && !dji_every && dji_num == 3932160);
    key(); rounds(30);
    CHECK(!file_is(OWED) && !dji_wrong);
}

static void slow_start(void) {                  /* taken, but still idle for a while: what was set for it stays */
    with(&g_an);
    dji_slow = 1;
    key(); rounds(2);
    CHECK(dji_starts == 1 && dji_num == 60000 && dji_every == 1 && API.runs());
    dji_state = 3;
    rounds(1);
    CHECK(W.ours && W.seen && dji_num == 60000 && dji_every == 1);
}

static void hold(void) {                        /* the panel is being set: later, but not much */
    with(&g_an);
    g_an.hold = 1;
    key(); rounds(1.5);
    CHECK(!dji_starts);
    g_an.hold = 0;
    rounds(0.25);
    CHECK(dji_starts == 1);
    key(); rounds(30);
    g_an.hold = 1;
    key(); rounds(4.5);
    CHECK(dji_starts == 2);
}

static void refusals(void) {
    with(&g_fp);
    dji_no_start = 1;
    key(); rounds(3);
    CHECK(!file_is(RADIO_RECORD_WHY_FILE) && W.want == START);
    dji_no_start = 0;
    rounds(0.25);
    CHECK(dji_starts == 1);                     /* it took it at last */
    dji_no_stop = 1;
    key(); rounds(2);
    CHECK(API.runs());
    dji_no_stop = 0;
    rounds(0.25);
    CHECK(dji_stops == 1);
    rounds(25);
    dji_no_start = 1;
    key(); rounds(6);
    CHECK(file_has(RADIO_RECORD_WHY_FILE, "source=fpvos\nwhy=The goggles did not start the recording") && W.want == NOTHING);
    dji_no_start = 0; dji_slow = 1;             /* taken, but nothing comes of it */
    key(); rounds(1);
    CHECK(!file_is(RADIO_RECORD_WHY_FILE) && API.runs());
    rounds(5);
    CHECK(file_has(RADIO_RECORD_WHY_FILE, "did not start") && !API.runs() && !W.times);
    dji_slow = 0;
    dji_source = 0; dji_no_source = 1;
    const int n = dji_starts;
    key(); rounds(6);
    CHECK(dji_starts == n && file_has(RADIO_RECORD_WHY_FILE, "does not take the picture"));
    card_out();
    dji_no_source = 0; dji_no_start = 1;
    key(); rounds(0.5);
    CHECK(file_has(RADIO_RECORD_WHY_FILE, "There is no card"));
}

static void it_ends_by_itself(void) {
    recording(&g_fp);
    card_out();                                 /* pulled */
    dji_state = 1;
    rounds(1);
    CHECK(file_has(RADIO_RECORD_WHY_FILE, "there is no card any more") && !API.runs() && file_has(RADIO_RECORDING_FILE, "on=0"));
    rounds(25);
    CHECK(!W.times && !dji_stops && !file_is(OWED));
    recording(&g_fp);
    movie("100MEDIA/DJI_0001.MOV", 100, 2);
    g_free_mb = 60;                             /* the card is full: DJI ends it, and the file is good */
    dji_state = 1;
    rounds(1);
    CHECK(file_has(RADIO_RECORD_WHY_FILE, "source=fpvos\nwhy=The recording ended: the card is full\n") && !dji_stops && !API.runs());
    recording(&g_fp);
    g_free_mb = 50000;                          /* room, and a card: only DJI knows */
    dji_state = 1;
    rounds(1);
    CHECK(file_has(RADIO_RECORD_WHY_FILE, "why=The goggles ended the recording\n"));
    recording(&g_fp);
    g_free_mb = 60;                             /* stopped by the pilot: nothing to say, full or not */
    key(); rounds(3);
    CHECK(dji_stops == 1 && !file_is(RADIO_RECORD_WHY_FILE));
    g_free_mb = 50000;
    recording(&g_fp);
    dji_hangs = 1;                              /* pulled, and DJI's recorder never gets over it */
    key(); rounds(1);
    CHECK(dji_stops == 1 && dji_state == 4 && !API.runs());
    key(); rounds(6);
    CHECK(dji_starts == 1 && file_has(RADIO_RECORD_WHY_FILE, "still closing the last recording"));
    dji_state = 1; dji_hangs = 0;
    rounds(0.5);
    CHECK(W.times);
}

static void the_receiver_dies(void) {
    recording(&g_an);
    dji_no_stop = 1;
    on(&g_an, 0);                               /* it is killed; its worker says so */
    rounds(12);
    CHECK(dji_state == 3 && !file_is(RADIO_RECORDING_FILE));
    key();
    CHECK(dji_keys == 1);                       /* no picture: DJI's key again */
    dji_no_stop = 0;                            /* refused on and on, and still ended */
    rounds(0.5);
    CHECK(dji_stops == 1 && dji_state == 1);
    rounds(25);
    CHECK(!dji_every && dji_num == 3932160 && !file_is(OWED));
    recording(&g_an);
    g_who = NULL;                               /* it says nothing any more at all */
    rounds(4);
    CHECK(!dji_stops);
    rounds(2);
    CHECK(dji_stops == 1 && !dji_wrong);
    recording(&g_an);                           /* another receiver follows at once */
    on(&g_fp, 1);
    rounds(1);
    CHECK(dji_stops == 1 && file_has(RADIO_RECORDING_FILE, "source=fpvos\non=0") && dji_starts == 1);
    g_an.on = 0;
    CHECK(API.picture(&g_an) == 0);             /* the first one's end is no news */
    rounds(1);
    CHECK(W.p.on && !strcmp(W.me, "fpvos"));
}

static void not_ours(void) {                    /* one that ran before, by whom ever, is not stopped with the picture */
    fresh();
    dji_state = 3;
    on(&g_fp, 1);
    rounds(2);
    on(&g_fp, 0);
    rounds(8);
    CHECK(!dji_stops && dji_state == 3);
    on(&g_fp, 1);
    rounds(1);
    key(); rounds(1);                           /* but with Record */
    CHECK(dji_stops == 1 && !dji_wrong && !W.times);
}

static void ui_restarts(void) {
    recording(&g_an);
    movie("100MEDIA/DJI_0001.MOV", 75, 2);
    ui_again();                                 /* the recording runs on in DJI's service */
    rounds(1.5);
    CHECK(!dji_stops && dji_num == 60000 && dji_every == 1);
    on(&g_an, 1);
    rounds(6);
    CHECK(W.ours && API.runs() && file_has(RADIO_RECORDING_FILE, "on=1"));
    on(&g_an, 0);
    rounds(4);
    CHECK(dji_stops == 1 && dji_num == 3932160 && !dji_every && !file_is(OWED));
    CHECK(same(secs("100MEDIA/DJI_0001.MOV"), 600 * 1001 / 60000.0));
    recording(&g_an);                           /* it ended with the UI, and no picture comes back */
    dji_state = 1;
    ui_again();
    rounds(31);
    CHECK(!dji_stops && dji_num == 3932160 && !dji_every && !file_is(OWED));
    recording(&g_an);                           /* the goggles were switched off: DJI has its own again, the note is void */
    CHECK(radio_text_store(RADIO_BOOT_ID, "b2\n") == 0);
    dji_state = 1; dji_num = 25; dji_den = 1; dji_every = 0;
    ui_again();
    rounds(2);
    CHECK(dji_num == 25 && !file_is(OWED));
    CHECK(radio_text_store(RADIO_BOOT_ID, "b1\n") == 0);
}

static void giving_back(void) {
    recording(&g_an);
    dji_every_later = 1;
    key(); rounds(24);
    CHECK(dji_num == 3932160 && dji_every == 1 && file_has(OWED, "every=1"));
    dji_every_later = 0;
    rounds(11);
    CHECK(!dji_every && !file_is(OWED));
    key(); rounds(1);
    dji_num = 100; dji_den = 1;                 /* DJI set its own meanwhile: that one stays */
    key(); rounds(25);
    CHECK(dji_num == 100 && !file_is(OWED));
    g_an.num = g_an.den = 0;
    key(); rounds(1);
    CHECK(!dji_every && dji_num == 100);        /* the rate is not known: DJI's way */
}

static void unlocked_times(void) {              /* fpvOS: spread over the real time */
    fresh();
    movie("100MEDIA/DJI_0007.MOV", 75, 2);
    on(&g_fp, 1);
    rounds(1);
    key(); rounds(1.25);
    movie("100MEDIA/DJI_0008.MOV", 100, 2);     /* 800 frames; DJI says 18 s */
    CHECK(same(secs("100MEDIA/DJI_0008.MOV"), 18));
    rounds(16.75);
    key(); rounds(3);
    CHECK(secs("100MEDIA/DJI_0008.MOV") > 16.3 && secs("100MEDIA/DJI_0008.MOV") < 17.5);
    CHECK(same(secs("100MEDIA/DJI_0007.MOV"), 13.5));   /* another recording's */
    key(); rounds(1.25);
    movie("100MEDIA/DJI_0009.MOV", 100, 2);
    rounds(60);                                 /* most of it is missing: not touched */
    key(); rounds(3);
    CHECK(same(secs("100MEDIA/DJI_0009.MOV"), 18) && strstr(g_log, "times left as they are"));
}

static void rules(void) {
    const double f = 1001 / 60000.0;
    int h;
    CHECK(rec_period_locked(600 * f, 600, f) == f && rec_period_locked(600 * f + 1.7, 600, f) == f);
    CHECK(rec_period_locked(600 * 2 * f + 1, 600, f) == 2 * f);
    CHECK(rec_period_locked(1200, (unsigned)(1200 / f * 0.996), f) == f);       /* a frame lost now and then for 20 minutes */
    CHECK(rec_period_locked(60, (unsigned)(60 / f * 0.9), f) == 0);
    CHECK(rec_period_locked(2, 100, f) == 0 && rec_period_locked(10, 600, 0) == 0);
    CHECK(fabs(rec_period_spread(60, 2900, 0, 0.02, 0.0236, &h) - 60.0 / 2900) < 1e-9 && h);
    CHECK(rec_period_spread(60, 3010, 0, 0.02, 0.0236, &h) == 0.02);
    CHECK(rec_period_spread(60, 1500, 0, 0.02, 0.0236, &h) == 0);
    CHECK(fabs(rec_period_spread(60, 2400, 10, 0.02, 0.0236, &h) - 50.0 / 2400) < 1e-9 && h);
}

/* DJI's UI started again under a recording of ours, and its receiver does not come back */
static void nobody_ends_it(void) {
    recording(&g_an);
    movie("100MEDIA/DJI_0001.MOV", 75, 2);
    ui_again();
    rounds(29);
    CHECK(!dji_stops);                          /* the receiver may be on its way */
    rounds(3);
    CHECK(dji_stops == 1 && !dji_wrong && dji_state == 1);
    rounds(25);
    CHECK(dji_num == 3932160 && !dji_every && !file_is(OWED) && dji_stops == 1);
    for (int i = 0; i < 2; i++) {               /* a DJI aircraft is there, or was: it may be its recording */
        recording(&g_an);
        ui_again();
        rounds(5);
        if (i) g_link_lost = 1; else g_link = 1;
        rounds(1);
        g_link = g_link_lost = 0;
        rounds(60);
        CHECK(!dji_stops && dji_state == 3 && file_has(OWED, "runs=0"));
        dji_state = 1;
        rounds(1);
        CHECK(dji_num == 3932160 && !dji_every);
    }
    recording(&g_an);                           /* nobody knows about the aircraft: not before somebody does */
    ui_again();
    g_link = -1;
    rounds(120);
    CHECK(!dji_stops);
    g_link = 0;
    rounds(1);
    CHECK(dji_stops == 1);
    recording(&g_an);                           /* a receiver with a recorder of its own has the picture: it is that one's */
    ui_again();
    CHECK(radio_text_store(RADIO_ROOT "/" RADIO_RECORDING_FILE, "boot=b1\nsource=raven\non=1\nsince=1\n") == 0);
    rounds(60);
    CHECK(!dji_stops);
}

/* A start that shows after it was given up, or that reports an error although it began */
static void late_starts(void) {
    with(&g_fp);
    dji_slow = 1;
    key(); rounds(6);
    CHECK(dji_starts == 1 && file_has(RADIO_RECORD_WHY_FILE, "did not start") && !API.runs());
    dji_state = 3;                              /* there it is, the picture still on: the pilot wanted it */
    rounds(0.5);
    CHECK(W.ours && API.runs() && !dji_stops && !file_is(RADIO_RECORD_WHY_FILE) && file_has(RADIO_RECORDING_FILE, "on=1") && file_has(OWED, "runs=1"));
    on(&g_fp, 0);
    rounds(1);
    CHECK(dji_stops == 1 && !dji_wrong);
    with(&g_fp);                                /* the picture has gone meanwhile */
    dji_slow = 1;
    key(); rounds(6);
    on(&g_fp, 0);
    rounds(2);
    dji_state = 3;
    rounds(1);
    CHECK(dji_stops == 1 && dji_starts == 1 && !dji_wrong && !file_is(RADIO_RECORDING_FILE));
    with(&g_fp);                                /* it came back before the start shows: that picture did not ask for it */
    dji_slow = 1;
    key(); rounds(6);
    on(&g_fp, 0); rounds(1);
    on(&g_fp, 1); rounds(1);
    dji_state = 3;
    rounds(1);
    CHECK(dji_stops == 1 && dji_starts == 1);
    with(&g_fp);                                /* stopped again at once, before anything showed */
    dji_slow = 1;
    key(); rounds(1);
    key(); rounds(6);
    dji_state = 3;
    rounds(1);
    CHECK(dji_stops == 1 && dji_starts == 1);
    with(&g_fp);                                /* an error, and yet it runs */
    dji_fibs = 1;
    key(); rounds(1);
    CHECK(dji_starts == 1 && !dji_wrong && W.ours && API.runs());
    on(&g_fp, 0);
    rounds(1);
    CHECK(dji_stops == 1 && dji_state == 1);
    with(&g_an);                                /* the last thing before the picture ends */
    dji_fibs = 1;
    key(); rounds(0.25);
    on(&g_an, 0);
    rounds(1);
    CHECK(dji_stops == 1 && dji_starts == 1 && dji_state == 1);
    rounds(25);
    CHECK(dji_num == 3932160 && !dji_every && !file_is(OWED));
}
static void late_at_djis_rate(void) {           /* what was set for it is given back by then: it is timed as DJI's way */
    with(&g_an);
    dji_slow = 1;
    key(); rounds(6);
    CHECK(dji_num == 3932160 && !dji_every);
    dji_state = 3; dji_slow = 0;
    W.take.t0 = g_ms;
    rounds(0.25);
    movie("100MEDIA/DJI_0001.MOV", 100, 2);     /* 800 frames in 17 s: 21 ms each, and not a whole number of the camera's */
    rounds(16.75);
    key(); rounds(3);
    CHECK(dji_stops == 1 && secs("100MEDIA/DJI_0001.MOV") > 16 && secs("100MEDIA/DJI_0001.MOV") < 17.3);
}
static void late_but_not_ours(void) {
    for (int i = 0; i < 4; i++) {
        with(&g_fp);
        dji_slow = 1;
        key(); rounds(6);
        on(&g_fp, 0); rounds(1);
        if (i == 0) g_link = 1;                 /* an aircraft links, and its pilot records */
        if (i == 1) g_link = -1;                /* it may be one */
        if (i == 2) CHECK(radio_text_store(RADIO_ROOT "/" RADIO_RECORDING_FILE, "boot=b1\nsource=analog\non=0\nsince=1\n") == 0);
        if (i == 3) rounds(61);                 /* so late is no start of ours */
        rounds(0.5);
        dji_state = 3;
        rounds(30);
        CHECK(!dji_stops && dji_state == 3);
        if (i == 0) { g_link = 0; rounds(5); CHECK(!dji_stops); }      /* gone again: still not ours */
        if (i == 1) { g_link = 0; rounds(1); CHECK(dji_stops == 1); }  /* there was none */
    }
}

static void session(void) {     /* the source was the wireless picture; 3 s recorded, no file on the card */
    fresh();
    dji_source = 0;
    on(&g_fp, 1);
    rounds(1);
    key(); rounds(3);
    CHECK(dji_source == 1);
}
static void gives_source_back(void) {
    session();
    on(&g_fp, 0);
    rounds(1);                                  /* as soon as it is idle: the files' times do not keep it */
    CHECK(dji_stops == 1 && dji_source == 0 && W.times);
    session();
    g_link = 1;                                 /* DJI has linked an aircraft: the source is its own matter now */
    on(&g_fp, 0);
    rounds(25);
    CHECK(dji_source == 1 && !file_is(OWED));
    g_link = 0;
    rounds(5);
    CHECK(dji_source == 1);
    session();
    g_link = -1;                                /* perhaps it has */
    on(&g_fp, 0);
    rounds(25);
    CHECK(dji_source == 1 && file_has(OWED, "source=1") && !strstr(g_log, "cannot be given back"));
    g_link = 0;
    rounds(1);
    CHECK(dji_source == 0 && !file_is(OWED));
    session();
    dji_source = 2;                             /* somebody else changed it: not touched */
    on(&g_fp, 0);
    rounds(3);
    CHECK(dji_source == 2 && !file_is(OWED));
    session();
    dji_hangs = 1;                              /* while it closes: not yet */
    on(&g_fp, 0);
    rounds(10);
    CHECK(dji_source == 1);
    dji_state = 2;                              /* and it starts again by somebody's hand */
    rounds(3); dji_state = 3; rounds(3);
    CHECK(dji_source == 1);
    dji_state = 1;
    rounds(1);
    CHECK(dji_source == 0);
    session();                                  /* DJI's UI starts again: nobody has asked it about the link yet */
    dji_state = 1;
    ui_again();
    g_link = -1;
    rounds(40);
    CHECK(dji_source == 1);
    g_link = 1;
    rounds(1);
    g_link = 0;
    rounds(10);
    CHECK(dji_source == 1 && !file_is(OWED));
    session();                                  /* DJI's own Record right after: a start of DJI's may be on its way */
    g_link = -1;
    on(&g_fp, 0);
    rounds(1);
    key();
    CHECK(dji_keys == 1);
    g_link = 0;
    rounds(2);
    CHECK(dji_source == 1);
    rounds(2);
    CHECK(dji_source == 0);
}

#define TIMES "data/home/recorder.times"
/* Times that cannot be written, a card with a fault: the note stays, for three tries over all starts, then it is given up */
static void cannot_write(void) {
    const char *f = "100MEDIA/DJI_0001.MOV";
    movtime_t m;
    fresh();
    movie(f, 75, 2);
    const int fd = movie_open(f, O_RDONLY);
    CHECK(fd >= 0 && movtime_read(fd, &m) == 0);
    close(fd);
    CHECK(note_store(f, &m, 0.018, 1) == 0);
    g_no_write = 1;
    CHECK(rec_files_finish(H) == 0 && file_is(TIMES));
    CHECK(rec_files_finish(H) == 0 && file_is(TIMES));
    g_no_write = 0;
    CHECK(rec_files_finish(H) == 1 && !file_is(TIMES) && same(secs(f), 600 * 0.018));     /* it works again: done */
    CHECK(note_store(f, &m, 0.018, 1) == 0);
    g_no_write = 1;
    CHECK(rec_files_finish(H) == 0 && rec_files_finish(H) == 0 && rec_files_finish(H) == 1 && !file_is(TIMES));
    g_no_write = 0;
    recording(&g_an);                           /* the same right after a recording: put back or not, the note says what is due */
    movie(f, 25, 2);
    g_no_write = 3;                             /* one fault, put back as it was: said, and nothing else about it */
    g_log[0] = 0;
    key(); rounds(4);
    CHECK(strstr(g_log, "not retimed (-2)") && !strstr(g_log, "frames:"));
    g_no_write = 0;
    recording(&g_an);
    movie(f, 25, 2);
    g_no_write = 2;                             /* written in part, and not put back */
    key(); rounds(4);
    CHECK(file_is(TIMES));
    g_no_write = 0;
    ui_again();
    rounds(6);
    CHECK(!file_is(TIMES) && !same(secs(f), 4.5));
}

/* The current fails while the times are written: they are written again when there is a card, and only into that file */
static void power_cut(void) {
    const char *f = "100MEDIA/DJI_0001.MOV";
    movtime_t m = { .frames = 1 };
    for (int i = 0; i < 3; i++) {
        fresh();
        movie(f, 75, 2);
        const int fd = movie_open(f, O_RDWR);
        CHECK(fd >= 0 && movtime_read(fd, &m) == 0);
        CHECK(note_store(f, &m, 0.018, 1) == 0);
        const uint8_t half[8] = { 0, 0, 0, 7, 0, 0, 3, 132 };      /* the first entry has its new time: 900, the others not */
        CHECK(pwrite(fd, half, 8, 12 + 108 + 8 + 108 + 8 + 92 + 36 + 8 + 32 + 33 + 8 + 8 + 16) == 8);
        close(fd);
        if (i == 1) movie(f, 80, 2);            /* another file of that name */
        if (i == 2) { CHECK(rename(REC_CARD, REC_CARD ".out") == 0); }
        CHECK(radio_text_store(RADIO_BOOT_ID, "b2\n") == 0);
        ui_again();
        rounds(6);
        if (i == 2) { CHECK(file_is(TIMES) && rename(REC_CARD ".out", REC_CARD) == 0); rounds(6); }
        CHECK(i == 1 ? same(secs(f), 14.4) : same(secs(f), 600 * 0.018));
        CHECK(!file_is(TIMES) && !dji_starts && !dji_stops);
        CHECK(radio_text_store(RADIO_BOOT_ID, "b1\n") == 0);
    }
    fresh();                                    /* the card never comes: not looked for forever */
    card_out();
    CHECK(note_store(f, &m, 0.018, 1) == 0);
    ui_again();
    rounds(700);
    CHECK(!file_is(TIMES));
    fresh();                                    /* the same name and length, made at another time */
    movie(f, 75, 2);
    m.created = 5; m.frames = 600;
    CHECK(note_store(f, &m, 0.018, 1) == 0);
    ui_again();
    rounds(6);
    CHECK(same(secs(f), 13.5) && !file_is(TIMES));
    recording(&g_an);                           /* and nothing is left of one that went well */
    g_noted = g_unnoted = 0;
    movie(f, 25, 2);
    key(); rounds(4);
    CHECK(!file_is(TIMES) && !same(secs(f), 4.5) && g_noted > 0 && !g_unnoted);
}

static void broken_movies(void) {
    char p[300];
    movtime_t m;
    fresh();
    snprintf(p, sizeof p, REC_DCIM "/100MEDIA/DJI_0001.MOV");
    FILE *f = fopen(p, "wb");
    if (!f) { perror(p); exit(2); }
    for (int i = 0; i < 200000; i++) boxh(f, 8, "free");        /* a damaged one: nothing but tiny boxes */
    fclose(f);
    const int fd = open(p, O_RDONLY);
    g_reads = 0;
    CHECK(movtime_read(fd, &m) == -1 && g_reads < 5000);
    close(fd);
}

/* HDZero: Record is its own, Home's recorder does what it asks for */
static void asks_itself(void) {
    with(&g_hd);
    dji_num = 50u << 16;                        /* DJI records 50 a second there */
    key(); home_ask(1, "open_ofdm", 1); rounds(2);
    CHECK(dji_keys == 1 && !dji_starts && !runs() && !file_is(RADIO_RECORDING_FILE));   /* its bar is answered by itself */
    CHECK(ASK.ask("analog", 1) != 0 && ASK.ask(NULL, 1) != 0 && ASK.ask("open_ofdm", 1) == 0 && runs());
    rounds(3);
    CHECK(dji_starts == 1 && dji_state == 3 && dji_num == 60 && dji_den == 1 && dji_every && runs());
    CHECK(ASK.ask("open_ofdm", 1) == 0); rounds(1); CHECK(dji_starts == 1 && !dji_stops);
    CHECK(ASK.ask("open_ofdm", 0) == 0 && !runs()); rounds(3);
    CHECK(dji_stops == 1 && dji_state == 1 && dji_num == 50u << 16 && !dji_every && !file_is("data/home/recorder.owed"));
    CHECK(ASK.ask("open_ofdm", 1) == 0 && ASK.ask("open_ofdm", 0) == 0); rounds(2);     /* thought better of it */
    CHECK(dji_starts == 1 && !runs());
    CHECK(ASK.ask("open_ofdm", 1) == 0); rounds(3); CHECK(dji_starts == 2 && dji_state == 3);
    on(&g_hd, 0); rounds(3);                    /* the viewer ends */
    CHECK(dji_stops == 2 && dji_state == 1 && !runs() && ASK.ask("open_ofdm", 1) != 0);
    on(&g_an, 1); rounds(1);                    /* and Record is ours again with the next one; it can ask as well */
    key(); rounds(3); CHECK(dji_keys == 1 && dji_starts == 3 && dji_num == 60000);
    CHECK(ASK.ask("analog", 0) == 0); rounds(3); CHECK(dji_stops == 3 && !runs() && !dji_wrong);
    with(&g_hd);                                /* what is refused is no recording for long */
    dji_no_start = 1; CHECK(ASK.ask("open_ofdm", 1) == 0); rounds(20); CHECK(!runs() && dji_state == 1);
}

/* config/home_records: names, by whole words */
static void who_moves(void) {
    (void)mkdir(RADIO_ROOT "/config", 0755);
    CHECK(!recorder_moved("raven"));
    static const struct { const char *text; int analog, raven; } T[] = {
        { "", 0, 0 }, { "analog\n", 1, 0 }, { " raven ,\tanalog", 1, 1 }, { "analogue ravens\n", 0, 0 }, { "raven\r\n", 0, 1 },
    };
    for (size_t i = 0; i < sizeof T / sizeof *T; i++) {
        CHECK(radio_text_store(RADIO_ROOT "/" RECORDER_MOVED_FILE, T[i].text) == 0);
        CHECK(recorder_moved("analog") == T[i].analog && recorder_moved("raven") == T[i].raven);
    }
    (void)unlink(RADIO_ROOT "/" RECORDER_MOVED_FILE);
}

/* fpvOS's own program: only its lock says that it runs */
static void by_its_lock(void) {
    ui_again();
    fresh();
    (void)mkdir(RADIO_ROOT "/run/fpvos", 0755);
    fpvos_says(picture);
    CHECK(!g_on);
    const int fd = open(FPVOS_LOCK, O_RDWR | O_CREAT, 0644);
    CHECK(fd >= 0);
    fpvos_says(picture);
    CHECK(!g_on);                               /* nobody has it */
    CHECK(flock(fd, LOCK_EX) == 0 && pwrite(fd, "look drones\n", 12, 0) == 12);
    fpvos_says(picture);
    CHECK(!g_on);                               /* somebody who only listens */
    CHECK(ftruncate(fd, 0) == 0);
    for (int i = 0; i < 40; i++) { fpvos_says(picture); round_step(g_ms); g_ms += 250; }
    CHECK(g_on && g_keys && !strcmp(In.me, "fpvos") && In.p.slowest_us == 11800);     /* longer than SILENT_MS */
    const int before = dji_starts;
    key();
    for (int i = 0; i < 20; i++) { fpvos_says(picture); round_step(g_ms); g_ms += 250; }
    CHECK(dji_starts == before + 1 && runs());
    close(fd);
    for (int i = 0; i < 40; i++) { fpvos_says(picture); round_step(g_ms); g_ms += 250; }
    CHECK(!g_on && !g_keys && !runs());
    on(&g_an, 1);
    rounds(2);
    fpvos_says(picture);
    CHECK(g_on && !strcmp(In.me, "analog"));    /* another's picture is not ended by it */
    on(&g_an, 0);
    rounds(8);
}

int main(void) {
    H = &HOST;
    dji_up();
    (void)mkdir(RADIO_ROOT, 0755); (void)mkdir(RADIO_ROOT "/run", 0755); (void)mkdir(RADIO_ROOT "/run/radio", 0755); (void)mkdir(RADIO_ROOT "/data", 0755);
    CHECK(radio_text_store(RADIO_BOOT_ID, "b1\n") == 0);
    CHECK(rec_dji_find());
    nobody_asks(); djis_own(); a_press(); homes_bar(); locked_panel(); slow_start(); hold(); refusals(); it_ends_by_itself(); the_receiver_dies(); not_ours();
    ui_restarts(); nobody_ends_it(); late_starts(); late_at_djis_rate(); late_but_not_ours(); gives_source_back(); power_cut(); cannot_write(); broken_movies(); giving_back(); unlocked_times(); rules(); asks_itself(); who_moves(); by_its_lock();
    printf("recorder: %d checks, %d failed\n", g_n, g_bad);
    return g_bad != 0;
}
