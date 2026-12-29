// SPDX-License-Identifier: AGPL-3.0-or-later
/* The mod's settings file, as tinkerglass writes it: key=value lines; a save changes only the keys it names, so a
 * key a newer version added stays absent until the pilot sets it */
#pragma once
#include <stddef.h>

/* The first line of key; def when it is not set */
void config_get(const char *path, const char *key, const char *def, char *out, size_t n);
/* A switch: 1 when it is set to 1; def when it is not set */
int config_is(const char *path, const char *key, int def);
/* A switch, on unless set to something other than 1 */
int config_on(const char *path, const char *key);
/* What the radio may do to Analog FPV for key (channel, record, osd): "analog" is All, Off or Custom (each its own
 * switch). Never chosen (settings from before the choice): Custom when one of the three was turned off, so an update
 * does not turn it back on */
/* The analog channel is changed by the radio only once somebody has switched that on: "All", or "Custom" with channel=1 */
int config_channel(const char *path);
int config_from_radio(const char *path, const char *key);
