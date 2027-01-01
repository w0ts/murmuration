#!/bin/bash
# pictures.sh FOLDER: the pictures of the page (site/img), anew from out/index.html. Needs cwebp. SPDX-License-Identifier: AGPL-3.0-or-later
set -euo pipefail
to=$(cd "$1" && pwd)
cd "$(dirname "$0")/.."
D='document.getElementById("page").contentDocument'
P="js:$D.querySelector('canvas').toDataURL('image/png')"
work=$(mktemp -d "$PWD/pictures.XXXXXX")
trap 'rm -rf "$work"' EXIT
# what the goggles show, in their own size. The channels and the panel: Analog, R5
node web/try.mjs mac "wait:2500,$P,click:739:613,new,wait:1200,$P,click:1052:905,wait:1500,down,wait:900,$P" > "$work/said"
grep -o 'data:image/png;base64,[A-Za-z0-9+/=]*' "$work/said" | cut -d, -f2 > "$work/all"
[ "$(wc -l < "$work/all")" -eq 3 ]
n=0
for name in home channels panel; do
    n=$((n + 1))
    sed -n "${n}p" "$work/all" | base64 -d > "$work/$name.png"
    cwebp -quiet -q 86 -resize 1440 810 "$work/$name.png" -o "$to/$name.webp"
done
# the web page: the browser's window without the bar of the demo
node web/try.mjs mac "wait:1500,web:/,wait:1500,shot:site" > "$work/said"
cwebp -quiet -q 86 -crop 0 54 1440 806 shots/mac-site.png -o "$to/web-page.webp"
rm shots/mac-site.png
