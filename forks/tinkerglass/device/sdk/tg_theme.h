/* The colours of Home, 0xAARRGGBB. Made from rust/home/src/theme.rs by rust/flock/theme.sh: change them there, not here.
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef TG_THEME_H
#define TG_THEME_H

#define THEME_BACK 0xff171716u
#define THEME_TILE 0xff1f1f1eu
#define THEME_LIT 0xff2a3832u
#define THEME_EDGE 0xff484b48u
#define THEME_TEXT 0xffeeede8u
#define THEME_DIM 0xffc2c1b9u
#define THEME_ACCENT 0xff4cc497u
#define THEME_HEADING 0xff7ddab8u
#define THEME_WARN 0xffffc020u
#define THEME_BAD 0xffff7a55u
#define THEME_GOOD 0xff98bffeu
#define THEME_SCANNED 0xffffffffu
#define THEME_GREY 0xff7d7c75u
#define THEME_DRONE 0xffd2d1cau
#define THEME_DARK 0xff10100fu
#define THEME_PANEL 0x9910111au
#define THEME_NIGHT 0xff161615u
#define THEME_LIT_OVER 0xba2c3f3au
#define THEME_DIM_OVER 0xffe4e3dcu
#define THEME_OFF_OVER 0xffaaa9a1u
#define THEME_LETTER_EDGE 0xe0121211u
#define THEME_TOOL_BOTTOM 0xff0a0909u
#define THEME_TOOL_MUTED 0xffb3b2a9u
#define THEME_TOOL_INK 0xff002508u
#define THEME_TOOL_MARK_END 0xff5ab4f0u
#define THEME_TOOL_OFF 0xff4a4941u
#define THEME_TOOL_CARD 0xff121210u
#define THEME_TOOL_CARD_EDGE 0xff303d39u
#define THEME_TOOL_RAIL 0xff10100eu
#define THEME_TOOL_RAIL_ROW 0xff1b1c1bu
#define THEME_TOOL_TILE 0xff201f1eu
#define THEME_TOOL_SELECTION 0xff212f29u
#define THEME_TOOL_CHIP 0xff222c27u
#define THEME_TOOL_DEEP 0xff253833u
#define THEME_TOOL_TOP 0xff131311u
#define THEME_TOOL_DIM_BG 0xff202120u
#define THEME_TOOL_DIM_ACCENT 0xff74b699u
#define THEME_TOOL_DIM_TEXT 0xff71706bu
#define THEME_TOOL_FAINT_TEXT 0xff918f87u
#define THEME_TOOL_LOG_BG 0xff605e57u
#define THEME_TOOL_LOG_TEXT 0xffd4d3cdu
#define THEME_TOOL_DIRTY_TEXT 0xff99d4bcu
#define THEME_BADGE_OFF 0xa01b1c1bu
#define THEME_BADGE_WAIT 0xff2c3f3au
#define THEME_BADGE_INK 0xff0f0f0eu
#define THEME_BADGE_MUTED 0xff96958du
#define THEME_BADGE_EDGE 0xff575751u
#define THEME_RESCUE_BG 0xff11110fu
#define THEME_RESCUE_ROW 0xff1e1f1eu
#define THEME_RESCUE_ROW_ON 0xff26342eu
#define THEME_RESCUE_TEXT 0xfff2f1ebu
#define THEME_RESCUE_MUTED 0xffb1b0a7u
#define THEME_ANALOG_ROW 0xff1d1e1du
#define THEME_ANALOG_ROW_ON 0xff232d28u
#define THEME_ANALOG_CHIP 0xff252625u
#define THEME_ANALOG_ROW_OFF 0xff161614u
#define THEME_ANALOG_DIM 0xff6f6e66u
#define THEME_ANALOG_BAR 0xff3e403eu
#define THEME_ANALOG_OFF 0xff484741u
#define THEME_ANALOG_TAG 0xd8151413u

/* `color`, but so much of 255 of it */
#define THEME_OVER(alpha, color) ((uint32_t)(alpha) << 24 | ((color) & 0xffffffu))

#endif
