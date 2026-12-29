// SPDX-License-Identifier: AGPL-3.0-or-later
/* screen.c: our pictures on the display's VIDEO0 plane, below the stock UI. */
#ifndef ANALOG_SCREEN_H
#define ANALOG_SCREEN_H
#include <stdint.h>

typedef struct screen_buf { uint8_t *y, *uv; int stride; } screen_buf_t;
typedef struct { uint32_t pushed, shown, dropped, errors; } screen_stats_t;

/* Centred on the panel; also makes the UI see-through. While the screen is taken it waits as long as wait() is not 0, and does not
 * ask for it while that says SCREEN_LENT: DJI's camera view is open, and needs the plane to close */
#define SCREEN_LENT 2
/* The part of screen_open() that takes nothing from anybody: DJI's library and the picture's memory. It may come long before */
int  screen_ready(int w, int h);
int  screen_open(int w, int h, int (*wait)(void));
screen_buf_t *screen_get(void);         /* a buffer to draw into, NULL while the display has all */
void screen_put_back(screen_buf_t *b);  /* not shown after all */
int  screen_push(screen_buf_t *b);
void screen_stats(screen_stats_t *s);
/* The picture that is on the panel: what is written to it shows at the panel's next pass over those rows, once
 * screen_rows() has brought it out of the cache. Never given back. */
screen_buf_t *screen_front(void);
void screen_rows(screen_buf_t *b, int row0, int row1);
int  screen_vsync(void);                /* waits for the panel's next vertical sync; -1: cannot tell */
/* The panel's refresh: pixels in a row and rows, both with blanking, at 237.6 MHz. Near 59.94 or 50 Hz after
 * screen_open(), which changes it if need be; screen_close() puts it back. -1: it is not known how. */
int  screen_timing(int *h, int *v);
/* A new one takes effect while the panel stands still: stop, then start. The first vertical sync that screen_vsync()
 * sees comes one refresh of the timing before and about SCREEN_START us after the call to start, or SCREEN_START_NEW if the
 * new one differs (measured with the picture running). With the radio running too, 28 of 62 came SCREEN_START_FAST us after
 * it instead, to 0.2 ms, and the others up to 2.5 ms later than that; which of the two comes next cannot be told. */
#define SCREEN_START      7870
#define SCREEN_START_NEW  8670
#define SCREEN_START_FAST 100
int  screen_stop(int h, int v, int pal);         /* pal: DJI's 50 Hz mode, where the timing is not ours to set */
int  screen_start(void);
void screen_close(void);
/* DJI's camera view (camera.h): the plane is given up, the panel gets DJI's timing back, the lease stays. Not at the same time as
 * screen_stop/start/vsync/timing: from their thread. While it is away screen_push() drops, and screen_front() has none.
 * 0; -1: give: the panel keeps our timing, so the screen stays ours; take: DJI still has the plane, again later.
 * -2: give: the plane does not go, only the end of this process frees it */
int  screen_give(void);
int  screen_take(void);
/* Without a picture: the panel in DJI's mode again, after one that was killed (service.c) */
int  screen_back(void);
#endif
