/*
 * movie.h: what a recording is: its length, its picture, its codec. Read from the file's own index (ISO 14496-12), a few
 * hundred bytes of it, nothing is decoded. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_MOVIE_H
#define HOME_MOVIE_H

#include <stdint.h>

enum { MOVIE_UNKNOWN /* not looked yet */, MOVIE_GOOD, MOVIE_BROKEN /* cut off, or not a video */, MOVIE_OTHER /* another codec */, MOVIE_LARGE };
enum { MOVIE_MAX_W = 1920, MOVIE_MAX_H = 1088 };        /* the display cannot make a picture smaller. 1088: 1080 lines as they are stored, which some write into the index */

typedef struct { int is, w, h, sound, rate; int64_t ms; char codec[12]; } movie;     /* rate: pictures a second, rounded */

movie movie_read(const char *path);
const char *movie_why(const movie *m);                  /* why it does not play; "" when it does */
void movie_time(int64_t ms, char *out, int cap);        /* "8:40", "1:02:10" */
void movie_say(const movie *m, char *out, int cap);     /* "1920 x 1080, 60 a second, H.264" */

#endif
