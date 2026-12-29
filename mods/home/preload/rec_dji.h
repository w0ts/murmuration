/* rec_dji.h: DJI's recorder as its UI has it (RecordManager and the media service's client; fw 01.00.1600). Worker only.
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef HOME_REC_DJI_H
#define HOME_REC_DJI_H

#include <stdint.h>

#include "tg.h"

enum { REC_IDLE = 1, REC_STARTING, REC_RECORDING, REC_STOPPING };       /* media_rec_record_status_e */
typedef struct { uint32_t num, den; } rec_rate;

int rec_dji_find(void);                 /* 1: it can be used */
int rec_dji_state(void);                /* REC_*; IDLE also before DJI made its manager */
int rec_dji_go(int start);              /* 0: taken */
int rec_dji_rate(rec_rate *r);          /* 0: read */
/* Sets it and reads it back: 0 only when it is so (Raven's way) */
int rec_dji_rate_set(rec_rate r);
int rec_same(rec_rate a, rec_rate b);   /* the same number a second */

/* What DJI's recorder is fed with. Before an aircraft was there it can be the wireless picture, which nobody sends: then no
 * file comes, and the time stays 00:00 */
enum { REC_SOURCE_WIRELESS = 0, REC_SOURCE_PANEL = 1, REC_SOURCE_UNKNOWN = -1 };
int rec_dji_source(void);
int rec_dji_source_set(int source);     /* 0: read back as such. DJI's own setting is not touched */

#endif
