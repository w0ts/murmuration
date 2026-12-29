/* osd_fonts.h: the letters over the picture (osd_fonts.c) and of DJI's readouts (goggles_font.c). SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef HOME_OSD_FONTS_H
#define HOME_OSD_FONTS_H

#include "tg.h"

#define OSD_FONTS_PART "osd_fonts"      /* tinkerglass's part, which this was */

void osd_fonts_init(const tg_host *host);
void osd_fonts_changed(void);           /* Home's settings, or the files in its data folder */
void goggles_font_init(const tg_host *host);

#endif
