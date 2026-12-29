/*
 * sound.c: how the goggles' buttons sound, in DJI's menus and in ours. From tinkerglass (mods/sounds/sounds.c, by Zuim), made a
 * part of Home: the settings are Home's own, and what was chosen for tinkerglass's `sounds` counts until Home has a choice.
 * Where `sounds` is installed too, this does nothing: exactly one of them acts, and Home's pages then set that one.
 *
 * The UI asks for a sound with buzzer_play(id, wav, loop, period) from
 * libapp_util.so, and ends one that repeats with buzzer_stop(id). DJI's BuzzerManager maps the WAV name to a pattern of
 * buzzer.json and plays it note by note on its own thread, each note through
 * BuzzerManager::playBack(freq, duty, ms), which writes the PWM files the
 * stock code opened at start. This interposes buzzer_play: sounds a set
 * replaces are played by our thread through that same playBack (so nothing is
 * opened or written that the stock UI doesn't write anyway, and DJI's mute
 * flag and mutex still apply); everything else goes to the real buzzer_play.
 *
 * Volume scales the duty of the notes we play (patterns.h, snd_duty); away
 * from 100 % Original's clicks are played by us from DJI's own patterns.
 *
 * "Apply to all sounds": every note of DJI's player, ours included, ends in
 * gs_buzzer_playback(buzzer, freq, duty, ms) (libapp_util.so, called through
 * its PLT, so a preload can wrap it). With the setting on, the wrapper scales
 * the notes DJI plays by the volume, or with Off sleeps through them instead
 * of sounding, so DJI's timing, repeats and stop stay as they are. Notes from
 * our own thread are already scaled and pass untouched.
 *
 * A battery warning is never silent and never quieter than SND_BATTERY_LEAST:
 * every note that can be one stays audible (sound_who.h). DJI's library does not
 * know the warning's name, so it may make no note at all: then our thread
 * makes it, no more often than DJI's UI asked for.
 *
 * The settings are live: the loader's change notice (sound_changed) re-reads them and plays
 * the new choice or volume once as a preview, so no UI reload is needed.
 *
 * Home's own sounds, off until chosen (sound_own.h): one when the goggles have started, and a beep in the place of DJI's
 * recording sound.
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <dlfcn.h>
#include <pthread.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#include "give.h"
#include "kept.h"
#include "sound.h"
#include "sound_own.h"
#include "sound_patterns.h"
#include "sound_who.h"

#define PREVIEW_WAV "2-ButtonAndSelectBox.wav"   /* what Original's preview asks DJI for */

typedef int (*buzzer_play_fn)(unsigned int, const char *, bool, unsigned int);
typedef int (*buzzer_stop_fn)(unsigned int);
typedef void *(*get_instance_fn)(void);
typedef int (*play_back_fn)(void *, int, int, int);
typedef int (*play_effect_fn)(void *, const char *);
typedef int (*gs_playback_fn)(void *, unsigned int, unsigned int, int);

static const tg_host *H;
static int g_active;                 /* tg_mod_init ran and DJI's buzzer API was found */
static int g_choice = SND_ORIGINAL;
static int g_volume = SND_VOL_DEFAULT;
static int g_all;                    /* volume and Off apply to every buzzer sound */
static int g_record;                 /* Home beeps where DJI asks for its recording sound */
static const snd_pattern *g_start;   /* and once at the start; NULL: no */
static buzzer_play_fn g_real_play;
static gs_playback_fn g_real_note;   /* the real gs_buzzer_playback */
static pthread_t g_worker;           /* our thread: its notes are scaled already */
static get_instance_fn g_instance;   /* BuzzerManager::getInstance() */
static play_back_fn g_play_back;     /* BuzzerManager::playBack(int, int, int) */
static play_effect_fn g_play_effect; /* BuzzerManager::playEffect(const char *), a pattern of buzzer.json by its name; or NULL */

/* one pending request; a newer one replaces it (fast scrolling drops clicks
 * instead of queueing them) */
static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_cv = PTHREAD_COND_INITIALIZER;
static const snd_pattern *g_pending;
static int g_pending_volume;
static int g_pending_stock;          /* preview of Original: one stock click */
static who g_who;                    /* what DJI's player was asked for, under g_mu too */

static int64_t now_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static void request(const snd_pattern *p, int volume, int stock) {
    pthread_mutex_lock(&g_mu);
    g_pending = p;
    g_pending_volume = volume;
    g_pending_stock = stock;
    pthread_cond_signal(&g_cv);
    pthread_mutex_unlock(&g_mu);
}

/* The recording beep instead of DJI's sound, so that there is only one. 0: DJI asked for another sound */
static int record(const char *wav, int volume) {
    const snd_pattern *p = snd_record_of(wav);
    if (!p) return 0;
    const int v = snd_record_volume(__atomic_load_n(&g_choice, __ATOMIC_RELAXED), volume, __atomic_load_n(&g_all, __ATOMIC_RELAXED));
    if (v) request(p, v, 0);
    return 1;
}

/* Exported: preloaded into dji_glasses' children too, where tg_mod_init never
 * ran; resolve the real function lazily. */
__attribute__((visibility("default")))
int buzzer_play(unsigned int id, const char *wav, bool loop, unsigned int period) {
    if (__atomic_load_n(&g_active, __ATOMIC_ACQUIRE)) {
        const snd_pattern *p = NULL;
        const int volume = __atomic_load_n(&g_volume, __ATOMIC_RELAXED);
        if (!loop && __atomic_load_n(&g_record, __ATOMIC_RELAXED) && record(wav, volume)) return 1;
        switch (snd_decide(__atomic_load_n(&g_choice, __ATOMIC_RELAXED), volume, wav, period, &p)) {
        case SND_MUTE: return 1;
        case SND_PLAY: request(p, volume, 0); return 1;   /* the UI never waits for us */
        default: break;
        }
        pthread_mutex_lock(&g_mu);
        who_ask(&g_who, id, wav, loop, period, now_ms());
        pthread_cond_signal(&g_cv);
        pthread_mutex_unlock(&g_mu);
    }
    buzzer_play_fn real = __atomic_load_n(&g_real_play, __ATOMIC_RELAXED);
    if (!real) {
        real = (buzzer_play_fn)dlsym(RTLD_NEXT, "buzzer_play");
        __atomic_store_n(&g_real_play, real, __ATOMIC_RELAXED);
    }
    return real ? real(id, wav, loop, period) : 0;
}

/* Exported: DJI's UI ends a sound that repeats. */
__attribute__((visibility("default")))
int buzzer_stop(unsigned int id) {
    static buzzer_stop_fn real;
    if (__atomic_load_n(&g_active, __ATOMIC_ACQUIRE)) {
        pthread_mutex_lock(&g_mu);
        who_stop(&g_who, id, now_ms());
        pthread_mutex_unlock(&g_mu);
    }
    if (!real) real = (buzzer_stop_fn)dlsym(RTLD_NEXT, "buzzer_stop");
    return real ? real(id) : 0;
}

/* Exported: every buzzer note, DJI's and ours, goes through here. */
__attribute__((visibility("default")))
int gs_buzzer_playback(void *buzzer, unsigned int hz, unsigned int duty, int ms) {
    if (__atomic_load_n(&g_active, __ATOMIC_ACQUIRE) && !pthread_equal(pthread_self(), g_worker)) {
        pthread_mutex_lock(&g_mu);
        const int other = who_other(&g_who, now_ms());
        if (duty) who_note(&g_who, now_ms());
        pthread_mutex_unlock(&g_mu);
        int d = snd_note_duty(__atomic_load_n(&g_choice, __ATOMIC_RELAXED), __atomic_load_n(&g_volume, __ATOMIC_RELAXED),
                              __atomic_load_n(&g_all, __ATOMIC_RELAXED), other, (int)duty);
        if (d < 0) {   /* silent, but as long as the note: DJI's timing stays */
            if (ms > 0) usleep((useconds_t)ms * 1000);
            return 0;
        }
        duty = (unsigned int)d;
    }
    gs_playback_fn real = __atomic_load_n(&g_real_note, __ATOMIC_RELAXED);
    if (!real) {
        real = (gs_playback_fn)dlsym(RTLD_NEXT, "gs_buzzer_playback");
        __atomic_store_n(&g_real_note, real, __ATOMIC_RELAXED);
    }
    return real ? real(buzzer, hz, duty, ms) : -1;
}

static void play(const snd_pattern *p, int vol) {
    void *mgr = g_instance();
    if (!mgr) return;
    for (int i = 0; i < p->count; i++) {
        const snd_note *n = &p->n[i];
        if (n->duty) g_play_back(mgr, n->hz, snd_duty(n->duty, vol), n->ms);   /* blocks for the note */
        else usleep((useconds_t)n->ms * 1000);
    }
}

/* DJI's UI asked for a battery warning and nothing was heard: DJI's own pattern for it, or ours. */
static void warn(int battery) {
    void *mgr = g_instance();
    if (mgr && g_play_effect && g_play_effect(mgr, battery == WHO_LOW ? "B_BAT_LOW_POWER" : "B_BAT_OVERHEAT") == 0) return;
    play(&SND_BATTERY, SND_BATTERY_LEAST);
}

static int setting(const char *key, char *v, int n) { return kept_get(H, key, "sounds", key, v, n); }

static int read_choice(void) {
    char v[32];
    return snd_choice(setting("sound", v, sizeof v) > 0 ? v : SND_CHOICE_DEFAULT);   /* unset: the default; unknown: Original */
}

static int read_volume(void) {
    char v[16];
    if (setting("volume", v, sizeof v) <= 0) return SND_VOL_DEFAULT;
    int x = atoi(v);
    return x < SND_VOL_MIN ? SND_VOL_MIN : x > SND_VOL_MAX ? SND_VOL_MAX : x;
}

static int read_all(void) {
    char v[8];
    return setting("all", v, sizeof v) > 0 && strcmp(v, "0") != 0;   /* unset: off */
}

static const snd_pattern *read_start(void) {
    char v[32];
    return H->cfg_get(NULL, "start_sound", v, sizeof v) > 0 ? snd_start_of(v) : NULL;
}

static int read_record(void) {
    char v[8];
    return H->cfg_get(NULL, "record_beep", v, sizeof v) > 0 && strcmp(v, "0") != 0;
}

static int own_volume(void) {
    const int v = __atomic_load_n(&g_volume, __ATOMIC_RELAXED);
    return v < SND_OWN_MOST ? v : SND_OWN_MOST;
}

/* The goggles have started: once for each start, dji.c knows when */
void sound_started(void) {
    const snd_pattern *p = __atomic_load_n(&g_start, __ATOMIC_RELAXED);
    if (__atomic_load_n(&g_active, __ATOMIC_ACQUIRE) && p) request(p, own_volume(), 0);
}

/* Home's own sounds: 1: one of them was changed, and is played once */
static int own_changed(void) {
    const snd_pattern *start = read_start(), *was = __atomic_exchange_n(&g_start, start, __ATOMIC_RELAXED);
    const int rec = read_record(), rec_was = __atomic_exchange_n(&g_record, rec, __ATOMIC_RELAXED);
    if (start && start != was) request(start, own_volume(), 0);
    else if (rec && !rec_was) request(&SND_RECORD_ON, own_volume(), 0);
    else return 0;
    return 1;
}

/* Play the current choice once at the current volume (after a change). */
static void preview(void) {
    int c = __atomic_load_n(&g_choice, __ATOMIC_RELAXED);
    if (c == SND_OFF) return;
    if (c == SND_ORIGINAL && __atomic_load_n(&g_volume, __ATOMIC_RELAXED) == 100) request(NULL, 0, 1);   /* DJI's own */
    else request(&snd_set_of(c)->p[SND_SELECT], __atomic_load_n(&g_volume, __ATOMIC_RELAXED), 0);
}

/* Until there is something to play. Returns a battery warning that has to be made now, or WHO_NONE: it goes before what is
 * pending, so that buttons pressed all the time do not hold it up. Under g_mu */
static int wait_for_work(void) {
    enum { LOOK_MS = 250 };             /* while DJI asks for a warning; else it just sleeps */
    int battery = WHO_NONE;
    while ((battery = who_due(&g_who, now_ms())) == WHO_NONE && !g_pending && !g_pending_stock) {
        if (!who_waits(&g_who)) { pthread_cond_wait(&g_cv, &g_mu); continue; }
        struct timespec t;
        clock_gettime(CLOCK_REALTIME, &t);
        t.tv_nsec += LOOK_MS * 1000000L;
        if (t.tv_nsec >= 1000000000L) { t.tv_sec++; t.tv_nsec -= 1000000000L; }
        pthread_cond_timedwait(&g_cv, &g_mu, &t);
    }
    return battery;
}

static void *worker(void *arg) {
    (void)arg;
    for (;;) {
        pthread_mutex_lock(&g_mu);
        const int battery = wait_for_work();
        const snd_pattern *p = g_pending;
        const int volume = g_pending_volume;
        int stock = g_pending_stock;
        g_pending = NULL;
        g_pending_stock = 0;
        pthread_mutex_unlock(&g_mu);

        if (battery != WHO_NONE) warn(battery);
        if (p) play(p, volume);
        if (stock) buzzer_play(0, PREVIEW_WAV, false, 0);   /* g_choice is Original: goes to DJI */
    }
    return NULL;
}

/* New settings. A new choice or volume plays once as a preview. */
void sound_changed(void) {
    if (!__atomic_load_n(&g_active, __ATOMIC_ACQUIRE)) return;
    int c = read_choice(), v = read_volume(), all = read_all();
    if (all != __atomic_load_n(&g_all, __ATOMIC_RELAXED)) {
        __atomic_store_n(&g_all, all, __ATOMIC_RELAXED);
        TG_LOG(H, TG_INFO, "all sounds: %s", all ? "on" : "off");
    }
    if (own_changed()) TG_LOG(H, TG_INFO, "own sounds: start %s, recording %s", g_start ? "on" : "off", g_record ? "on" : "off");
    if (c == __atomic_load_n(&g_choice, __ATOMIC_RELAXED) && v == __atomic_load_n(&g_volume, __ATOMIC_RELAXED)) return;
    __atomic_store_n(&g_choice, c, __ATOMIC_RELAXED);
    __atomic_store_n(&g_volume, v, __ATOMIC_RELAXED);
    TG_LOG(H, TG_INFO, "sound set: %s, volume %d %%", snd_choice_name(c), v);
    preview();
}

void sound_init(const tg_host *host) {
    H = host;
    given_say("buzzer", GIVEN_NONE);
    if (kept_other_acts(H, "sounds")) { given_say("buzzer", GIVEN_OTHER); TG_LOG(H, TG_INFO, "button sounds: tinkerglass's own part makes them"); return; }
    g_choice = read_choice();
    g_volume = read_volume();
    g_all = read_all();
    g_start = read_start();
    g_record = read_record();

    /* C++ members of DJI's BuzzerManager (libapp_util.so), by their mangled names */
    g_instance = (get_instance_fn)dlsym(RTLD_DEFAULT, "_ZN13BuzzerManager11getInstanceEv");
    g_play_back = (play_back_fn)dlsym(RTLD_DEFAULT, "_ZN13BuzzerManager8playBackEiii");
    g_play_effect = (play_effect_fn)dlsym(RTLD_DEFAULT, "_ZN13BuzzerManager10playEffectEPKc");
    if (!g_instance || !g_play_back) {
        TG_LOG(H, TG_WARN, "DJI's buzzer API not found; all sounds stay stock");
        return;     /* harmless: stock sounds */
    }

    pthread_attr_t a;
    pthread_attr_init(&a);
    pthread_attr_setdetachstate(&a, PTHREAD_CREATE_DETACHED);
    int r = pthread_create(&g_worker, &a, worker, NULL);
    pthread_attr_destroy(&a);
    if (r != 0) { TG_LOG(H, TG_ERROR, "no sound thread; all sounds stay stock"); return; }

    __atomic_store_n(&g_active, 1, __ATOMIC_RELEASE);
    given_say("buzzer", GIVEN_OK);
    TG_LOG(H, TG_INFO, "button sounds: %s, volume %d %%, warnings too: %s", snd_choice_name(g_choice), g_volume,
           g_all ? "on" : "off");
}
