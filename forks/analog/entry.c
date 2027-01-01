/*
 * entry — what a press on ANALOG in Select Aircraft does.
 *
 * The press itself (aircraft_switch.c) only writes two files in the analog
 * dir: analog-enter ("the user chose ANALOG", ignored when older than 5 s)
 * and menu.cmd. A late thread here consumes them and decides, per the
 * plan's entry table:
 *
 *   an armed O4 aircraft   nothing (refused, logged)
 *   already analog         the channel list, through the menu's launch
 *                          request, exactly as a tap starts an app
 *   a channel remembered   tune it at once: one set-mode line, no UI
 *   nothing remembered     open the channel matrix right away (no forced scan)
 *
 * The analog radio is a separate process (view/service.c): everything here is
 * its command files, the same protocol channels.c shows (see that file for the
 * formats). It runs only while analog is wanted, so the same thread starts it:
 * when there is a command and no service, when the last session was analog,
 * and when a service was killed and left the radio to be put back.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <fcntl.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#include "files_lock.h"
#include "now_dir.h"
#include "view/step.h"
#include "tg.h"
#include "tg_analog_contract.h"
#include "tg_request.h"
#include "tg_status.h"
#include "entry.h"
#include "power_watch.h"
#include "record.h"
#include "radio_between.h"
#include "radio_rec.h"
#include "radio_say.h"
#include "recorder_end.h"
#include "view/radio_unhang.h"
#include "see_through.h"
#include "stock_ui.h"

#define ENTER_FRESH_MS 5000
#define POLL_MS 250
#define START_AFTER_S 5
/* Analog that was on last waits this long past START_AFTER_S for the UI to have its aircraft type
 * (stock_ui_type_known): taken before it asked, the radio leaves the UI without one, and OK opens no menu.
 * stock_ui.c then gives it the last one; goggles that never had an aircraft have none, and get their first by this wait. */
#define TYPE_WAIT_S 15

/* 1: take the radio now, after `waited` rounds past START_AFTER_S */
static int resume_due(int waited, int type_known)
{
    return type_known || waited >= TYPE_WAIT_S * 1000 / POLL_MS;
}

/* Standard 5.8 GHz band letters (channels.c has the full table). */
static const char *const BANDS[11] = { "A","B","E","F","R","L","D","U","O","H","X" };

/* ---- the decision, over the files' contents (host-tested) --------------- */

typedef enum { E_NOTHING = 0, E_TUNE, E_LIST } entry_act_t;

typedef struct { int mode, locked, band, channel, freq, scan_bands; } econf_t;

static const char *kv_find(const char *text, const char *key)
{
    size_t n = strlen(key);
    for (const char *p = text; p && *p; ) {
        const char *eol = strchr(p, '\n');
        size_t len = eol ? (size_t)(eol - p) : strlen(p);
        if (len > n && !memcmp(p, key, n) && p[n] == '=') return p + n + 1;
        p = eol ? eol + 1 : NULL;
    }
    return NULL;
}

static int kv_int(const char *text, const char *key, int dflt)
{
    const char *v = kv_find(text, key);
    return v ? atoi(v) : dflt;
}

static void conf_load(econf_t *c, const char *text)
{
    memset(c, 0, sizeof *c);
    c->band = -1;
    const char *b = kv_find(text, "band");
    if (b) for (int i = 0; i < 11; i++) if (BANDS[i][0] == *b) { c->band = i; break; }
    c->mode = kv_int(text, "mode", 0);
    c->locked = kv_int(text, "locked", 0);
    c->channel = kv_int(text, "channel", 0);
    c->freq = kv_int(text, "freq_mhz", 0);
    c->scan_bands = kv_int(text, "scan_bands", 0);
    if (c->channel < 0 || c->channel > 7) c->channel = 0;
    if (c->band < 0) c->band = 4;   /* R */
}

/* The tune command for the remembered channel (ch on the wire is 1-based). */
static void tune_cmd(char *out, size_t n, const econf_t *c)
{
    snprintf(out, n, "set-mode analog band %s ch %d freq %d",
             BANDS[c->band], c->channel + 1, c->freq);
}

/* An armed O4 aircraft first. "Already analog" is conf_text()'s mode: the radio's status has
 * no mode key, so
 * that is the UI's own record of what it switched. A remembered
 * channel on a digital conf is tuned at once. */
static entry_act_t decide(const char *conf, int flying, long enter_age_ms)
{
    if (enter_age_ms < 0 || enter_age_ms > ENTER_FRESH_MS) return E_NOTHING;
    if (flying) return E_NOTHING;
    econf_t c;
    conf_load(&c, conf);
    if (c.mode) return E_LIST;
    if (c.locked) return E_TUNE;
    return E_LIST;
}

/* What the service is needed for, when none runs. `last`: the last command
 * waiting (or ""), `ours`: a service took the radio in this boot and is gone. */
typedef enum { S_NOTHING = 0, S_START, S_DROP, S_RESUME } service_act_t;

static service_act_t decide_service(const char *last, int ours, int flying, const char *conf)
{
    if (ours && flying) return last[0] ? S_DROP : S_NOTHING;        /* a load failed and an aircraft has the radio: later */
    econf_t c;
    conf_load(&c, conf);
    if (!strncmp(last, "set-mode digital", 16) && !ours) return S_DROP;   /* it is digital */
    if (last[0]) return S_START;
    if (!ours) return S_NOTHING;
    return c.mode && c.locked ? S_RESUME : S_START;   /* without a command it puts the radio back */
}

/* The service will want the screen: for a picture, or a search that ends in one. Not to put the radio back */
static int wants_screen(service_act_t act, const char *last)
{
    return act == S_RESUME || (act == S_START && last[0] && strncmp(last, "set-mode digital", 16));
}

static void last_line(const char *text, char *out, size_t n)
{
    out[0] = 0;
    for (const char *p = text; p && *p; ) {
        const char *eol = strchr(p, '\n');
        size_t len = eol ? (size_t)(eol - p) : strlen(p);
        if (len) snprintf(out, n, "%.*s", (int)len, p);
        p = eol ? eol + 1 : NULL;
    }
}

static int home_line(char *out, size_t n, const char *self, const char *tone, const char *value, const char *detail,
                     const char *shortv)
{
    const int k = snprintf(out, n, "%stone=%s\nvalue=%s\ndetail=%s\nshort=%s\npill=picture %s -\n", self, tone, value, detail,
                           shortv, tone);
    return k > 0 && (size_t)k < n ? k : -1;
}

/* Home's row and card, the LIVE footer and the pill (mod.json home, tg_status.h), from what the worker reads anyway.
 * self: the writer's lines (tg_status_self); running: the service holds its lock; coming: analog was on last and
 * the service is not up yet; failed: the service this UI saw gave up. */
static int home_text(char *out, size_t n, const char *self, const char *conf, const char *status, int running, int coming,
                     int flying, int failed)
{
    static const char *const tones[] = { "grey", "green", "amber", "red", "blue" };
    enum { GREY, GREEN, AMBER, RED, BLUE };
    econf_t c;
    conf_load(&c, conf);
    char chan[40], tuned[40], name[8], detail[48];
    if (c.freq) snprintf(chan, sizeof chan, "%s%d  \xc2\xb7  %d MHz", BANDS[c.band], c.channel + 1, c.freq);
    else snprintf(chan, sizeof chan, "No channel yet");
    snprintf(name, sizeof name, "%s%d", BANDS[c.band], c.channel + 1);
    const char *ch = kv_find(status, "channel");
    const int mhz = kv_int(status, "freq_mhz", 0);
    if (ch && mhz) {
        snprintf(name, sizeof name, "%.*s", (int)strcspn(ch, "\n"), ch);
        snprintf(tuned, sizeof tuned, "%s  \xc2\xb7  %d MHz", name, mhz);
    } else snprintf(tuned, sizeof tuned, "%s", chan);
    int tone = GREY;
    const char *value = "Off", *shortv = "Off";
    snprintf(detail, sizeof detail, "%s", flying ? "O4 armed" : chan);
    if (running && !strncmp(status, "state=parked\n", 13)) {
        return home_line(out, n, self, tones[BLUE], "Radio parked", tuned, "Parked");
    }
    if (!running && !coming) {
        if (failed) { tone = RED; value = "Failed"; shortv = "Failed"; snprintf(detail, sizeof detail, "Back to O4"); }
    } else if (!running || !strncmp(status, "state=starting\n", 15)) {
        tone = AMBER; value = "Starting\xe2\x80\xa6"; shortv = "Starting";
        snprintf(detail, sizeof detail, "%s", chan);
    } else if (!strncmp(status, "state=searching\n", 16)) {
        tone = AMBER; value = "Searching"; shortv = "Search";
        snprintf(detail, sizeof detail, "%s", c.scan_bands ? "Common bands" : "All channels");
    } else if (!strncmp(status, "state=live\n", 11)) {
        tone = AMBER; value = "Live Spectrum"; shortv = "Live";
        snprintf(detail, sizeof detail, "%s", c.scan_bands ? "Common bands" : "All channels");
    } else if (!strncmp(status, "state=searched\n", 15)) {
        tone = BLUE; value = "Pick a channel"; shortv = "Pick";
        snprintf(detail, sizeof detail, "Search done");
    } else if (!strncmp(status, "state=paused\n", 13)) {
        tone = BLUE; value = chan; shortv = name;
        snprintf(detail, sizeof detail, "Paused");
    } else if (!strncmp(status, "state=viewing\n", 14)) {
        value = tuned; shortv = name;
        if (kv_int(status, "video", 1)) {
            const char *std = kv_find(status, "standard");
            tone = GREEN;
            snprintf(detail, sizeof detail, "%.*s  \xc2\xb7  %d dB", std ? (int)strcspn(std, "\n") : 0, std ? std : "",
                     kv_int(status, "signal_db", 0));
        } else {
            tone = AMBER;
            snprintf(detail, sizeof detail, "No video");
        }
    } else {
        tone = AMBER; value = "Stopping\xe2\x80\xa6"; shortv = "Stopping";
        snprintf(detail, sizeof detail, "Back to O4");
    }
    return home_line(out, n, self, tones[tone], value, detail, shortv);
}

/* ---- the file side ------------------------------------------------------- */

static long read_file(const char *path, char *buf, size_t n)
{
    int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return -1;
    ssize_t r = read(fd, buf, n - 1);
    close(fd);
    if (r < 0) return -1;
    buf[r] = 0;
    return r;
}

static const tg_host *H;

static void conf_spare_said(const char *path)
{
    char copy[512];
    if (conf_spare(path, copy, sizeof copy) && H) TG_LOG(H, TG_WARN, "%s was damaged, a copy is in %s", path, copy);
}

/* radio_conf_set(), but it outlasts a power cut. Under the lock, after conf_mend() */
static int conf_set_all(const char *path, const char *const (*kv)[2], int n)
{
    char old[8192] = "", out[8704];
    if (radio_read(path, old, sizeof old) < 0 && !files_missing(path)) return -1;
    const long len = radio_conf_merge(out, sizeof out, old, kv, n);
    return len < 0 ? -1 : conf_replace(path, out, (size_t)len);
}

/* The menu's launch request (core.menu, tg_request.h): "<mod> [args…]", picked up by the
 * UI's launch thread within ~100 ms. One file per request, published by rename. */
static int launch_app(const char *prefix, const char *args)
{
    char line[128], path[TG_REQUEST_PATH];
    int len = snprintf(line, sizeof line, "analog%s%s\n", args ? " " : "", args ? args : "");
    return len > 0 && (size_t)len < sizeof line && tg_request_put(prefix, "analog", line, (size_t)len, path, sizeof path) == 0 ? 0 : -1;
}

static int64_t wall_ms(void)
{
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    return (int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}

static char g_dir[96], g_cmd[192], g_conf[192], g_status[192];
static char g_enter[192], g_menu[192], g_launch[192], g_leave[192];
static char g_flying[192], g_rec[192], g_rec_taken[200];
static int g_save_due;          /* conf_save_step() */
static char g_lock[192], g_radio[192], g_view[300], g_hook[300], g_out[300], g_home[300];

/* analog.conf, and before it whether Analog is on (mode_now.h): the first line of a key counts */
static void conf_text(char *out, size_t size)
{
    const int n = snprintf(out, size, "mode=%d\n", files_is_on(g_conf));
    if (read_file(g_conf, out + n, size - (size_t)n) < 0) out[n] = 0;
}

/* On or off. This is the newer word: no channel is saved after it */
static int set_mode(int analog)
{
    g_save_due = 0;
    return files_mode(g_conf, analog);
}

/* One consumed press. Returns 0 on a clean decision, -1 when nothing should
 * happen (the files are consumed either way: a press is a press). */
static int entry_step(void)
{
    static char menu[64], conf[8192];
    long n;
    int fd = open(g_menu, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return 1;                       /* no press pending */
    n = read(fd, menu, sizeof menu - 1);
    close(fd);
    menu[n > 0 ? n : 0] = 0;

    /* the age first: the flag is consumed together with the command below */
    struct stat st;
    long age = stat(g_enter, &st) == 0 ? (long)(wall_ms() - (int64_t)st.st_mtime * 1000) : -1;
    unlink(g_menu);
    unlink(g_enter);

    conf_text(conf, sizeof conf);
    const int flying = stock_ui_flying();
    econf_t c;
    conf_load(&c, conf);
    char line[64];
    switch (decide(conf, flying, age)) {
    case E_NOTHING:
        if (age >= 0 && age <= ENTER_FRESH_MS && flying)
            TG_LOG(H, TG_INFO, "entry refused: armed");
        else
            TG_LOG(H, TG_INFO, "entry ignored: analog-enter %s",
                   age >= 0 ? "stale" : "missing");
        return -1;
    case E_TUNE:
        tune_cmd(line, sizeof line, &c);
        if (cmd_append(g_cmd, line) == 0 && set_mode(1) == 0) {
            TG_LOG(H, TG_INFO, "entry: tuned %s%d %d MHz at once",
                   BANDS[c.band], c.channel + 1, c.freq);
            return 0;
        }
        TG_LOG(H, TG_WARN, "entry: the tune command could not be written");
        return -1;
    case E_LIST:
        if (launch_app(g_launch, NULL) == 0) {
            TG_LOG(H, TG_INFO, "entry: %s, the channel list", c.mode ? "already analog" : "first entry");
            return 0;
        }
        TG_LOG(H, TG_WARN, "entry: the launch request could not be written");
        return -1;
    }
    return -1;
}

/* An aircraft was chosen in Select Aircraft while analog ran: the radio goes
 * digital (the marker is written by the press hook). Unconditional on
 * purpose — a digital radio treats the command as a no-op, and the conf
 * refresh keeps the UI's own record straight. */
static int service_runs(void);
static int status_changed(const char *path, const struct stat *before);

/* Somebody takes the picture away. It leaves the screen at once; DJI's firmware then needs some 3 s more, and only after them does the service
 * let go of its lock. The recording ends before the picture, else those seconds are in it */
enum { STAYS, LEAVES, COMES_BACK };     /* COMES_BACK: chosen again meanwhile. Until the service says something new it still ends */
static int g_leaving;
static struct stat g_leaving_st;
static void leave_begin(void)
{
    if (g_leaving != LEAVES && service_runs()) record_end(RECORDER_END_MS);
    g_leaving = LEAVES;
}

static void leave_step(void)
{
    if (!service_runs() || (g_leaving == COMES_BACK && status_changed(g_status, &g_leaving_st))) g_leaving = STAYS;
    if (access(g_leave, F_OK) != 0) return;
    unlink(g_leave);
    leave_begin();
    if (cmd_append(g_cmd, "set-mode digital") == 0 && set_mode(0) == 0)
        TG_LOG(H, TG_INFO, "an aircraft was chosen: the radio goes digital");
    else
        TG_LOG(H, TG_WARN, "the leave command could not be written");
}

static int service_runs(void)
{
    int fd = open(g_lock, O_RDWR | O_CLOEXEC);
    if (fd < 0) return 0;
    int held = flock(fd, LOCK_SH | LOCK_NB) != 0;
    close(fd);
    return held;
}

/* ---- with the home screen: its request decides (radio_obey.h) ---- */
#define RADIO_ME "analog"
static int g_managed;

/* "R5" and 5806 as the conf and the service want them; 0 when it is not one of our channels */
static int want_channel(const radio_want *w, econf_t *c)
{
    memset(c, 0, sizeof *c);
    c->band = -1;
    for (int i = 0; i < 11; i++) if (BANDS[i][0] == w->channel[0]) c->band = i;
    c->channel = w->channel[1] - '1';
    c->freq = w->mhz;
    return c->band >= 0 && c->channel >= 0 && c->channel <= 7 && !w->channel[2] && c->freq >= 5470 && c->freq <= 5969;
}

/* The home screen is told what is on the picture: run/radio/status (radio_say.h) */
static radio_say g_say;
#define SAY_PATH RADIO_ROOT "/" SAY_FILE
#define SAY_OLD_MS 6000         /* the viewer writes every second; the service takes 6 s for a hang too */

static int64_t up_ms(void)      /* unlike wall_ms() it does not jump when the goggles learn the time */
{
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}

static void conf_now(econf_t *c)
{
    static char conf[8192];
    conf_text(conf, sizeof conf);
    conf_load(c, conf);
}

static void said(int r)         /* once, until it works again */
{
    static int failed;
    if (r != 0 && !failed) TG_LOG(H, TG_WARN, "%s cannot be changed: %s", SAY_PATH, strerror(errno));
    failed = r != 0;
}

/* Starts in a row without a picture or a search (service_step) */
static int g_starts;

enum { WANT_SENT = 0, WANT_LATER = -1 /* a file is busy or cannot be written */, WANT_NEVER = -2 };
static int g_unsaved;           /* a picture was asked for, and the conf could not say so */
static econf_t g_to_save, g_saved_was;    /* and what the conf said when it was sent */
static int g_unnoted;           /* only the conf can tell whether somebody chose after the home screen */
/* The channel that was sent, once the service has taken the command: the storage may take a while and has the lock for so long, and the
 * picture does not wait for it. Nor does the service's look at an armed aircraft (flying_step) */
static void conf_save_step(void)
{
    char channel[8], freq[16], note[256];
    const econf_t c = g_to_save;
    if (!g_save_due || !files_missing(g_cmd)) return;
    snprintf(channel, sizeof channel, "%d", c.channel);
    snprintf(freq, sizeof freq, "%d", c.freq);
    const char *const kv[][2] = { { "band", BANDS[c.band] }, { "channel", channel },
                                  { "freq_mhz", freq }, { "locked", "1" } };
    conf_spare_said(g_conf);
    const int lock = files_lock(g_conf);
    if (lock < 0) return;                       /* in the next round */
    g_save_due = 0;
    /* A newer choice of the list, the quick bar or the Backpack stays: it has emptied the note, or there is another channel in the conf */
    files_now(g_conf, HOME_NOW_FILE, note, sizeof note);
    econf_t is;
    conf_now(&is);
    const int newer = (!g_unnoted && !home_was_last(note)) || is.band != g_saved_was.band || is.channel != g_saved_was.channel || is.freq != g_saved_was.freq;
    const int clear = conf_mode_clear(g_conf, 0) >= 0;
    g_unsaved = conf_mend(g_conf) != 0 || (!newer && conf_set_all(g_conf, kv, 4) != 0) || !clear || !files_is_on(g_conf);     /* a full storage: the command has all that the service needs */
    if (!g_unsaved) home_not_last(note);
    close(lock);
    if (g_unsaved) TG_LOG(H, TG_WARN, "the channel could not be saved");
}

static int want_start(const radio_want *w, const econf_t *is)
{
    econf_t c;
    char line[64];
    if (stock_ui_flying()) return WANT_NEVER;
    if (!strcmp(w->channel, RADIO_SCAN)) {      /* view/scan.c writes the levels */
        if (is->mode && set_mode(0) != 0) TG_LOG(H, TG_WARN, "the mode could not be saved");
        g_unsaved = g_save_due = 0;
        return cmd_append(g_cmd, "search live common") == 0 ? WANT_SENT : WANT_LATER;
    }
    if (!want_channel(w, &c)) return WANT_NEVER;
    /* in memory, so before the command: whatever dies from here on, the next UI knows that it is on */
    const int lock = files_lock(g_conf);
    if (lock < 0) return WANT_LATER;
    if (files_on_locked(g_conf, 1) != 0) TG_LOG(H, TG_WARN, "the mode could not be saved");
    close(lock);
    tune_cmd(line, sizeof line, &c);
    const int sent = cmd_append_by(g_cmd, line, 1);
    if (sent < 0) return WANT_LATER;
    g_unnoted = sent;
    g_to_save = c;
    g_saved_was = *is;
    if (!sent) conf_now(&g_saved_was);          /* what the Backpack saved while we waited for the lock is older than this choice */
    g_save_due = g_unsaved = 1;
    return WANT_SENT;
}

/* The channel of the picture that is on, in MHz; 0: none is */
static int picture_mhz(void)
{
    static char text[4096];
    if (read_file(g_status, text, sizeof text) <= 0 || !kv_find(text, "channel")) return 0;
    return kv_int(text, "freq_mhz", 0);
}

/* The home screen shows it at once instead of waiting for a receiver that does not come */
static void home_why(const char *text)
{
    if (radio_why_say(RADIO_ME, text) != 0) TG_LOG(H, TG_WARN, "the home screen cannot be told: %s", text);
}

/* A tune or a search from the channel list while the home screen has not chosen Analog */
static void past_home(void)
{
    TG_LOG(H, TG_WARN, "not started: the home screen has not chosen Analog");
    stock_ui_refuse_later("Start Analog " ANALOG_HOME);
}

static int asked_for_analog(void)
{
    static char text[65536];
    char last[96];
    last_line(read_file(g_cmd, text, sizeof text) > 0 ? text : "", last, sizeof last);
    return last[0] && strncmp(last, "set-mode digital", 16);
}

/* A change that cannot be made: the picture goes on with its channel, and nobody tries again behind the pilot's back. Home goes back to it.
 * 1: so it is */
enum { CHANGE_MS = 2000 };      /* so long a file may be busy, or the storage full */
static int g_refused;
static int refuse_change(const radio_want *w, int r)
{
    static unsigned seq;
    static int64_t since;
    if (seq != w->seq) { seq = w->seq; since = up_ms(); }
    if (r == WANT_LATER && up_ms() - since < CHANGE_MS) return 0;
    g_refused = 1;
    const char *const why = r == WANT_LATER ? "Storage error" : stock_ui_flying() ? "Drone armed" : "Analog does not have this channel";
    TG_LOG(H, TG_WARN, "%s %d MHz refused, the picture stays: %s", w->channel, w->mhz, why);
    if (radio_refuse_say(RADIO_ME, why) != 0) TG_LOG(H, TG_WARN, "the home screen cannot be told: %s", why);
    return 1;
}

static void obey_start(radio_obey *o, const radio_want *w, const econf_t *c, int changes)
{
    static unsigned told;
    const int on = changes ? picture_mhz() : 0, back = g_refused && on && on == w->mhz;
    said(radio_say_forget(&g_say, SAY_PATH, RADIO_ME, up_ms()));        /* Home has taken it away: said anew, also for a channel that stays */
    g_refused = 0;
    if (back) return;           /* nothing was changed */
    const int r = want_start(w, c);
    if (on && r != WANT_SENT && refuse_change(w, r)) return;
    g_starts = 0;                               /* somebody asks: earlier failures don't count */
    if (r == WANT_LATER) o->served = w->seq - 1;        /* again in the next round, while it is wanted */
    if (r == WANT_LATER && told == w->seq) return;
    told = w->seq;
    if (r == WANT_SENT) TG_LOG(H, TG_INFO, "the home screen chose Analog, %s %d MHz", w->channel, w->mhz);
    else TG_LOG(H, TG_WARN, "%s %d MHz %s", w->channel, w->mhz, r == WANT_LATER ? "waits: the command or the conf cannot be written"
                                                                 : "not started: an aircraft is armed, or it is no channel of ours");
    if (r == WANT_NEVER) home_why(stock_ui_flying() ? "Not available: drone armed" : "Analog does not have this channel");
}

static void obey_step(void)
{
    static radio_obey o;
    static int was_mine;
    const radio_want w = radio_wanted_now();
    const int mine = !strcmp(w.source, RADIO_ME), runs = service_runs();
    econf_t c;
    conf_now(&c);
    /* Still "on" would start it again: also a reason to stop */
    switch (radio_obey_step(&o, &w, RADIO_ME, runs || (!mine && c.mode), up_ms())) {
    case RADIO_DO_START:
    case RADIO_DO_CHANGE:                       /* the service takes the last command, with the radio it has */
        obey_start(&o, &w, &c, runs);
        if (g_leaving == LEAVES) {
            g_leaving = COMES_BACK;
            if (stat(g_status, &g_leaving_st) != 0) memset(&g_leaving_st, 0, sizeof g_leaving_st);
        }
        break;
    case RADIO_DO_STOP:
        if (!runs && !was_mine && asked_for_analog()) past_home();
        else TG_LOG(H, TG_INFO, "the home screen wants the radio back");
        said(radio_say_forget(&g_say, SAY_PATH, RADIO_ME, up_ms()));
        leave_begin();
        if (cmd_append(g_cmd, "set-mode digital") != 0) {
            /* The service takes the file away once it has read it, so each command needs a new page: a full storage may have none.
             * SIGTERM needs none, and it ends the same way: the picture, then DJI's firmware */
            const int asked = runs && radio_end_holder(g_lock, "analog_view") == 0;
            TG_LOG(H, TG_WARN, "the stop command could not be written%s", asked ? ": its service was asked to end" : "");
        }
        if (set_mode(0) != 0) TG_LOG(H, TG_WARN, "the mode could not be saved");
        break;
    default:
        break;
    }
    was_mine = mine;
}

/* As the menu starts an app: not our child, its own session, and without our
 * preloads. Its messages go to a file that starts anew with it; O_APPEND so that no writer's own offset can overwrite. */
static void service_start(void)
{
    extern char **environ;
    static char *env[256];
    int n = 0;
    for (int i = 0; environ[i] && n < 255; i++)
        if (strncmp(environ[i], "LD_PRELOAD=", 11) &&
            (strncmp(environ[i], "TG_", 3) || !strncmp(environ[i], "TG_CURRENT_DIR=", 15))) env[n++] = environ[i];
    env[n] = NULL;
    char *argv[] = { g_view, (char *)"serve", g_hook, NULL };
    pid_t pid = fork();
    if (pid == 0) {
        if (fork() != 0) _exit(0);
        setsid();
        int nul = open("/dev/null", O_RDWR), out = open(g_out, O_WRONLY | O_CREAT | O_APPEND, 0644);
        if (nul >= 0) dup2(nul, 0);
        if (out < 0) out = nul;
        if (out >= 0) { dup2(out, 1); dup2(out, 2); }
        for (int fd = 3; fd < 1024; fd++) close(fd);   /* the UI's devices */
        execve(g_view, argv, env);
        _exit(127);
    }
    if (pid > 0) waitpid(pid, NULL, 0);
}

/* The camera view stays on: the command goes, and a radio still ours goes back to stock (that needs no screen) */
static void refuse_start(const char *last, int ours)
{
    static char text[65536];
    char now[96];
    g_save_due = 0;
    conf_spare_said(g_conf);
    const int lock = files_lock(g_cmd);
    if (lock < 0) return;
    last_line(read_file(g_cmd, text, sizeof text) > 0 ? text : "", now, sizeof now);
    if (!strcmp(now, last)) unlink(g_cmd);              /* else there is a newer one */
    if (files_missing(g_cmd)) files_mode_locked(g_conf, 0);
    close(lock);
    if (ours && cmd_append(g_cmd, "set-mode digital") != 0) TG_LOG(H, TG_WARN, "the radio could not be sent back to digital");
    home_why("Close the camera view first (double tap)");
    stock_ui_refuse_later(g_managed ? "Close the camera view (double tap), then start Analog again " ANALOG_HOME
                                    : "Close the camera view (double tap), then select Analog again");
}

/* Starts in a row without a picture or a search: something kills it at once, and the rest is left to a power cycle */
#define STARTS_MAX 20
static int works(const char *status)
{
    return !strncmp(status, "state=viewing\n", 14) || !strncmp(status, "state=searched\n", 15)
        || !strncmp(status, "state=live\n", 11) || !strncmp(status, "state=parked\n", 13);
}

static int status_changed(const char *path, const struct stat *before)
{
    struct stat now;
    if (stat(path, &now) != 0) return 0;
    return now.st_ino != before->st_ino || now.st_size != before->st_size ||
           now.st_mtim.tv_sec != before->st_mtim.tv_sec || now.st_mtim.tv_nsec != before->st_mtim.tv_nsec;
}

static int clean_exit_ack(const char *status, int changed)
{
    return changed && (works(status) || !strncmp(status, "state=digital\n", 14));
}

/* The service has given no sign of life for longer than any of its steps takes: said once, for the log. It is only ended when the
 * home screen wants the radio back (unhang_step) */
static void hung_step(int runs)
{
    static int said_it;
    char what[STEP_LEN];
    const int64_t age = runs ? step_age(what, sizeof what) : -1;
    if (age < STEP_LONG_MS) { said_it = 0; return; }
    if (said_it) return;
    said_it = 1;
    TG_LOG(H, TG_ERROR, "the radio's service gives no sign of life for %d s; the last was: %s", (int)(age / 1000), what);
}

/* Its last step was no load and no way back: nothing of the radio is half done */
static int loads_nothing(void)
{
    char what[STEP_LEN];
    return step_age(what, sizeof what) >= 0 && (!strcmp(what, "watching") || !strcmp(what, "waiting") || !strcmp(what, "ending") || !strcmp(what, "ended"));
}

/* The home screen wants the radio back, and the service hangs: ended (view/radio_unhang.h). service_step() starts the next one,
 * which ends a picture that was left behind and gives the radio back */
static void unhang_step(void)
{
    static radio_unhang u;
    const long pid = service_runs() ? radio_unhang_holder(g_lock, strrchr(g_view, '/') + 1) : 0;
    const int may = radio_is_unwanted(RADIO_ME) && !stock_ui_flying();
    const int did = radio_unhang_step(&u, pid, may, loads_nothing() ? RADIO_HANGS_SOON_MS : RADIO_HANGS_MS, POLL_MS, NULL);
    if (!did) return;
    TG_LOG(H, TG_ERROR, "the radio's service hangs: %s", did == RADIO_UNHANG_ASKED ? "asked to end" : did == RADIO_UNHANG_KILLED ? "killed"
                                                       : "it cannot be ended, only off and on helps");
    if (did == RADIO_UNHANG_ASKED && radio_unhang_say(RADIO_ME, "Analog hung and was ended") != 0) TG_LOG(H, TG_WARN, "the home screen cannot be told");
}

static void service_step(void)
{
    static char text[65536], conf[8192], status[512];
    static int quiet, have_st;
    static radio_gap gap, between;
    static struct stat started_st;
    char last[96], line[64];
    if (quiet > 0) { quiet--; return; }
    if (g_starts && !service_runs() && have_st && status_changed(g_status, &started_st) &&
        read_file(g_status, status, sizeof status) > 0 && clean_exit_ack(status, 1)) {
        g_starts = 0;
        have_st = 0;
    }
    int cmd = read_file(g_cmd, text, sizeof text) > 0;
    const int note = radio_note_kind(g_radio), ours = note != RADIO_NOTE_NONE;
    const int runs = service_runs();
    hung_step(runs);
    const radio_want w = radio_wanted_now();
    /* Not while a DJI aircraft is armed: after a failed load DJI's service may still run, and have it */
    int back = radio_give_back(&gap, &w, RADIO_ME, runs || cmd, note == RADIO_NOTE_OURS, stock_ui_flying(), up_ms());
    /* the radio rests for the next receiver (radio_between.h). A wish for a picture takes it from there */
    if (ours && !runs && !asked_for_analog()) {
        const int rests = radio_between_step(&between, RADIO_ME, stock_ui_flying(), up_ms());
        if (rests == RADIO_BETWEEN_KEEP) return;
        back |= rests == RADIO_BETWEEN_BACK;
    }
    if (!cmd && !ours) return;
    if (runs) {
        if (g_starts && read_file(g_status, status, sizeof status) > 0 && works(status)) {
            g_starts = 0;
            have_st = 0;
        }
        return;
    }
    if (!cmd && !back) return;                          /* the radio is kept for the home screen, which asks again */
    last_line(cmd ? text : "", last, sizeof last);
    conf_text(conf, sizeof conf);
    service_act_t act = decide_service(last, ours, stock_ui_flying(), conf);
    if (act == S_DROP) {
        const int lock = files_lock(g_cmd);
        if (lock < 0) return;
        char now[96];
        last_line(read_file(g_cmd, text, sizeof text) > 0 ? text : "", now, sizeof now);
        if (!strcmp(now, last)) unlink(g_cmd);          /* else there is a newer one */
        close(lock);
        return;
    }
    if (act == S_NOTHING) return;
    if (act == S_RESUME && g_managed) {         /* only the home screen starts it again, and that is a command */
        const int told = cmd_append(g_cmd, "set-mode digital") == 0;
        if (set_mode(0) != 0) TG_LOG(H, TG_WARN, "the mode could not be saved");
        if (told) return;
        act = S_START;          /* no page for the command: started without one, the service puts DJI's firmware back too */
    }
    if (g_managed && wants_screen(act, last) && !radio_is_wanted(RADIO_ME)) {   /* asked for past the home screen */
        past_home();
        if (cmd_append(g_cmd, "set-mode digital") != 0) TG_LOG(H, TG_WARN, "the command could not be replaced");
        return;
    }
    /* DJI's camera view has the planes the picture needs (see_through.c) */
    const int clear = wants_screen(act, last) ? see_through_clear() : SEE_THROUGH_GO;
    if (clear == SEE_THROUGH_WAIT) return;
    if (clear == SEE_THROUGH_REFUSE) {
        refuse_start(last, ours);
        return;
    }
    if (act == S_RESUME) {
        econf_t c;
        conf_load(&c, conf);
        tune_cmd(line, sizeof line, &c);
        TG_LOG(H, TG_WARN, "the radio's service was killed: starting it again");
        if (cmd_append(g_cmd, line) != 0) return;
    }
    if (++g_starts > STARTS_MAX) {
        if (g_starts == STARTS_MAX + 1) TG_LOG(H, TG_ERROR, "the radio's service does not stay; no more starts");
        home_why("The receiver ends as soon as it starts");
        return;
    }
    if (stat(g_status, &started_st) != 0) memset(&started_st, 0, sizeof started_st);
    have_st = 1;
    TG_LOG(H, TG_INFO, "starting the radio's service");
    service_start();
    quiet = 8;             /* 2 s: until it holds its lock */
}

/* What to tell the pilot about the picture; "" when there is one, when none is meant to be shown, or when Home says it: it
 * has its own line over the picture ("Searching on R6 5843 MHz", "Signal lost") */
static void no_signal(const char *status, char *out, size_t n)
{
    const char *ch = kv_find(status, "channel");
    out[0] = 0;
    if (g_managed || strncmp(status, "state=viewing\n", 14) || kv_int(status, "video", 1)) return;
    snprintf(out, n, "No video signal on %.*s (%d MHz). Check the video transmitter or select another channel in " ANALOG_PAGE,
             ch ? (int)strcspn(ch, "\n") : 0, ch ? ch : "", kv_int(status, "freq_mhz", 0));
}

/* Analog was on last: the UI starts as analog instead of looking for O4 until the service runs. Rounds
 * left, in case it never does. */
static int g_coming;

/* Another mod's request file, consumed; anything but "on" and "off" asks nothing */
static int rec_request(void)
{
    char v[8];
    /* taken before it is read: one that replaces it meanwhile is the next round's */
    if (rename(g_rec, g_rec_taken)) return REC_ASK_NONE;
    const long n = read_file(g_rec_taken, v, sizeof v);
    remove(g_rec_taken);        /* a directory too: it would stop the next one */
    return n == 2 && !memcmp(v, "on", 2) ? REC_ASK_START : n == 3 && !memcmp(v, "off", 3) ? REC_ASK_STOP : REC_ASK_NONE;
}

static int auto_rec(void)
{
    char v[8];
    return H->cfg_get(NULL, "auto_rec", v, sizeof v) > 0 && v[0] == '1';
}

static void stock_ui_step(void)
{
    char status[512], msg[STOCK_UI_MESSAGE] = "";
    int on = service_runs(), connecting = !on, have = 0, battery = 0;
    if (on) g_coming = 0;
    if (on && read_file(g_status, status, sizeof status) > 0) {
        if (!see_through_open()) no_signal(status, msg, sizeof msg);     /* not over DJI's cameras */
        connecting = !strncmp(status, "state=starting\n", 15);
        battery = kv_int(status, "hud_battery", 0);
        have = 1;
    }
    if (g_coming > 0) g_coming--;
    const int stays = on && g_leaving == STAYS;
    const char *const seen = stays && have ? status : NULL;
    if (stays) (void)record_home(1, seen);                  /* settled before a key can come, and let go after the last one */
    stock_ui_set(on || g_coming > 0, connecting, battery, msg);
    if (!stays) (void)record_home(0, NULL);
    record_request(rec_request());
    record_auto(stays && auto_rec() && !record_is_homes(), seen);      /* the home screen begins its own */
    record_step(stays, seen);
    power_watch_step(on, have ? status : "");
}

/* Record in the home screen's bar over the picture: a start or a stop by name, never a toggle, and kept until it is done */
static void home_record_step(void)
{
    static radio_rec r;
    if (record_is_homes()) return;          /* it asks itself */
    const int runs = record_runs();         /* asked for is always the other one */
    if (radio_rec_step(&r, RADIO_ME, service_runs() && g_leaving == STAYS, runs)) record_request(runs ? REC_ASK_STOP : REC_ASK_START);
}

static void home_step(void)
{
    static char conf[8192], status[512], last[TG_HOME_STATUS_MAX], self[64];
    static int seen, failed;
    char text[TG_HOME_STATUS_MAX];
    if (!*g_home) return;
    if (!*self) tg_status_self(self, sizeof self);
    const int running = service_runs();
    conf_text(conf, sizeof conf);
    if (read_file(g_status, status, sizeof status) < 0) status[0] = 0;
    if (running) { seen = 1; failed = 0; }
    else if (seen) { seen = 0; failed = !strncmp(status, "state=failed\n", 13); }
    if (home_text(text, sizeof text, self, conf, running ? status : "", running, g_coming > 0,
                  stock_ui_flying(), failed) < 0 || !strcmp(text, last)) return;
    if (tg_status_store(g_home, text) == 0) snprintf(last, sizeof last, "%s", text);
}

/* The same for our home screen. Only while analog is meant to be on (mode_now.h): on the way out the viewer's last
 * word stays until DJI's firmware is back, which takes a while */
static void say_step(void)
{
    static struct stat seen;
    static int64_t at;
    const int64_t now = up_ms();
    char status[512] = "";
    econf_t c;
    if (status_changed(g_status, &seen) && stat(g_status, &seen) == 0) at = now;
    conf_now(&c);
    if ((!c.mode && !(g_unsaved && radio_is_wanted(RADIO_ME))) || !service_runs() || now - at >= SAY_OLD_MS || read_file(g_status, status, sizeof status) < 0) status[0] = 0;
    said(radio_say_step(&g_say, SAY_PATH, RADIO_ME, status, now));
}

static int was_analog(econf_t *c)
{
    static char conf[8192];
    conf_text(conf, sizeof conf);
    conf_load(c, conf);
    return c->mode && c->locked && c->freq;
}

/* Commands from before this UI are stale unless a service still works on them;
 * a UI that starts again in the same power-on comes up analog again when that is how it was left. */
static void service_resume(void)
{
    char line[64];
    econf_t c;
    if (service_runs()) return;
    unlink(g_cmd);
    if (g_managed || !was_analog(&c)) return;
    tune_cmd(line, sizeof line, &c);
    if (cmd_append(g_cmd, line) == 0) TG_LOG(H, TG_INFO, "analog was on last: %s", line);
}

/* For the channel list and the service, which are other processes */
static void flying_step(void)
{
    static int was;
    const int now = stock_ui_flying();
    if (now == was) return;
    if (now) {
        const int fd = open(g_flying, O_WRONLY | O_CREAT | O_CLOEXEC, 0644);
        if (fd < 0) return;         /* again in the next round */
        close(fd);
    } else unlink(g_flying);
    TG_LOG(H, TG_INFO, "the O4 aircraft is %s", now ? "armed: analog is refused" : "disarmed");
    was = now;
}

/* An older Analog kept "on" in analog.conf, and starts by itself where it is installed: put to 0 once, not while a receiver runs from
 * it. What it left running in this power-on, or was killed, is on here too */
static void old_mode_step(void)
{
    static int done, known, warned, rounds;
    if (done || rounds++ % (10000 / POLL_MS)) return;
    const int says = conf_mode_clear(g_conf, 1), runs = service_runs();
    if (says == 0) { done = 1; return; }
    const int lock = files_lock(g_conf);
    if (lock < 0) { rounds = 0; return; }
    if (says == 1 && !known) known = (!runs && radio_note_kind(g_radio) == RADIO_NOTE_NONE) || files_on_locked(g_conf, 1) == 0;
    if (says == 1 && !runs) done = conf_mode_clear(g_conf, 0) == 1;
    const int err = errno;
    close(lock);
    if (done) TG_LOG(H, TG_INFO, "%s said that Analog is on: not any more", g_conf);
    else if (!runs && !warned) { warned = 1; TG_LOG(H, TG_WARN, "%s may say that Analog is on: %s", g_conf, strerror(err)); }
}

static void worker_round(void)
{
    old_mode_step();
    flying_step();
    leave_step();           /* with the home screen too: it sees the service end */
    if (g_managed) { obey_step(); unhang_step(); }
    else entry_step();
    service_step();
    conf_save_step();
    stock_ui_step();
    home_step();
    if (g_managed) { say_step(); home_record_step(); }
    see_through_step();
}

/* Has the home screen written its request since the last look? */
static int want_came(void)
{
    static struct stat was;
    struct stat st;
    if (stat(RADIO_ROOT "/" RADIO_WANT_FILE, &st) != 0) memset(&st, 0, sizeof st);
    const int came = st.st_ino != was.st_ino || st.st_mtim.tv_sec != was.st_mtim.tv_sec || st.st_mtim.tv_nsec != was.st_mtim.tv_nsec;
    was = st;
    return came;
}

/* Until the next round is due, or the home screen asks for something */
static void round_wait(void)
{
    static int watch = -1;
    if (!g_managed) { see_through_wait(POLL_MS); return; }
    if (watch < 0) watch = tg_request_watch(RADIO_ROOT "/" RADIO_WANT_FILE);        /* its directory may come later */
    see_through_wait_or(POLL_MS, watch, want_came);
}

static void *worker(void *arg)
{
    econf_t c;
    (void)arg;
    old_mode_step();
    const int resume = !g_managed && was_analog(&c);           /* with the home screen analog never starts by itself */
    if (resume) g_coming = (START_AFTER_S + TYPE_WAIT_S + 5) * 1000 / POLL_MS;
    if (g_managed) said(radio_say_clear(SAY_PATH, RADIO_ME));   /* from before this UI, or before the last power-off */
    /* The stock service starts the radio itself at this time; taking it away
     * in the middle only costs another start, but there is no hurry either. */
    for (int i = 0; i < START_AFTER_S * 4; i++) {
        stock_ui_step();    /* the service outlives a restart of the UI */
        flying_step();
        home_step();
        if (g_managed) say_step();
        see_through_step();
        see_through_wait(POLL_MS);
    }
    int waited = 0;
    for (; resume && !resume_due(waited, stock_ui_type_known()); waited++) {
        stock_ui_step();
        flying_step();
        home_step();
        see_through_step();
        see_through_wait(POLL_MS);
    }
    if (resume) {               /* the rounds it did not wait no longer hold the UI as analog */
        g_coming -= TYPE_WAIT_S * 1000 / POLL_MS - waited;
        if (g_coming < 0) g_coming = 0;
    }
    if (resume && !stock_ui_type_known()) TG_LOG(H, TG_WARN, "the UI has no aircraft type after %d s: analog takes the radio all the same", START_AFTER_S + TYPE_WAIT_S);
    else if (waited) TG_LOG(H, TG_INFO, "waited %d ms for the UI's aircraft type", waited * POLL_MS);
    service_resume();
    for (;;) {
        worker_round();
        round_wait();
    }
    return NULL;
}

static void entry_run_paths(const tg_host *host, const char *fallback)
{
    char run[200];
    const int have_run = host->path(TG_PATH_KIND_RUN, NULL, run, sizeof run) > 0;
    if (have_run) snprintf(g_home, sizeof g_home, "%s/" TG_HOME_STATUS, run);
    snprintf(g_out, sizeof g_out, "%s/" TG_SERVICE_LOG_FILE, have_run ? run : fallback);
}

/* Home, HDZero, Backpack and the services look for these in the analog dir, where they were before now_dir.h: links lead them to
 * where they are. `to` is what a link in the analog dir says, so the tests can have their own. A file that an older Analog left
 * is state of long ago, but for the note that the radio is ours: that one is carried over (Analog replaced without a restart).
 * With a full storage a link needs no block. 0, or how many are not there. */
static int links_make(const char *from, const char *to)
{
    static const char *const names[] = { "analog.cmd", "analog.status", "radio", FILES_FLYING, "files.lock", MODE_NOW_FILE, HOME_NOW_FILE };
    char link[256], want[256], is[256];
    int missing = 0;
    for (size_t i = 0; i < sizeof names / sizeof *names; i++) {
        snprintf(link, sizeof link, "%s/%s", from, names[i]);
        snprintf(want, sizeof want, "%s/%s", to, names[i]);
        const ssize_t n = readlink(link, is, sizeof is - 1);
        is[n > 0 ? n : 0] = 0;
        if (!strcmp(is, want)) continue;
        char note[128];
        const int ours = n < 0 && !strcmp(names[i], "radio") && read_file(link, note, sizeof note) > 0;
        unlink(link);
        if (symlink(want, link) != 0) missing++;
        else if (ours && access(link, F_OK) != 0) {
            const int fd = open(link, O_WRONLY | O_CREAT | O_CLOEXEC, 0644);       /* through the link: a rename would replace it */
            if (fd < 0 || write(fd, note, strlen(note)) != (ssize_t)strlen(note)) missing++;
            if (fd >= 0) close(fd);
        }
    }
    return missing;
}

int analog_entry_start(const tg_host *host)
{
    H = host;
    g_managed = radio_managed();
    snprintf(g_dir, sizeof g_dir, "%s", TG_PATH_ANALOG_DIR);
    mkdir(ANALOG_NOW_DIR, 0771);                        /* tgd makes it; without tgd, or with an older one, nobody has */
    snprintf(g_cmd, sizeof g_cmd, "%s/analog.cmd", ANALOG_NOW_DIR);
    snprintf(g_conf, sizeof g_conf, "%s/analog.conf", g_dir);
    snprintf(g_status, sizeof g_status, "%s/analog.status", ANALOG_NOW_DIR);
    snprintf(g_enter, sizeof g_enter, "%s/analog-enter", g_dir);
    snprintf(g_menu, sizeof g_menu, "%s/menu.cmd", g_dir);
    snprintf(g_leave, sizeof g_leave, "%s/analog-leave", g_dir);
    snprintf(g_launch, sizeof g_launch, "%s/%s", TG_PATH_RUN, TG_FILE_LAUNCH);
    snprintf(g_lock, sizeof g_lock, "%s/service.lock", g_dir);      /* view/service.h */
    snprintf(g_radio, sizeof g_radio, "%s/radio", ANALOG_NOW_DIR);
    entry_run_paths(H, g_dir);
    power_watch_start(H, ANALOG_NOW_DIR);               /* its request to the service: beside the command */
    char files[200];
    H->path(TG_PATH_KIND_FILES, NULL, files, sizeof files);
    if (TG_PATHS_VIEW_BIN[0] == '/') snprintf(g_view, sizeof g_view, "%s", TG_PATHS_VIEW_BIN);
    else snprintf(g_view, sizeof g_view, "%s/%s", files, TG_PATHS_VIEW_BIN);
    snprintf(g_hook, sizeof g_hook, "%s/assets/radio_hook.bin", files);
    snprintf(g_flying, sizeof g_flying, "%s/" FILES_FLYING, ANALOG_NOW_DIR);
    if (links_make(g_dir, ANALOG_NOW_DIR) != 0)
        TG_LOG(H, TG_ERROR, "%s: no link to %s: others cannot see whether Analog has the radio (%s)", g_dir, ANALOG_NOW_DIR, strerror(errno));
    see_through_share(ANALOG_NOW_DIR);
    unlink(g_flying);
    unlink(g_leave);      /* a marker from a UI that died unclaimed is stale */
    snprintf(g_rec, sizeof g_rec, "%s/" TG_RECORD_REQUEST_FILE, g_dir);
    snprintf(g_rec_taken, sizeof g_rec_taken, "%s.taken", g_rec);
    unlink(g_rec);        /* so is a request */
    pthread_t th;
    pthread_attr_t a;
    pthread_attr_init(&a);
    pthread_attr_setdetachstate(&a, PTHREAD_CREATE_DETACHED);
    int r = pthread_create(&th, &a, worker, NULL);
    pthread_attr_destroy(&a);
    return r == 0 ? 0 : -1;
}

#ifdef TG_ANALOG_TEST
/* The host test drives decide() and the formatting helpers directly. */
void test_no_signal(const char *status, char *out, size_t n) { no_signal(status, out, n); }
entry_act_t test_decide(const char *conf, int flying, long age) { return decide(conf, flying, age); }
service_act_t test_service(const char *cmds, int ours, int flying, const char *conf) { char l[96]; last_line(cmds, l, sizeof l); return decide_service(l, ours, flying, conf); }
int test_wants_screen(const char *cmds, int ours, const char *conf) { char l[96]; last_line(cmds, l, sizeof l); return wants_screen(decide_service(l, ours, 0, conf), l); }
int test_works(const char *status) { return works(status); }
int test_clean_exit_ack(const char *status, int changed) { return clean_exit_ack(status, changed); }
int test_set_mode(const char *path, int analog) { return files_mode(path, analog); }
void test_conf_text(const char *path, char *out, size_t n) { snprintf(g_conf, sizeof g_conf, "%s", path); conf_text(out, n); }
void test_tune_cmd(char *out, size_t n, const char *conf) { econf_t c; conf_load(&c, conf); tune_cmd(out, n, &c); }
int test_resume_due(int waited, int type_known) { return resume_due(waited, type_known); }
int test_home(char *out, size_t n, const char *conf, const char *status, int running, int coming, int flying, int failed) { return home_text(out, n, "pid=7\nstart=9\n", conf, status, running, coming, flying, failed); }
#endif
