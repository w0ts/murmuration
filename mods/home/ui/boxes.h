/* boxes.h: the boxes a MOV or MP4 is made of (ISO 14496-12). SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef HOME_BOXES_H
#define HOME_BOXES_H

#include <stddef.h>
#include <stdint.h>

typedef struct { int64_t at, end; } part_of;    /* what is in a box, without its head */

uint32_t be32(const uint8_t *p);
int64_t be64(const uint8_t *p);
int box_get(int fd, part_of in, int64_t at, void *b, size_t n);                     /* 1: all of it */
int box_find(int fd, part_of in, const char *type, int nth, part_of *out);          /* the box `type` number `nth` in there */

#endif
