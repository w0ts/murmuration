/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* Back over Analog's picture, with the times of the goggles' log (2026-12-30): the picture is gone 0.3 s after the service is told, and DJI's
 * firmware needs 2.8 s more. The real worker (entry.c) and the real recording (record.c) with a made-up service and a made-up recorder of
 * DJI's. leave.test.ts builds and runs it: a library with DJI's names (-DDJIS_RECORDER), and the test. */
#include <stdint.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

enum { D_IDLE = 1, D_STARTING, D_RECORDING, D_STOPPING };
/* blocks_ms: the stop does not come back for so long, with a card that hangs */
typedef struct { int state, stops, needs_ms, begins_ms, blocks_ms, refuses, refuses_late; int64_t until; } djis_recorder;
extern djis_recorder djis;
int djis_state(void);

#ifdef DJIS_RECORDER
djis_recorder djis = { .state = D_IDLE, .needs_ms = 300 };
static uint8_t manager[64];
void *_ZN13RecordManager9mInstanceE = manager;
static uint32_t rate[2] = { 60, 1 };
static int64_t now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000; }
int djis_state(void) {
    const int s = __atomic_load_n(&djis.state, __ATOMIC_ACQUIRE);
    if (s == D_STOPPING && now() >= djis.until) __atomic_store_n(&djis.state, D_IDLE, __ATOMIC_RELEASE);
    if (s == D_IDLE && djis.begins_ms && djis.until && now() >= djis.until) { djis.until = 0; __atomic_store_n(&djis.state, D_RECORDING, __ATOMIC_RELEASE); }
    return __atomic_load_n(&djis.state, __ATOMIC_ACQUIRE);
}
void *_ZN13RecordManager11getInstanceEv(void) { *(void **)(manager + 0x18) = manager; return manager; }
int _ZN13RecordManager11startRecordEv(void *m) {
    (void)m;
    if (djis.begins_ms) djis.until = now() + djis.begins_ms;      /* it does not show for so long */
    else __atomic_store_n(&djis.state, D_RECORDING, __ATOMIC_RELEASE);
    return 0;
}
int _ZN13RecordManager10stopRecordEv(void *m) {
    (void)m;
    djis.stops++;
    if (djis.refuses > 0) { djis.refuses--; return -1; }
    usleep((useconds_t)djis.blocks_ms * 1000);
    if (djis.refuses_late) return -1;
    djis.begins_ms = 0;
    djis.until = now() + djis.needs_ms;
    __atomic_store_n(&djis.state, D_STOPPING, __ATOMIC_RELEASE);
    return 0;
}
int _ZN13RecordManager11getRecStateEv(void *m) { (void)m; return djis_state(); }
int media_recorder_get_param(void *h, void *p) { (void)h; memcpy((uint8_t *)p + 0x30, rate, sizeof rate); return 0; }
int media_recorder_set_param(void *h, void *p) { (void)h; memcpy(rate, (uint8_t *)p + 0x30, sizeof rate); return 0; }
#else
#include "../entry.c"
#undef NDEBUG
#include <assert.h>
#include <stdarg.h>
#include "../capture.h"

#define SAYS(x) __atomic_load_n(&(x), __ATOMIC_ACQUIRE)
#define SAY(x, v) __atomic_store_n(&(x), (v), __ATOMIC_RELEASE)

void power_watch_start(const tg_host *host, const char *analog_dir) { (void)host; (void)analog_dir; }
void power_watch_step(int analog, const char *status) { (void)analog; (void)status; }
static int g_ui_on, g_hurt, g_told, g_full_now;
int stock_ui_flying(void) { return 0; }
int stock_ui_analog(void) { return SAYS(g_ui_on); }
int stock_ui_type_known(void) { return 1; }
int stock_ui_post(void (*fn)(void *), void *arg) { fn(arg); return 0; }
void stock_ui_set(int on, int connecting, int battery, const char *msg) { (void)connecting; (void)battery; (void)msg; SAY(g_ui_on, on); }
void stock_ui_refuse_later(const char *why) { (void)why; }
int see_through_clear(void) { return SEE_THROUGH_GO; }
void see_through_share(const char *dir) { (void)dir; }
void see_through_step(void) { }
void see_through_runs(void) { }
int see_through_open(void) { return 0; }
void see_through_wait(int ms) { usleep((useconds_t)ms * 1000); }
void see_through_wait_or(int ms, int watch, int (*come)(void)) { (void)watch; for (; ms > 0 && !come(); ms -= 10) usleep(10000); }     /* as inotify wakes it */
/* The capture changed while a file is written: its last pictures are wrong */
int capture_full(int on) {
    const int was = g_full_now;
    if (was && !on && djis_state() != D_IDLE) SAY(g_hurt, g_hurt + 1);
    g_full_now = on;
    return was == on ? CAPTURE_OK : CAPTURE_CHANGED;
}
static int64_t ms_now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000; }
static void t_log(char level, const char *component, const char *fmt, ...) {
    char line[300];
    va_list ap;
    (void)component;
    va_start(ap, fmt);
    vsnprintf(line, sizeof line, fmt, ap);
    va_end(ap);
    printf("%10.3f %c %s\n", (double)ms_now() / 1000, level, line);
    if (strstr(line, "wants the radio back")) SAY(g_told, g_told + 1);
}
static int no_setting(const char *mod, const char *key, char *out, int n) { (void)mod; (void)key; (void)out; (void)n; return -1; }
static const tg_host HOST = { .log = t_log, .cfg_get = no_setting, .mod_id = "analog" };

static int there(const char *p) { return access(p, F_OK) == 0; }
static void file(const char *path, const char *text) { assert(radio_text_store(path, text) == 0); }
static void want(const char *source) {
    static unsigned seq;
    char boot[64];
    radio_want w = { .seq = ++seq, .mhz = 5806 };
    snprintf(w.source, sizeof w.source, "%s", source);
    snprintf(w.channel, sizeof w.channel, "%s", "R5");
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    assert(boot[0] && radio_want_store(RADIO_ROOT "/" RADIO_WANT_FILE, boot, &w) == 0);
}

/* ---- the service: it takes the last command, then the picture ends, then DJI's firmware comes back ---- */
#define PICTURE "state=viewing\nlink=1\nvideo=1\nstandard=NTSC\nchannel=R5\nfreq_mhz=5806\n"
static int64_t g_gone, g_free;
static int g_dies;                      /* the service ends by itself, with its picture */
static int g_deaf;                      /* the service has not looked for a command yet */
static int g_writes;                    /* the recorder's state when the picture went */
static void until(int64_t ms) { while (ms_now() < ms) usleep(2000); }
static void *service_thread(void *a) {
    char text[2000];
    int64_t said = 0;
    for (;; usleep(100000)) {
        if (ms_now() - said >= 1000) { said = ms_now(); snprintf(text, sizeof text, PICTURE "at=%lld\n", (long long)said); file(g_status, text); }
        if (SAYS(g_dies)) { SAY(g_gone, ms_now()); close(*(int *)a); return NULL; }
        if (SAYS(g_deaf) || read_file(g_cmd, text, sizeof text) <= 0) continue;
        unlink(g_cmd);
        char last[96];
        last_line(text, last, sizeof last);
        if (!strncmp(last, "set-mode digital", 16)) break;
    }
    const int64_t t = ms_now();
    until(t + 190);
    SAY(g_writes, djis_state());
    SAY(g_gone, ms_now());
    until(t + 3000);
    file(g_status, "state=digital\nlink=0\n");
    SAY(g_free, ms_now());
    close(*(int *)a);
    return NULL;
}
static pthread_t g_service, g_worker;
static volatile int g_quits, g_rounds;
static void *rounds(void *a) { (void)a; while (!g_quits) { worker_round(); g_rounds++; round_wait(); } return NULL; }
static void flies(int records) {
    static int lock;
    g_gone = g_free = g_hurt = g_told = 0;
    djis.stops = djis.until = 0;
    want(RADIO_ME);
    lock = open(g_lock, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    assert(lock >= 0 && flock(lock, LOCK_EX | LOCK_NB) == 0);
    assert(files_mode(g_conf, 1) == 0);
    file(g_status, PICTURE);
    assert(pthread_create(&g_service, NULL, service_thread, &lock) == 0);
    usleep(1200000);
    if (records) { assert(record_press(RECORD_BY_QUICK_BAR, 0) && djis_state() == D_RECORDING && g_full_now); usleep(700000); }
}
static int bad;
#define CHECK(x) do { if (!(x)) { bad++; printf("FAILED line %d: %s\n", __LINE__, #x); } } while (0)

static void ends(int64_t t, int records, int stops) {
    pthread_join(g_service, NULL);
    CHECK(SAYS(g_ui_on));                       /* DJI's parts and its aircraft type: only once the radio is DJI's */
    usleep(600000);
    CHECK(!SAYS(g_ui_on) && djis_state() == D_IDLE && !g_hurt && !g_full_now && djis.stops == stops);
    printf("   picture gone after %d ms, recorder %s then, radio free after %d ms\n", (int)(g_gone - t), !records ? "not used" : g_writes == D_IDLE ? "done" : "still writing", (int)(g_free - t));
}
static void back(const char *what, int records, int most) {
    printf("-- %s\n", what);
    flies(records);
    const int64_t t = ms_now();
    want(RADIO_NONE);
    until(t + most);
    CHECK(SAYS(g_gone) && SAYS(g_gone) - t <= most);
    CHECK(!there(RADIO_ROOT "/" RADIO_RECORDING_FILE));         /* nor does the home screen show a recording any more */
    CHECK(record_press(RECORD_BY_QUICK_BAR, 0) && (djis_state() != D_RECORDING || djis.blocks_ms));    /* no new one while DJI's firmware comes */
    ends(t, records, records);
    CHECK(g_told == 1);
}

static void *presses(void *a) { (void)a; (void)record_press(RECORD_BY_QUICK_BAR, 0); return NULL; }
static int records_within(int ms) {
    for (const int64_t t = ms_now(); ms_now() - t < ms; usleep(5000)) if (djis_state() == D_RECORDING) return 1;
    return 0;
}

int main(int argc, char **argv) {
    if (argc != 2 || chdir(argv[1]) != 0) return 2;
    setvbuf(stdout, NULL, _IOLBF, 0);
    H = &HOST;
    assert(system("mkdir -p root/run/radio root/data/home root/config root/home now") == 0);
    snprintf(g_dir, sizeof g_dir, ".");
#define PATH(p, name) snprintf(p, sizeof p, "now/" name)
    PATH(g_cmd, "analog.cmd"); PATH(g_conf, "analog.conf"); PATH(g_status, "analog.status"); PATH(g_enter, "enter"); PATH(g_menu, "menu.cmd");
    PATH(g_leave, "leave"); PATH(g_launch, "launch"); PATH(g_lock, "service.lock"); PATH(g_radio, "radio"); PATH(g_out, "out"); PATH(g_flying, "flying");
    PATH(g_view, "none/analog_view"); PATH(g_rec, "rec"); PATH(g_rec_taken, "rec.taken");
    g_managed = 1;
    record_start(&HOST);
    assert(pthread_create(&g_worker, NULL, rounds, NULL) == 0);

    back("no recording", 0, 550);
    back("while it records", 1, 850);
    CHECK(g_writes == D_IDLE);                  /* the file was closed before the picture and the panel changed */
    djis.needs_ms = 1500;
    back("the recorder takes long", 1, 1050);
    CHECK(g_writes == D_STOPPING);              /* the picture does not wait for it; the capture does */
    djis.needs_ms = 300;

    djis.blocks_ms = 3000;
    back("the card hangs: DJI's recorder does not even answer", 1, 1050);
    CHECK(g_writes == D_RECORDING);
    djis.blocks_ms = 0;
    back("and the next flight records again", 1, 850);
    CHECK(g_writes == D_IDLE);

    printf("-- the pilot's own stop hangs, then Back\n");
    flies(1);
    djis.blocks_ms = 2500;
    pthread_t key;
    assert(pthread_create(&key, NULL, presses, NULL) == 0);
    usleep(200000);
    int64_t t = ms_now();
    want(RADIO_NONE);
    until(t + 1050);
    CHECK(SAYS(g_gone));
    pthread_join(key, NULL);
    djis.blocks_ms = 0;
    ends(t, 1, 2);

    printf("-- the stop is refused\n");
    flies(1);
    djis.refuses = 3;
    t = ms_now();
    want(RADIO_NONE);
    ends(t, 1, 4);

    printf("-- Record in the next flight, while the last file is still being closed\n");
    flies(1);
    djis.blocks_ms = 6500;
    want(RADIO_NONE);
    pthread_join(g_service, NULL);
    usleep(400000);
    flies(0);
    CHECK(djis_state() == D_RECORDING);         /* the old one: this press must not end the new flight's */
    CHECK(record_press(RECORD_BY_QUICK_BAR, 0));
    djis.blocks_ms = 0;
    for (int i = 0; i < 400 && djis_state() != D_IDLE; i++) usleep(10000);
    CHECK(records_within(1500) && djis.stops == 0 && !g_hurt);
    t = ms_now();
    want(RADIO_NONE);
    ends(t, 1, 1);

    printf("-- the picture ends by itself, and the card hangs: the next picture does not wait for it\n");
    flies(1);
    djis.blocks_ms = 4000;
    SAY(g_dies, 1);
    pthread_join(g_service, NULL);
    usleep(600000);
    int before = g_rounds;
    usleep(1500000);
    CHECK(g_rounds - before >= 4 && djis_state() == D_RECORDING && g_full_now);     /* the worker, which starts it, goes on; the capture stays */
    want(RADIO_NONE);
    for (int i = 0; i < 500 && djis_state() != D_IDLE; i++) usleep(10000);
    usleep(700000);
    CHECK(djis_state() == D_IDLE && !g_full_now && djis.stops == 1);
    djis.blocks_ms = 0;
    SAY(g_dies, 0);

    printf("-- our stop hangs, the recorder ends by itself, DJI begins one of its own, and only then the stop is refused: DJI's goes on\n");
    flies(1);
    djis.blocks_ms = 5500;
    djis.refuses_late = 1;
    want(RADIO_NONE);
    pthread_join(g_service, NULL);
    __atomic_store_n(&djis.state, D_IDLE, __ATOMIC_RELEASE);
    usleep(700000);
    CHECK(!SAYS(g_ui_on) && record_press(RECORD_BY_QUICK_BAR, 0) == 0);         /* the key is DJI's again */
    __atomic_store_n(&djis.state, D_RECORDING, __ATOMIC_RELEASE);
    usleep(3000000);
    CHECK(djis_state() == D_RECORDING && djis.stops == 1);
    __atomic_store_n(&djis.state, D_IDLE, __ATOMIC_RELEASE);
    djis.blocks_ms = djis.refuses_late = 0;
    usleep(700000);
    CHECK(!g_full_now);

    printf("-- an aircraft is chosen in DJI's list\n");
    flies(1);
    t = ms_now();
    file(g_leave, "");
    until(t + 1100);
    CHECK(SAYS(g_gone) && g_writes == D_IDLE);
    want(RADIO_NONE);
    ends(t, 1, 1);

    printf("-- a start that DJI does not show yet\n");
    flies(0);
    djis.begins_ms = 700;
    CHECK(record_press(RECORD_BY_QUICK_BAR, 0) && djis_state() == D_IDLE);
    t = ms_now();
    want(RADIO_NONE);
    ends(t, 0, 1);

    printf("-- chosen again before the service has heard of the stop: it records on request\n");
    flies(0);
    SAY(g_deaf, 1);
    want(RADIO_NONE);
    for (int i = 0; i < 100 && !there(g_cmd); i++) usleep(1000);
    want(RADIO_ME);
    for (int i = 0; i < 300 && g_leaving != COMES_BACK; i++) usleep(1000);
    CHECK(record_press(RECORD_BY_QUICK_BAR, 0));        /* before the service has said anything new */
    SAY(g_deaf, 0);
    CHECK(records_within(1600) && !SAYS(g_gone));
    usleep(700000);
    t = ms_now();
    want(RADIO_NONE);
    pthread_join(g_service, NULL);
    usleep(1000000);
    CHECK(djis_state() == D_IDLE && !g_hurt);

    g_quits = 1;
    pthread_join(g_worker, NULL);
    printf("leave_test: %s\n", bad ? "FAILED" : "OK");
    return bad != 0;
}
#endif
