/* The made-up DJI of clean_test.c. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef CLEAN_LIB_H
#define CLEAN_LIB_H
typedef struct { const void *what, *pad, *ancestor; } class;
/* A view as clean.c reads it: its class first, an image's opacity at 0x8c */
typedef struct view { const class *class; char pad[0x8c - sizeof(void *)]; int opacity, visible, n; struct view *views[10]; } view;
typedef struct { char pad[0x80]; int kind, code; } note;
extern view cross, mode, lines, frame, rate, port, icon, bubble, recorder, tips, tip, card_time, card_icon, no_storage, rec, card, uav_card, signs, record,
            level_text, level_icon, battery, osd, oa_part, oa, capsule, toast, notes, root;
extern struct { const class *class; int percent; } DeviceMiscgGlassBattery;
extern note connecting, failed, hot, *capsule_note, *toast_note, *shown_note;
#endif
