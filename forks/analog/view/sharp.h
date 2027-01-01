// SPDX-License-Identifier: AGPL-3.0-or-later
/* Sharpness (setting sharpness, 0 to 4; 2 is the picture as it came), along each line, after the noise filters. Fine detail
 * (strongest at 3 MHz) is raised by half or doubled; what is no more than the line's noise is not, and no pixel goes further
 * than SHARP_MOST, so that edges get no bright rims. 0 and 1 take fine detail out instead. No other line is needed. */
#ifndef ANALOG_SHARP_H
#define ANALOG_SHARP_H
#include "picture.h"

#define SHARP_AS_IS 2
#define SHARP_MOST 24           /* luma codes */
void field_sharp(field_t *f, int line0, int line1);
extern int g_sharp;
#endif
