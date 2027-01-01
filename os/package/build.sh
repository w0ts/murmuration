#!/bin/sh
# Builds what mod.json packs, into package/out. Then, in tinkerglass, with mods-external/services linked to this folder:
# node bin/tg.js dev pack. The id is "screencast" because the PC programs ask for the app with that name.
# AIRPLAY=1: with the AirPlay plugin. AIRPLAYTV=1: with AirPlay to a TV. FIREWALL=1: with the network filter.
# BACKPACK=1: with ELRS Backpack.
# BETAFLIGHT=1: with Betaflight setup, which is left out for now (only_with in parts.json).
# SMBSHARE=1: with Recordings share.
# PCDISPLAY=1: with PC display; it needs tinkerglass' PC Display from forks/tinkerglass, whose program asks us (owner.h).
# The Mac app for the web page comes along when mac-app/build.sh has made it: about 0.7 MB in the module, none in a program. MACAPP=<file>: that
# one, and it has to be there. MACAPP=0: without it.
# OUT=<folder>: there instead of package/out; tg dev pack-all uses its own, so two builds do not meet.
# SMALL=1: Rust's standard library is built along, without the part that decodes backtraces: ours have no symbols to decode.
# A crash still says its message, file and line, and is still caught. It takes the library's source, once:
# rustup component add rust-src --toolchain stable
set -eu
with="${AIRPLAY:+--features tg-plugins/airplay} ${AIRPLAYTV:+--features tg-plugins/airplaytv} ${FIREWALL:+--features tg-plugins/firewall} ${BACKPACK:+--features tg-plugins/backpack} ${BETAFLIGHT:+--features tg-plugins/betaflight} ${PCDISPLAY:+--features tg-plugins/pcdisplay} ${SMBSHARE:+--features tg-plugins/smbshare}"
here=$(cd "$(dirname "$0")" && pwd)
out=${OUT:-$here/out}
PATH="$(dirname "$(rustup which rustc --toolchain stable)"):$PATH"
ndk=${ANDROID_NDK_HOME:-/opt/homebrew/share/android-ndk}
linker=$(ls "$ndk"/toolchains/llvm/prebuilt/*/bin/aarch64-linux-android28-clang)
small=
if [ -n "${SMALL:-}" ]; then
    source=$(rustc --print sysroot)/lib/rustlib/src/rust/library
    [ -d "$source" ] || { echo "SMALL=1 takes: rustup component add rust-src --toolchain stable" >&2; exit 1; }
    small="-Zbuild-std=std,panic_unwind -Zbuild-std-features=panic-unwind"
    # -Z is refused without it; and no folder of this computer in the programs
    export RUSTC_BOOTSTRAP=1
    export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="--remap-path-prefix=$source=std --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}/registry/src=crates"
fi
cd "$here/.."
CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$linker CARGO_TARGET_DIR=target/device cargo build --release \
    --target aarch64-linux-android --bin tinkerglass_core --bin tinkerglass_plugins $with $small
unset RUSTC_BOOTSTRAP
# the same code tells what is in it: this computer's build
cargo build --release --bin tinkerglass_plugins $with
rm -rf "$out"
mkdir "$out"
cp target/device/aarch64-linux-android/release/tinkerglass_core target/device/aarch64-linux-android/release/tinkerglass_plugins "$out/"
for id in airdrop ${AIRPLAY:+airplay} ${AIRPLAYTV:+airplaytv} ${BACKPACK:+backpack} ${BETAFLIGHT:+betaflight} ${FIREWALL:+firewall} network ${PCDISPLAY:+pcdisplay} screencast share ${SMBSHARE:+smbshare}; do target/release/tinkerglass_plugins "$id" --info > "$out/$id.json"; done
case "${MACAPP:-}" in
    0) app= ;;
    "") app=$here/../../mac-app/out/Murmuration-Screen-Mirroring.zip; [ -f "$app" ] || { echo "without the Mac app: mac-app/build.sh makes it, on a Mac" >&2; app=; } ;;
    *) app=$MACAPP ;;
esac
[ -z "$app" ] || cp "$app" "$out/Murmuration-Screen-Mirroring.zip"
ls -l "$out"
