/*
 * tones.h: brightness, contrast and colour of Analog's picture, a set for each of four cameras, in its data/analog/picture.conf.
 * The viewer reads the file when a picture starts; what changes after that it hears over a socket, at once. As Analog's
 * tone.h and dgram.h have them; test/tones_test.c compares. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_TONES_H
#define HOME_TONES_H

#include <stddef.h>
#include <stdint.h>

#define TONES_CONF   "data/analog/picture.conf"
#define TONES_SOCKET "run/analog/picture.sock"

enum { TONES = 3, TONES_CAMERAS = 4, TONES_MOST = 10 };
extern const char *const TONES_LABEL[TONES];
typedef struct { int camera; int v[TONES_CAMERAS][TONES]; } tones;     /* camera: 0.., the one in use */

tones tones_read(const char *text);
void tones_text(const tones *t, char *out, size_t cap);
tones tones_step(const tones *t, int which, int by);
tones tones_camera(const tones *t, int by);                     /* the next one, round */
tones tones_reset(const tones *t);                              /* of the camera in use */
uint32_t tones_word(const tones *t);                            /* the set in use, for the socket */

tones tones_load(const char *root);
int tones_store(const char *root, const tones *t);              /* to the file, then to the picture. 0, or -1: not saved */

#endif
