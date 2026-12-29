/*
 * radio_ask.h: DJI's own screen wants the radio while a receiver of ours has it.
 *
 *   run/radio/dji_ask      DJI's UI (preload/ask.c) writes it: boot= pid= seq=<n> what=<aircraft|pair|button>, and takes it away
 *                          when the matter is over
 *   run/radio/dji_answer   Home (ui/dji_ask.c) writes it: boot= pid= seq=<the same> go=<1|0>
 *
 * aircraft, pair: a press that is held back until the answer comes. button: a pairing that did not come from DJI's screen and
 * was not held back; Home only asks.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef RADIO_ASK_H
#define RADIO_ASK_H

#include "radio_want.h"

#define RADIO_ASK_FILE    "run/radio/dji_ask"       /* under /data/tinkerglass */
#define RADIO_ANSWER_FILE "run/radio/dji_answer"
#define RADIO_ASK_MS      120000                    /* a held press is forgotten then: a receiver may take 80 s to stop */
enum { DJI_ASK_NOTHING, DJI_ASK_AIRCRAFT, DJI_ASK_PAIR, DJI_ASK_BUTTON };

typedef struct { int what, pid, go; unsigned seq; } radio_ask;      /* what: DJI_ASK_NOTHING for everything that is not whole and of this boot */

static inline const char *radio_ask_name(int what) { return what == DJI_ASK_AIRCRAFT ? "aircraft" : what == DJI_ASK_PAIR ? "pair" : "button"; }

static inline radio_ask radio_ask_load(const char *path, const char *boot) {
    const radio_ask none = { .what = DJI_ASK_NOTHING };
    char text[256], v[64];
    radio_ask a = none;
    if (!boot[0] || radio_read(path, text, sizeof text) <= 0) return none;
    if (!radio_field(text, "boot", v, sizeof v) || strcmp(v, boot)) return none;
    if (!radio_field(text, "pid", v, sizeof v) || (a.pid = atoi(v)) <= 0) return none;
    if (!radio_field(text, "seq", v, sizeof v)) return none;
    a.seq = (unsigned)strtoul(v, NULL, 10);
    if (radio_field(text, "go", v, sizeof v)) a.go = v[0] == '1';
    if (!radio_field(text, "what", v, sizeof v)) return none;       /* the last line */
    for (int i = DJI_ASK_AIRCRAFT; i <= DJI_ASK_BUTTON; i++) if (!strcmp(v, radio_ask_name(i))) a.what = i;
    return a;
}

static inline int radio_ask_text(char *out, size_t cap, const char *boot, const radio_ask *a) {
    const int n = snprintf(out, cap, "boot=%s\npid=%d\nseq=%u\ngo=%d\nwhat=%s\n", boot, a->pid, a->seq, a->go, radio_ask_name(a->what));
    return n > 0 && (size_t)n < cap ? 0 : -1;
}

#endif
