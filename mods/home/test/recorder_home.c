/* Home's part for recorder_order_test.c. SPDX-License-Identifier: AGPL-3.0-or-later */
#include "recorder_in.h"
int dji_link(int *lost) { *lost = 0; return 0; }       /* no aircraft: dji.c is not here */
__attribute__((visibility("default"))) void part_init(const tg_host *host) { recorder_init(host); }
