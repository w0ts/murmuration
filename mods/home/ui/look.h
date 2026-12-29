/*
 * look.h: HDZero's picture: its presets, and the five values of Custom in data/open_ofdm/picture.conf. The viewer reads both
 * five times a second. As open_ofdm/view/look.h has them; test/look_test.c compares. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_LOOK_H
#define HOME_LOOK_H

#include <stddef.h>

#define LOOK_CONF "data/open_ofdm/picture.conf"
#define LOOK_OWN  "Custom"

enum { LOOKS = 5 };
typedef struct { const char *key, *label; int min, max, step, neutral; const char *unit; } look_kind;
extern const look_kind LOOK_KIND[LOOKS];
typedef struct { int v[LOOKS]; } look_values;

look_values look_read(const char *text);
void look_text(const look_values *l, char *out, size_t cap);
int look_preset(const char *name, look_values *out);            /* 1: one of the presets; 0: Custom, or none */
look_values look_step(const look_values *l, int which, int by);
void look_say(const look_values *l, int which, char *out, size_t cap);
int look_part(const look_values *l, int which);                 /* percent of its way */

look_values look_load(const char *path);
int look_store(const char *path, const look_values *l);         /* 0, or -1 */

#endif
