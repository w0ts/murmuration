/*
 * dji_link.c: what DJI's own radio link is set to, for our Right panel. Off until its setting (dji_link) is on.
 *
 * It only reads. NOTHING IN HERE CHANGES DJI'S RADIO: would_ask() is the empty place where the call would be, and it logs what it
 * would have asked for. Before anything is put there, it has to be proved on the bench, propellers off, that the
 * link stands each change and comes back with its old values. The transmit power is shown and has no wish at all.
 *
 * Read in fw 01.00.1600, not tried on goggles yet. What the numbers mean is the order of the rows in DJI's own menus
 * (DuMenuItemsDataSourceHdvt...Selector), which are tied to the same values.
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dlfcn.h>
#include <pthread.h>
#include <string.h>

#include "tg.h"
#include "dji_link.h"
#include "dji_ours_in.h"
#include "radio_obey.h"

#define FILE_WISH RADIO_ROOT "/run/radio/dji_link_wish"
#define FILE_HAS  RADIO_ROOT "/run/radio/dji_link"

typedef struct { void *object, *class; int (*get)(void *); } value;

static const tg_host *H;
static int g_on, g_can;                     /* atomic; set once */
static value V[LINKS], V_channels, V_power;
static void *(*g_auto_object)(void *, void *);
static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static struct { link_values v; int known; int64_t open; } g;

static int get(const value *v) {
    void *o = g_auto_object(v->object, v->class);
    return o ? v->get(o) : -1;
}

/* The UI's thread */
void dji_link_look(int linked, int type, int64_t now) {
    if (!g_can || !__atomic_load_n(&g_on, __ATOMIC_ACQUIRE)) return;
    pthread_mutex_lock(&g_mu);
    const int open = linked == 1 && now < g.open;
    pthread_mutex_unlock(&g_mu);
    link_values v = { .air_unit = dji_is_air_unit(type) };
    if (open) {
        for (int i = 0; i < LINKS; i++) v.value[i] = get(&V[i]);
        v.value[LINK_RACE] = (v.value[LINK_RACE] & 0xff) != 0;      /* it gives a byte */
        v.channels = get(&V_channels);
        v.power = get(&V_power);
    }
    pthread_mutex_lock(&g_mu);
    g.v = v;
    g.known = open;
    pthread_mutex_unlock(&g_mu);
}

/* Left empty on purpose, see above */
static void would_ask(link_what what, int row) {
    TG_LOG(H, TG_INFO, "DJI's radio is not touched. It would have been asked for %s, row %d (DJI's value %d)", LINK[what].key, row, LINK[what].from + row);
}

/* Our own thread */
void dji_link_step(const char *boot, int armed, int64_t now) {
    static char was[LINK_TEXT];
    static int64_t at;
    static unsigned done, tried;
    static int wrote;
    char text[256], has[LINK_TEXT], whole[LINK_TEXT + 160];
    if (!g_can || !__atomic_load_n(&g_on, __ATOMIC_ACQUIRE)) {
        if (wrote) { wrote = 0; was[0] = 0; (void)unlink(FILE_HAS); }
        return;
    }
    const link_wish w = link_wish_parse(radio_read(FILE_WISH, text, sizeof text) > 0 ? text : "", boot, now);
    pthread_mutex_lock(&g_mu);
    g.open = w.open;
    if (!w.open) g.known = 0;
    const int known = g.known;
    link_values v = g.v;
    pthread_mutex_unlock(&g_mu);
    if (!known) return;
    v.armed = armed;
    if (w.seq && w.seq != done) {
        done = w.seq;
        if (w.what >= 0 && w.row < link_rows((link_what)w.what, &v) && !link_locked((link_what)w.what, &v)) {
            would_ask((link_what)w.what, w.row);
            tried = w.seq;
        }
    }
    link_say(has, sizeof has, &v, done, tried);
    if (!strcmp(has, was) && now - at < OURS_AGAIN_MS) return;
    snprintf(whole, sizeof whole, "boot=%s\n%sat=%lld\n", boot, has, (long long)now);
    if (radio_text_store(FILE_HAS, whole) == 0) { memcpy(was, has, sizeof was); at = now; wrote = 1; }
}

void dji_link_changed(void) {
    char v[16];
    const int on = g_can && H->cfg_get(NULL, "dji_link", v, sizeof v) > 0 && !strcmp(v, "1");
    __atomic_store_n(&g_on, on, __ATOMIC_RELEASE);
    if (on) return;
    (void)unlink(FILE_HAS);                         /* our own thread may be about to write it once more, and removes that */
    pthread_mutex_lock(&g_mu);
    g.known = 0;
    pthread_mutex_unlock(&g_mu);
}

static int find(void *to, const char *name) {
    void *p = dlsym(RTLD_DEFAULT, name);
    memcpy(to, &p, sizeof p);
    return p != NULL;
}

static int find_value(value *v, const char *object, const char *class, const char *get_name) {
    return find(&v->object, object) & find(&v->class, class) & find(&v->get, get_name);
}

void dji_link_init(const tg_host *host) {
    static const char SET[] = "DeviceVTgSettings", SET_CLASS[] = "__vmt_DeviceVTSettings";
    H = host;
    g_can = find(&g_auto_object, "EwGetAutoObject") &
            find_value(&V[LINK_CHANNEL], "DeviceVTgPlayerFreq", "__vmt_DeviceVTPlayerFreq", "DeviceVTPlayerFreq_OnGetchnlIdx") &
            find_value(&V[LINK_CHOICE], SET, SET_CLASS, "DeviceVTSettings_OnGetmode") &
            find_value(&V[LINK_BAND], SET, SET_CLASS, "DeviceVTSettings_OnGetband") &
            find_value(&V[LINK_WIDTH], SET, SET_CLASS, "DeviceVTSettings_OnGetbandwidth") &
            find_value(&V[LINK_RACE], SET, SET_CLASS, "DeviceVTSettings_OnGetRacingMode") &
            find_value(&V_channels, "DeviceVTgPlayerFreqInfo", "__vmt_DeviceVTPlayerFreqInfo", "DeviceVTPlayerFreqInfo_OnGetFreqNums_Num") &
            find_value(&V_power, SET, SET_CLASS, "DeviceVTSettings_OnGetTransmittingPower");
    if (!g_can) TG_LOG(H, TG_WARN, "not in this version of DJI's UI: what its radio is set to");
    dji_link_changed();
}
