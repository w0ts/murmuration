/* The player's decoder and screen for the tests, and its clock (out_av.c): as rust/player/edge/examples/player_av.rs calls them.
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef TEST_OUT_AV_H
#define TEST_OUT_AV_H

#include <poll.h>
#include <stddef.h>
#include <stdint.h>

int64_t av_clock_us(void);
int av_poll(struct pollfd *p, nfds_t n, int ms);
int av_open_it(int is_h265, int reorders, int pictures, void (*wake)(void));     /* 0, or -1. av_close_it either way */
int av_room(void);
int av_give(const uint8_t *data, size_t len, uint32_t number);
int av_ready(uint32_t *number);
void av_show(int picture);
void av_drop(int picture);
void av_close_it(void);

#endif
