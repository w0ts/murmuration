/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* soft.h: the room behind Home, softened (soft.c). For display.c, inside dji_media_server. */
#ifndef RVW_SOFT_H
#define RVW_SOFT_H

#include <stdbool.h>
#include <stdint.h>

/* The display library's word that a picture is on the panel, or not needed any more. Both have this form: DJI's sink takes the
 * four in its two functions (libOmxLiveDispSink.so 01.00.1600, at 0x16ac0 and 0x16b2c) and gives them on to its
 * frameReturnCallback and onVsyncFrameCallback(duss_disp_instance_info_t *, signed char, duss_frame_buffer *) */
typedef int (*soft_told_fn)(void *disp, int8_t plane, void *frame, void *user);
typedef int (*soft_register_fn)(void *disp, uint8_t plane, soft_told_fn told, void *user);

/* What is used of the display library, and how it is reached */
struct soft_hal {
    int (*device_open)(const char *, const uint64_t *, void **);
    int (*device_start)(void *, const uint64_t *);
    int (*mem_alloc)(void *, void **, uint32_t, uint32_t, uint32_t, uint32_t);
    int (*mem_map)(void *, void **);
    int (*mem_free)(void *);            /* may be NULL. Only with the switch "_give" (soft.c) */
    int (*create)(void *, const uint8_t *, void **);
    int (*draw)(void *, void *);
};

/* word: Home's file; NULL or "": never soft. Beside it, with "_small" at its end, the tiny picture is given for what lies over the
 * room (mods/home/over/behind.h) */
void soft_begin(const struct soft_hal *hal, void (*log)(const char *fmt, ...));
void soft_word(const char *word);

/* For the sink's two registrations: its own function is told through ours, with its own pictures. Without a word file: as if we
 * were not there */
int soft_register(void *disp, uint8_t plane, bool shown, soft_told_fn told, void *user, soft_register_fn real);

/* The picture to show for `frame` (1920 x 1080, NV12) on this plane: one of ours, or `frame` itself. `seen_w`: so many columns
 * from the left are picture, the rest is never seen. x, y: where its left upper corner is on the screen. Waits
 * 12 ms at most, and only while Home's own program wants the ground of its buttons laid into it (soft.c, "in step"). */
void *soft_instead(void *disp, uint8_t plane, void *frame, uint32_t seen_w, int32_t x, int32_t y);
/* Home lies over the cameras now, on a layer of its own: DJI's small picture is not to be seen */
bool soft_over(void);
/* The display did not take it: show the sink's own */
void soft_refused(void *shown);
/* Before the plane goes: nobody reads the sink's pictures after this. Its next owner has registrations of its own.
 * And when the plane is gone: the display has none of our pictures any more. Not `released`: it refused, and may have some. */
void soft_leave(void *disp, uint8_t plane);
void soft_gone(void *disp, uint8_t plane, bool released);

#endif
