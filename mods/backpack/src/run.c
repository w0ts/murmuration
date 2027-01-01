// SPDX-License-Identifier: AGPL-3.0-or-later
/* The run: listens to the radio's backpack and does what it says, until it is stopped. */
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "act.h"
#include "addr.h"
#include "air.h"
#include "app.h"
#include "clock.h"
#include "config.h"
#include "espnow.h"
#include "home.h"
#include "ht.h"
#include "msg.h"
#include "osd.h"
#include "radio.h"
#include "remember.h"
#include "ring.h"
#include "tell.h"
#include "tg_backpack_contract.h"
#include "tg_contract.h"

static void on_recenter(int s) { (void)s; ht_recenter(); }

static void setting(const char *key, const char *def, char *out, size_t n) { config_get(g_config, key, def, out, n); }
static int on(const char *key) { return config_on(g_config, key); }

/* The analog mod is installed: its data folder exists. Without it the channel, REC and OSD have nobody to ask */
static int analog(void) { return access(TG_PATH_ANALOG_DIR, F_OK) == 0; }

/* Where the way to the radio is kept: the mod's data directory */
static void addr_where(char *out, size_t n) {
    snprintf(out, n, "%s/" TG_BACKPACK_ADDR_FILE, g_data);
}

static void start_addr(addr_t *a, const char *file, const uint8_t uid[6], long long now) {
    addr_start(a, addr_load(file, uid) == 1, now);
    radio_address(a->broadcast);
}

/* The mark of a start under way (remember.h), only until this run has listened once: what goes wrong later is no
 * reason not to start it at the next power-on */
static int g_listened;
static int start_under_way(void) { return g_listened ? 0 : starting_mark(g_data, 1); }
static void start_over(void) { if (!g_listened) starting_mark(g_data, 0); }

/* Others: only what they send to everyone. A radio with another bind phrase sends to its own UID, which the chip drops: none of it shows */
static void say_heard(void) {
    const ring_count_t c = radio_count();
    say("heard %u frames from the radio, at most %u lost, %u found too late; %u from other senders", c.heard, c.missed, c.late, c.others);
    if (home_calls()) say("%u calls from a module bay", home_calls());
}

/* What was changed could not be given back: once more, and then again and again (give_back) */
static void not_back(void) {
    say("could not give the Wi-Fi back");
    if (!radio_recover(g_run, 0)) return;
    g_not_back = 1;
    say("nor at a second try: restart the goggles before another Wi-Fi");
}

static void close_radio(void) {
    const int rc = radio_close();
    say_heard();
    if (rc) not_back();
}

/* While it does not listen. Nothing else may change the drivers or the interface then */
#define GIVE_BACK_MS 10000
static void give_back(long long now) {
    static long long last;
    if (!g_not_back || (now >= last && now - last < GIVE_BACK_MS)) return;
    last = now;
    if (radio_recover(g_run, 1)) return;
    g_not_back = 0;
    say("the Wi-Fi is given back");
}

static int from_radio(const char *key) { return config_from_radio(g_config, key); }

/* Beside Network (radio_beside) the chip hung at the first frame sent from the second interface: the driver waits 3 s for
 * its answer (WIFI_CMD_TX_MGMT) and then resets the chip, which takes Network's Wi-Fi and GPS along. Seen on the goggles on
 * 2026-12-30, each time, with the one driver and chip program this runs on; listening alone is steady. As an access point
 * it should answer (read, not measured: radio.c, second_ap). So nothing is sent, no asks, no head tracking, unless the bench
 * has put this file there. It is good for one opening: gone before the access point is opened, and back once that has sent
 * for a steady minute. So whatever happens until then, also without power, it happens once */
#define SEND_FILE "send"
static struct {
    int allowed;                        /* the file was there and is gone: for the next opening */
    int proven;                         /* it is there again */
    long long since;                    /* the first frame taken */
} g_send;

static void send_file(char *out, size_t n) { snprintf(out, n, "%s/" SEND_FILE, g_data); }

static int send_waits(void) {
    char file[240];
    send_file(file, sizeof file);
    return g_send.allowed || access(file, F_OK) == 0;
}

/* The file removed, on the flash too: 0; -1 it may still be there */
static int gone(const char *file) {
    if (unlink(file)) return -1;
    const int fd = open(g_data, O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    const int rc = fd < 0 ? -1 : fsync(fd);
    if (fd >= 0) close(fd);
    return rc;
}

static int send_remove(void) {
    char file[240];
    send_file(file, sizeof file);
    return gone(file);
}

/* Beside a Network that runs it is opened again only while this file is there: read in a published driver, never done on the
 * goggles. Each step is a question to the chip, and one without an answer within 3 s makes the driver reset it (as with
 * sending, above). Gone before the first change, and back after some seconds of listening. So a hang happens once, also without
 * power. Without it Network has to start again */
#define AGAIN_FILE "again"
#define AGAIN_WELL_MS 10000
static struct {
    int allowed;                        /* the file was there, and is gone for now */
    int tried;                          /* this opening is one of those */
} g_again;

static void again_file(char *out, size_t n) { snprintf(out, n, "%s/" AGAIN_FILE, g_data); }

static int again_may(void) {
    char file[240];
    again_file(file, sizeof file);
    return g_again.allowed || access(file, F_OK) == 0;
}

/* Right before an opening changes anything (radio_before_change). -1: then nothing is changed */
static int about_to_change(void) {
    if (start_under_way()) return -1;
    if (!(radio_other_wifi() & 2)) return 0;
    char file[240];
    again_file(file, sizeof file);
    if (access(file, F_OK) == 0 && gone(file)) return -1;
    g_again.allowed = g_again.tried = 1;
    return 0;
}

/* Listening beside Network for a while: it may the next time, too */
static void again_well(void) {
    if (!g_again.tried) return;
    g_again.tried = 0;
    char file[240];
    again_file(file, sizeof file);
    const int fd = open(file, O_WRONLY | O_CREAT | O_CLOEXEC, 0644);
    if (fd >= 0) close(fd);
    say(fd >= 0 ? "back beside Network: also the next time" : "back beside Network, but the file for it cannot be put back");
}

/* It could not be opened, or was lost soon */
static void again_failed(void) {
    if (!g_again.tried) return;
    memset(&g_again, 0, sizeof g_again);
    say("not tried beside Network any more: Network restart needed");
}

/* Before an opening. 1: as an access point */
static int send_take(void) {
    if (g_send.allowed || !send_waits()) return g_send.allowed;
    g_send.allowed = send_remove() == 0;
    say(g_send.allowed ? "sending is tried once" : "the file for sending cannot be removed: only listening");
    return g_send.allowed;
}

/* Open as an access point: after a minute with frames taken and none refused it may the next time, too */
static void send_look(long long now) {
    if (g_send.proven || radio_taken() <= 0) return;
    if (!g_send.since) g_send.since = now;
    if (now - g_send.since < TG_BACKPACK_RADIO_STEADY_MS) return;
    g_send.proven = 1;
    char file[240];
    send_file(file, sizeof file);
    const int fd = open(file, O_WRONLY | O_CREAT | O_CLOEXEC, 0644);
    if (fd >= 0) close(fd);
    say(fd >= 0 ? "sending works: also the next time" : "sending works, but the file for it cannot be put back");
}

/* The Wi-Fi was lost while it could send */
static void send_lost(void) {
    if (g_send.proven && radio_taken() >= 0) return;
    if (g_send.proven && send_remove()) say("the file for sending cannot be removed");
    say("lost while sending was tried: only listening from now on");
}

/* From a fault to the next try: longer each time. Each try loads the driver and may reset the chip */
static long long pause_ms(int faults) {
    long long ms = TG_BACKPACK_RADIO_RETRY_MS;
    while (--faults > 0 && ms < TG_BACKPACK_RADIO_PAUSE_MAX_MS) ms *= 2;
    return ms < TG_BACKPACK_RADIO_PAUSE_MAX_MS ? ms : TG_BACKPACK_RADIO_PAUSE_MAX_MS;
}

/* So many times in a row without a steady minute, and it is left alone: each may crash the chip, and take Network's Wi-Fi and
 * GPS along. Until it is switched on again, has another bind phrase, or another Wi-Fi comes or goes. What does so in the
 * first minutes after the last try may only be the crash's: Network tries again after 5, 15 and 45 s, and joining takes a while.
 * Else one try each half hour, so that it is never off for good */
#define TRIES 10
#define SETTLES_MS 180000
#define SELDOM_MS 1800000
static struct { int failed, stopped, wifi; long long at; } g_tries;

static void tries_anew(void) {
    memset(&g_tries, 0, sizeof g_tries);
    radio_again_anew();
}

static void try_failed(void) {
    if (++g_tries.failed < TRIES) return;
    g_tries.stopped = 1;
    g_tries.at = now_ms();
    g_tries.wifi = radio_other_wifi();
    say("failed %d times in a row: from now on every %d min", TRIES, SELDOM_MS / 60000);
}

/* 1: it may be tried */
static int may_try(long long now) {
    if (!g_tries.stopped) return 1;
    const int wifi = radio_other_wifi();
    if (now - g_tries.at < SETTLES_MS) g_tries.wifi = wifi;
    if (now - g_tries.at >= SELDOM_MS) {
        g_tries.failed = TRIES - 1;             /* one more is enough to wait again */
        g_tries.stopped = 0;
        return 1;
    }
    if (wifi == g_tries.wifi) return 0;
    say("another Wi-Fi came or went: tried again");
    tries_anew();
    return 1;
}

/* The same words for as long as it is tried again. A restart of the goggles only when the Wi-Fi could not be given back */
static void say_fault(void) {
    if (g_not_back) status("red", "Wi-Fi failed", "Restart the goggles");
    else status("amber", "Not listening", g_tries.stopped ? "Wi-Fi fault, long pause" : "Wi-Fi fault");
}

/* Another Wi-Fi has it, or is joined soon */
static void say_busy(void) {
    if (radio_waits()) status("amber", "Not listening", "Wi-Fi connecting");
    else status("amber", "Wi-Fi in use", radio_holder());
}

/* Another Wi-Fi beside this one, on another channel than the radio's (radio_wifi_mhz) */
static int g_apart;
static void look_beside(void) {
    static int last;
    const int mhz = radio_wifi_mhz();
    if (mhz != last && mhz) say("Wi-Fi beside it on %d MHz%s", mhz, mhz == TG_BACKPACK_RADIO_CHANNEL_MHZ ? "" : ": best on channel 1");
    last = mhz;
    g_apart = mhz && mhz != TG_BACKPACK_RADIO_CHANNEL_MHZ;
}

/* Home while the radio is held: head tracking first, else the radio's last word */
static void listening(const char *said) {
    const ht_state_t ht = ht_state();
    if (ht == HT_SENDING) status("green", "Head tracking", ht_recentered() ? "Recentered" : "Sending");
    else if (ht == HT_NO_IMU) status("amber", "No head tracking", "Motion sensor silent");
    else if (*said) status("green", "Ready", said);
    else {
        const int heard = radio_count().heard > 0;
        status("green", heard ? "Ready" : "Waiting", g_apart ? "Best on Wi-Fi channel 1" : heard ? "Radio found" : "No radio yet");
    }
}

static const char *ht_words(ht_state_t s) {
    return s == HT_SENDING ? "head tracking: sending" : s == HT_NO_IMU ? "head tracking: no IMU sample" : "head tracking: not sending";
}

static void tell_arm(const link_t_ *link) {
    if (link->arms) fact(FACT_ARM, "arm %d %u %lld", link->armed, link->arms, link->arm_at);
    else fact(FACT_ARM, "arm none");
}

/* For the owner (tell.h), once a second */
static void tell_state(int open_, int sends, const link_t_ *link, long long now) {
    static const char *const head[] = { [HT_OFF] = "off", [HT_IDLE] = "waits", [HT_SENDING] = "sends", [HT_NO_IMU] = "silent" };
    static const char *const has[] = { [LINK_UNKNOWN] = "unknown", [LINK_OFF] = "off", [LINK_ON] = "on" };
    if (!tells()) return;
    const ring_count_t c = open_ ? radio_count() : (ring_count_t){ 0 };
    fact(FACT_LISTENS, "listens %d", open_);
    fact(FACT_HEARD, "heard %u", c.heard);
    fact(FACT_OTHERS, "others %u", c.others);
    fact(FACT_CALLS, "calls %u", home_calls());
    fact(FACT_WIFI, "wifi %d", open_ ? radio_wifi_mhz() : 0);
    fact(FACT_HEAD, "head %s", head[ht_state()]);
    fact(FACT_LINK, "link %s", has[open_ ? link_now(link, now) : LINK_UNKNOWN]);
    fact(FACT_SENDS, "sends %d", sends);
    tell_arm(link);
}

/* A channel or a recording: the owner has the rules, also for what the radio repeats or remembers */
static int tell_command(const msg_t_ *m, int memory) {
    if (!tells() || (m->kind != MSG_CHANNEL && m->kind != MSG_RECORD)) return 0;
    if (m->kind == MSG_RECORD) tell_wish("record %d %d %d", m->record, m->delay_s, memory);
    else if (m->band) tell_wish("channel %d %c%d %d", m->mhz, m->band, m->channel + 1, memory);
    else tell_wish("channel %d - %d", m->mhz, memory);
    return 1;
}

/* Without a bind phrase only the call from the module bay is listened for, which needs none: an address of nobody's,
 * and nothing is sent to anybody */
static void uid_of(const char *phrase, uint8_t uid[6]) {
    static const uint8_t nobody[6] = { 0x02, 'T', 'G', 0, 0, 1 };
    if (*phrase) espnow_uid(phrase, uid);
    else memcpy(uid, nobody, 6);
}

void run(void) {
    stop_on_signals();
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_handler = on_recenter;
    sa.sa_flags = SA_RESTART;
    sigaction(SIGUSR1, &sa, NULL);
    signal(SIGPIPE, SIG_IGN);

    static uint8_t frame[RING_FRAME], uid[6];
    char phrase[96] = "", now_phrase[96], said[96] = "", last[96] = "", err[160];
    static osd_t osd;
    int open_ = 0, faults = 0, sends = 0, can_send = 0, waiting = 0, radio_rec = 0, due_rec = 0, show_osd = 0, texts = 0;
    msg_t_ heard = { .kind = MSG_NONE };
    long long heard_at = 0;
    long long opened = 0;
    long long due = 0, retry = 0, reread = 0, burst = 0;      /* due: a delayed start or stop (due_rec) of the recording */
    int ht_on = 0, ht_sw = -1;
    static addr_t addr;
    int unknown = 0;                        /* air_still_clear */
    int grounded = 0;                       /* listening may begin */
    static link_t_ link;
    memset(&link, 0, sizeof link);
    const int calls = config_is(g_config, "calls", 1);
    if (calls) home_start(g_run);
    radio_others(calls ? home_take : NULL);
    uid_of(phrase, uid);
    static long long answer_until;          /* what comes before this may answer the last ask */
    answer_until = 0;
    static msg_t_ last_cmd[MSG_OTHER + 1];      /* the radio's last command of each kind */
    char addr_file[240];
    addr_where(addr_file, sizeof addr_file);
    ht_state_t ht_was = HT_OFF;
    say("up");
    g_listened = g_apart = 0;
    memset(&g_send, 0, sizeof g_send);
    memset(&g_again, 0, sizeof g_again);
    tries_anew();
    radio_beside(1);            /* always: wlan* never has the radio's address, which DJI's software could write down */
    radio_before_change(about_to_change);       /* not before: until then nothing can take the goggles down */
    if (ht_start()) say("head tracking cannot start its thread");
    osd_open(&osd, TG_PATH_ANALOG_DIR "/" TG_BACKPACK_ANALOG_OSD_FILE);
    while (!g_stop) {
        const long long now = now_ms();
        if (open_ && now - opened >= TG_BACKPACK_RADIO_STEADY_MS) {
            faults = 0;
            tries_anew();
        }
        if (open_ && can_send) send_look(now);
        if (open_ && now - opened >= AGAIN_WELL_MS) again_well();
        const int shown = open_ && (!faults || radio_count().heard);     /* after a fault a new try is not success yet */
        if (now >= reread) {
            reread = now + 1000;
            sends = open_ ? can_send : send_waits();
            if (!open_) give_back(now);
            const char *why;
            const int may_send = open_ ? air_still_clear(&unknown, &why) : air_dji_clear(&why);
            if (open_ && !may_send) {               /* nothing is sent beside a DJI aircraft; the driver stays as it is */
                say("stopped listening: %s", why);
                ht_set(ht_on, 0);
                close_radio();
                open_ = 0;
                ht_switch(ht_sw = -1);
                osd_blank(&osd);
            }
            grounded = open_ || (may_send && air_ground(&why));
            if (!grounded) status("amber", "Not listening", why);
            else if ((faults || g_tries.stopped) && !shown && !waiting) say_fault();
            if (!open_ && g_tries.stopped && may_try(now)) {
                retry = 0;
                if (!g_tries.failed) faults = 0;
            }
            if (open_) look_beside();
            if (open_ && calls && *phrase) home_link(&link, now);
            tell_state(shown, sends, &link, now);
            char pace[96];
            if (link_pace(&link, now, pace, sizeof pace)) say("%s", pace);
            const int ht_was_on = ht_on;
            ht_on = on("head_tracking");
            if (ht_on && !ht_was_on) addr_kick(&addr, now);
            const int want = from_radio("osd");
            if (show_osd && !want) osd_blank(&osd);
            show_osd = want;
            setting("bind_phrase", "", now_phrase, sizeof now_phrase);
            if (strcmp(now_phrase, phrase)) {
                snprintf(phrase, sizeof phrase, "%s", now_phrase);
                if (open_) close_radio();
                open_ = 0;
                osd_blank(&osd);                /* another radio's text */
                faults = 0;
                tries_anew();
                retry = 0;
                waiting = 0;
                uid_of(phrase, uid);
                memset(&link, 0, sizeof link);
                *said = *last = 0;              /* its words */
                heard.kind = MSG_NONE;          /* and commands */
                memset(last_cmd, 0, sizeof last_cmd);
                radio_rec = 0;                  /* and another radio's recording */
                due = 0;
                ht_switch(ht_sw = -1);          /* and its head tracking */
                start_addr(&addr, addr_file, uid, now);     /* and finds the new radio's way */
            }
            if (!*phrase && !calls) {
                start_over();
                status("amber", "No bind phrase", "Set it in the web app");
            }
        }
        if (due && now >= due) {
            due = 0;
            if (from_radio("record")) {                 /* not turned off since it was asked. Only a stop is tried again */
                if (act_record(TG_PATH_ANALOG_DIR, due_rec, said, sizeof said)) due = due_rec ? 0 : now + TG_BACKPACK_RADIO_RETRY_MS;
                else radio_rec = due_rec;
                if (strcmp(said, last)) {
                    say("%s", said);
                    if (shown) listening(said);                  /* else Home says why there is no radio */
                    snprintf(last, sizeof last, "%s", said);
                }
            }
        }
        if (grounded && (*phrase || calls) && !open_ && !g_tries.stopped && now >= retry) {
            can_send = sends = send_take();
            radio_sends(can_send);
            radio_again(again_may());
            g_again.tried = 0;
            const int rc = radio_open(uid, g_run, err, sizeof err);
            if (rc != RADIO_BUSY) memset(&g_send, 0, sizeof g_send);
            retry = now_ms() + TG_BACKPACK_RADIO_RETRY_MS;
            if (rc == RADIO_BUSY) {
                const int as = radio_waits() ? 2 : 1;       /* another reason is said, too */
                if (waiting != as) say("the goggles' Wi-Fi is in use: %s", radio_holder());
                waiting = as;
                if (!faults) start_over();
                say_busy();
            } else if (rc && g_stop) {          /* stopped while it started: not a failure */
                break;
            } else if (rc) {
                again_failed();
                start_under_way();          /* also one that changed nothing (no lock, say): it did not come to listen */
                if (rc == RADIO_STUCK) not_back();
                const long long wait = pause_ms(++faults);
                retry = now_ms() + wait;
                waiting = 0;
                try_failed();
                if (g_tries.stopped) say("%s", err);
                else say("%s; again in %lld s", err, wait / 1000);
                say_fault();
            } else {
                start_over();
                g_listened = 1;
                open_ = 1;
                opened = now_ms();
                link.signs = 0;             /* what was said meanwhile is not known: "armed" counts only after a new "disarmed" */
                g_not_back = 0;             /* it is held again, and given back anew */
                waiting = 0;
                start_addr(&addr, addr_file, uid, now);
                say("listening on channel 1; another Wi-Fi is noticed %s", radio_events() ? "by events" : "by looking for it");
                *link.craft = 0;            /* maybe another drone by now: it has to say its name anew */
                if (!faults) listening(said);
                continue;                       /* that took a while: the first ask with the time as it is now */
            }
        }
        osd_due(&osd, now);
        ht_set(ht_on, open_ && *phrase && sends);
        if (open_) {
            const ht_state_t s = ht_state();
            if (s != ht_was && (s == HT_SENDING || s == HT_NO_IMU || ht_was == HT_SENDING || ht_was == HT_NO_IMU)) say("%s", ht_words(s));
            ht_was = s;
            if (shown) listening(said);     /* written only when it changes */
        }
        if (!open_) { nap_ms(200); continue; }
        /* the radio's backpack keeps its last VTx and head tracking packets and sends them again when asked: that
         * is how a receiver learns the HT switch, which the radio sends only when it changes */
        int to_all;
        if (*phrase && sends && addr_probe(&addr, now, &to_all)) {
            static const uint8_t zero = 0;
            uint8_t req[16];
            radio_send_to(req, msg_command(req, MSP_ELRS_REQU_VTX_PKT, &zero, 1), to_all);
            answer_until = addr.until;
            if (addr.probes == TG_BACKPACK_ADDR_PROBES + 1) say_heard();        /* only when it was never heard */
        }
        /* lines come in a burst, and the chip has few buffers */
        const int n = radio_receive(frame, now < burst ? TG_BACKPACK_OSD_BURST_POLL_MS : 100);
        if (n < 0) {
            const char *air;
            const int aircraft = !air_dji_clear(&air);      /* the guard saw it first */
            if (aircraft) say("stopped listening: %s", air);
            else if (n == RADIO_BUSY) say("another Wi-Fi started: stopped listening");
            const int fault = !aircraft && n != RADIO_BUSY;
            if (can_send) send_lost();
            const long long wait = fault ? pause_ms(++faults) : TG_BACKPACK_RADIO_RETRY_MS;
            if (!aircraft && now_ms() - opened < TG_BACKPACK_RADIO_STEADY_MS) {     /* a crash too: DJI's software may notice it first */
                again_failed();
                try_failed();
            }
            if (fault && g_tries.stopped) say("the Wi-Fi was lost");
            else if (fault) say("the Wi-Fi was lost; again in %lld s", wait / 1000);
            ht_set(ht_on, 0);
            close_radio();
            open_ = 0;
            ht_switch(ht_sw = -1);
            osd_blank(&osd);
            retry = now_ms() + wait;
            if (fault || (!aircraft && g_tries.stopped)) say_fault();
            else status("amber", "Not listening", aircraft ? air : radio_holder());
            continue;
        }
        const uint8_t *body;
        size_t size;
        if (n == 0 || !espnow_body(frame, (size_t)n, uid, &body, &size)) continue;
        static msg_stream_t stream;
        stream.n = 0;                       /* a message never spans two frames */
        for (size_t k = 0; k < size; k++) {
            msg_t_ m;
            if (!msg_feed(&stream, body[k], &m)) continue;
            if (m.kind == MSG_OSD) {            /* not a command: it may come between a command's repeats */
                burst = now_ms() + TG_BACKPACK_OSD_BURST_MS;
                if (show_osd) {
                    osd_take(&osd, &m, now_ms());
                    if (!texts++) say("OSD messages from the radio");
                }
                continue;
            }
            if (m.kind == MSG_LINK) {
                link_take(&link, m.quality, now_ms());
                if (link_craft(&link, m.craft)) say("the drone has said its craft name");
                const long long before = link.arm_at, came = now_ms();
                if (m.arm >= 0 && link_arm(&link, m.arm, came)) {       /* another word at once, the same once a second */
                    tell_arm(&link);
                    say("arm state from telemetry: %s, %lld ms after the last word", m.arm ? "armed" : "disarmed", before ? came - before : 0);
                }
            }
            if (m.kind == MSG_OTHER || m.kind == MSG_LINK) continue;      /* telemetry, say: no answer, and nothing to do */
            if (addr_heard(&addr, now_ms())) {
                radio_address(addr.broadcast);
                say("the radio's backpack takes frames %s", addr.broadcast ? "to everyone" : "to the UID");
                if (addr_save(addr_file, uid, addr.broadcast)) say("could not remember the way to the radio");
            }
            if (m.kind == MSG_HEAD_TRACKING) {      /* a state, not a command: never a repeat to drop */
                if (m.enabled != ht_sw) say("the radio's HT switch is %s", m.enabled ? "on" : "off");
                /* it has a state to answer with now. Also when this seems an answer: the radio may just have started */
                if (ht_on && m.enabled && ht_sw != 1) addr_kick(&addr, now_ms());
                if (m.enabled && now_ms() >= answer_until) ht_recenter();   /* as ExpressLRS: at each "on", not at an answer */
                ht_switch(ht_sw = m.enabled);
                continue;
            }
            if (tell_command(&m, now_ms() < answer_until)) continue;
            /* an answer to an ask is the radio's cache: a command already acted on is not done again (the channel
             * chosen on the goggles since stays) */
            const int cached = now_ms() < answer_until && msg_same(&m, &last_cmd[m.kind]);
            last_cmd[m.kind] = m;
            if (cached) continue;
            const int repeated = msg_same(&m, &heard) && now_ms() - heard_at < TG_BACKPACK_RADIO_REPEAT_MS;
            heard = m;
            heard_at = now_ms();
            if (repeated) continue;
            if (m.kind == MSG_CHANNEL && config_channel(g_config) && analog()) act_channel(TG_PATH_ANALOG_DIR, &m, said, sizeof said);
            else if (m.kind == MSG_RECORD && from_radio("record") && analog() && act_record_wanted(&radio_rec, m.record)) {
                due_rec = m.record;
                if (m.delay_s) {
                    due = now_ms() + m.delay_s * 1000LL;
                    snprintf(said, sizeof said, "REC %s to Analog FPV in %d s", m.record ? "start" : "stop", m.delay_s);
                } else {
                    due = 0;
                    if (act_record(TG_PATH_ANALOG_DIR, m.record, said, sizeof said)) {
                        heard.kind = MSG_NONE;          /* the radio's repeat is another try */
                        if (!m.record) {                /* a stop is owed: tried again without the radio too */
                            radio_rec = 1;
                            due = now_ms() + TG_BACKPACK_RADIO_RETRY_MS;
                        }
                    }
                }
            } else continue;
            if (strcmp(said, last)) {           /* the radio repeats itself */
                say("%s", said);
                listening(said);
                snprintf(last, sizeof last, "%s", said);
            }
        }
    }
    if (!faults) start_over();
    ht_stop();                          /* before the radio goes: it sends on it */
    if (open_) close_radio();
    else {                              /* the copy another Wi-Fi had, now free, or what could not be given back so far */
        const int rc = radio_recover(g_run, 0);
        if (rc == -1) say("could not give the Wi-Fi back");
        g_not_back = rc == -1 || (rc && g_not_back);
    }
    osd_close(&osd);
    say("down");
}
