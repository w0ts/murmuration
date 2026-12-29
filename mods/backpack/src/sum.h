// SPDX-License-Identifier: AGPL-3.0-or-later
/* SHA-256 of a file (FIPS 180-4) */
#ifndef BACKPACK_SUM_H
#define BACKPACK_SUM_H

/* 1: the file can be read whole and has this sum, 64 small hex digits */
int sum_is(const char *path, const char *want);
#endif
