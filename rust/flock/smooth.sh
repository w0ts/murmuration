#!/bin/sh
# Takes the colour steps out of a drawn background, once. Its first picture in, the new one out. Needs djpeg and cjpeg (libjpeg-turbo).
#   smooth.sh <old.jpg> <new.jpg>
set -eu
old=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
new=$(cd "$(dirname "$2")" && pwd)/$(basename "$2")
cd "$(dirname "$0")"
one=$(mktemp)
trap 'rm -f "$one" "$one.new"' EXIT
djpeg -ppm "$old" > "$one"
cargo run --quiet --release --locked --example smooth < "$one" > "$one.new"
# as stills.sh
cjpeg -quality 98 -sample 1x1 -dct int -optimize -outfile "$new" "$one.new"
