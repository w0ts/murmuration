// SPDX-License-Identifier: AGPL-3.0-or-later
/* radio.c on a PC: who has the Wi-Fi and in which order it changes hands, with a pretended driver and interface in
 * place of wifi.c. The locks, the mark and Network's files are real ones in a temporary directory. */
#define _GNU_SOURCE
#include <stdlib.h>
#include <sys/file.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/wait.h>

#include "tg_backpack_contract.h"
/* what the guard watches, in the test's own directory */
#undef TG_BACKPACK_RADIO_DJI_START_DIR
#undef TG_BACKPACK_RADIO_HOSTAPD
#undef TG_BACKPACK_RADIO_WPA_SUPPLICANT
static char dji_dir[200], hostapd[240], wpa_supplicant[240];
#define TG_BACKPACK_RADIO_DJI_START_DIR dji_dir
#define TG_BACKPACK_RADIO_HOSTAPD hostapd
#define TG_BACKPACK_RADIO_WPA_SUPPLICANT wpa_supplicant

#include "../src/espnow.c"
#include "../src/netmod.c"
#include "../src/owner.c"
#include "../src/radio.c"
#include "../src/ring.c"

static int failed;
#define CHECK(c, what) do { if (!(c)) { printf("FAIL %s (line %d)\n", what, __LINE__); failed = 1; } } while (0)

static const uint8_t OWN[6] = { 0x40, 1, 2, 3, 4, 5 }, THE_UID[6] = { 0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc };
static char run_dir[200], net_dir[200];

/* The goggles' Wi-Fi, shared with the children so that it outlives one that is killed */
enum { NO_DRIVER, STOCK, COPY };
enum { STATION, ACCESS_POINT, GROUP };
static struct {
    int driver, up, ap, station, daemons;
    uint8_t mac[6];
    int other_firmware, copy_refused, no_interface;
    int calls, die_at;                  /* the call before which the process is killed, 0 never */
    int cut_off;                        /* the driver was unloaded under a running Wi-Fi */
    int unlocked;                       /* the driver changed while Network could start */
    int guard_blind, station_fails;     /* the guard gets no socket; so many calls that make a station fail */
    int second, second_up, second_type; /* the interface beside: there, up, STATION, ACCESS_POINT or GROUP */
    uint8_t second_mac[6];
    int no_second, deaf_mac;            /* the driver refuses one; it takes no address and says yes */
    int own_lost;                       /* wlan* was seen with another address, or taken from under another Wi-Fi */
    int mhz;
    int meets;                          /* DJI's software starts its Wi-Fi in the middle of a call of radio_receive's */
    long long now;
} *w;

static void step(void) { if (++w->calls == w->die_at) raise(SIGKILL); }

long long now_ms(void) { return __atomic_load_n(&w->now, __ATOMIC_RELAXED); }
void nap_ms(int ms) { __atomic_add_fetch(&w->now, ms, __ATOMIC_RELAXED); }

static void driver(int d) {
    char p[260];
    snprintf(p, sizeof p, "%s/" TG_BACKPACK_RADIO_NETWORK_STATE_FILE ".lock", net_dir);
    const int fd = open(p, O_RDWR | O_CREAT, 0644);
    if (fd >= 0 && flock(fd, LOCK_EX | LOCK_NB) == 0) w->unlocked = 1;
    if (fd >= 0) close(fd);
    w->driver = d;
    w->up = w->ap = w->second = w->second_up = 0;
    w->station = 1;
    memcpy(w->mac, OWN, 6);
}

static int on_second;                       /* the selected interface */

static void (*at_daemons)(void);            /* once, in the middle of a look for daemons */
int wifi_daemons(void) {
    void (*const now)(void) = at_daemons;
    const int seen = __atomic_load_n(&w->daemons, __ATOMIC_RELAXED);
    if (!now) return seen;
    at_daemons = NULL;
    now();
    return seen || __atomic_load_n(&w->daemons, __ATOMIC_RELAXED);
}
int wifi_driver_loaded(void) { return w->driver != NO_DRIVER; }
int wifi_driver_fits(void) { return !w->other_firmware; }
int wifi_driver_prepare(void) { step(); return 0; }
int wifi_driver_remove(void) { step(); if (w->daemons) w->cut_off = 1; driver(NO_DRIVER); step(); return 0; }
int wifi_driver_stock(void) { step(); if (w->driver == NO_DRIVER) driver(STOCK); return 0; }
int wifi_driver_copy(const char *run, char *err, size_t n) {
    (void)run;
    step();
    if (w->copy_refused) { snprintf(err, n, "refused"); return -1; }
    driver(COPY);
    step();
    return 0;
}
int wifi_look(void) { on_second = 0; return w->driver == NO_DRIVER || w->no_interface ? -1 : 0; }
int wifi_there(void) { return w->driver != NO_DRIVER && !w->no_interface && (!on_second || w->second); }
void wifi_select(int second) { on_second = second; }
int wifi_up(int up) {
    step();
    if (on_second) { if (!w->second) return -1; w->second_up = up; if (!up) w->ap = 0; return 0; }
    if (w->daemons) w->own_lost = 1;
    if (!up && !w->second) w->ap = 0;
    __atomic_store_n(&w->up, up, __ATOMIC_RELEASE);
    return 0;
}
int wifi_second_add(int fd) {
    (void)fd;
    step();
    if (w->no_second || w->second || w->station) return -1;     /* one station at a time */
    w->second = 1;
    w->second_up = 0;
    w->second_type = STATION;
    memset(w->second_mac, 0x77, 6);
    on_second = 1;
    return 0;
}
int wifi_second_remove(int fd) { (void)fd; step(); if (w->second) w->ap = 0; w->second = w->second_up = on_second = 0; return 0; }
int wifi_group(int fd) { (void)fd; step(); if (!on_second || w->second_up) return -1; w->second_type = GROUP; return 0; }
int wifi_mhz(int fd) { (void)fd; return w->mhz; }
enum { NOTHING, IN_CHECK, IN_READ };
static pthread_t main_thread;
static void dji_starts(void);
static void met(int in) { if (w->meets == in) { w->meets = NOTHING; dji_starts(); } }
int wifi_running(void) { met(IN_CHECK); return on_second ? w->second && w->second_up : __atomic_load_n(&w->up, __ATOMIC_ACQUIRE); }
int wifi_address(uint8_t mac[6]) { memcpy(mac, on_second ? w->second_mac : w->mac, 6); return 0; }
int wifi_set_address(const uint8_t mac[6]) {
    step();
    if (on_second ? w->second_up : w->up) return -1;
    if (on_second && !w->deaf_mac && w->second_type == STATION) memcpy(w->second_mac, mac, 6);
    if (!on_second) memcpy(w->mac, mac, 6);
    return 0;
}
int wifi_socket(void) { return w->guard_blind && !pthread_equal(pthread_self(), main_thread) ? -1 : open("/dev/null", O_RDWR); }
int wifi_families(int fd, int chip) { (void)fd; (void)chip; return w->driver == NO_DRIVER ? -1 : 0; }
int wifi_station(int fd) {
    (void)fd;
    step();
    if (w->station_fails) { w->station_fails--; return -1; }
    if (on_second || w->up || (w->second && w->second_type == STATION)) return -1;
    w->station = 1;
    return 0;
}
int wifi_ap(int fd) { (void)fd; step(); if (on_second || w->up) return -1; w->station = 0; return 0; }
int wifi_ap_start(int fd, const uint8_t uid[6]) {
    (void)fd; (void)uid;
    step();
    w->ap = on_second ? w->second_up && w->second_type == GROUP : w->up && !w->station;
    return w->ap ? 0 : -1;
}
void wifi_ap_stop(int fd) { (void)fd; step(); w->ap = 0; }
int wifi_register(void) { return wifi_socket(); }
int wifi_send(int fd, const uint8_t *f, size_t n, int ms) { (void)fd; (void)f; (void)n; (void)ms; return 0; }
int wifi_chip_read(void *fd, uint32_t addr, uint8_t *out, int words) {
    (void)fd; (void)addr;
    met(IN_READ);
    memset(out, 0, 4 * (size_t)words);
    return wifi_there() && (on_second ? w->second_up : w->up) ? 0 : -1;
}

static int marked(void) {
    char p[260];
    struct stat st;
    snprintf(p, sizeof p, "%s/" TG_BACKPACK_RADIO_LOCK_FILE, run_dir);
    return stat(p, &st) == 0 && st.st_size > 0;
}

static int recorded(void) {
    char p[260];
    snprintf(p, sizeof p, "%s/" TG_BACKPACK_RADIO_RESTORE_FILE, run_dir);
    return access(p, F_OK) == 0;
}

/* As before the mod: this driver, the interface's own address, a station, no access point, nothing kept */
static int as_before(int stock) {
    return w->driver == stock && !w->ap && !w->second && w->station && !memcmp(w->mac, OWN, 6) && !marked() && !recorded();
}

static int listens(void) { return w->driver == COPY && w->up && w->ap && !memcmp(w->mac, THE_UID, 6) && marked(); }

/* wlan* as the driver made it, and free for Network */
static int own_free(void) { return !w->up && w->station && !memcmp(w->mac, OWN, 6) && !w->own_lost; }

static int listens_beside(void) {
    return w->driver == COPY && w->second_up && w->second_type == GROUP && w->ap && !memcmp(w->second_mac, THE_UID, 6) && marked();
}

/* A new pretended Wi-Fi and a process that has not seen another one */
static void anew(int driver_now) {
    memset(w, 0, sizeof *w);
    w->now = 1000000;
    w->driver = driver_now;
    w->station = 1;
    memcpy(w->mac, OWN, 6);
    g_busy_at = 0;
}

/* Network's link, as its own state file says it; NULL: none */
static void network(const char *state) {
    char p[260], tmp[270], text[200], me[80];
    snprintf(p, sizeof p, "%s/" TG_BACKPACK_RADIO_NETWORK_STATE_FILE, net_dir);
    if (!state) { unlink(p); return; }
    snprintf(tmp, sizeof tmp, "%s.tmp", p);
    tg_status_self(me, sizeof me);
    snprintf(text, sizeof text, "state=%s\nlink=wifi\n%s", state, me);
    const int fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    CHECK(fd >= 0 && write(fd, text, strlen(text)) == (ssize_t)strlen(text), "Network's state written");
    close(fd);
    rename(tmp, p);
}

/* what in a process of its own that is killed before its die_at-th step, or once it is through: how many it took */
static int killed_at(int die_at, void (*what)(void)) {
    w->calls = 0;
    w->die_at = die_at;
    const pid_t child = fork();
    if (!child) { what(); raise(SIGKILL); }
    waitpid(child, NULL, 0);
    w->die_at = 0;
    w->ap = w->second = w->second_up = 0;       /* the kernel stops and removes them with their owner's socket */
    return w->calls;
}

static void opening(void) { char err[160]; radio_open(THE_UID, run_dir, err, sizeof err); }
static void open_and_close(void) { opening(); radio_close(); }
static void recovering(void) { radio_recover(run_dir, 0); }

static void whole(void) {
    char err[160] = "";
    for (int before = NO_DRIVER; before <= STOCK; before++) {
        anew(before);
        CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == 0 && listens(), "listening");
        CHECK(radio_close() == 0 && as_before(before), "and given back as it was");
        CHECK(!w->unlocked, "Network could not start while the driver changed");
    }
}

/* What is called before each opening that changes something: how often, and whether the Wi-Fi was as it was */
static int told, told_late, told_no;
static int before(void) {
    told++;
    if (w->calls || !as_before(w->driver)) told_late = 1;
    return told_no;
}

static void refusals(void) {
    char err[160] = "";
    radio_before_change(before);
    anew(STOCK);
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == 0 && told == 1 && !told_late, "told once, before anything changes");
    radio_close();
    anew(STOCK);
    w->daemons = 1;
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == RADIO_BUSY && told == 1, "a radio in use: not told");
    anew(STOCK);
    told_no = 1;
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == -1 && told == 2 && w->calls == 0 && as_before(STOCK), "it says no: not touched");
    radio_before_change(NULL);
    anew(STOCK);
    w->other_firmware = 1;
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == -1 && w->calls == 0, "another firmware's driver: not touched");
    anew(STOCK);
    w->copy_refused = 1;
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == -1 && !strcmp(err, "refused") && as_before(STOCK), "the copy refused: DJI's back");
    anew(STOCK);
    w->no_interface = 1;
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == -1 && as_before(STOCK), "no interface: DJI's back");
    anew(STOCK);
    w->daemons = 1;
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == RADIO_BUSY && w->calls == 0, "DJI's Wi-Fi is on: not touched");
    anew(STOCK);
    network("starting");
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == RADIO_BUSY && w->calls == 0, "Network is starting: not touched");
    network(NULL);
    CHECK(radio_recover("/nowhere/backpack", 1) == -1, "no lock to take: a failure, not a radio in use for ever");
}

/* Killed at any step of a run's start or stop, what is left is given back; also when that is killed in its turn */
static void killed(void) {
    for (int before = NO_DRIVER; before <= STOCK; before++) {
        int steps = 1000;
        for (int k = 1; k <= steps + 1; k++) {
            anew(before);
            steps = killed_at(k, open_and_close);
            CHECK(radio_recover(run_dir, 0) == 0, "recovered");
            if (!as_before(before)) { printf("FAIL killed at step %d of %d, driver before %d: driver %d\n", k, steps, before, w->driver); failed = 1; }
            if (k > steps) break;
        }
        CHECK(steps > 10, "steps were counted");
        for (int k = 1; ; k++) {
            anew(before);
            killed_at(0, opening);
            CHECK(listens() || (w->driver == COPY && marked()), "killed while listening: the copy, marked");
            steps = killed_at(k, recovering);
            CHECK(radio_recover(run_dir, 0) == 0, "recovered after a recovery that was killed");
            if (!as_before(before)) { printf("FAIL recovery killed at step %d, driver before %d: driver %d\n", k, before, w->driver); failed = 1; }
            if (k > steps) break;
        }
        /* or the next run takes over what is left, and gives it back */
        char err[160];
        steps = 1000;
        for (int k = 1; k <= steps; k++) {
            anew(before);
            steps = killed_at(k, open_and_close);
            CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == 0 && listens(), "a new run listens after a kill");
            if (radio_close() || !as_before(before)) { printf("FAIL new run after a kill at step %d, driver before %d: driver %d\n", k, before, w->driver); failed = 1; }
        }
    }
}

static void opened(const char *path, const char *text) {
    const int fd = open(path, text ? O_WRONLY | O_CREAT | O_TRUNC : O_RDONLY, 0644);
    CHECK(fd >= 0 && (!text || write(fd, text, strlen(text)) > 0), path);
    close(fd);
}

static int handed(int ms) {
    for (; ms > 0 && !__atomic_load_n(&g_handed, __ATOMIC_ACQUIRE); ms -= 10) usleep(10000);   /* the guard's thread */
    return __atomic_load_n(&g_handed, __ATOMIC_ACQUIRE);
}

/* Another Wi-Fi starts while listening */
enum { NETWORK, DJI, A_DAEMON, UNWATCHED };     /* Network says so first; DJI's software too; somebody's hostapd just runs */
static void handing_over(int who) {
    char err[160], p[300];
    uint8_t frame[RING_FRAME];
    anew(STOCK);
    if (who == UNWATCHED) CHECK(!unlink(wpa_supplicant), "one that cannot be watched");
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == 0 && radio_events() == (who != UNWATCHED), "listening, by events or not");
    if (who != UNWATCHED) {
        opened(hostapd, NULL);          /* read by somebody: no hostapd runs */
        snprintf(p, sizeof p, "%s/hostapd.conf", dji_dir);
        opened(p, "x");
        CHECK(!handed(150) && listens(), "a file read or another one written: nothing is handed over");
    }
    if (who == NETWORK) network("starting");
    else if (who == DJI) {
        snprintf(p, sizeof p, "%s/" TG_BACKPACK_RADIO_DJI_START_FILE, dji_dir);
        opened(p, "x");
    } else {
        __atomic_store_n(&w->daemons, 1, __ATOMIC_RELAXED);
        if (who == A_DAEMON) opened(hostapd, NULL);
    }
    CHECK(handed(5000) && radio_receive(frame, 1) == RADIO_BUSY, "handed over");
    __atomic_store_n(&w->daemons, 1, __ATOMIC_RELAXED);
    CHECK(radio_close() == 0 && w->driver == COPY && !w->cut_off && !w->ap && marked(), "the driver stays while it is in use");
    if (who == NETWORK || who == DJI) CHECK(!w->up && w->station && !memcmp(w->mac, OWN, 6), "it found the interface's own address");
    CHECK(radio_recover(run_dir, 1) == RADIO_BUSY && w->driver == COPY, "nor is it taken while in use");
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == RADIO_BUSY, "nor does another run take it");
    w->daemons = 0;
    network(NULL);
    w->now += TG_BACKPACK_RADIO_QUIET_MS + 1;
    CHECK(radio_recover(run_dir, 1) == 0 && as_before(STOCK) && !w->cut_off, "given back once it has stopped");
    if (who == UNWATCHED) opened(wpa_supplicant, "x");
}

/* DJI's software says that it starts its Wi-Fi, and the guard has taken the interface down for it */
static void dji_starts(void) {
    char p[300];
    snprintf(p, sizeof p, "%s/" TG_BACKPACK_RADIO_DJI_START_FILE, dji_dir);
    opened(p, "x");
    CHECK(handed(5000), "the guard saw it");
    for (int ms = 5000; ms > 0 && __atomic_load_n(&w->up, __ATOMIC_ACQUIRE); ms -= 10) usleep(10000);
}

/* The guard hands the radio over while radio_receive looks at the interface, or reads the chip: what then fails is
 * another Wi-Fi, not a lost one. And the other way round */
static void handed_meanwhile(void) {
    char err[160];
    uint8_t frame[RING_FRAME];
    for (int in = IN_CHECK; in <= IN_READ; in++) {
        anew(STOCK);
        CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == 0, "listening");
        w->now += 2 * CHECK_MS;
        CHECK(radio_receive(frame, 1) == 0, "nothing heard");
        w->now += 2 * CHECK_MS;
        w->meets = in;
        CHECK(radio_receive(frame, 1) == RADIO_BUSY && !w->meets, in == IN_READ ? "in a read: another Wi-Fi" : "in the check: another Wi-Fi");
        CHECK(radio_close() == 0 && !w->up && w->station && !memcmp(w->mac, OWN, 6), "ready for it");
        w->now += TG_BACKPACK_RADIO_QUIET_MS + 1;
        CHECK(radio_recover(run_dir, 1) == 0 && as_before(STOCK), "and given back");
    }
    anew(STOCK);
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == 0, "listening");
    w->now += 2 * CHECK_MS;
    w->up = 0;
    CHECK(radio_receive(frame, 1) == -1, "nobody's start: the Wi-Fi was lost");
    CHECK(radio_close() == 0 && as_before(STOCK), "given back all the same");
}

/* What the guard could not do of a handover, radio_close does */
static void half_handed(void) {
    char err[160], p[300];
    snprintf(p, sizeof p, "%s/" TG_BACKPACK_RADIO_DJI_START_FILE, dji_dir);
    for (int blind = 0; blind <= 1; blind++) {
        anew(STOCK);
        w->guard_blind = blind;
        CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == 0 && listens(), "listening");
        w->station_fails = !blind;
        opened(p, "x");
        CHECK(handed(5000), "handed over");
        if (blind) CHECK(listens(), "but without a socket nothing was done");
        CHECK(radio_close() == 0 && w->driver == COPY && marked(), "the copy stays");
        CHECK(!w->up && !w->ap && w->station && !memcmp(w->mac, OWN, 6), blind ? "no socket: done by radio_close" : "a call failed: done again");
        w->now += TG_BACKPACK_RADIO_QUIET_MS + 1;
        CHECK(radio_recover(run_dir, 1) == 0 && as_before(STOCK), "and given back");
    }
}

/* DJI's software begins, and no daemon comes: not taken back at once, then as after any other Wi-Fi */
static void dji_gives_up(void) {
    char err[160], p[300];
    anew(STOCK);
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == 0, "listening");
    snprintf(p, sizeof p, "%s/" TG_BACKPACK_RADIO_DJI_START_FILE, dji_dir);
    opened(p, "x");
    CHECK(handed(5000) && radio_close() == 0 && w->driver == COPY, "handed over");
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == RADIO_BUSY, "not taken from under a start");
    w->now += TG_BACKPACK_RADIO_QUIET_MS + 1;
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == 0 && listens(), "then it is");
    CHECK(radio_close() == 0 && as_before(STOCK), "and given back");
}

/* A run was killed while listening and Network starts at once, before its hostapd: the interface's address first */
static void killed_then_network(void) {
    anew(STOCK);
    killed_at(0, opening);
    network("starting");
    CHECK(radio_recover(run_dir, 1) == RADIO_BUSY && w->driver == COPY && !memcmp(w->mac, OWN, 6) && w->station, "its own address, the copy still");
    w->calls = 0;
    CHECK(radio_recover(run_dir, 1) == RADIO_BUSY && w->calls == 0, "and once is enough");
    network(NULL);
    w->now += TG_BACKPACK_RADIO_QUIET_MS + 1;
    CHECK(radio_recover(run_dir, 1) == 0 && as_before(STOCK), "the driver after Network");
}

/* ---- beside Network ---- */

static void beside_whole(void) {
    char err[160] = "";
    uint8_t frame[RING_FRAME];
    for (int before = NO_DRIVER; before <= STOCK; before++) {
        anew(before);
        CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == 0 && listens_beside() && own_free(), "listening beside, wlan* free");
        CHECK(!w->unlocked, "Network could not start while the driver changed");
        w->mhz = 2437;
        CHECK(radio_wifi_mhz() == 2437, "the other's channel is known");
        CHECK(radio_close() == 0 && as_before(before), "and given back as it was");
        CHECK(radio_wifi_mhz() == 0, "nothing beside a closed radio");
    }
    anew(STOCK);
    w->no_second = 1;
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == -1 && !strcmp(err, "no second interface") && as_before(STOCK), "the driver makes none: DJI's back");
    anew(STOCK);
    w->deaf_mac = 1;
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == -1 && as_before(STOCK), "it took no address: not believed");
    /* Network was first: nothing is taken from it, and once it has stopped there is no wait */
    anew(STOCK);
    network("connected");
    w->daemons = 1;
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == RADIO_BUSY && !w->calls && !strcmp(radio_holder(), "Restart Network once"), "Network first: not touched, and what helps is said");
    network(NULL);
    w->daemons = 0;
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == 0 && listens_beside(), "at once when it has stopped");
    CHECK(radio_receive(frame, 1) == 0 && radio_close() == 0 && as_before(STOCK), "and given back");
}

/* Network comes, stays, goes and comes again; then this mod is switched off while Network is on */
static void beside_network(void) {
    char err[160];
    uint8_t frame[RING_FRAME];
    anew(STOCK);
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == 0, "listening beside");
    for (int times = 0; times < 2; times++) {
        network("starting");
        w->daemons = 1;
        w->up = 1;
        opened(wpa_supplicant, NULL);
        CHECK(!handed(150), "Network starts: nothing is handed over");
        w->now += 2 * CHECK_MS;
        CHECK(radio_receive(frame, 1) == 0 && listens_beside() && w->up && !w->own_lost, "both are on");
        w->daemons = 0;
        w->up = 0;
        network(NULL);
        w->now += 2 * CHECK_MS;
        CHECK(radio_receive(frame, 1) == 0 && listens_beside(), "Network is off: still listening");
    }
    network("connected");
    w->daemons = 1;
    w->up = 1;
    CHECK(radio_close() == 0 && !w->second && !w->ap && w->up && w->driver == COPY && marked() && !w->cut_off && !w->own_lost, "switched off: only the second interface goes");
    CHECK(radio_recover(run_dir, 1) == RADIO_BUSY && w->up && !w->own_lost, "nothing is taken from Network later");
    w->daemons = 0;
    w->up = 0;
    network(NULL);
    w->now += TG_BACKPACK_RADIO_QUIET_MS + 1;
    CHECK(radio_recover(run_dir, 1) == 0 && as_before(STOCK), "the driver goes once Network is off");
}

/* Network comes or goes between two looks of the same check */
static void network_comes(void) { network("starting"); w->daemons = 1; }
static void network_goes(void) { w->daemons = 0; network(NULL); }
static void dji_comes(void) { w->daemons = 1; }
static void in_the_middle(void) {
    char err[160];
    anew(STOCK);
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == 0, "listening beside");
    guard_stop();                               /* this thread looks in its place */
    at_daemons = network_comes;
    CHECK(!disturbed() && !at_daemons, "Network comes in the middle of a look: stayed beside");
    CHECK(!disturbed(), "and it is there");
    at_daemons = network_goes;
    CHECK(!disturbed() && !at_daemons, "it goes in the middle: nobody else was there");
    CHECK(!g_busy_at, "and nobody is waited for");
    at_daemons = dji_comes;
    CHECK(disturbed() && g_busy_at, "a daemon that is not Network's counts");
    w->daemons = 0;
    w->now += TG_BACKPACK_RADIO_QUIET_MS + 1;
    CHECK(radio_close() == 0 && as_before(STOCK), "given back");
}

/* DJI's own Wi-Fi is not stayed beside */
static void beside_dji(void) {
    char err[160], p[300];
    uint8_t frame[RING_FRAME];
    for (int says = 0; says <= 1; says++) {
        anew(STOCK);
        CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == 0, "listening beside");
        if (says) {
            snprintf(p, sizeof p, "%s/" TG_BACKPACK_RADIO_DJI_START_FILE, dji_dir);
            opened(p, "x");
        } else {
            __atomic_store_n(&w->daemons, 1, __ATOMIC_RELAXED);
            opened(hostapd, NULL);
        }
        CHECK(handed(5000) && radio_receive(frame, 1) == RADIO_BUSY, "handed over");
        w->daemons = 1;
        CHECK(radio_close() == 0 && !w->second && own_free() && w->driver == COPY && !w->cut_off, "it has the driver to itself");
        w->daemons = 0;
        w->now += TG_BACKPACK_RADIO_QUIET_MS + 1;
        CHECK(radio_recover(run_dir, 1) == 0 && as_before(STOCK), "and it is given back");
    }
}

/* As killed(); and at no step has wlan* another address than its own */
static void beside_killed(void) {
    char err[160];
    for (int before = NO_DRIVER; before <= STOCK; before++) {
        int steps = 1000;
        for (int k = 1; k <= steps + 1; k++) {
            anew(before);
            steps = killed_at(k, open_and_close);
            CHECK(!memcmp(w->mac, OWN, 6), "wlan* has its own address");
            CHECK(radio_recover(run_dir, 0) == 0, "recovered");
            if (!as_before(before)) { printf("FAIL beside: killed at step %d of %d, driver before %d: driver %d\n", k, steps, before, w->driver); failed = 1; }
            anew(before);
            killed_at(k, open_and_close);
            CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == 0 && listens_beside() && own_free(), "a new run listens after a kill");
            CHECK(radio_close() == 0 && as_before(before), "and gives it back");
        }
        CHECK(steps > 10, "steps were counted");
    }
    /* killed while it listened as the only one: the UID on wlan*, taken over beside */
    anew(STOCK);
    radio_beside(0);
    killed_at(0, opening);
    CHECK(!memcmp(w->mac, THE_UID, 6), "left on wlan*");
    radio_beside(1);
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == 0 && listens_beside() && own_free(), "its own address before Network may come");
    CHECK(radio_close() == 0 && as_before(STOCK), "and given back");
}

/* An aircraft that comes at the nth look for one: nothing is loaded or unloaded from then on, and all of it is given
 * back once it is gone */
static int looks, comes_at;
static int no_aircraft(void) { return !comes_at || ++looks < comes_at; }
static void aircraft(void) {
    char err[160];
    radio_may_change(no_aircraft);
    for (int before = NO_DRIVER; before <= STOCK; before++)
        for (int at = 1; at <= 6; at++) {
            anew(before);
            looks = 0;
            comes_at = at;
            const int rc = radio_open(THE_UID, run_dir, err, sizeof err);
            if (at == 1) CHECK(rc == -1 && w->calls <= 1 && as_before(before), "there already: not touched");
            if (rc == 0) {
                radio_close();
                CHECK(!w->ap && !w->second && own_free(), "nothing is sent any more");
                CHECK(looks < at || w->driver != STOCK, "none is loaded beside an aircraft");
            } else CHECK(!w->ap && !w->second, "nothing is sent");
            const int was = w->driver, calls = looks;
            radio_recover(run_dir, 0);
            CHECK(calls < at || w->driver == was, "nor is it changed later");
            comes_at = 0;
            CHECK(radio_recover(run_dir, 0) == 0 && as_before(before), "given back when it is gone");
        }
    radio_may_change(NULL);
}

/* A DJI aircraft links while the loop waits for the chip: silent without the loop */
static int g_quiet;
static int may_send_now(void) { return !__atomic_load_n(&g_quiet, __ATOMIC_ACQUIRE); }
static void silent(void) {
    char err[160];
    uint8_t frame[RING_FRAME];
    radio_may_send(may_send_now);
    for (int beside = 0; beside <= 1; beside++) {
        radio_beside(beside);
        anew(STOCK);
        g_quiet = 0;
        CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == 0 && w->ap && !handed(300), "it listens as long as nobody is there");
        __atomic_store_n(&g_quiet, 1, __ATOMIC_RELEASE);
        CHECK(handed(400) && !w->ap && !w->second && radio_send((const uint8_t *)"x", 1) == -1, "gone within two looks of the guard");
        CHECK(radio_receive(frame, 1) == RADIO_BUSY && radio_close() == 0 && w->driver == COPY, "the driver stays");
        g_quiet = 0;
        CHECK(radio_recover(run_dir, 0) == 0 && as_before(STOCK), "and is given back later");
    }
    radio_may_send(NULL);
}

/* Network of tinkerglass' own services: a lock instead of a state file */
static void service(void) {
    char err[160], p[260];
    uint8_t frame[RING_FRAME];
    snprintf(p, sizeof p, "%s/../wifi.lock", run_dir);
    const int fd = open(p, O_RDWR | O_CREAT, 0644);
    anew(STOCK);
    CHECK(fd >= 0 && flock(fd, LOCK_EX | LOCK_NB) == 0, "it runs");
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == RADIO_BUSY && !w->calls, "first: not touched");
    flock(fd, LOCK_UN);
    CHECK(radio_open(THE_UID, run_dir, err, sizeof err) == 0 && listens_beside(), "gone: at once");
    CHECK(flock(fd, LOCK_EX | LOCK_NB) == 0, "it can start while this one listens");
    w->daemons = 1;
    opened(wpa_supplicant, NULL);
    CHECK(!handed(150), "and nothing is handed over");
    w->now += 2 * CHECK_MS;
    CHECK(radio_receive(frame, 1) == 0 && listens_beside(), "both are on");
    CHECK(radio_close() == 0 && w->driver == COPY && !w->cut_off && !w->second, "the copy stays for it");
    w->daemons = 0;
    close(fd);
    w->now += TG_BACKPACK_RADIO_QUIET_MS + 1;
    CHECK(radio_recover(run_dir, 1) == 0 && as_before(STOCK), "and goes with it");
}

int main(int argc, char **argv) {
    if (argc < 2) return 2;
    snprintf(run_dir, sizeof run_dir, "%s/backpack", argv[1]);
    snprintf(net_dir, sizeof net_dir, "%s/" TG_NETWORK_MOD, argv[1]);
    mkdir(run_dir, 0755);
    mkdir(net_dir, 0755);
    snprintf(dji_dir, sizeof dji_dir, "%s/wifi", argv[1]);
    snprintf(hostapd, sizeof hostapd, "%s/hostapd", argv[1]);
    snprintf(wpa_supplicant, sizeof wpa_supplicant, "%s/wpa_supplicant", argv[1]);
    mkdir(dji_dir, 0755);
    opened(hostapd, "x");
    opened(wpa_supplicant, "x");
    main_thread = pthread_self();
    w = mmap(NULL, sizeof *w, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    if (w == MAP_FAILED) return 2;
    whole();
    refusals();
    killed();
    handing_over(NETWORK);
    handing_over(DJI);
    handing_over(A_DAEMON);
    handing_over(UNWATCHED);
    handed_meanwhile();
    half_handed();
    dji_gives_up();
    killed_then_network();
    radio_beside(1);
    beside_whole();
    beside_network();
    in_the_middle();
    beside_dji();
    beside_killed();
    aircraft();
    silent();
    service();
    return failed;
}
