/* dji_parts.h: what dji.c drives besides itself, left out in the tests that are not about it. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef HOME_TEST_DJI_PARTS_H
#define HOME_TEST_DJI_PARTS_H

#include "../preload/dji_ours_in.h"

void dji_ours_init(const tg_host *h) { (void)h; }
void dji_ours_changed(void) {}
void dji_ours_look(void *root, int linked, int type, int64_t now) { (void)root; (void)linked; (void)type; (void)now; }
void dji_ours_step(const char *boot, int64_t now) { (void)boot; (void)now; }
void dji_camera_init(const tg_host *h) { (void)h; }
void dji_camera_changed(void) {}
void dji_camera_look(int linked, int64_t now) { (void)linked; (void)now; }
void dji_camera_step(const char *boot, int armed, int64_t now) { (void)boot; (void)armed; (void)now; }
void dji_link_init(const tg_host *h) { (void)h; }
void clean_init(const tg_host *host) { (void)host; }
void dji_link_changed(void) {}
void dji_link_look(int linked, int type, int64_t now) { (void)linked; (void)type; (void)now; }
void clean_look(void *root, int linked, int64_t now) { (void)root; (void)linked; (void)now; }
void dji_link_step(const char *boot, int armed, int64_t now) { (void)boot; (void)armed; (void)now; }
void clean_step(int64_t now) { (void)now; }

#endif
