/*
 * recorder.c: one recorder for all receivers (radio/recorder.h), inside DJI's UI.
 *
 * DJI's media service encodes what the display shows and writes the usual DJI_nnnn.MOV; only the ways to it ask for an aircraft.
 * While a receiver has said here that its picture is on, Record leads here: the button, the shortcut bar, and Home's own bar
 * (run/radio/record). Nobody said so: every key goes on to the next one, and nothing of DJI's is touched, so a receiver with a
 * recorder of its own, or a DJI aircraft, has it to itself.
 *
 * One worker does all of it. A key only leaves a note and wakes it, so DJI's UI never waits for the card or the service. Nothing
 * here is near the picture: a receiver shows it from a program of its own.
 *
 * Over a DJI aircraft's picture our panel (core.display, edge.h) shows DJI's recorder and presses its Record: nothing else is
 * done to it then (djis_step), and nothing at all before the first such panel.
 *
 * A start: DJI's recorder is given the panel for its source, and, with the panel locked to the camera, the camera's rate and every
 * refresh. What was DJI's is written down first (rec_owed.h) and given back once the recorder is idle. An end, by whom ever: the
 * files get their true times (rec_files.c). Whatever fails is said in run/radio/record.why, for Home.
 *
 * A recording of ours never runs on without its picture: also not when its start showed late or reported an error (late_step), nor
 * when DJI's UI crashed under it and the receiver does not come back (former_step). One that may be a DJI aircraft's, or another
 * receiver's, is never stopped: while DJI's link (dji.c) is not known, nothing is done.
 *
 * Built on the Analog mod's record.c (MacieGx, LeoArs06 and others), with OpenOFDM's times and patience, and Raven's way to look
 * whether a rate was taken.
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dlfcn.h>
#include <pthread.h>
#include <stdint.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <time.h>

#include "capture.h"
#include "rec_dji.h"
#include "rec_files.h"
#include "rec_owed.h"
#include "radio_rec.h"
#include "recorder.h"
#include "recorder_move.h"
#include "recorder_in.h"
#include "recorder_lock.h"

#define EXPORT __attribute__((visibility("default")))
#define FILE_WHY  RADIO_ROOT "/" RADIO_RECORD_WHY_FILE
#ifndef FILE_PANEL
#define FILE_PANEL "/tmp/tinkerglass-panel"             /* core.display's: a panel was asked for */
#endif
#define DJIS      "dji"
#define DIR_OWED  RADIO_ROOT "/data/home"
#define FILE_OWED DIR_OWED "/recorder.owed"
enum { BY_QUICK_BAR = 1, BY_MOTOR_UP = 4, BY_MOTOR_OFF = 5 };
enum {
    EVERY_MS = 250, FIND_TRIES = 240,   /* a minute: DJI's libraries are there from the start or not at all */
    SILENT_MS = 5000,                   /* the receiver's worker says nothing any more */
    BEGIN_MS = 4000,                    /* a start was taken; its state shows by then */
    HOLD_MS = 3500,                     /* no longer for the panel */
    START_MS = 4500,                    /* a start that has to wait is given up: Home waits 5 s for it (ui/dvr.c) */
    STOP_MS = 4500,                     /* a stop that is refused is tried so long */
    CLOSED_MS = 1000, TIMES_MS = 20000, /* idle so long: DJI is done with the file; no file until then: given up */
    TIMES_WAIT_MS = 2500,               /* a start waits so long for them */
    FORMER_MS = 30000,                  /* a UI that started again: so long until its recorder shows what runs */
    LATE_MS = 60000,                    /* a start that was given up can still show for so long */
    KEY_MS = 3000,                      /* DJI had Record: a start of its own shows by then */
    CARD_MS = 5000, CARD_TRIES = 24,    /* times that were cut off: looked for a card so often */
    TRIES = 3, PAUSE_MS = 10000,
    ROOM_MB = 100,                      /* less than that: it ended because the card is full */
};
enum { NOTHING = -1, STOP = 0, START = 1 };

static const tg_host *H;

/* Said by receivers and keys, taken by the worker. Never held while DJI or the card is asked */
static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_wake;
static struct { char me[24]; recorder_picture p; int64_t heard; int presses, asks, ask; } In;      /* asks: Record is the receiver's, it asks; ask: START, STOP */
static int g_on, g_runs;                /* atomic: a picture is on; DJI's recorder runs or is about to */
static int g_keys;                      /* atomic: and Record is ours */
static int64_t g_key;                   /* atomic: when DJI's UI got Record */

/* The worker's own */
static struct {
    char boot[64];
    recorder_picture p;                 /* .me points at `me` */
    char me[24];
    int asks;
    int want;                           /* NOTHING, STOP, START */
    int64_t since;                      /* the want's */
    int told;                           /* that a stop is refused */
    int64_t began;                      /* a start was taken, its state does not show yet */
    int ours, seen;                     /* the recording that runs was started here; it was RECORDING */
    rec_take take;
    int times;                          /* the take is over and its files wait for their times */
    int64_t idle;                       /* since when; 0: it is not */
    rec_owed owed;
    int64_t former;                     /* a UI before this one left a recording: looked for until then */
    int64_t late;                       /* since when a start of ours is given up that may still show; 0: none */
    int late_ends;                      /* nobody wants it any more */
    int cut;                            /* times that were cut off are looked for: so often yet */
    int64_t cut_at;
    int fails;
    int64_t pause;                      /* giving back is tried again then */
    unsigned served;                    /* run/radio/record */
    int said;                           /* run/radio/recording: 1 + on, 0: no file */
    int djis;                           /* the same, of DJI's own link */
} W;

static int64_t clock_ms(clockid_t c) {
    struct timespec t;
    clock_gettime(c, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

/* ---- what the receivers and the keys say ---- */
static int said(const recorder_picture *p, int asks) {
    if (!p->me || !p->me[0] || strlen(p->me) >= sizeof In.me) return -1;
    pthread_mutex_lock(&g_mu);
    const int mine = !strcmp(In.me, p->me);
    if (p->on || mine) {                /* the end of one that another has followed already is no news */
        if (!mine || !p->on) { In.presses = 0; In.ask = NOTHING; }
        In.asks = asks;
        snprintf(In.me, sizeof In.me, "%s", p->me);
        In.p = *p;
        In.heard = clock_ms(CLOCK_MONOTONIC);
        __atomic_store_n(&g_keys, p->on && !asks, __ATOMIC_RELEASE);
        if (__atomic_exchange_n(&g_on, p->on != 0, __ATOMIC_ACQ_REL) != (p->on != 0)) pthread_cond_signal(&g_wake);
    }
    pthread_mutex_unlock(&g_mu);
    return 0;
}

static int picture(const recorder_picture *p) { return said(p, 0); }
static int picture_asks(const recorder_picture *p) { return said(p, 1); }

static int ask(const char *me, int on) {
    pthread_mutex_lock(&g_mu);
    const int its = In.p.on && me && !strcmp(In.me, me);
    if (its) {
        In.ask = on ? START : STOP;
        __atomic_store_n(&g_runs, on != 0, __ATOMIC_RELEASE);      /* about to */
        pthread_cond_signal(&g_wake);
    }
    pthread_mutex_unlock(&g_mu);
    return its ? 0 : -1;
}

static int runs(void) { return __atomic_load_n(&g_runs, __ATOMIC_ACQUIRE); }

/* 1: it is ours */
static int press(int trigger, int long_press) {
    if (!__atomic_load_n(&g_keys, __ATOMIC_ACQUIRE)) { __atomic_store_n(&g_key, clock_ms(CLOCK_MONOTONIC), __ATOMIC_RELEASE); return 0; }
    if (long_press || trigger == BY_MOTOR_UP || trigger == BY_MOTOR_OFF) return 1;      /* photo or video; no aircraft of ours */
    pthread_mutex_lock(&g_mu);
    In.presses++;
    pthread_cond_signal(&g_wake);
    pthread_mutex_unlock(&g_mu);
    return 1;
}

/* ---- for Home ---- */
static void why_say(const char *why) {
    char text[200];
    TG_LOG(H, TG_WARN, "recording: %s", why);
    snprintf(text, sizeof text, "boot=%s\nsource=%s\nwhy=%s\n", W.boot, W.me, why);
    if (radio_text_store(FILE_WHY, text) != 0) TG_LOG(H, TG_WARN, "recording: Home cannot be told so");
}

static void recording_say(int on) {
    char text[200];
    if (W.said == 1 + on) return;
    snprintf(text, sizeof text, "boot=%s\nsource=%s\non=%d\nsince=%lld\n", W.boot, W.me, on, (long long)clock_ms(CLOCK_MONOTONIC));
    if (radio_text_store(RADIO_ROOT "/" RADIO_RECORDING_FILE, text) == 0) W.said = 1 + on;
}

/* What Home's bar asks for, once each: START, STOP or NOTHING. What was asked for before the picture came does not count */
static int home_asks(int first) {
    char text[200];
    const radio_record r = radio_record_parse(radio_read(RADIO_ROOT "/" RADIO_RECORD_FILE, text, sizeof text) > 0 ? text : "", W.boot);
    if (!r.source[0] || r.seq == W.served) return NOTHING;
    W.served = r.seq;
    return first || strcmp(r.source, W.me) != 0 ? NOTHING : r.on ? START : STOP;
}

/* ---- what is DJI's ---- */
static int owe(const rec_owed *o) {
    if (owed_store(FILE_OWED, W.boot, o) != 0) return -1;
    W.owed = *o;
    return 0;
}

/* The panel as the recorder's source. 0: it is, or DJI does not tell: then it is left to it. -1: not yet */
static int source_panel(void) {
    if (rec_dji_source() != REC_SOURCE_WIRELESS) return 0;
    rec_owed o = W.owed;
    o.source = 1;
    if (!W.owed.source && owe(&o) != 0) return -1;
    if (rec_dji_source_set(REC_SOURCE_PANEL) != 0) return -1;
    TG_LOG(H, TG_INFO, "recording: from the panel");
    return 0;
}

/* The camera's rate and every refresh, only together: at DJI's rate the file would run slow, at half the pictures it is DJI's
 * way anyhow. Returns the time between two refreshes, 0: every second one */
static double every_refresh(const recorder_picture *p) {
    const rec_rate ours = { p->num, p->den };
    rec_rate was;
    if (!p->num || !p->den || rec_dji_rate(&was) != 0) return 0;
    if (!rec_same(was, ours) || W.owed.rate.den) {
        rec_owed o = W.owed;
        if (!o.rate.den || !rec_same(was, o.ours)) o.rate = was;        /* else it is still ours of the recording before */
        o.ours = ours;
        o.every = 1;
        if (owe(&o) != 0) return 0;     /* not known by the next UI: not changed */
        if (rec_dji_rate_set(ours) != 0) { TG_LOG(H, TG_WARN, "recording: the rate %u/%u is not taken", ours.num, ours.den); return 0; }
    } else {
        rec_owed o = W.owed;
        o.every = 1;
        if (owe(&o) != 0) return 0;
    }
    const int r = capture_full(1);
    TG_LOG(H, r < 0 ? TG_WARN : TG_INFO, "recording: %s of the panel at %u/%u: %d", r < 0 ? "every second picture" : "every picture", p->num, p->den, r);
    return (double)p->den / p->num;     /* also at every second one: a whole number of them */
}

static int capture_back(void) {
    const int r = capture_full(0);
    if (r == CAPTURE_UNKNOWN) TG_LOG(H, TG_WARN, "recording: DJI's capture is not the one we know, left alone");
    return r == CAPTURE_LATER ? -1 : 0;
}

/* The source, without a picture: 1 it is settled, 0 not now, -1 it does not take it. DJI chooses the source for an aircraft of
 * its own, and that can be the panel too: once one has linked, what is set is DJI's */
static int source_back(void) {
    int lost;
    const int link = dji_link(&lost);
    if (link == 1 || rec_dji_source() != REC_SOURCE_PANEL) return 1;
    if (link != 0 || rec_dji_state() != REC_IDLE) return 0;
    return rec_dji_source_set(REC_SOURCE_WIRELESS) == 0 ? 1 : -1;
}

/* Once the recorder is idle and nothing of ours waits: the rate and the capture, and without a picture the source too */
static void give_back(int64_t now) {
    rec_owed o = W.owed;
    rec_rate is;
    int bad = 0;
    const int64_t key = __atomic_load_n(&g_key, __ATOMIC_ACQUIRE);
    if (now < W.pause || (key && now - key < KEY_MS)) return;
    if (o.every && capture_back() == 0) o.every = 0;
    if (o.rate.den) {
        /* DJI sets its own when an aircraft's picture changes its rate: then ours is gone, and that one stays */
        if (rec_dji_rate(&is) != 0) bad = 1;
        else if (!rec_same(is, o.ours) || rec_dji_rate_set(o.rate) == 0) o.rate.den = 0;
    }
    if (o.source && !W.p.on) {
        const int r = source_back();
        if (r == 1) o.source = 0;
        bad |= r < 0;
    }
    bad |= o.every || o.rate.den;
    if (o.every != W.owed.every || o.rate.den != W.owed.rate.den || o.source != W.owed.source) {
        TG_LOG(H, TG_INFO, "recording: DJI's own settings are back%s", bad ? ", not all yet" : "");
        if (owe(&o) != 0) bad = 1;
    }
    W.fails = bad ? W.fails + 1 : 0;
    if (W.fails < TRIES) return;
    TG_LOG(H, TG_WARN, "recording: DJI's own settings cannot be given back; again in %d s", PAUSE_MS / 1000);
    W.fails = 0;
    W.pause = now + PAUSE_MS;
}

/* ---- the recording ---- */
static void want(int what, int64_t now) { W.want = what; W.since = now; W.told = 0; }

static void over(int64_t now) {         /* what runs no more */
    rec_owed o = W.owed;
    W.ours = 0;
    W.began = 0;
    if (o.runs) { o.runs = 0; (void)owe(&o); }
    if (!W.seen) return;                /* it never began: there is no file */
    W.times = 1;
    if (!W.take.t1) W.take.t1 = now;
}

/* The room on the card, MB; -1: no card. Without one its folder is on the goggles' own storage */
static long long card_mb(void) {
    char card[300] = REC_CARD;
    struct stat a, b;
    struct statvfs v;
    if (stat(card, &a) != 0 || stat(REC_CARD "/..", &b) != 0 || statvfs(card, &v) != 0) return -1;
#ifndef REC_CARD_IS_FOLDER              /* tests: a card is a folder that is there */
    if (a.st_dev == b.st_dev) return -1;
#endif
    return (long long)v.f_bavail * (long long)(v.f_frsize ? v.f_frsize : v.f_bsize) / 1000000;
}

static void late_from(int64_t now, int ends) { W.late = now; W.late_ends = ends; }

static const char *ended_why(void) {
    const long long mb = card_mb();
    return mb < 0 ? "The recording ended: there is no card any more" : mb < ROOM_MB ? "The recording ended: the card is full"
                                                                                   : "The goggles ended the recording";
}

static void start_now(int64_t now) {
    rec_owed o;
    W.take = (rec_take){ .slowest = (W.p.slowest_us ? W.p.slowest_us : 10000) / 1e6 };
    (void)unlink(FILE_WHY);
    if (rec_files_last(W.take.last) != 0) W.take.last[0] = 0;   /* a new card: all of it is this one's */
    W.take.field = every_refresh(&W.p);
    W.take.t0 = clock_ms(CLOCK_MONOTONIC);
    W.take.real0 = clock_ms(CLOCK_REALTIME);
    o = W.owed;
    o.runs = 1;
    o.take = W.take;
    snprintf(o.me, sizeof o.me, "%s", W.me);
    (void)owe(&o);
    W.late = 0;
    const int r = rec_dji_go(1);
    TG_LOG(H, r ? TG_WARN : TG_INFO, "recording: start for %s: %d", W.me, r);
    if (r != 0) {
        o.runs = 0;
        (void)owe(&o);
        late_from(now, 0);              /* it may have begun all the same */
        return;                         /* again in the next round, until START_MS; what was changed stays for it */
    }
    W.ours = 1;
    W.seen = 0;
    W.began = now;
    W.want = NOTHING;
}

/* Why a start has to wait, or NULL */
static const char *waits(int s, int64_t now) {
    if (s != REC_IDLE) return "The goggles are still closing the last recording";
    if (W.times && now - W.since < TIMES_WAIT_MS) return "The last recording is still being finished";
    if (W.p.hold && now - W.since < HOLD_MS) return "The panel is still being set";
    if (source_panel() != 0) return "The goggles' recorder does not take the picture";
    return NULL;
}

static void do_start(int s, int64_t now) {
    if (!W.p.on || s == REC_STARTING || s == REC_RECORDING || W.began) { W.want = NOTHING; return; }
    const char *why = waits(s, now);
    int no_card = 0;
    if (!why) {
        if (W.times) TG_LOG(H, TG_INFO, "recording: a new one is wanted: times left as they are");
        W.times = 0;
        start_now(now);
        if (W.want == NOTHING) return;
        no_card = card_mb() < 0;
        why = no_card ? "There is no card in the goggles" : "The goggles did not start the recording";
    }
    if (!no_card && now - W.since < START_MS) return;
    W.want = NOTHING;
    why_say(why);
}

static void do_stop(int s, int64_t now) {
    if (s == REC_IDLE && W.began) return;       /* its state does not show yet: then */
    if (s == REC_IDLE || s == REC_STOPPING) { W.want = NOTHING; return; }
    const int r = rec_dji_go(0);
    if (r == 0) {
        if (W.ours && !W.take.t1) W.take.t1 = clock_ms(CLOCK_MONOTONIC);
        W.want = NOTHING;
        W.seen |= W.ours;
        TG_LOG(H, TG_INFO, "recording: stop");
        return;
    }
    if (now - W.since < STOP_MS) return;
    if (W.p.on) W.want = NOTHING;               /* the pilot can press again. Without a picture nobody would end it: on and on */
    if (!W.told) why_say("The goggles do not stop the recording");
    W.told = 1;
}

static void times_step(int s, int64_t now) {
    if (!W.times) return;
    if (s == REC_STARTING || s == REC_RECORDING) {      /* not by us: whose files are whose is not clear any more */
        TG_LOG(H, TG_INFO, "recording: a new one began first: times left as they are");
        W.times = 0;
        return;
    }
    if (!W.idle || now - W.idle < CLOSED_MS) return;
    if (rec_files_times(H, &W.take)) {
        W.times = 0;
        W.cut = 1;                              /* one whose times could not be written has left a note */
        W.cut_at = now + CARD_MS;
    }
    else if (now - W.idle > TIMES_MS) {
        TG_LOG(H, TG_WARN, "recording: no file of it to read: times left as they are");
        W.times = 0;
    }
}

/* DJI's recorder against what we think of it */
static void look(int s, int64_t now) {
    if (s != REC_IDLE) { W.idle = 0; W.began = 0; }
    else if (!W.idle) W.idle = now;
    if (!W.ours) return;
    if (s == REC_RECORDING) W.seen = 1;
    if (s != REC_IDLE) return;
    if (W.began && now - W.began < BEGIN_MS) return;
    const int asked = W.take.t1 != 0, seen = W.seen;
    over(now);
    if (!seen) late_from(now, W.want == STOP || !W.p.on);
    if (!seen) why_say(card_mb() < 0 ? "There is no card in the goggles" : "The goggles did not start the recording");
    else if (!asked) why_say(ended_why());      /* its files wait for their times now, up to the moment it was seen */
}

/* Another receiver than `me` has the picture, one with a recorder of its own: it says so there */
static int others_picture(const char *me) {
    char text[200];
    const radio_recording r = radio_recording_parse(radio_read(RADIO_ROOT "/" RADIO_RECORDING_FILE, text, sizeof text) > 0 ? text : "", W.boot);
    return !W.p.on && r.source[0] && strcmp(r.source, me) != 0;
}

/* It runs, and it is ours after all */
static void adopt(int s, int64_t now, int ends) {
    rec_owed o = W.owed;
    W.ours = 1;
    W.seen = s == REC_RECORDING;
    W.take.t1 = 0;
    o.runs = 1;
    o.take = W.take;
    (void)owe(&o);
    if (ends) want(STOP, now);
}

/* A start of ours that was given up, and here it is: kept while its picture is on, else ended. With an aircraft on DJI's link
 * since then, or another receiver's picture, it may be theirs */
static void late_step(int s, int64_t now) {
    int lost;
    if (!W.late) return;
    const int link = dji_link(&lost);
    if (W.ours || (!W.p.on && link == 1) || others_picture(W.me)) { W.late = 0; return; }
    if (s == REC_IDLE || s == REC_STOPPING) { if (now - W.late > LATE_MS) W.late = 0; return; }
    if (!W.p.on && link != 0) return;           /* nobody knows whose it is: later */
    const int ends = W.late_ends || !W.p.on;
    TG_LOG(H, TG_WARN, "recording: a start of ours shows only now (%lld s)%s", (long long)(now - W.take.t0) / 1000, ends ? ": ended" : "");
    if (!W.owed.every) W.take.field = 0;        /* given back meanwhile: it runs DJI's way */
    (void)unlink(FILE_WHY);
    W.late = 0;
    W.want = NOTHING;
    adopt(s, now, ends);
}

/* A recording of ours that a UI before this one began. Its receiver has the picture again: it goes on. Nobody comes: it is ended,
 * once it is sure that no DJI aircraft was there, whose it could be. Not seen to run: its end is not known, nothing is done to it */
static void former_step(int s, int64_t now) {
    int lost;
    if (!W.former) return;
    const int runs = s == REC_STARTING || s == REC_RECORDING, link = dji_link(&lost), back = W.p.on && !strcmp(W.me, W.owed.me);
    const int theirs = !back && (link == 1 || lost || others_picture(W.owed.me));
    if (!W.ours && !theirs && !(runs && back)) {
        if (now < W.former || (runs && link != 0)) return;
    }
    W.former = 0;
    if (W.ours) return;
    if (!runs || theirs) {
        rec_owed o = W.owed;
        o.runs = 0;
        (void)owe(&o);
        TG_LOG(H, TG_WARN, "recording: one that began before this UI %s: left as it is", runs ? "may be an aircraft's or another receiver's now" : "is not seen any more");
        return;
    }
    W.take = W.owed.take;
    TG_LOG(H, TG_INFO, "recording: one that began before this UI %s (%lld s)", back ? "goes on" : "is ended, its receiver is gone", (long long)(now - W.take.t0) / 1000);
    if (!W.p.on) memcpy(W.me, W.owed.me, sizeof W.me);
    adopt(s, now, !back);
}

/* Times that a power cut has left half written, once there is a card */
static void cut_step(int64_t now) {
    if (!W.cut || now < W.cut_at) return;
    W.cut_at = now + CARD_MS;
    if (rec_files_finish(H)) W.cut = 0;
    else if (++W.cut > CARD_TRIES) { W.cut = 0; rec_files_forget(); }
}

/* No receiver of ours, and an aircraft on DJI's link: what its recorder does, and Home's Record is DJI's */
static void djis_step(int64_t now) {
    char text[200];
    int lost;
    if (access(FILE_PANEL, F_OK) != 0 || dji_link(&lost) != 1) {
        if (W.djis) (void)unlink(RADIO_ROOT "/" RADIO_RECORDING_FILE);
        W.djis = 0;
        return;
    }
    const int s = rec_dji_state(), on = s == REC_STARTING || s == REC_RECORDING;
    const radio_record r = radio_record_parse(radio_read(RADIO_ROOT "/" RADIO_RECORD_FILE, text, sizeof text) > 0 ? text : "", W.boot);
    if (r.source[0] && r.seq != W.served) {
        W.served = r.seq;       /* what was asked for before anything was said here does not count */
        const int may = r.on ? s == REC_IDLE : s == REC_RECORDING;
        if (W.djis && may && !strcmp(r.source, DJIS) && rec_dji_go(r.on) != 0) TG_LOG(H, TG_WARN, "recording: DJI does not take Home's Record");
    }
    if (W.djis == 1 + on) return;
    snprintf(text, sizeof text, "boot=%s\nsource=%s\non=%d\nsince=%lld\n", W.boot, DJIS, on, (long long)now);
    if (radio_text_store(RADIO_ROOT "/" RADIO_RECORDING_FILE, text) == 0) W.djis = 1 + on;
}

static void round_step(int64_t now) {
    recorder_picture p;
    char me[24];
    pthread_mutex_lock(&g_mu);
    int presses = In.presses;
    In.presses = 0;
    const int ask = In.ask, asks = In.asks;
    In.ask = NOTHING;
    if (In.p.on && now - In.heard > SILENT_MS) { In.p.on = 0; __atomic_store_n(&g_on, 0, __ATOMIC_RELEASE); __atomic_store_n(&g_keys, 0, __ATOMIC_RELEASE); }
    p = In.p;
    memcpy(me, In.me, sizeof me);
    pthread_mutex_unlock(&g_mu);

    if (!p.on && !W.p.on && !W.ours && !W.times && !W.late && W.want == NOTHING && !owed_any(&W.owed)) { W.idle = 0; cut_step(now); djis_step(now); return; }     /* DJI is not even asked, but for a panel */
    W.djis = 0;
    const int s = rec_dji_state();
    const int begins = p.on && (!W.p.on || strcmp(me, W.me) != 0), ends = W.p.on && (!p.on || strcmp(me, W.me) != 0);
    look(s, now);
    if (ends) {
        if (W.said) (void)unlink(RADIO_ROOT "/" RADIO_RECORDING_FILE);
        W.said = 0;
        want(W.ours ? STOP : NOTHING, now);
        W.late_ends = 1;
    }
    W.p = p;
    if (p.on) memcpy(W.me, me, sizeof W.me);
    W.p.me = W.me;
    W.asks = asks;
    if (p.on) {
        const int asked = asks ? NOTHING : home_asks(begins);
        for (; presses > 0; presses--) {
            const int on = W.want != NOTHING ? W.want : s == REC_STARTING || s == REC_RECORDING || W.began;
            want(!on, now);
        }
        if (asked != NOTHING) want(asked, now);
        if (ask != NOTHING) want(ask, now);
    }
    former_step(s, now);
    late_step(s, now);
    if (W.ours && W.owed.every && !p.num && capture_back() == 0) {      /* the panel is free again: not a hundred pictures a second */
        rec_owed o = W.owed;
        o.every = 0;
        (void)owe(&o);
    }
    times_step(s, now);
    if (W.want == STOP) do_stop(s, now);
    else if (W.want == START) do_start(s, now);
    const int after = rec_dji_state(), on = after == REC_STARTING || after == REC_RECORDING || W.began || (asks && W.want == START);
    if (owed_any(&W.owed) && after == REC_IDLE && !W.owed.runs && !W.ours && W.want == NOTHING) give_back(now);
    __atomic_store_n(&g_runs, on, __ATOMIC_RELEASE);
    if (p.on && !asks) recording_say(on);
}

/* ---- DJI's keys ---- */
#define REAL(ret, name, ...) \
    static ret (*real)(__VA_ARGS__); \
    if (!real) *(void **)&real = dlsym(RTLD_NEXT, name)

/* GlassCoolie::handleRecordCaptureKeyEvent(bool, unsigned char) */
EXPORT void _ZN11GlassCoolie27handleRecordCaptureKeyEventEbh(void *self, _Bool long_press, unsigned char trigger) {
    REAL(void, "_ZN11GlassCoolie27handleRecordCaptureKeyEventEbh", void *, _Bool, unsigned char);
    if (!press(trigger, long_press) && real) real(self, long_press, trigger);
}

/* Record in the shortcut bar: grey and dead without an aircraft */
EXPORT int DuQuickBarRecordCaptureItem_configFrameNumber(void *self) {
    REAL(int, "DuQuickBarRecordCaptureItem_configFrameNumber", void *);
    return __atomic_load_n(&g_keys, __ATOMIC_ACQUIRE) || !real ? 0 : real(self);          /* 0: white */
}
EXPORT void DuQuickBarRecordCaptureItem_OnSetActive(void *self, unsigned char active) {
    REAL(void, "DuQuickBarRecordCaptureItem_OnSetActive", void *, unsigned char);
    if (real) real(self, __atomic_load_n(&g_keys, __ATOMIC_ACQUIRE) ? (unsigned char)runs() : active);
}
EXPORT void DuQuickBarRecordCaptureItem_onTap(void *self, void *sender) {
    REAL(void, "DuQuickBarRecordCaptureItem_onTap", void *, void *);
    if (press(BY_QUICK_BAR, 0)) DuQuickBarRecordCaptureItem_OnSetActive(self, 0);
    else if (real) real(self, sender);
}

/* ---- */
static const recorder_api API = { picture, runs };
static const recorder_ask_api ASK = { { picture_asks, runs }, ask };

/* Under g_mu: until the next round, or a key. By the monotonic clock: the other one can be set back by half an hour */
#ifdef __APPLE__                        /* the tests */
static int nap_init(void) { return pthread_cond_init(&g_wake, NULL); }
static void nap(void) { (void)pthread_cond_timedwait_relative_np(&g_wake, &g_mu, &(struct timespec){ 0, EVERY_MS * 1000000L }); }
#else
static int nap_init(void) {
    pthread_condattr_t a;
    return pthread_condattr_init(&a) || pthread_condattr_setclock(&a, CLOCK_MONOTONIC) || pthread_cond_init(&g_wake, &a);
}
static void nap(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    t.tv_nsec += EVERY_MS * 1000000L;
    if (t.tv_nsec >= 1000000000L) { t.tv_sec++; t.tv_nsec -= 1000000000L; }
    (void)pthread_cond_timedwait(&g_wake, &g_mu, &t);
}
#endif

static void begin(void) {
    radio_boot_id(RADIO_BOOT_ID, W.boot, sizeof W.boot);
    W.want = In.ask = NOTHING;
    if (mkdir(DIR_OWED, 0771) != 0 && errno != EEXIST) TG_LOG(H, TG_WARN, "data/home: %s", strerror(errno));
    W.owed = owed_load(FILE_OWED, W.boot);
    if (W.owed.runs) W.former = clock_ms(CLOCK_MONOTONIC) + FORMER_MS;
    W.cut = 1;
    (void)unlink(FILE_WHY);
}

static void *worker(void *arg) {
    (void)arg;
    for (int i = 0; !rec_dji_find(); i++) {
        if (i == FIND_TRIES) { TG_LOG(H, TG_WARN, "recording: DJI's recorder is not found: each receiver has its own"); return NULL; }
        usleep(EVERY_MS * 1000);
    }
    begin();
    if (H->service_register(RECORDER_ASK_SERVICE, RECORDER_ASK_VERSION, &ASK) != 0) TG_LOG(H, TG_WARN, "recording: HDZero cannot leave it to Home");
    if (H->service_register(RECORDER_SERVICE, RECORDER_VERSION, &API) != 0) TG_LOG(H, TG_WARN, "recording: not offered: each receiver has its own");
    for (;;) {
        fpvos_says(picture);
        round_step(clock_ms(CLOCK_MONOTONIC));
        pthread_mutex_lock(&g_mu);
        if (!In.presses) nap();
        pthread_mutex_unlock(&g_mu);
    }
    return NULL;
}

void recorder_init(const tg_host *host) {
    pthread_t t;
    H = host;
    if (!host->service_register || nap_init() != 0 || pthread_create(&t, NULL, worker, NULL) != 0) { TG_LOG(H, TG_WARN, "recording: each receiver has its own"); return; }
    pthread_detach(t);
}
