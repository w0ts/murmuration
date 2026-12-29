/* give.h: what is told to the pages (radio/given.h says what). Init and changes only, one at a time. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef HOME_GIVE_H
#define HOME_GIVE_H

#include "../radio/given.h"

void given_say(const char *key, const char *fmt, ...) __attribute__((format(printf, 2, 3)));
int given_write(const char *path, const char *boot);    /* 0, also when nothing is new; or -1 */

#endif
