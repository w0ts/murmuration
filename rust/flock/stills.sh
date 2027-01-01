#!/bin/sh
# Home's computed skies and its plain ground as pictures for DJI's screen, into mods/home/assets. Again after every change of the looks in src/sky.rs or of
# the colours (theme.sh): until then tests in rust/home/src/jpeg.rs fail. Needs cjpeg (libjpeg-turbo).   stills.sh [<folder>]
set -eu
cd "$(dirname "$0")"
to=${1:-../../mods/home/assets}
one=$(mktemp)
trap 'rm -f "$one"' EXIT
for look in "Last light" "Dusk" "Long exposure" "Plain" "Plain wide"; do
    cargo run --quiet --release --locked --example still -- "$look" > "$one"
    # 98: with less the grain is lost. Not progressive: DJI's decoder takes a baseline only
    cjpeg -quality 98 -sample 1x1 -dct int -optimize -outfile "$to/$(echo "$look" | tr 'A-Z ' 'a-z-').jpg" "$one"
done
