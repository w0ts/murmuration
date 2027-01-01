#!/bin/sh
# After every change of a colour in rust/home/src/theme.rs: the same colours for the programs in C, and the skies as pictures for DJI's
# screen. Until then tests fail in src/theme_h.rs and rust/home/src/jpeg.rs. Needs cjpeg (libjpeg-turbo).   theme.sh
set -eu
cd "$(dirname "$0")"
header=../../forks/tinkerglass/device/sdk/tg_theme.h
one=$(mktemp)
trap 'rm -f "$one"' EXIT
cargo run --quiet --release --locked --example theme_h < ../home/src/theme.rs > "$one"
cat "$one" > "$header"
sh stills.sh
