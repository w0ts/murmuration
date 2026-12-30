#!/bin/sh
# Home and its player: tools/home.sh mac | goggles      into out/home/<which>/home and home_player. JOBS: 4
# SPDX-License-Identifier: AGPL-3.0-or-later
set -eu
case ${1:-} in mac | goggles) ;; *) echo "tools/home.sh mac | goggles" >&2; exit 2 ;; esac
here=$(cd "$(dirname "$0")/.." && pwd); tg=$here/forks/tinkerglass; h=$here/mods/home; out=$here/out/home/$1
rm -rf "$out"; mkdir -p "$out/o"
PATH="$(dirname "$(rustup which rustc --toolchain stable)"):$PATH"; export PATH
export CARGO_BUILD_JOBS="${JOBS:-4}"
if [ "$1" = goggles ]; then
    bin=$(echo "${ANDROID_NDK_HOME:-/opt/homebrew/share/android-ndk}"/toolchains/llvm/prebuilt/*/bin)
    cc=$bin/aarch64-linux-android28-clang; ar=$bin/llvm-ar; strip="$bin/llvm-strip --strip-all"; made=$here/rust/target/aarch64-linux-android/release
    [ -x "$cc" ] || { echo "no Android NDK: $cc. Set ANDROID_NDK_HOME" >&2; exit 1; }
    flags='-O2 -g0 -std=gnu11 -ffunction-sections -fdata-sections -fstack-protector-strong -D_FORTIFY_SOURCE=2 -DTG_BUILD_VERSION="x" -fPIE'      # tinkerglass's
    # Rust's standard library is built along, and no folder of this computer gets into the program
    source=$(rustc --print sysroot)/lib/rustlib/src/rust/library
    [ -d "$source" ] || { echo "rustup component add rust-src --toolchain stable" >&2; exit 1; }
    export RUSTC_BOOTSTRAP=1 CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$cc"
    # Home ends on every crash (panic = "abort"): nothing needs tables to unwind
    export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="--remap-path-prefix=$source=std --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}/registry/src=crates --remap-path-prefix=$here/rust=home --remap-path-prefix=$here/os=os -Clink-arg=-Wl,-z,max-page-size=4096 -Clink-arg=-Wl,--build-id=none -Cforce-unwind-tables=no"
    target="--target aarch64-linux-android -Zbuild-std=std,panic_abort -Zbuild-std-features=optimize_for_size"
else
    cc=cc; ar=ar; strip=strip; target=; made=$here/rust/target/release
    flags='-O2 -g0 -std=gnu11 -ffunction-sections -fdata-sections -DTG_HOST -Dst_mtim=st_mtimespec -D_DARWIN_C_SOURCE'
fi
for f in "$tg/device/lib/ui/ui.c" "$tg/device/lib/ui/draw.c" "$tg/device/runtime/common/tgc.c"; do
    # shellcheck disable=SC2086
    "$cc" $flags -Wall -Wextra -Werror -I"$tg/device/sdk" -I"$tg/device/runtime/common" -I"$tg/device/lib/ui" -I"$h/radio" -I"$h/ui" -c -o "$out/o/$(basename "$f" .c).o" "$f"
done
"$ar" rc "$out/libtgui.a" "$out"/o/*.o
# shellcheck disable=SC2086
(cd "$here/rust"; HOME_TOOLKIT="$out" TG_SRC="$tg" cargo build --release --locked $target -p home-app -p home-player-edge --bins)
cp "$made/home" "$made/home_player" "$out/"
$strip "$out/home" "$out/home_player"
rm -rf "$out/o"
[ "$1" = mac ] || ! strings "$out/home" "$out/home_player" | grep -F "$HOME" || { echo "a folder of this computer is in it" >&2; exit 1; }
ls -l "$out/home" "$out/home_player"
