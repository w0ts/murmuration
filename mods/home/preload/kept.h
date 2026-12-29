/*
 * kept.h: what Home keeps of three parts of tinkerglass that are now Home's own: sounds, background, osd_fonts. A choice made
 * there counts until Home has one, and files put there are still used. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_KEPT_H
#define HOME_KEPT_H

#include "tg.h"

/* Home's setting `key`, or `old_key` of `part` before anything was chosen in Home, or Home's default. Its length, or less than 1 */
int kept_get(const tg_host *h, const char *key, const char *part, const char *old_key, char *v, int n);

/* That part itself, where it is loaded in this program: it acts, and Home's own does nothing. NULL: it is not */
void *kept_other_acts(const tg_host *h, const char *part);

/* The user's own file: in Home's data folder, or in that part's. 1 and its path in out: it can be read */
int kept_file(const tg_host *h, const char *part, const char *name, char *out, int n);

#endif
