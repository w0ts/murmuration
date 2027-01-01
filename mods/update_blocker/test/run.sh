#!/bin/sh
# All tests of the plugin, on this computer. SPDX-License-Identifier: AGPL-3.0-or-later
set -eu
cd "$(dirname "$0")/.."
at=$(mktemp -d); trap 'rm -rf "$at"' EXIT
cc -Wall -Wextra -Werror -Isrc test/policy_test.c -o "$at/policy_test"
"$at/policy_test"
cc -Wall -Wextra -Werror -Isrc test/chips_test.c -o "$at/chips_test"
mkdir "$at/logs"; "$at/chips_test" "$at/logs"
mkdir "$at/sys"; printf '#define PROP_VALUE_MAX 92\nint __system_property_get(const char *, char *);\n' > "$at/sys/system_properties.h"
cc -Wall -Wextra -Werror -pthread -Isrc -I"$at" -I../../forks/tinkerglass/device/sdk test/settings_test.c -o "$at/settings_test"
"$at/settings_test"
python3 -B test/responder_test.py
test="$PWD/test/default_test.mts"
cd ../../forks/tinkerglass
node --import tsx "$test"
