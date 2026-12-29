/* Android's, for the receivers' parts on Linux (recorder_real.sh). SPDX-License-Identifier: AGPL-3.0-or-later */
#pragma once
#define PROP_VALUE_MAX 92
int __system_property_get(const char *name, char *value);
