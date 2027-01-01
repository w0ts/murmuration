// SPDX-License-Identifier: AGPL-3.0-or-later
/* run.c and keeper.c on a PC: what the run does with what the radio says, and what its keeper does once it has ended.
 * The Wi-Fi (radio.h), the head tracking thread (ht.h) and the clock are pretended; the files are real ones in a
 * temporary directory, the analog mod's folder too. */
#define _GNU_SOURCE
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/wait.h>

#include "tg_contract.h"
#undef TG_PATH_ANALOG_DIR
#define TG_PATH_ANALOG_DIR "analog"     /* the test runs in its own directory */

#include "../src/act.c"
#include "../src/addr.c"
#include "../src/air.c"
#include "../src/tell.c"
#include "../src/app.c"
#include "../src/config.c"
#include "../src/espnow.c"
#include "../src/home.c"
#include "../src/keeper.c"
#define main backpack_main
#include "../src/main.c"
#undef main
#include "../src/msg.c"
#include "../src/osd.c"
#include "../src/owner.c"
#include "../src/remember.c"
#include "../src/run.c"

static int failed;
#define CHECK(c, what) do { if (!(c)) { printf("FAIL %s (line %d)\n", what, __LINE__); failed = 1; } } while (0)

/* ---- the pretended rest ---- */

static struct {
    long long now, end, kill_at;        /* the run is stopped at end, or killed at kill_at (0 never) */
    long long file_at;                  /* the bench puts its file there */
    long long rephrase_at;              /* the bind phrase is changed then */
    int opens, closes, asks, recovers, switches, recenters;
    int may_again, file_again;          /* radio_again; the file for it was there when the radio was changed */
    int waits;                          /* it is in use only because Network connects */
    int busy_until_open, lost;          /* the first opens find the Wi-Fi in use; radio_receive says so once */
    int fails, dies, stops;             /* so many opens fail; the next one crashes, or is stopped by a SIGTERM */
    int ht_switch, open_now;
    int opening;                        /* how long an open takes */
    long long lost_at;                  /* the Wi-Fi goes, and the pilot tunes to another channel */
    long long free_at;                  /* the request for a recording can be written again */
    int answer_open;                    /* after this open the first ask is answered with the last Send VTx */
    long long aircraft_at;              /* DJI's link gets one then */
    int beside, mhz;                    /* radio_beside's; another Wi-Fi's channel */
    int lost_after_aircraft;            /* and radio_receive says it at once */
    int hangs, loses_every;             /* sending hangs the chip; each listening is lost after so many ms */
    long long opened;
    long long gone_at;                  /* DJI's link has none any more */
    int left_for;                       /* radio_recover: how many times there is still something to wait for */
    int loses_busy;                     /* and DJI's software has it then */
    int stuck, stuck_open;              /* so many recovers cannot give it back; each close, or each failed open, could not */
    int left_always;                    /* radio_recover: there always is */
    long long recovered;                /* and when it was asked last, and the shortest time between two that were patient */
    long long hurry;
    long long wifi_at;                  /* another Wi-Fi comes or goes then */
    int wifi, wifi_after;               /* so many ms after the tenth opening */
    int can_send;                       /* radio_sends: the opened one is an access point */
    int next_sends;
    int busy_after;                     /* a hang is noticed by DJI's software first */
    long long hangs_at;                 /* `hangs`, at one frame from then on */
    int taken;                          /* radio_taken's: frames since the opening, -1 once one was refused */
    int takes_none;
    int file_there;                     /* the bench's, at an opening as an access point */
    int ht_sent;                        /* head tracking was allowed to send */
    const struct { long long at; uint16_t function; uint8_t data[10]; int size; } *script;
    int said, said_before;              /* before the last open: not counted any more */
} *w;

static void put(const char *path, const char *text);
static void tune(void);
static void dji(const char *state);
static char g_blocked[260];
long long now_ms(void) { return w->now; }
static void pass(int ms) {
    w->now += ms > 0 ? ms : 1;
    if (w->kill_at && w->now >= w->kill_at) raise(SIGKILL);
    if (w->now >= w->end) g_stop = 1;
    if (w->aircraft_at && w->now >= w->aircraft_at) { w->aircraft_at = 0; dji("linked=1\narmed=0\nlost=0"); if (w->lost_after_aircraft) w->lost = RADIO_BUSY; }
    if (w->gone_at && w->now >= w->gone_at) { w->gone_at = 0; dji("linked=0\narmed=0\nlost=0"); }
    if (w->wifi_at && w->now >= w->wifi_at) { w->wifi_at = 0; w->wifi = !w->wifi; }
    if (w->free_at && w->now >= w->free_at) { w->free_at = 0; rmdir(g_blocked); }
    if (w->file_at && w->now >= w->file_at) { w->file_at = 0; put("send", "1"); }
    if (w->rephrase_at && w->now >= w->rephrase_at) { w->rephrase_at = 0; put(g_config, "head_tracking=1\nchannel=1\nsend=1\nbind_phrase=another\n"); tune(); }
}
void nap_ms(int ms) { pass(ms); }

/* The channel chosen on the goggles */
static void tune(void) {
    char conf[260];
    snprintf(conf, sizeof conf, "%s/" TG_BACKPACK_ANALOG_CONF_FILE, TG_PATH_ANALOG_DIR);
    put(conf, "mode=0\nband=E\nchannel=5\nfreq_mhz=5905\n");
}

static int (*before_change)(void);
void radio_before_change(int (*fn)(void)) { before_change = fn; }

static uint8_t g_uid[6];
int radio_open(const uint8_t uid[6], const char *run, char *err, size_t n) {
    (void)run;
    memcpy(g_uid, uid, sizeof g_uid);
    if (w->opening) pass(w->opening);
    snprintf(err, n, "pretended");
    w->opens++;
    if (w->wifi_after && w->opens == 10) w->wifi_at = w->now + w->wifi_after;
    if (w->busy_until_open >= w->opens || ((w->wifi & 2) && !w->may_again)) return RADIO_BUSY;
    if (before_change()) return -1;
    if ((w->wifi & 2) && !access("again", F_OK)) w->file_again = 1;
    if (w->next_sends && !access("send", F_OK)) w->file_there = 1;
    if (w->dies) raise(SIGKILL);
    if (w->stops) { raise(SIGTERM); return -1; }
    if (w->fails > 0) { w->fails--; return w->stuck_open ? RADIO_STUCK : -1; }
    w->open_now = 1;
    w->can_send = w->next_sends;
    w->taken = 0;
    w->opened = w->now;
    w->said_before = w->said;
    return 0;
}
int radio_close(void) { w->closes++; w->open_now = 0; return w->stuck ? -1 : 0; }
int radio_recover(const char *run, int patient) {
    (void)run;
    if (patient && w->recovered && (!w->hurry || w->now - w->recovered < w->hurry)) w->hurry = w->now - w->recovered;
    if (patient) w->recovered = w->now;
    w->recovers++;
    if (w->left_always) return RADIO_BUSY;
    if (w->stuck > 0) { w->stuck--; return -1; } return w->left_for-- > 0 ? RADIO_BUSY : 0;
}
int radio_other_wifi(void) { return w->wifi; }
int radio_waits(void) { return w->waits; }
void radio_again(int on) { w->may_again = on; }
void radio_again_anew(void) {}
void radio_cancel(void) {}
int radio_events(void) { return 1; }
void radio_may_change(int (*fn)(void)) { (void)fn; }
void radio_may_send(int (*fn)(void)) { (void)fn; }
static void (*others)(const uint8_t *);
void radio_others(void (*fn)(const uint8_t *)) { others = fn; }
void radio_beside(int on) { w->beside = on; }
void radio_sends(int on) { w->next_sends = on; }
int radio_taken(void) { return w->taken; }
int radio_wifi_mhz(void) { return w->mhz; }
ring_count_t radio_count(void) { return (ring_count_t){ .heard = (unsigned)(w->said - w->said_before) }; }
void radio_address(int broadcast) { (void)broadcast; }
int radio_send_to(const uint8_t *msp, size_t n, int broadcast) { (void)msp; (void)n; (void)broadcast; CHECK(w->can_send, "only an access point is asked to send"); w->asks++; if (!w->hangs && !(w->hangs_at && w->now >= w->hangs_at)) { if (!w->takes_none && w->taken >= 0) w->taken++; return 0; } w->hangs_at = 0; w->taken = -1; pass(3000); w->lost = w->busy_after ? RADIO_BUSY : -1; return -1; }
const char *radio_holder(void) { return "Somebody"; }
int radio_receive(uint8_t *frame, int ms) {
    CHECK(w->open_now, "only an open radio is read");
    pass(ms < 60 ? ms : 60);
    if (w->lost) { const int rc = w->lost; w->lost = 0; return rc; }
    if (w->loses_every && w->now >= w->opened + w->loses_every) return w->loses_busy ? RADIO_BUSY : -1;
    if (w->lost_at && w->now >= w->lost_at) { w->lost_at = 0; tune(); return -1; }
    if (w->answer_open && w->opens == w->answer_open) {
        uint8_t vtx[32];
        w->answer_open = 0;
        return (int)espnow_frame(frame, RING_FRAME, g_uid, g_uid, vtx, msg_command(vtx, MSP_SET_VTX_CONFIG, (const uint8_t[]){ 36, 0 }, 2));
    }
    if (!w->script || !w->script[w->said].at || w->now < w->script[w->said].at) return 0;
    uint8_t uid[6], packet[32];
    espnow_uid("a test phrase", uid);
    const size_t n = msg_command(packet, w->script[w->said].function, w->script[w->said].data, (size_t)w->script[w->said].size);
    w->said++;
    return (int)espnow_frame(frame, RING_FRAME, uid, uid, packet, n);
}

int ht_start(void) { return 0; }
void ht_stop(void) {}
void ht_set(int setting, int radio_up) { if (setting && radio_up) w->ht_sent = 1; }
void ht_switch(int on) { if (on != w->ht_switch) w->switches++; w->ht_switch = on; }
void ht_recenter(void) { w->recenters++; }
ht_state_t ht_state(void) { return HT_IDLE; }
int ht_recentered(void) { return 0; }

/* ---- */

static const char *file(const char *path) {
    static char text[2048];
    const int fd = open(path, O_RDONLY);
    const ssize_t n = fd < 0 ? 0 : read(fd, text, sizeof text - 1);
    if (fd >= 0) close(fd);
    text[n > 0 ? n : 0] = 0;
    return text;
}

static void put(const char *path, const char *text) {
    const int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    CHECK(fd >= 0 && write(fd, text, strlen(text)) == (ssize_t)strlen(text), path);
    close(fd);
}

/* What Home writes of DJI's link (run/radio/dji) */
static void dji(const char *state) {
    char p[300], text[300], boot[64];
    snprintf(p, sizeof p, "%s/../radio", g_run);
    mkdir(p, 0755);
    snprintf(p, sizeof p, "%s/../radio/dji", g_run);
    owner_boot_id(boot, sizeof boot);
    snprintf(text, sizeof text, "boot=%spid=%d\n%s\nat=%lld\n", boot, (int)getppid(), state, (long long)tg_dji_now_ms());
    put(p, text);
}

/* A run of so many ms of the pretended clock, in this process */
static void run_for(int ms) {
    w->now = 1000000;
    w->end = w->now + ms;
    if (strstr(file(g_config), "send=1")) put("send", "1");     /* only these tests' word for it */
    g_stop = 0;
    run();
}

#define SCRIPT(...) (void *)&(const struct { long long at; uint16_t function; uint8_t data[10]; int size; }[]){ __VA_ARGS__, { 0, 0, { 0 }, 0 } }

static void listening_run(void) {
    put(g_config, "head_tracking=1\ncalls=0\nbind_phrase=\n");
    memset(w, 0, sizeof *w);
    run_for(5000);
    CHECK(!w->opens && strstr(file(g_status), "No bind phrase"), "no bind phrase: the Wi-Fi is not touched, and Home says so");

    put(g_config, "head_tracking=1\nsend=1\nbind_phrase=a test phrase\n");
    memset(w, 0, sizeof *w);
    w->ht_switch = -1;
    w->script = SCRIPT({ 1002000, MSP_ELRS_SET_HEAD_TRACKING, { 1 }, 1 }, { 1004000, MSP_ELRS_SET_HEAD_TRACKING, { 0 }, 1 },
                       { 1006000, MSP_ELRS_SET_HEAD_TRACKING, { 1 }, 1 });
    run_for(8000);
    CHECK(w->opens == 1 && w->closes == 1, "opened once, and given back at the end");
    CHECK(w->said == 3 && w->switches == 3 && w->ht_switch == 1, "each change of the radio's HT switch is taken");
    /* unanswered ones at the start, a second apart, and again at each time the switch goes on */
    CHECK(w->asks >= 7 && w->asks <= 10, "the radio was asked for its state, as often as a receiver asks");
    CHECK(w->ht_sent, "head tracking may send");
    CHECK(strstr(file(g_log), "HT switch is off") && strstr(file(g_log), "down"), "the log has it");
}

/* The radio is switched off with its HT switch on, which it cannot say, and on again: a second "on" */
static void on_again(void) {
    memset(w, 0, sizeof *w);
    w->script = SCRIPT({ 1012000, MSP_ELRS_SET_HEAD_TRACKING, { 1 }, 1 }, { 1040000, MSP_ELRS_SET_HEAD_TRACKING, { 1 }, 1 });
    run_for(30000);
    const int first = w->recenters;
    memset(w, 0, sizeof *w);
    w->script = SCRIPT({ 1012000, MSP_ELRS_SET_HEAD_TRACKING, { 1 }, 1 }, { 1040000, MSP_ELRS_SET_HEAD_TRACKING, { 1 }, 1 });
    run_for(50000);
    CHECK(w->said == 2 && w->recenters == first + 1, "a second \"on\" recenters again");
    memset(w, 0, sizeof *w);
    w->script = SCRIPT({ 1000100, MSP_ELRS_SET_HEAD_TRACKING, { 1 }, 1 });
    run_for(5000);
    CHECK(w->said == 1 && !w->recenters, "an answer does not");
}

/* The radio starts while it is asked: its own first "on", right after an ask to everyone, answers nothing */
static void radio_starts(void) {
    memset(w, 0, sizeof *w);
    w->script = SCRIPT({ 1002100, MSP_ELRS_SET_HEAD_TRACKING, { 1 }, 1 });
    run_for(8000);
    CHECK(w->said == 1 && w->asks > 5, "it is still asked which way works");
}

/* Telemetry (CRSF in MSP 0x0011) comes at any time, also right after an ask */
static void telemetry(void) {
    memset(w, 0, sizeof *w);
    w->script = SCRIPT({ 1000100, 0x0011, { 0xc8, 2, 0x14, 0 }, 4 });
    run_for(8000);
    CHECK(w->said == 1 && w->asks > 5, "telemetry is not an answer: still asked");
}

/* Nothing heard: the log says so while it listens, once, and when it ends */
static void silence(void) {
    memset(w, 0, sizeof *w);
    unlink(g_log);
    run_for(60000);
    const char *const first = strstr(file(g_log), "heard 0 frames from the radio"), *const last = first ? strstr(first + 1, "heard 0 frames") : NULL;
    CHECK(last && !strstr(last + 1, "heard 0 frames"), "said once while listening and once at the end");
}

/* What the radio says is not wanted, but it is there */
static void unwanted(void) {
    put(g_config, "head_tracking=1\nanalog=Off\nsend=1\nbind_phrase=a test phrase\n");
    memset(w, 0, sizeof *w);
    w->script = SCRIPT({ 1012000, MSP_SET_VTX_CONFIG, { 36, 0 }, 2 });
    run_for(11000);
    CHECK(strstr(file(g_status), "Waiting"), "not heard yet");
    run_for(16000);
    CHECK(strstr(file(g_status), "Ready") && strstr(file(g_status), "Radio found"), "heard: Home says so");
    put(g_config, "head_tracking=1\nsend=1\nbind_phrase=a test phrase\n");
}

/* Another Wi-Fi beside, and what its channel does to Home's words */
static void beside(void) {
    memset(w, 0, sizeof *w);
    run_for(3000);
    CHECK(w->beside, "always beside: wlan* keeps its own address");
    memset(w, 0, sizeof *w);
    w->mhz = 2412;
    run_for(5000);
    CHECK(w->beside && strstr(file(g_status), "No radio yet"), "on channel 1: nothing to say");
    w->mhz = 2437;
    run_for(5000);
    CHECK(strstr(file(g_status), "Best on Wi-Fi channel 1") && strstr(file(g_log), "on 2437 MHz: best on channel 1"), "on another one: Home and the log say so");
    put(g_config, "head_tracking=1\nsend=1\nbind_phrase=a test phrase\n");
}

/* A DJI aircraft connects while it listens; then it is gone, and lost, and safe */
static void beside_an_aircraft(void) {
    memset(w, 0, sizeof *w);
    dji("linked=1\narmed=-1\nlost=0");
    run_for(5000);
    CHECK(!w->opens && strstr(file(g_status), "DJI drone connected"), "connected: the Wi-Fi is not touched, and Home says why");
    memset(w, 0, sizeof *w);
    dji("linked=0\narmed=0\nlost=0");
    w->aircraft_at = 1010000;
    run_for(30000);
    CHECK(w->opens == 1 && w->closes == 1 && !w->open_now && strstr(file(g_log), "stopped listening: DJI drone connected"), "it connects: nothing more is sent");
    memset(w, 0, sizeof *w);
    dji("linked=0\narmed=0\nlost=2\naloft=2");
    run_for(3000);
    CHECK(!w->opens && strstr(file(g_status), "DJI drone lost"), "lost: not either");
    /* the guard has seen it before the loop's own look */
    memset(w, 0, sizeof *w);
    dji("linked=0\narmed=0\nlost=0");
    unlink(g_log);
    w->aircraft_at = 1000300;
    w->lost_after_aircraft = 1;
    run_for(3000);
    CHECK(w->opens == 1 && w->closes == 1 && strstr(file(g_status), "DJI drone connected") && !strstr(file(g_log), "another Wi-Fi started"), "it says why");
    dji("linked=0\narmed=0\nlost=0");
    unlink(g_log);
}

/* A sender in the module bay needs no bind phrase; nothing is sent then */
static void calls_only(void) {
    put(g_config, "bind_phrase=\n");
    memset(w, 0, sizeof *w);
    run_for(8000);
    CHECK(w->opens == 1 && w->closes == 1 && others && !w->asks && g_uid[1] == 'T', "listening without a phrase, and silent");
    put(g_config, "calls=0\nhead_tracking=1\nsend=1\nbind_phrase=a test phrase\n");
    memset(w, 0, sizeof *w);
    run_for(3000);
    CHECK(!others, "not when it is switched off");
    put(g_config, "head_tracking=1\nsend=1\nbind_phrase=a test phrase\n");
    unlink(g_log);                      /* file() reads its first 2 KB */
}

static void trouble(void) {
    memset(w, 0, sizeof *w);
    w->busy_until_open = 2;
    run_for(60000);
    CHECK(w->opens == 3 && w->closes == 1, "in use by another Wi-Fi: tried until it is free");
    CHECK(strstr(file(g_status), "Waiting") && strstr(file(g_status), "No radio yet"), "nothing heard: Home says so");
    /* another bind phrase while it listens beside Network: open again at once, also three times in a row; when Network only
     * connects, that is what Home says, and no restart is asked for */
    memset(w, 0, sizeof *w);
    w->rephrase_at = 1010000;
    run_for(12000);
    CHECK(w->opens == 2 && w->closes == 2 && strstr(file(g_status), "No radio yet"), "another phrase: listening again");
    put(g_config, "head_tracking=1\nsend=1\nbind_phrase=a test phrase\n");
    unlink(g_log);
    memset(w, 0, sizeof *w);
    w->waits = 1;
    w->busy_until_open = 1000;
    run_for(30000);
    CHECK(strstr(file(g_status), "Not listening") && strstr(file(g_status), "Wi-Fi connecting") && !strstr(file(g_status), "Network"), "Network connects: said so");
    CHECK(w->opens >= 9 && w->opens <= 11, "asked each 3 s, no faster");
    CHECK(strstr(file(g_log), "down"), "and stopped in the middle of it");
    memset(w, 0, sizeof *w);
    w->fails = 1 << 30;
    run_for(60000);
    CHECK(strstr(file(g_status), "Wi-Fi fault"), "Home does not blame the radio");
    starting_mark(g_data, 0);

    memset(w, 0, sizeof *w);
    w->lost = -1;
    run_for(60000);
    CHECK(w->opens == 2 && w->closes == 2, "lost: given back, and opened again");
    CHECK(strstr(file(g_log), "the Wi-Fi was lost"), "and the log says that it was lost");
    memset(w, 0, sizeof *w);
    w->lost = RADIO_BUSY;
    unlink(g_log);
    run_for(60000);
    CHECK(w->opens == 2 && w->closes == 2, "handed over: opened again later");
    CHECK(strstr(file(g_log), "another Wi-Fi started") && !strstr(file(g_log), "was lost"), "and the log says why");
}

/* Beside Network the chip hangs at the first frame that is sent: the driver waits 3 s and resets it, with Network and GPS.
 * The settings as the service writes them */
static void only_listens(void) {
    memset(w, 0, sizeof *w);
    put(g_config, "head_tracking=1\nanalog=Off\ncalls=1\nbind_phrase=a test phrase\n");
    unlink(g_log);
    w->hangs = 1;
    w->script = SCRIPT({ 1012000, MSP_ELRS_SET_HEAD_TRACKING, { 1 }, 1 }, { 1500000, MSP_SET_VTX_CONFIG, { 36, 0 }, 2 });
    run_for(600000);
    CHECK(!w->asks, "nothing is sent");
    CHECK(!w->ht_sent, "nor by head tracking");
    CHECK(w->opens == 1 && w->closes == 1 && !strstr(file(g_log), "was lost"), "it listens steadily");
    CHECK(w->said == 2 && strstr(file(g_status), "Ready"), "and hears the radio");
    put(g_config, "head_tracking=1\nsend=1\nbind_phrase=a test phrase\n");
}

/* The bench's file: sending from the next opening on. When the chip hangs all the same, once and never again */
/* The bench's file: gone while an access point is not proven, whatever ends the run then */
/* The bench's file: gone while an access point is not proven, whatever ends the run then */
static void bench_sends(void) {
    put(g_config, "head_tracking=1\nanalog=Off\ncalls=1\nbind_phrase=a test phrase\n");
    unlink("send");
    memset(w, 0, sizeof *w);
    w->file_at = 1005000;
    run_for(20000);
    CHECK(!w->asks && !w->ht_sent && w->opens == 1, "put there while it listens as a group owner: nothing is sent");
    memset(w, 0, sizeof *w);
    run_for(50000);
    CHECK(w->asks > 5 && w->ht_sent && w->opens == 1 && !w->file_there, "there at the start: gone before the access point, and it sends");
    CHECK(access("send", F_OK), "ended before the minute: it stays away");
    put("send", "1");
    memset(w, 0, sizeof *w);
    run_for(80000);
    CHECK(!access("send", F_OK) && strstr(file(g_log), "sending works"), "a steady minute with frames taken: put back");
    memset(w, 0, sizeof *w);
    w->takes_none = 1;
    run_for(80000);
    CHECK(access("send", F_OK), "a minute without a frame taken shows nothing");
    for (int busy = 0; busy <= 1; busy++) {
        put("send", "1");
        memset(w, 0, sizeof *w);
        w->hangs = 1;
        w->busy_after = busy;
        run_for(600000);
        CHECK(w->asks == 1 && w->opens == 2 && !w->can_send && access("send", F_OK), "it hangs: one frame, and then it only listens");
        memset(w, 0, sizeof *w);
        w->hangs = 1;
        run_for(60000);
        CHECK(!w->asks && w->opens == 1, "nor at the next start");
    }
    put("send", "1");
    memset(w, 0, sizeof *w);
    w->lost_at = 1030000;
    run_for(200000);
    CHECK(w->opens == 2 && !w->can_send && access("send", F_OK), "lost within the minute, no frame refused: only listening too");
    put("send", "1");
    memset(w, 0, sizeof *w);
    w->lost_at = 1090000;
    run_for(120000);
    CHECK(w->opens == 2 && w->can_send && !w->file_there && access("send", F_OK), "lost after the minute: once more, on trial again");
    put("send", "1");
    memset(w, 0, sizeof *w);
    w->hangs_at = 1090000;
    w->script = SCRIPT({ 1089000, MSP_ELRS_SET_HEAD_TRACKING, { 1 }, 1 });
    run_for(200000);
    CHECK(w->opens == 2 && !w->can_send && access("send", F_OK), "it hangs after the minute: taken away again");
    put("send", "1");
    memset(w, 0, sizeof *w);
    w->busy_until_open = 3;
    run_for(40000);
    CHECK(w->opens == 4 && w->can_send, "another Wi-Fi first: the permission waits with it");
    put("send", "1");
    memset(w, 0, sizeof *w);
    w->fails = 1;
    run_for(40000);
    CHECK(w->opens == 2 && !w->can_send, "it did not open: only listening from then on");
    const pid_t child = fork();
    if (child == 0) {
        put("send", "1");
        memset(w, 0, sizeof *w);
        w->dies = 1;
        run_for(20000);
        _exit(0);
    }
    int status;
    CHECK(waitpid(child, &status, 0) == child && WIFSIGNALED(status) && access("send", F_OK), "killed, or no power, while it opens: gone");
    unlink("send");
    CHECK(mkdir("send", 0755) == 0 && mkdir("send/x", 0755) == 0, "a file that cannot be removed");
    memset(w, 0, sizeof *w);
    run_for(20000);
    CHECK(w->opens == 1 && !w->can_send && !w->asks, "it cannot be removed: not opened as an access point");
    rmdir("send/x");
    rmdir("send");
    put(g_config, "head_tracking=1\nsend=1\nbind_phrase=a test phrase\n");
}

static int count(const char *text, const char *what) {
    int n = 0;
    for (; (text = strstr(text, what)); text += strlen(what)) n++;
    return n;
}

/* The Wi-Fi goes again and again, or never comes: one steady word, and pauses that grow */
static void growing_pauses(void) {
    memset(w, 0, sizeof *w);
    unlink(g_log);
    w->loses_every = 3000;
    run_for(3600000);
    CHECK(w->opens == 11 && !w->open_now, "an hour of faults: tried ten times, ever more rarely, and then once each half hour");
    CHECK(strstr(file(g_status), "Not listening") && strstr(file(g_status), "Wi-Fi fault, long pause"), "and Home says so");
    memset(w, 0, sizeof *w);
    w->fails = 10;
    run_for(3600000);
    CHECK(w->opens == 11 && w->open_now == 0 && strstr(file(g_status), "No radio yet"), "it is never off for good: back after the long pause");
    starting_mark(g_data, 0);
    memset(w, 0, sizeof *w);
    w->loses_every = 3000;
    run_for(100000);
    CHECK(w->opens >= 4, "switched on again: tried again");
    memset(w, 0, sizeof *w);
    w->loses_every = 3000;
    w->wifi = 1;
    w->wifi_at = 1000000 + 2400000;
    run_for(2399000);
    CHECK(w->opens == 10, "stopped");
    memset(w, 0, sizeof *w);
    w->loses_every = 3000;
    w->wifi = 1;
    w->wifi_at = 1000000 + 2400000;
    run_for(2410000);
    CHECK(w->opens >= 11, "another Wi-Fi went: tried again");
    /* the last loss comes 3 s after the opening. Network's own tries may come more than a minute after a crash */
    static const int after[] = { 20000, 70000, 125000 };
    for (size_t k = 0; k < sizeof after / sizeof *after; k++) {
        memset(w, 0, sizeof *w);
        w->loses_every = 3000;
        w->wifi_after = 3000 + after[k];
        run_for(3600000);
        CHECK(w->opens == 11 && w->wifi, "Network that comes back after the last crash: no new tries");
    }
    memset(w, 0, sizeof *w);
    w->loses_every = 3000;
    w->loses_busy = 1;
    run_for(3600000);
    CHECK(w->opens == 11, "also when DJI's software is the first to notice each crash");
    memset(w, 0, sizeof *w);
    w->loses_every = 70000;
    w->loses_busy = 1;
    run_for(3600000);
    CHECK(w->opens > 20, "another Wi-Fi now and then is no fault");
    memset(w, 0, sizeof *w);
    w->loses_every = 3000;
    run_for(8000);                      /* it listens again, for 2 s so far */
    CHECK(w->opens == 2 && strstr(file(g_status), "Not listening"), "a new try is not success yet");
    memset(w, 0, sizeof *w);
    w->lost = -1;
    run_for(70000);
    CHECK(w->opens == 2 && strstr(file(g_status), "No radio yet"), "steady for a minute: as before");
    memset(w, 0, sizeof *w);
    w->lost = -1;
    w->script = SCRIPT({ 1010000, MSP_ELRS_SET_HEAD_TRACKING, { 1 }, 1 });
    run_for(12000);
    CHECK(w->opens == 2 && strstr(file(g_status), "Ready"), "at once when the radio is heard");
    memset(w, 0, sizeof *w);
    w->fails = 1 << 30;
    unlink(g_log);
    run_for(3600000);
    CHECK(w->opens == 11 && count(file(g_log), "again in") == 9, "a start that fails: the same");
    CHECK(!strstr(file(g_status), "Wi-Fi failed"), "no restart of the goggles is asked for: the Wi-Fi was given back");
    starting_mark(g_data, 0);
    memset(w, 0, sizeof *w);
    w->fails = 1 << 30;
    w->aircraft_at = 1100000;
    w->gone_at = 1110000;
    run_for(115000);
    CHECK(!w->gone_at && strstr(file(g_status), "Wi-Fi fault"), "in a long pause: not the reason of before");
    starting_mark(g_data, 0);
    memset(w, 0, sizeof *w);
    w->fails = 5;
    run_for(200000);
    CHECK(w->opens == 6 && strstr(file(g_status), "No radio yet"), "and it listens once it can");
}

/* Beside a Network that runs: only while the file for it is there, and a hang happens once */
static void again_beside(void) {
    unlink("again");
    memset(w, 0, sizeof *w);
    w->wifi = 2;
    run_for(60000);
    CHECK(!w->open_now && w->opens >= 18 && strstr(file(g_status), "Wi-Fi in use"), "no file: never beside Network");
    CHECK(access("again", F_OK) != 0, "nor is it made");
    put("again", "1");
    memset(w, 0, sizeof *w);
    w->wifi = 2;
    w->rephrase_at = 1005000;
    unlink(g_log);
    run_for(9000);
    CHECK(w->opens == 2 && !w->file_again && access("again", F_OK) != 0, "gone before anything changes, and good for another phrase at once");
    put(g_config, "head_tracking=1\nsend=1\nbind_phrase=a test phrase\n");
    put("again", "1");
    memset(w, 0, sizeof *w);
    w->wifi = 2;
    run_for(15000);
    CHECK(w->opens == 1 && access("again", F_OK) == 0, "back after ten seconds of listening");
    for (int k = 0; k < 3; k++) {       /* refused; lost at once; DJI's software is the first to notice that */
        put("again", "1");
        memset(w, 0, sizeof *w);
        w->wifi = 2;
        w->fails = k == 0;
        w->loses_every = k ? 3000 : 0;
        w->loses_busy = k == 2;
        run_for(600000);
        CHECK(!w->open_now && access("again", F_OK) != 0 && strstr(file(g_status), "Wi-Fi in use"), "one bad try: never again by itself");
        CHECK(strstr(file(g_log), "Network restart needed"), "and said so");
    }
    /* before Network the file is not used up */
    put("again", "1");
    memset(w, 0, sizeof *w);
    w->loses_every = 3000;
    run_for(5000);
    CHECK(w->opens >= 1 && access("again", F_OK) == 0, "without Network: not touched");
    unlink("again");
    starting_mark(g_data, 0);
}

/* Deaf for a moment: what the drone said before does not vouch for what comes after, also within one link */
static void armed_after_a_pause(void) {
    for (int sign = 0; sign <= 1; sign++) {
        const uint8_t on = 0x3f, off = 0x70;
        memset(w, 0, sizeof *w);
        unlink(g_log);
        w->lost_at = 1004000;               /* open again 3 s later */
        w->script = SCRIPT({ 1001000, MSP_ELRS_CRSF_TLM, { 0xc8, 7, 0x21, 'A', 'I', 'R', '*', 0, off }, 9 },
                           { 1002000, MSP_ELRS_CRSF_TLM, { 0xc8, 6, 0x21, 'A', 'I', 'R', 0, on }, 8 },
                           { 1003000, MSP_ELRS_CRSF_TLM, { 0xc8, 7, 0x21, 'A', 'I', 'R', '*', 0, off }, 9 },
                           { 1008000, MSP_ELRS_CRSF_TLM, { 0xc8, 6, 0x21, 'A', 'I', 'R', 0, on }, 8 },
                           { sign ? 1009000 : 1100000, MSP_ELRS_CRSF_TLM, { 0xc8, 7, 0x21, 'A', 'I', 'R', '*', 0, off }, 9 },
                           { 1010000, MSP_ELRS_CRSF_TLM, { 0xc8, 6, 0x21, 'A', 'I', 'R', 0, on }, 8 });
        run_for(12000);
        CHECK(w->opens == 2 && w->said == (sign ? 6 : 4), "deaf in between, and all of it came");
        CHECK(count(file(g_log), "telemetry: armed") == 1 + sign, sign ? "armed after a new disarmed" : "no armed without one after the pause");
    }
}

/* The Wi-Fi could not be given back: said as long as that is so, and tried again while it does not listen */
static void stuck(void) {
    for (int opening = 0; opening <= 1; opening++) {
        dji("linked=0\narmed=0\nlost=0");
        memset(w, 0, sizeof *w);
        unlink(g_log);
        g_not_back = 0;
        w->stuck = 100;                     /* the second try, and the next ones */
        w->stuck_open = opening;
        if (opening) w->fails = 1 << 30;
        else { w->aircraft_at = 1010000; w->gone_at = 1000000000; }
        run_for(20000);
        CHECK(w->hurry == 0 || w->hurry >= 10000, "it is not asked for all the time");
        CHECK(g_not_back && w->stuck < 100, opening ? "a failed start: it is known" : "an end: it is known");
        if (opening) CHECK(strstr(file(g_status), "Wi-Fi failed") && strstr(file(g_status), "Restart the goggles"), "and Home asks for a restart");
        dji("linked=0\narmed=0\nlost=0");
        memset(w, 0, sizeof *w);
        w->stuck = 4;
        w->stuck_open = opening;
        if (opening) w->fails = 1 << 30;
        else { w->aircraft_at = 1010000; w->gone_at = 1000000000; }
        run_for(100000);
        CHECK(!w->stuck && !g_not_back && strstr(file(g_log), "the Wi-Fi is given back"), "tried again until it is back");
        CHECK(!strstr(file(g_status), "Restart the goggles"), "and no restart is asked for any more");
        starting_mark(g_data, 0);
    }
    dji("linked=0\narmed=0\nlost=0");
    memset(w, 0, sizeof *w);
    w->stuck = 2;                       /* the close and the next try; the run's end is the third */
    w->aircraft_at = 1003000;
    w->gone_at = 1000000000;
    run_for(5000);
    CHECK(!g_not_back && w->recovers == 3, "given back at the end: not said any more");
    dji("linked=0\narmed=0\nlost=0");
    memset(w, 0, sizeof *w);
    w->stuck = 1;
    w->left_always = 1;
    w->aircraft_at = 1003000;
    w->gone_at = 1000000000;
    run_for(5000);
    CHECK(g_not_back, "not yet: not given back either");
    memset(w, 0, sizeof *w);
    w->stuck = 1;
    CHECK(backpack_main(2, (char *[]){ "backpack", "down", NULL }) == 3, "`down` says that it could not");
    CHECK(backpack_main(2, (char *[]){ "backpack", "down", NULL }) == 0, "and that it could");
    g_not_back = 0;
    dji("linked=0\narmed=0\nlost=0");
    unlink(g_log);
}

/* A name from the air: two drones that take turns do not fill the log, and after a deaf moment it has to be said anew */
static void craft_names(void) {
    static const char line[] = "the drone has said its craft name";
    memset(w, 0, sizeof *w);
    unlink(g_log);
    w->script = SCRIPT({ 1001000, MSP_ELRS_CRSF_TLM, { 200, 8, 123, 234, 200, 48, 1, 10, 65, 182 }, 10 },
                       { 1001500, MSP_ELRS_CRSF_TLM, { 200, 8, 123, 234, 200, 48, 1, 10, 66, 28 }, 10 },
                       { 1002000, MSP_ELRS_CRSF_TLM, { 200, 8, 123, 234, 200, 48, 1, 10, 65, 182 }, 10 },
                       { 1002500, MSP_ELRS_CRSF_TLM, { 200, 8, 123, 234, 200, 48, 1, 10, 66, 28 }, 10 },
                       { 1003000, MSP_ELRS_CRSF_TLM, { 200, 8, 123, 234, 200, 48, 1, 10, 65, 182 }, 10 },
                       { 1003500, MSP_ELRS_CRSF_TLM, { 200, 8, 123, 234, 200, 48, 1, 10, 66, 28 }, 10 });
    run_for(8000);
    CHECK(w->said == 6 && count(file(g_log), line) == 1, "one line for each link");
    memset(w, 0, sizeof *w);
    unlink(g_log);
    w->lost_at = 1004000;               /* open again 3 s later, still the same link */
    w->script = SCRIPT({ 1001000, MSP_ELRS_CRSF_TLM, { 200, 8, 123, 234, 200, 48, 1, 10, 65, 182 }, 10 },
                       { 1008000, MSP_ELRS_CRSF_TLM, { 200, 8, 123, 234, 200, 48, 1, 10, 65, 182 }, 10 });
    run_for(12000);
    CHECK(w->opens == 2 && w->said == 2 && count(file(g_log), line) == 2, "the name from before the pause does not count");
}

/* A channel sent once is tuned once; the same in an answer to an ask does not undo one chosen on the goggles since */
static void channel(void) {
    char conf[260];
    snprintf(conf, sizeof conf, "%s/" TG_BACKPACK_ANALOG_CONF_FILE, TG_PATH_ANALOG_DIR);
    put(conf, "mode=0\nband=E\nchannel=5\nfreq_mhz=5905\n");
    memset(w, 0, sizeof *w);
    w->script = SCRIPT({ 1003000, MSP_SET_VTX_CONFIG, { 36, 0 }, 2 });
    run_for(6000);
    CHECK(strstr(file(conf), "band=E\nchannel=5\n"), "not asked for: the radio changes no channel");
    put(g_config, "head_tracking=1\nchannel=1\nsend=1\nbind_phrase=a test phrase\n");
    memset(w, 0, sizeof *w);
    w->script = SCRIPT({ 1003000, MSP_SET_VTX_CONFIG, { 36, 0 }, 2 });
    run_for(6000);
    CHECK(strstr(file(conf), "band=R\nchannel=4\n"), "Send VTx tunes analog");
    memset(w, 0, sizeof *w);
    w->script = SCRIPT({ 1003000, MSP_SET_VTX_CONFIG, { 36, 0 }, 2 });
    w->rephrase_at = 1005000;
    run_for(8000);
    CHECK(strstr(file(g_status), "Waiting"), "another phrase: a radio not heard yet");
    put(g_config, "head_tracking=1\nchannel=1\nsend=1\nbind_phrase=a test phrase\n");
    memset(w, 0, sizeof *w);
    w->script = SCRIPT({ 1003000, MSP_SET_VTX_CONFIG, { 36, 0 }, 2 });
    w->rephrase_at = 1005000;
    w->answer_open = 2;
    run_for(8000);
    CHECK(!w->answer_open && strstr(file(conf), "band=R\nchannel=4\n"), "its first answer is news, also if it is what the other radio said");
    put(g_config, "head_tracking=1\nsend=1\nbind_phrase=a test phrase\n");

    memset(w, 0, sizeof *w);
    w->script = SCRIPT({ 1003000, MSP_SET_VTX_CONFIG, { 36, 0 }, 2 });
    w->opening = 1000;
    w->lost_at = 1006000;
    w->answer_open = 2;
    run_for(12000);
    CHECK(w->opens == 2 && !w->answer_open && strstr(file(conf), "band=E\nchannel=5\n"), "a slow open: the first answer is still one, the pilot's channel stays");
}

/* The DVR switch with a start delay of 5 s, and a stop within it */
static void rec_delay(void) {
    char on[260], rec[260], boot[64];
    snprintf(on, sizeof on, "%s/" TG_BACKPACK_ANALOG_ON_FILE, TG_PATH_ANALOG_DIR);
    mode_line(MODE_BOOT_ID, boot, sizeof boot);
    snprintf(rec, sizeof rec, "%s/" TG_BACKPACK_ANALOG_REC_FILE, TG_PATH_ANALOG_DIR);
    put(on, boot);
    memset(w, 0, sizeof *w);
    w->script = SCRIPT({ 1012000, MSP_RECORDING_STATE, { 1, 5, 0 }, 3 });
    run_for(16000);
    CHECK(w->said == 1 && !*file(rec), "not before the delay");
    memset(w, 0, sizeof *w);
    w->script = SCRIPT({ 1012000, MSP_RECORDING_STATE, { 1, 5, 0 }, 3 });
    run_for(18000);
    CHECK(!strcmp(file(rec), "on"), "after it");
    memset(w, 0, sizeof *w);
    w->script = SCRIPT({ 1012000, MSP_RECORDING_STATE, { 1, 5, 0 }, 3 }, { 1014000, MSP_RECORDING_STATE, { 0, 0, 0 }, 3 });
    run_for(25000);
    CHECK(!strcmp(file(rec), "off"), "a stop within it: no start after");
    unlink(rec);
    memset(w, 0, sizeof *w);
    snprintf(g_blocked, sizeof g_blocked, "%s", rec);
    CHECK(!mkdir(rec, 0755), rec);
    unlink(g_log);
    w->free_at = 1030000;
    w->script = SCRIPT({ 1012000, MSP_RECORDING_STATE, { 1, 5, 0 }, 3 });
    run_for(40000);
    CHECK(w->said == 1 && strstr(file(g_log), "REC start: not passed on") && access(rec, F_OK), "a start that could not be passed on does not come much later");
}

/* The keeper of a run that ended so, in a process of its own; its exit status */
static int kept(int killed, int left_for, int another_up) {
    memset(w, 0, sizeof *w);
    w->now = 1000000;
    w->end = w->now + 3600000;
    w->left_for = left_for;
    char self[80];
    snprintf(self, sizeof self, "pid=999999\nstart=1\n");
    if (another_up) tg_status_self(self, sizeof self);
    put(g_state, self);
    put(g_status, "tone=green\nvalue=Ready\n");
    unlink(g_log);
    int st = 0;
    const pid_t keeper = fork();
    if (!keeper) {
        const pid_t worker = fork();
        if (!worker) { if (killed) raise(SIGKILL); _exit(0); }
        keep(worker);
    }
    waitpid(keeper, &st, 0);
    return WIFEXITED(st) ? WEXITSTATUS(st) : -1;
}

static void keeping(void) {
    CHECK(kept(0, 0, 0) == 0 && w->recovers == 1 && !strstr(file(g_log), "given back"), "a run that gave all back: looked at once, nothing said");
    CHECK(kept(1, 0, 0) == 0 && w->recovers == 1, "a killed one: given back");
    CHECK(access(g_state, F_OK) && access(g_status, F_OK) && strstr(file(g_log), "killed (signal 9)") && strstr(file(g_log), "given back"),
          "its files are gone, and the log says so");
    CHECK(kept(0, 3, 0) == 0 && w->recovers == 4 && strstr(file(g_log), "given back"), "another Wi-Fi on the driver: waits for its end");
    CHECK(kept(0, 3, 1) == 0 && !w->recovers, "another run is up: the radio is its business");
}

/* The command as the menu runs it */
static int command(const char *name) {
    char *argv[] = { (char *)"backpack", (char *)name, NULL };
    return backpack_main(2, argv);
}

/* Waits until the run that is up has ended, however it was asked to */
static void ended(pid_t pid) {
    const int fd = owner_watch(pid);
    CHECK(fd >= 0 && owner_ended(fd, 5000), "the run ends");
    if (fd >= 0) close(fd);
}

/* Until the run listens, for a few seconds of the real clock */
static void listens(void) {
    for (int i = 0; i < 500 && !(w->open_now && !starting_marked(g_data)); i++) usleep(10000);
    CHECK(w->open_now && !starting_marked(g_data), "it listens, and no mark is left");
}

/* A run in this process; whether it left the mark of a start that failed */
static int left_mark(int ms) { run_for(ms); return starting_marked(g_data); }

/* The mark of a start under way, by how the run went */
static void start_mark(void) {
    put(g_config, "bind_phrase=\n");
    memset(w, 0, sizeof *w);
    CHECK(!left_mark(5000), "no bind phrase: nothing was tried");
    put(g_config, "send=1\nbind_phrase=a test phrase\n");
    memset(w, 0, sizeof *w);
    w->busy_until_open = 1 << 30;
    CHECK(!left_mark(60000) && w->opens > 3, "another Wi-Fi all the time: nothing was tried");
    memset(w, 0, sizeof *w);
    CHECK(!left_mark(5000) && w->closes == 1, "it listened");
    memset(w, 0, sizeof *w);
    w->fails = 2;
    CHECK(!left_mark(60000) && w->closes == 1, "it listened at the third try");
    memset(w, 0, sizeof *w);
    w->stops = 1;
    CHECK(!left_mark(60000) && w->opens == 1, "stopped while it started: not a failure");
    memset(w, 0, sizeof *w);
    w->lost = -1;
    run_for(100);                       /* lost at the first read; what follows is another start's */
    CHECK(!starting_marked(g_data), "lost after it listened: no mark");
    memset(w, 0, sizeof *w);
    w->fails = 1 << 30;
    CHECK(left_mark(60000) && w->opens == 5, "it never listened: marked");
    memset(w, 0, sizeof *w);
    w->busy_until_open = 2;
    CHECK(!left_mark(60000) && w->closes == 1, "an earlier start's mark goes once one listens");

    /* killed while it waits, as by a power-off: a stop would clear the mark whatever the waiting did */
    for (int busy = 0; busy <= 1; busy++) {
        put(g_config, busy ? "send=1\nbind_phrase=a test phrase\n" : "bind_phrase=\n");
        memset(w, 0, sizeof *w);
        w->busy_until_open = busy ? 1 << 30 : 0;
        w->kill_at = 1000000 + 20000;
        const pid_t child = fork();
        if (!child) { run_for(60000); _exit(0); }
        int st;
        waitpid(child, &st, 0);
        CHECK(WIFSIGNALED(st) && (w->opens > 3) == busy, "killed while it waited");
        CHECK(!starting_marked(g_data), busy ? "for another Wi-Fi: no mark" : "for a bind phrase: no mark");
    }

    /* crashed as it opened the radio, also after it had waited for another Wi-Fi */
    for (int busy = 0; busy <= 2; busy += 2) {
        memset(w, 0, sizeof *w);
        w->busy_until_open = busy;
        w->dies = 1;
        starting_mark(g_data, 0);
        const pid_t child = fork();
        if (!child) { run_for(60000); _exit(0); }
        int st;
        waitpid(child, &st, 0);
        CHECK(WIFSIGNALED(st) && starting_marked(g_data), "crashed as it started: marked");
    }
    starting_mark(g_data, 0);
    char was[160];
    snprintf(was, sizeof was, "%s", g_data);
    snprintf(g_data, sizeof g_data, "/proc/nowhere");
    memset(w, 0, sizeof *w);
    run_for(60000);
    CHECK(!w->open_now && !w->closes, "the mark cannot be written: nothing is started");
    snprintf(g_data, sizeof g_data, "%s", was);
}

/* What is remembered: "on\n", "off\n", or "" nothing yet */
static const char *left(void) {
    char path[240];
    snprintf(path, sizeof path, "%s/" TG_BACKPACK_LAST_STATE_FILE, g_data);
    return file(path);
}
static int left_on(void) { return !strcmp(left(), "on\n"); }

/* At power-on, by the commands: as the pilot left it. What `autostart` finds is on the flash, so a power-off is a run
 * that is gone, killed or not */
static void power_on(void) {
    unlink(g_state);
    memset(w, 0, sizeof *w);
    w->now = 1000000;
    w->end = 1LL << 60;                 /* a run stays up until it is stopped */
    g_stop = 0;                         /* the runs above ended with it set, and a new one is a fork of this */
    put(g_config, "send=1\nbind_phrase=a test phrase\n");
    CHECK(command("autostart") == 0 && !running(), "never switched on: not started");
    CHECK(command("up") == 0 && running() && !*left(), "`up` is not the pilot's hand: nothing is remembered");
    CHECK(command("down") == 0 && !running() && !*left(), "nor is `down`");

    CHECK(command("toggle") == 0 && running() && left_on(), "switched on: remembered");
    listens();
    pid_t pid = running();
    CHECK(command("autostart") == 0 && running() == pid, "already up: left as it is, never switched off");
    kill(pid, SIGTERM);                 /* what a reload of the goggles' UI, or the end of the session, does */
    ended(pid);
    CHECK(left_on(), "a SIGTERM changes nothing of it");
    CHECK(command("autostart") == 0 && running() && running() != pid, "after a UI reload, or a power-off: back");
    listens();
    pid = running();
    kill(pid, SIGKILL);
    CHECK(command("autostart") == 0 && running() && running() != pid && left_on(), "right after a kill: back too");
    listens();
    CHECK(command("down") == 0 && !running() && left_on(), "`down` changes nothing of it");
    CHECK(command("autostart") == 0 && running(), "so it is back");
    listens();
    kill(running(), SIGKILL);
    CHECK(command("toggle") == 0 && running() && left_on(), "switched on right after a kill: on, not off");
    CHECK(command("toggle") == 0 && !running() && command("autostart") == 0 && !running(), "switched off: stays off");
    CHECK(command("up") == 0 && running() && !strcmp(left(), "off\n"), "`up` changes nothing of it either");
    command("down");
    last_state_save(g_data, 1);

    memset(w, 0, sizeof *w);
    w->now = 1000000;
    w->end = 1LL << 60;
    w->busy_until_open = 1 << 30;
    CHECK(command("autostart") == 0 && running(), "another Wi-Fi is on: up all the same, waiting for it");
    pid = running();
    CHECK(command("down") == 0 && !running() && !w->open_now, "without touching the radio");

    memset(w, 0, sizeof *w);
    w->now = 1000000;
    w->end = 1LL << 60;
    w->dies = 1;
    CHECK(command("autostart") == 0, "a start that crashes");
    for (int i = 0; i < 500 && running(); i++) usleep(10000);
    for (int i = 0; i < 500 && !w->recovers; i++) usleep(10000);        /* its keeper is done with its files */
    const int opens = w->opens;
    CHECK(opens == 1 && command("autostart") == 0 && !running() && w->opens == opens, "is not tried again by itself");
    CHECK(left_on(), "though the pilot left it on, which a crash does not change");
    CHECK(strstr(file(g_status), "Not started") && strstr(file(g_log), "last start failed"), "Home and the log say so");
    w->dies = 0;
    CHECK(command("autostart") == 0 && !running(), "nor at any later power-on");
    CHECK(command("toggle") == 0 && running(), "by hand it is");
    listens();
    for (int i = 0; i < 500 && strstr(file(g_status), "Not started"); i++) usleep(10000);     /* written right after */
    CHECK(!strstr(file(g_status), "Not started"), "and Home says how it goes");
    kill(running(), SIGKILL);
    CHECK(command("autostart") == 0 && running(), "once it has listened, by itself again");
    command("down");
}

/* A run for a program that owns it: what it hears comes as lines, and analog's files stay as they are */
static void served(void) {
    static char text[8192];
    char conf[260];
    int out[2], st = 0;
    snprintf(conf, sizeof conf, "%s/" TG_BACKPACK_ANALOG_CONF_FILE, TG_PATH_ANALOG_DIR);
    put(g_config, "head_tracking=1\nanalog=Custom\nchannel=1\nrecord=1\nosd=0\nbind_phrase=a test phrase\n");
    tune();
    memset(w, 0, sizeof *w);
    w->now = 1000000;
    w->end = w->now + 40000;
    w->mhz = 2437;
    w->script = SCRIPT({ 1012000, MSP_SET_VTX_CONFIG, { 32, 0 }, 2 }, { 1012500, MSP_SET_VTX_CONFIG, { 32, 0 }, 2 },
                       { 1015000, MSP_RECORDING_STATE, { 1, 3, 0 }, 3 },
                       { 1016000, MSP_ELRS_CRSF_TLM, { 0xc8, 7, 0x21, 'A', 'I', 'R', '*', 0, 0x70 }, 9 },
                       { 1018000, MSP_ELRS_CRSF_TLM, { 0xc8, 6, 0x21, 'A', 'I', 'R', 0, 0x3f }, 8 });
    CHECK(pipe(out) == 0, "a pipe");
    fflush(stdout);
    const pid_t pid = fork();
    if (!pid) {
        dup2(out[1], 1);
        close(out[0]);
        close(out[1]);
        g_stop = 0;
        _exit(backpack_main(2, (char *[]){ "backpack", "serve", NULL }));
    }
    close(out[1]);
    size_t n = 0;
    for (ssize_t k; n < sizeof text - 1 && (k = read(out[0], text + n, sizeof text - 1 - n)) > 0; ) n += (size_t)k;
    text[n] = 0;
    close(out[0]);
    CHECK(waitpid(pid, &st, 0) == pid && WIFEXITED(st) && !WEXITSTATUS(st), "it ends in order");
    CHECK(w->opens == 1 && w->closes == 1 && !running(), "the Wi-Fi is given back");
    CHECK(strstr(text, "status green|Waiting|Best on Wi-Fi channel 1\n") && strstr(text, "listens 1\n") && strstr(text, "wifi 2437\n"), text);
    CHECK(strstr(text, "heard 3\n") && strstr(text, "head waits\n") && strstr(text, "link unknown\n"), "what it knows");
    const char *first = strstr(text, "channel 5658 R1 0\n");
    CHECK(first && strstr(first + 1, "channel 5658 R1 0\n"), "a channel each time, as the radio says it");
    CHECK(strstr(text, "record 1 3 0\n"), "a recording with its delay");
    const char *none = strstr(text, "arm none\n"), *off = strstr(text, "arm 0 1 ");
    const char *up = off ? strstr(off, "arm 1 2 ") : NULL;
    CHECK(none && off > none && up, "what the flight controller says of arming");
    const long long off_at = off ? atoll(off + 8) : 0, up_at = up ? atoll(up + 8) : 0;
    CHECK(off_at >= 1016000 && off_at < 1017000 && up_at >= 1018000 && up_at < 1019000, "and when, by the clock");
    CHECK(!strstr(off + 1, "\narm 0 1 "), "once: its time does not change");
    CHECK(strstr(file(conf), "band=E") && !strstr(text, "test phrase"), "analog's files stay, and no phrase is told");
    CHECK(!strstr(file(g_log), "test phrase"), "nor in the log");
}

int main(int argc, char **argv) {
    if (argc < 2 || chdir(argv[1])) return 2;
    w = mmap(NULL, sizeof *w, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    if (w == MAP_FAILED || mkdir("backpack", 0755) || mkdir(TG_PATH_ANALOG_DIR, 0755)) return 2;
    setenv("TG_RUN_DIR", "backpack", 1);
    setenv("TG_CONFIG_FILE", "backpack.conf", 1);
    setenv("TG_DATA_DIR", ".", 1);
    app_paths();
    air_start(g_run);
    dji("linked=0\narmed=0\nlost=0");
    listening_run();
    on_again();
    radio_starts();
    telemetry();
    silence();
    unwanted();
    beside();
    beside_an_aircraft();
    calls_only();
    trouble();
    only_listens();
    bench_sends();
    growing_pauses();
    armed_after_a_pause();
    again_beside();
    stuck();
    channel();
    rec_delay();
    keeping();
    craft_names();
    start_mark();
    power_on();
    served();
    return failed;
}
