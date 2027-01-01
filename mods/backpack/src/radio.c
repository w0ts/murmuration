// SPDX-License-Identifier: AGPL-3.0-or-later
/* Who has the goggles' Wi-Fi and when it changes hands; the hands themselves are wifi.c. DJI's driver, from a copy that
 * does not log: at its level it writes three kernel lines for each command, the goggles keep the kernel log on flash,
 * and listening is hundreds of commands a second. The interface takes the UID as its MAC, so the chip acknowledges the
 * radio's frames, and becomes a hidden access point on channel 1, which holds the channel and is the one kind of
 * interface cfg80211 lets send ESP-NOW (vendor action frames: only from an AP whose address is the frame's BSSID).
 * Nobody can join it: it announces WPA2 and nothing runs the handshake. No received frame reaches Linux that way: they
 * are read from the chip's memory (ring.c), with the driver's factory command that reads a register, which takes any
 * address.
 *
 * Beside another Wi-Fi (radio_beside) all of that is a second interface's, and wlan* keeps its own address and is free
 * for Network: the driver allows a station or an access point, a P2P group owner beside it, and two channels.
 * A group owner listens, but the chip hung at its first frame each time (measured). Read in the chip's program, not
 * measured: it leaves a group owner's frame without an answer, and an access point's goes out. So only an access point
 * sends (radio_sends, second_ap).
 *
 * Closed under a Network that runs, it comes back without it (joins, second_again): wlan* is not touched for that. */
#define _GNU_SOURCE
#include <errno.h>
#include <limits.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/eventfd.h>
#include <sys/inotify.h>
#include <unistd.h>

#include "clock.h"
#include "espnow.h"
#include "netmod.h"
#include "owner.h"
#include "radio.h"
#include "ring.h"
#include "tg_backpack_contract.h"
#include "wifi.h"

#define CHECK_MS 250

static struct {
    int cmd, events;                    /* netlink for commands (it owns the AP: closing it stops the AP); the registration */
    int tx;                             /* netlink for radio_send, from another thread; under tx_lock */
    pthread_mutex_t tx_lock;
    int loaded, had_stock;
    uint8_t mac[6];                     /* the interface's before the UID */
    uint8_t uid[6];
    int has_mac;
    uint64_t driver;                    /* the copy's number (wifi_driver_id), 0 not known */
    int beside;                         /* this opening listens on the second interface */
    int mute;                           /* as a group owner: it must not send */
    int again;                          /* and it was opened while Network ran */
    long long opened;
    int settled;                        /* and wlan* is as it was found: Network may have it */
    long long checked;
    ring_t ring;
    char run[200];
} g = { .cmd = -1, .events = -1, .tx = -1, .tx_lock = PTHREAD_MUTEX_INITIALIZER };
static int g_taken;                     /* frames since the opening, -1 once one was not; under tx_lock */

static long long g_busy_at;              /* when another Wi-Fi was last seen holding the radio, 0 never */

/* Also while the network mod's link is coming up, before its daemons run: the radio is given back first */
static int g_beside;
void radio_beside(int on) { g_beside = on ? 1 : 0; }

static int g_sends;
void radio_sends(int on) { g_sends = on ? 1 : 0; }

/* Network is waited for by its own lock and state, so only another one leaves quiet_ms behind when it will be beside */
static int taken(void) {
    const int network = netmod_active(g.run), t = network || wifi_daemons();
    if (t && !(g_beside && network)) __atomic_store_n(&g_busy_at, now_ms(), __ATOMIC_RELAXED);
    return t;
}

/* A daemon that is not Network's. Both are looked at one after the other, and Network can come or go in between. It says so before its
 * daemon runs and until that has ended: so after a daemon was seen it is asked for Network, and both once more */
static int others_daemon(void) { return wifi_daemons() && !netmod_active(g.run) && wifi_daemons() && !netmod_active(g.run); }

/* While listening: another Wi-Fi that this one cannot stay beside */
static int disturbed(void) {
    if (!g.beside) return taken();
    if (!others_daemon()) return 0;
    __atomic_store_n(&g_busy_at, now_ms(), __ATOMIC_RELAXED);
    return 1;
}

int radio_other_wifi(void) { return (netmod_active(g.run) ? 2 : 0) | (wifi_daemons() ? 1 : 0); }

/* Opening beside a Network that runs. Each of these tries might cost Network its Wi-Fi, so after three bad ones it is left
 * alone for five minutes, as "armed" is not known meanwhile: Network's restart brings the way back that is known to work.
 * A chip that crashed has another driver by then, and is not tried at all */
#define AGAIN_BAD 3
#define AGAIN_PAUSE_MS TG_BACKPACK_RADIO_PAUSE_MAX_MS
#define UNJOINED_MS 20000               /* so long Network may look for its access point first */
static struct {
    int bad;                            /* tries in a row that failed, or were lost within steady_ms */
    long long until;                    /* none before this */
    long long unjoined;                 /* since when Network has no channel, 0 it has one */
    int needs_restart, waits;           /* what the last radio_open found: radio_holder, radio_waits */
} g_live;

int radio_waits(void) { return g_live.waits; }
void radio_again_anew(void) { g_live.bad = 0, g_live.until = 0; }

static int g_again;
void radio_again(int on) { g_again = on ? 1 : 0; }

static void again_bad(void) {
    if (++g_live.bad < AGAIN_BAD) return;
    g_live.bad = AGAIN_BAD - 1;         /* after the pause one is enough */
    g_live.until = now_ms() + AGAIN_PAUSE_MS;
}

const char *radio_holder(void) {
    if (!netmod_active(g.run)) return "Goggles' Wi-Fi is on";
    if (!g_beside) return "The Network mod has the Wi-Fi";
    return g_live.needs_restart ? "Restart Network once" : "Wi-Fi connecting";
}

/* Another one than Network had it less than quiet_ms ago */
static int just_left(void) {
    const long long at = __atomic_load_n(&g_busy_at, __ATOMIC_RELAXED);
    return at && now_ms() - at < TG_BACKPACK_RADIO_QUIET_MS;
}

/* Taken, or given back less than quiet_ms ago: not yet ours again */
static int not_free(void) { return taken() || just_left(); }

/* ---- the driver ---- */

static int (*g_may)(void);
void radio_may_change(int (*fn)(void)) { g_may = fn; }
static int may(void) { return !g_may || g_may(); }

static int (*g_may_send)(void);
void radio_may_send(int (*fn)(void)) { g_may_send = fn; }
static int silenced(void) { return g_may_send && !g_may_send(); }

/* No copy is loaded any more: DJI's driver, if it was loaded before the copy. The record goes last, so that a crash
 * before that is made good by the next to look (radio_recover, load), and stays when the driver is not back: RADIO_BUSY
 * not now, -1 refused */
static int changed_back(int had_stock) {
    owner_mark(0);
    if (had_stock && !may()) return RADIO_BUSY;
    if (had_stock && wifi_driver_stock()) return -1;
    owner_record_drop(g.run);
    return 0;
}

/* The loaded driver is the copy of the run that wrote the record. DJI's software loads its own under the same name after a
 * crash of the chip, and the mark stays. unsure: the answer when the record has no number */
static int is_copy(const owner_record_t *r, int unsure) {
    if (!owner_marked() || !wifi_driver_loaded()) return 0;
    return r->driver ? r->driver == wifi_driver_id() : unsure;
}

static int load(const char *run, char *err, size_t n) {
    /* the file is checked before anything is unloaded: another firmware's driver stays as it is */
    if (!wifi_driver_fits()) { snprintf(err, n, "another firmware's %s", TG_BACKPACK_RADIO_MODULE); return -1; }
    /* our copy is still loaded since an earlier run this boot (it gave the radio to another Wi-Fi, or died): taken as
     * it is, with what that run kept for giving it back; never DJI's driver taken for the stock one */
    owner_record_t r;
    owner_record_load(run, &r);
    if (is_copy(&r, 1)) {
        g.had_stock = r.stock;
        memcpy(g.mac, r.mac, 6);
        g.has_mac = r.has_mac;
        g.driver = r.driver;
        g.loaded = 1;
        return 0;
    }
    if (g.again) { g_live.needs_restart = 1; return RADIO_BUSY; }      /* another one since joins(): not under Network */
    if (wifi_driver_prepare()) {
        snprintf(err, n, "cannot load " TG_BACKPACK_RADIO_MODULE_DEP_NAME ": %s", strerror(errno));
        return -1;
    }
    /* DJI's driver was loaded: it is, or a run that was killed says that it had just unloaded it */
    owner_record_t was;
    g.had_stock = (owner_record_load(run, &was) == 0 && was.stock) || wifi_driver_loaded();
    /* kept before anything changes, and the mark before the copy: a crash at any point finds what to give back */
    owner_record_t keep = { .stock = g.had_stock };
    if (owner_record_save(run, &keep)) { snprintf(err, n, "cannot write in %s", run); return -1; }
    if (!may()) { snprintf(err, n, "not now: an aircraft"); if (wifi_driver_loaded() || !g.had_stock) owner_record_drop(run); return -1; }
    if (wifi_driver_remove()) snprintf(err, n, "cannot unload the Wi-Fi driver: %s", strerror(errno));
    else if (!may()) snprintf(err, n, "not now: an aircraft");
    else if (owner_mark(1)) snprintf(err, n, "cannot mark the radio as changed");
    else if (wifi_driver_copy(run, err, n) == 0) {
        g.loaded = 1;
        /* not kept: only the way back beside a Network that runs is closed */
        keep.driver = wifi_driver_id();
        g.driver = owner_record_save(run, &keep) ? 0 : keep.driver;
        return 0;
    }
    /* no copy is loaded: an earlier crash's went above */
    return changed_back(g.had_stock) == -1 ? RADIO_STUCK : -1;
}

/* The copy unloaded, and DJI's driver back if it was loaded before it. 0, RADIO_BUSY not now, -1 refused */
static int unload(int had_stock) {
    if (!may()) return RADIO_BUSY;
    return wifi_driver_remove() ? -1 : changed_back(had_stock);
}

static volatile sig_atomic_t g_cancel;
void radio_cancel(void) { g_cancel = 1; }

static int find_interface(void) {
    for (long long end = now_ms() + TG_BACKPACK_RADIO_IFACE_WAIT_MS; now_ms() < end && !g_cancel; nap_ms(100))
        if (wifi_look() == 0) return 0;
    return -1;
}

/* The interface has the address it had before the UID; also when that one is not known */
static int own_address(void) {
    uint8_t mac[6];
    return !g.has_mac || (wifi_address(mac) == 0 && !memcmp(mac, g.mac, 6));
}

/* down, the UID as its address, an access point, up */
static int interface_up(const uint8_t uid[6]) {
    if (wifi_up(0)) return -1;
    if (!g.has_mac && wifi_address(g.mac) == 0) g.has_mac = 1;
    /* before the UID: a crash from here on finds what to give back */
    owner_record_t keep = { .stock = g.had_stock, .has_mac = g.has_mac, .driver = g.driver };
    memcpy(keep.mac, g.mac, 6);
    return owner_record_save(g.run, &keep) || wifi_set_address(uid) || wifi_ap(g.cmd) || wifi_up(1) ? -1 : 0;
}

/* The interface as it was before the listening: no access point, down, a station, its own address (the UID must not
 * outlive the listening). fd: a netlink socket. -1: not a station again */
static int give_interface(int fd) {
    wifi_ap_stop(fd);
    const int rc = wifi_up(0) || wifi_station(fd) ? -1 : 0;
    wifi_up(0);
    if (g.has_mac) wifi_set_address(g.mac);
    return rc;
}

/* Beside wlan*. An access point cannot be made with an address, and the driver takes a new one only while the interface
 * is a station, of which it has one at a time. So wlan* is an access point for a moment, down and sending nothing; the
 * second interface becomes the station, takes the UID, turns into a group owner, which opens it in the chip with that
 * address; and wlan* is a station again. Its address is never another one */
static int second_up(const uint8_t uid[6]) {
    uint8_t own[6], now[6];
    g.settled = 0;
    if (give_interface(g.cmd) || wifi_address(own)) return -1;     /* as it was, whatever an earlier run left */
    if (wifi_ap(g.cmd) || wifi_second_add(g.cmd, 0) || wifi_set_address(uid) || wifi_group(g.cmd)) return -1;
    if (wifi_address(now) || memcmp(now, uid, 6)) return -1;        /* the driver says yes also when it takes none */
    wifi_select(0);
    if (wifi_station(g.cmd) || wifi_address(now) || memcmp(now, own, 6)) return -1;
    g.settled = 1;
    wifi_select(1);
    return wifi_up(1);
}

/* The same for sending. The driver takes an address for a P2P client too, which it has beside a station: so wlan* stays
 * one, and the access point is opened last, in a context of the chip that nothing else closes */
static int second_ap(const uint8_t uid[6]) {
    uint8_t own[6], now[6];
    g.settled = 0;
    if (give_interface(g.cmd) || wifi_address(own)) return -1;     /* as it was, whatever an earlier run left */
    g.settled = 1;
    if (wifi_second_add(g.cmd, 1) || wifi_set_address(uid) || wifi_ap(g.cmd)) return -1;
    if (wifi_address(now) || memcmp(now, uid, 6)) return -1;        /* the driver says yes also when it takes none */
    wifi_select(0);
    const int same = wifi_address(now) == 0 && !memcmp(now, own, 6);
    wifi_select(1);
    return same ? wifi_up(1) : -1;
}

/* While Network runs: wlan* is only looked at. The second interface begins as a P2P client, which the driver has beside a
 * station and which takes an address, and becomes the group owner. Read in the driver's source, as second_ap */
static int second_again(const uint8_t uid[6]) {
    uint8_t own[6], now[6];
    g.settled = 1;
    if (wifi_address(own) || wifi_second_add(g.cmd, 1) || wifi_set_address(uid) || wifi_group(g.cmd)) return -1;
    if (wifi_address(now) || memcmp(now, uid, 6)) return -1;        /* the driver says yes also when it takes none */
    wifi_select(0);
    const int same = wifi_address(now) == 0 && !memcmp(now, own, 6);
    wifi_select(1);
    return same ? wifi_up(1) : -1;
}

static int second(const uint8_t uid[6]) { return g.again ? second_again(uid) : g.mute ? second_up(uid) : second_ap(uid); }

/* What was changed of the interfaces is given back; wlan* is not touched when it is another Wi-Fi's by now */
static int give_all(int fd) {
    if (!g.beside) return give_interface(fd);
    const int rc = wifi_second_remove(fd);
    if (g.settled || rc || wifi_daemons()) return rc;
    g.settled = give_interface(fd) == 0;
    return g.settled ? 0 : -1;
}

static void (*g_others)(const uint8_t *);
void radio_others(void (*fn)(const uint8_t *frame)) { g_others = fn; }

/* ---- the whole ---- */

static int listen_up(const uint8_t uid[6], char *err, size_t n) {
    const char *what;
    memcpy(g.uid, uid, 6);
    if (find_interface()) what = "no Wi-Fi interface";
    else if ((g.cmd = wifi_socket()) < 0 || wifi_families(g.cmd, 1))
        what = "no netlink to the driver";
    else if (g.beside && second(uid)) what = "no second interface";
    else if (!g.beside && interface_up(uid)) what = "cannot bring the interface up";
    else if (wifi_ap_start(g.cmd, uid)) what = "cannot hold channel 1";
    else if ((g.events = wifi_register()) < 0) what = "cannot register for the frames";
    else if (ring_open(&g.ring, uid, wifi_chip_read, &g.cmd)) what = "cannot read the Wi-Fi chip";
    else {
        g.ring.other = g_others;
        const int tx = wifi_socket();
        pthread_mutex_lock(&g.tx_lock);
        g.tx = tx;
        g_taken = 0;
        pthread_mutex_unlock(&g.tx_lock);
        return 0;
    }
    snprintf(err, n, "%s", what);
    return -1;
}

/* ---- giving the radio to another Wi-Fi ---- */

/* How long to wait for Network's state lock, which it holds only to read or write its state file */
#define NETWORK_WAIT_MS 2000

/* How long a start or a stop waits for a recovery under way in another process: unloading and loading the driver */
#define RECOVERY_WAIT_MS 5000

static int g_handed;                    /* another Wi-Fi has the radio, or is about to: this listening is over */
static int g_ready;                     /* and what it needs of the interface is done */
static volatile int g_guard_stop;
static pthread_t g_guard;
static int g_guarding;

/* At once and without unloading anything, from any thread, on its own netlink socket fd (the main thread may be
 * waiting on g.cmd for the chip; what it reads meanwhile of the selected interface may be wrong, and g_handed makes that
 * RADIO_BUSY): no more sending, no frames registered, the access point stopped (which also ends
 * g.cmd's ownership of it, so closing g.cmd later stops nobody's), and while no hostapd or wpa_supplicant runs yet,
 * the interface down, a station, its own address. The copy of the driver stays loaded, the mark with it; the other
 * Wi-Fi runs on it. radio_close leaves the rest, and calls this again once the guard has ended: what the guard could
 * not do (no socket, a call that failed) is done then */
static void hand_over(int fd) {
    __atomic_store_n(&g_handed, 1, __ATOMIC_RELEASE);
    pthread_mutex_lock(&g.tx_lock);
    if (g.tx >= 0) close(g.tx);
    g.tx = -1;
    pthread_mutex_unlock(&g.tx_lock);
    const int events = __atomic_exchange_n(&g.events, -1, __ATOMIC_ACQ_REL);
    if (events >= 0) close(events);
    if (g_ready || fd < 0 || !wifi_there()) return;
    if (g.beside) { g_ready = give_all(fd) == 0; return; }
    if (wifi_daemons()) { wifi_ap_stop(fd); g_ready = 1; }
    else g_ready = give_interface(fd) == 0;
}

/* ---- noticing another Wi-Fi ---- */

/* What is watched for one, from before radio_open looks whether there is one, so that none falls in between:
 * - the network mod's state file, the moment it is published (it writes a temporary file and links or renames it). Its
 *   run directory may not exist yet: the run root is watched for it;
 * - DJI's: its software writes the interface's address to a file before it loads the driver, brings the interface up
 *   and runs hostapd or wpa_supplicant. Handed over then, the interface has its own address again by the time DJI's
 *   daemon reads it;
 * - hostapd and wpa_supplicant run by anybody else: their files are opened to be run, and also to be read, so it only
 *   makes the guard look for the process. */
static struct {
    int in, net, dji;                   /* inotify and its watches */
    int stop;                           /* an eventfd: the guard is to end */
    int all;                            /* each of them is watched: nothing is looked for by the clock */
} g_watch = { .in = -1, .net = -1, .dji = -1, .stop = -1 };

static int watch(const char *dir) { return inotify_add_watch(g_watch.in, dir, IN_CREATE | IN_MOVED_TO | IN_ONLYDIR); }

/* Also again: Network's directory may just have been created */
static void watch_network(void) {
    char net[260];
    netmod_dir(g.run, net, sizeof net);
    g_watch.net = watch(net);
}

static void watch_stop(void) {
    if (g_watch.in >= 0) close(g_watch.in);
    if (g_watch.stop >= 0) close(g_watch.stop);
    g_watch.in = g_watch.stop = -1;
}

static void watch_start(void) {
    char root[220];
    snprintf(root, sizeof root, "%s/..", g.run);
    g_watch.stop = eventfd(0, EFD_CLOEXEC);
    g_watch.in = inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
    const int up = watch(root);
    watch_network();
    g_watch.dji = inotify_add_watch(g_watch.in, TG_BACKPACK_RADIO_DJI_START_DIR, IN_CLOSE_WRITE | IN_MOVED_TO | IN_ONLYDIR);
    const int ap = inotify_add_watch(g_watch.in, TG_BACKPACK_RADIO_HOSTAPD, IN_OPEN);
    const int sta = inotify_add_watch(g_watch.in, TG_BACKPACK_RADIO_WPA_SUPPLICANT, IN_OPEN);
    g_watch.all = g_watch.stop >= 0 && up >= 0 && g_watch.dji >= 0 && ap >= 0 && sta >= 0;
}

int radio_events(void) { return g_watch.all; }

/* Takes what has happened: 1 when DJI's software has begun to start its Wi-Fi */
static int watch_read(void) {
    char buf[4096] __attribute__((aligned(__alignof__(struct inotify_event))));
    int dji = 0;
    for (ssize_t n; (n = read(g_watch.in, buf, sizeof buf)) > 0; )
        for (const char *p = buf; p < buf + n; ) {
            const struct inotify_event *e = (const void *)p;
            if (e->wd == g_watch.dji && e->len && !strcmp(e->name, TG_BACKPACK_RADIO_DJI_START_FILE)) dji = 1;
            p += sizeof *e + e->len;
        }
    watch_network();
    return dji;
}

/* Apart from the loop, which can wait 3 s on the chip */
static void *guard(void *arg) {
    (void)arg;
    const int fd = wifi_socket();
    while (!g_guard_stop) {
        struct pollfd p[2] = { { g_watch.in, POLLIN, 0 }, { g_watch.stop, POLLIN, 0 } };
        const int n = poll(p, 2, g_watch.all && !g_may_send ? -1 : TG_BACKPACK_RADIO_GUARD_MS);
        const int dji = n > 0 && p[0].revents && watch_read();
        if (g_guard_stop) break;
        if (dji) __atomic_store_n(&g_busy_at, now_ms(), __ATOMIC_RELAXED);      /* its daemon comes in a moment */
        /* nothing happened, and every event is watched: only the aircraft is looked for */
        if (dji || silenced() || ((n || !g_watch.all) && disturbed())) { hand_over(fd); break; }
    }
    if (fd >= 0) close(fd);
    return NULL;
}

static void guard_stop(void) {
    if (!g_guarding) return;
    g_guard_stop = 1;
    if (g_watch.stop >= 0) eventfd_write(g_watch.stop, 1);
    pthread_join(g_guard, NULL);
    g_guarding = 0;
}

static int (*g_before_change)(void);
void radio_before_change(int (*fn)(void)) { g_before_change = fn; }

/* Network has a channel, or has looked for one long enough: there may be none in reach */
static int joined(void) {
    if (wifi_look()) return 0;
    const int fd = wifi_socket();
    const int mhz = fd >= 0 && !wifi_families(fd, 0) ? wifi_mhz(fd) : 0;
    if (fd >= 0) close(fd);
    const long long now = now_ms();
    if (mhz) g_live.unjoined = 0;
    else if (!g_live.unjoined) g_live.unjoined = now;
    return mhz || now - g_live.unjoined >= UNJOINED_MS;
}

/* Whether it can be opened beside the Network that runs; the radio's lock is held. 0, or RADIO_BUSY with the reason in g_live */
static int joins(const char *run) {
    owner_record_t r;
    if (!g_again || owner_record_load(run, &r) || !is_copy(&r, 0) || now_ms() < g_live.until) g_live.needs_restart = 1;
    else if (!joined()) g_live.waits = 1;
    else return 0;
    return RADIO_BUSY;
}

/* 0: nobody else has it and it stays so until netmod_release; or RADIO_BUSY */
static int holds(const char *run) {
    /* Network waits for its lock while the driver is swapped and the access point comes up, then finds it handed over */
    if (netmod_hold(run, NETWORK_WAIT_MS)) return RADIO_BUSY;
    if (!taken()) return 0;             /* one may have started before */
    netmod_release();
    return RADIO_BUSY;
}

static int take(const uint8_t uid[6], const char *run, char *err, size_t n) {
    g_live.needs_restart = g_live.waits = 0;
    const int network = g_beside && netmod_active(run), again = network && !g_sends;
    if (network && !again) g_live.needs_restart = 1;
    if (again ? others_daemon() || just_left() : not_free()) return RADIO_BUSY;
    if (owner_take(run, RECOVERY_WAIT_MS)) { snprintf(err, n, "cannot take the radio's lock"); return -1; }
    if (again ? joins(run) : holds(run)) { owner_give(); return RADIO_BUSY; }
    if (g_before_change && g_before_change()) {
        snprintf(err, n, "cannot write in the data folder");
        netmod_release();
        owner_give();
        return -1;
    }
    g.beside = g_beside;
    g.mute = g_beside && !g_sends;
    g.again = again;
    const int loaded = load(run, err, n);
    if (loaded) { netmod_release(); owner_give(); return loaded; }
    g_handed = g_ready = 0;
    if (listen_up(uid, err, n) == 0) {
        g.opened = now_ms();
        g_live.unjoined = 0;
        if (!again) radio_again_anew();
        g_guard_stop = 0;
        g_guarding = pthread_create(&g_guard, NULL, guard, NULL) == 0;
        if (!g_guarding) g_watch.all = 0;       /* radio_receive looks */
        netmod_release();                /* the guard takes it from here, and what happened since watch_start */
        return 0;
    }
    netmod_release();
    if (again) again_bad();
    return radio_close() ? RADIO_STUCK : -1;
}

int radio_open(const uint8_t uid[6], const char *run, char *err, size_t n) {
    snprintf(g.run, sizeof g.run, "%s", run);
    watch_start();
    const int rc = take(uid, run, err, n);
    if (rc) watch_stop();
    return rc;
}

/* What failed, failed because the guard was handing the radio over meanwhile, or by itself */
static int lost(void) {
    if (__atomic_load_n(&g_handed, __ATOMIC_ACQUIRE)) return RADIO_BUSY;
    if (g.again && now_ms() - g.opened < TG_BACKPACK_RADIO_STEADY_MS) again_bad();
    return -1;
}

int radio_receive(uint8_t *frame, int ms) {
    if (__atomic_load_n(&g_handed, __ATOMIC_ACQUIRE)) return RADIO_BUSY;
    const long long now = now_ms();
    if (now - g.checked >= CHECK_MS) {
        g.checked = now;
        if (g.again && now - g.opened >= TG_BACKPACK_RADIO_STEADY_MS) g_live.bad = 0;
        if (!g_watch.all && (disturbed() || silenced())) return RADIO_BUSY;
        /* someone else's `network down` (Network's, after its crash) brings it down, and the chip then hears
         * nothing while the mod would say Ready */
        if (!wifi_running()) return lost();
    }
    const int n = ring_next(&g.ring, frame);            /* up to 3 s, when the chip does not answer */
    if (n < 0) return lost();
    if (n == 0) nap_ms(ms < TG_BACKPACK_RADIO_POLL_MS ? ms : TG_BACKPACK_RADIO_POLL_MS);
    return n;
}

/* A frame goes every 20 ms: a chip that stalls must not hold tx_lock, and radio_close with it, for long */
#define SEND_WAIT_MS 100

static int g_broadcast;

void radio_address(int broadcast) { __atomic_store_n(&g_broadcast, broadcast ? 1 : 0, __ATOMIC_RELEASE); }

int radio_send(const uint8_t *msp, size_t n) { return radio_send_to(msp, n, __atomic_load_n(&g_broadcast, __ATOMIC_ACQUIRE)); }

int radio_send_to(const uint8_t *msp, size_t n, int broadcast) {
    static const uint8_t everyone[6] = { 0xff, 0xff, 0xff, 0xff, 0xff, 0xff };
    uint8_t frame[RING_FRAME];
    const size_t len = espnow_frame(frame, sizeof frame, broadcast ? everyone : g.uid, g.uid, msp, n);
    if (!len) return -1;
    pthread_mutex_lock(&g.tx_lock);
    const int tried = g.tx >= 0 && !g.mute, rc = tried ? wifi_send(g.tx, frame, len, SEND_WAIT_MS) : -1;
    if (tried) g_taken = rc ? -1 : g_taken < 0 || g_taken == INT_MAX ? g_taken : g_taken + 1;
    pthread_mutex_unlock(&g.tx_lock);
    return rc;
}

int radio_taken(void) {
    pthread_mutex_lock(&g.tx_lock);
    const int n = g_taken;
    pthread_mutex_unlock(&g.tx_lock);
    return n;
}

/* Two ways. Another Wi-Fi wants the radio (it runs, or the network mod's link is starting): handed over as above,
 * nothing unloaded. Nobody: the access point stopped, the interface a station with its own address, the copy
 * unloaded and DJI's driver back if it was there */
int radio_close(void) {
    guard_stop();
    watch_stop();
    /* A Network in the middle of its up or down: another Wi-Fi, as far as unloading goes */
    const int held = !(g.beside && netmod_active(g.run)) && netmod_hold(g.run, NETWORK_WAIT_MS) == 0;     /* it runs: no use to wait */
    const int other = !held || __atomic_load_n(&g_handed, __ATOMIC_ACQUIRE) || taken() || !may();
    int rc = 0;
    if (other) hand_over(g.cmd);
    pthread_mutex_lock(&g.tx_lock);
    if (g.tx >= 0) close(g.tx);
    g.tx = -1;
    pthread_mutex_unlock(&g.tx_lock);
    const int events = __atomic_exchange_n(&g.events, -1, __ATOMIC_ACQ_REL);
    if (events >= 0) close(events);
    if (!other && g.cmd >= 0 && wifi_there() && give_all(g.cmd)) rc = -1;
    if (g.cmd >= 0) close(g.cmd);
    g.cmd = -1;
    /* Another Wi-Fi runs on this driver, or is about to: unloading it would cut that Wi-Fi off */
    if (g.loaded && !other && unload(g.had_stock) == -1) rc = -1;
    g.loaded = g.has_mac = g.beside = g.again = 0;
    g.driver = 0;
    netmod_release();
    owner_give();
    return rc;
}

/* What a run left changed: it died (a crash, SIGKILL after the 10 s of `down`), could not give the radio back, or
 * ended while another Wi-Fi ran on the copy of the driver. Given back as radio_close does, under both locks */
int radio_recover(const char *run, int patient) {
    snprintf(g.run, sizeof g.run, "%s", run);
    const int lock = owner_take(run, patient ? 0 : RECOVERY_WAIT_MS);
    if (lock) return lock == OWNER_HELD ? RADIO_BUSY : -1;      /* held: a run listens, or recovers */
    owner_record_t r;
    const int known = owner_record_load(run, &r) == 0;
    if (!owner_marked()) {                      /* no copy; a record: killed between unloading one driver and loading the other */
        const int rc = known ? changed_back(r.stock) : 0;
        owner_give();
        return rc;
    }
    memcpy(g.mac, r.mac, 6);
    g.has_mac = r.has_mac;
    const int there = wifi_look() == 0;
    /* free: also once Network's lock is held, so that it does not start meanwhile */
    const int free_now = may() && !(patient ? not_free() : taken()) && netmod_hold(run, NETWORK_WAIT_MS) == 0 && !taken();
    const owner_left_t left = owner_left(free_now, netmod_active(run) && !wifi_daemons(), !there || own_address());
    int rc = left == LEFT_ALL ? 0 : RADIO_BUSY;
    if (left != LEFT_WAIT && there && (g.cmd = wifi_socket()) >= 0) {
        if (!wifi_families(g.cmd, 0) && give_interface(g.cmd) && left == LEFT_ALL) rc = -1;
        close(g.cmd);
        g.cmd = -1;
    }
    const int gone = left == LEFT_ALL ? unload(r.stock) : 0;
    if (gone) rc = gone;
    g.has_mac = 0;
    netmod_release();
    owner_give();
    return rc;
}

ring_count_t radio_count(void) { return g.ring.count; }

int radio_wifi_mhz(void) { return g.beside && g.cmd >= 0 ? wifi_mhz(g.cmd) : 0; }
