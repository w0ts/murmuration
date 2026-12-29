/* SPDX-License-Identifier: AGPL-3.0-or-later */
#include "look.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "radio_obey.h"

const look_kind LOOK_KIND[LOOKS] = {
    { "brightness", "Brightness", -40, 40, 2, 0, "" }, { "contrast", "Contrast", 50, 150, 5, 100, "%" },
    { "saturation", "Saturation", 0, 200, 10, 100, "%" }, { "gamma", "Gamma", 60, 160, 5, 100, "" }, { "warmth", "Warmth", -10, 10, 1, 0, "" },
};
static const struct { const char *name; look_values l; } PRESET[] = {
    { "Natural", { { 0, 100, 100, 100, 0 } } }, { "Vivid", { { 0, 110, 135, 100, 0 } } }, { "Night", { { 6, 95, 90, 75, 0 } } }, { "Sun", { { 0, 105, 110, 110, 0 } } },
};

static int within(int i, long v) { return v < LOOK_KIND[i].min ? LOOK_KIND[i].min : v > LOOK_KIND[i].max ? LOOK_KIND[i].max : (int)v; }

look_values look_read(const char *text) {
    look_values l;
    for (int i = 0; i < LOOKS; i++) {
        char v[24], *end = v;
        const long n = radio_field(text, LOOK_KIND[i].key, v, sizeof v) ? strtol(v, &end, 10) : 0;
        l.v[i] = end == v ? LOOK_KIND[i].neutral : within(i, n);
    }
    return l;
}

void look_text(const look_values *l, char *out, size_t cap) {
    size_t used = 0;
    out[0] = 0;
    for (int i = 0; i < LOOKS && used < cap; i++) used += (size_t)snprintf(out + used, cap - used, "%s=%d\n", LOOK_KIND[i].key, l->v[i]);
}

int look_preset(const char *name, look_values *out) {
    for (size_t i = 0; i < sizeof PRESET / sizeof *PRESET; i++) if (!strcmp(PRESET[i].name, name)) { *out = PRESET[i].l; return 1; }
    return 0;
}

look_values look_step(const look_values *l, int which, int by) {
    look_values out = *l;
    out.v[which] = within(which, l->v[which] + (long)by * LOOK_KIND[which].step);
    return out;
}

void look_say(const look_values *l, int which, char *out, size_t cap) {
    const look_kind *k = &LOOK_KIND[which];
    const int v = l->v[which];
    if (!strcmp(k->key, "gamma")) snprintf(out, cap, "%d.%02d", v / 100, v % 100);
    else snprintf(out, cap, !k->neutral && v ? "%+d%s" : "%d%s", v, k->unit);
}

int look_part(const look_values *l, int which) { return (l->v[which] - LOOK_KIND[which].min) * 100 / (LOOK_KIND[which].max - LOOK_KIND[which].min); }

look_values look_load(const char *path) {
    char text[1024];
    return look_read(radio_read(path, text, sizeof text) > 0 ? text : "");
}

int look_store(const char *path, const look_values *l) {
    char text[256];
    look_text(l, text, sizeof text);
    return radio_text_store(path, text);
}
