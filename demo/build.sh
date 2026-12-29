#!/bin/bash
# The demo page from this source: demo/build.sh [--check]      into demo/out/index.html, one file. JOBS: 4
# --check: also tests it in Chrome without a window (CHROME: another one). SPDX-License-Identifier: AGPL-3.0-or-later
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
export JOBS="${JOBS:-4}"
bash "$here/web/setup.sh" "$(dirname "$here")"
bash "$here/web/build.sh"
[ "${1:-}" != --check ] || bash "$here/web/check.sh"
