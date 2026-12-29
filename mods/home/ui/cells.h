/*
 * cells.h: HDZero's lossless recordings (OFDM_0006.cells, OFDM_0006_2.cells ...): what one is, read from its first and its
 * last picture. Playing one, or making a video of it, is done by HDZero's own program. The format: forks/open_ofdm,
 * view/cells_file.h. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_CELLS_H
#define HOME_CELLS_H

#include "movie.h"

enum { CELLS_PARTS = 20 };                          /* files of one recording at most */

int cells_part(const char *name);                   /* 1: the first file of one, 2: its second ...; 0: not such a file */
movie cells_read(const char *first, const char *last);      /* the first and the last file, the same one when there is no other */

#endif
