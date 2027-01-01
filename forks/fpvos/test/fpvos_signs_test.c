/*
 * fpvos_signs_test.c — which of DJI's signs stay in a session (stock_osd.c), over a pretended UI: alone, and with another program that shows some of
 * them itself (run/fpvos/front).
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "../preload/stock_osd.c"

void camera_view_ready(void) { }
#undef NDEBUG
#include <assert.h>
#include <stdio.h>

static int g_runs;
int record_runs(void) { return g_runs; }
int record_in_hud(void) { return 0; }
int record_only(void) { return 0; }

/* A view: its class first, as in DJI's */
typedef struct view { void *vmt; int opacity, n; struct view *in[8]; } view;
static int v_count(void *g) { return ((view *)g)->n; }
static void *v_at(void *g, int i) { return ((view *)g)->in[i]; }
static int v_get(void *v) { return ((view *)v)->opacity; }
static void v_set(void *v, int o) { ((view *)v)->opacity = o; }

enum { GROUP, OSD, BATTERY, BITRATE, SIGNAL, RECORD, OTHER, OVERLAY, CLASSES };
static char g_class[CLASSES][0x400];

static int g_overlay_on = 1;
static int shown(void) { return g_overlay_on; }

static view g_root_v, g_osd, g_battery_v, g_bitrate, g_signal, g_record, g_other, g_overlay_v;
static void look(int battery, int link, int record, int other) {
    hide_all(&g_root_v, &g_osd, 1);
    assert(!g_battery_v.opacity == !battery && !g_bitrate.opacity == !link && !g_signal.opacity == !link);
    assert(!g_record.opacity == !record && !g_other.opacity == !other && g_overlay_v.opacity);
}

int main(void) {
    for (int i = 0; i < CLASSES; i++) *(void **)(g_class[i] + TG_OSD_UI_VMT_ANCESTOR) = i == GROUP ? NULL : (void *)g_class[GROUP];
    static const struct { view *v; int c; } T[] = { { &g_battery_v, BATTERY }, { &g_bitrate, BITRATE }, { &g_signal, SIGNAL }, { &g_record, RECORD },
                                                    { &g_other, OTHER }, { &g_overlay_v, OVERLAY } };
    g_osd = (view){ .vmt = g_class[OSD], .opacity = 255 };
    for (unsigned i = 0; i < sizeof T / sizeof *T; i++) {
        *T[i].v = (view){ .vmt = g_class[T[i].c], .opacity = 255 };
        g_osd.in[g_osd.n++] = T[i].v;
    }
    g_root_v = (view){ .vmt = g_class[GROUP], .n = 1, .in = { &g_osd } };
    U.count = v_count, U.at = v_at, U.get_opacity = v_get, U.set_opacity = v_set;
    U.group = g_class[GROUP], U.battery = g_class[BATTERY], U.osd = g_class[OSD];
    L.bitrate = g_class[BITRATE], L.signal = g_class[SIGNAL], R.record = g_class[RECORD];
    g_keep[0] = g_class[OVERLAY], g_keep[1] = g_class[RECORD];
    static tg_display_api display;
    display.overlay_shown = shown;
    g_overlay = &display;

    look(1, 0, 1, 0); /* no link yet */
    g_link = 1;
    look(1, 1, 1, 0);
    stock_osd_battery(1); /* our own HUD shows it */
    look(0, 1, 1, 0);
    stock_osd_battery(0);
    look(1, 1, 1, 0);

    fpvos_front f = { .signs = 1 };
    stock_osd_front(&f);
    look(1, 0, 1, 0);
    f = (fpvos_front){ .battery = 1 };
    stock_osd_front(&f);
    look(0, 1, 1, 0);
    f = (fpvos_front){ .rec = 1 };
    stock_osd_front(&f);
    look(1, 1, 1, 0); /* nothing records */
    g_runs = 1;
    look(1, 1, 0, 0);
    f = (fpvos_front){ .signs = 1, .battery = 1, .rec = 1 };
    stock_osd_front(&f);
    look(0, 0, 0, 0);
    g_overlay_on = 0; /* under a menu of DJI's its signs are hidden: a pilot never has none */
    look(1, 1, 1, 0);
    g_overlay_on = 1;
    look(0, 0, 0, 0);
    g_overlay = NULL; /* and where nobody can tell */
    look(1, 1, 1, 0);
    g_overlay = &display;
    look(0, 0, 0, 0);
    f = (fpvos_front){ 0 }; /* it crashed */
    stock_osd_front(&f);
    look(1, 1, 1, 0);
    hide_all(&g_root_v, &g_osd, 0); /* the session ends: all as before */
    for (unsigned i = 0; i < sizeof T / sizeof *T; i++) assert(T[i].v->opacity == 255);
    printf("fpvos_signs_test: ok\n");
    return 0;
}
