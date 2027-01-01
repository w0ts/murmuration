#!/bin/bash
# On a Linux computer with Docker: all.sh <ready> <cargo's folder> <out> [one|two|three|four ...]: `away`, all parts side by side, with this tree's own programs.
#                                  all.sh <ready> <cargo's folder> <out> prepare: only what needs a network: the image, and <ready> when it does not fit
# <ready>: Image, tg_ecm.ko, busybox, mksh and lib/ with their sums. When the module's source or the kernel's settings have changed, or a file, it is built anew (ready.sh).
# <cargo's folder>: fetched already. <out>: a log for each part, and RESULT. Ends with 0 only when every part is green and every case of `away` has run.
set -euo pipefail
umask 0022
[ $# -ge 3 ] || { sed -n 2,6p "$0"; exit 2; }
lab=$(cd "$(dirname "$0")" && pwd); tree=$(cd "$lab/../../../.." && pwd)
mkdir -p "$1" "$2" "$3"; ready=$(cd "$1" && pwd) cargo=$(cd "$2" && pwd) out=$(cd "$3" && pwd); shift 3
image=tinkerglass-usb-lab:$(cksum < "$lab/Dockerfile" | cut -d ' ' -f 1)
# always into an empty folder: cargo goes by the times of the files, and would take the programs of another tree as its own
rm -rf "$out/RESULT" "$out"/away-*.txt "$out/stage" "$out/target"; mkdir -p "$out/stage/core/assets" "$out/target"
say() { echo "$*" | tee -a "$out/RESULT"; }
fail() { say "RED: $*"; exit 1; }
# in MB, twice the peak that was measured: a cap is a net, not the plan
cap() { case $1 in one | two | three | four) echo 440 ;; *) return 1 ;; esac; }
box() { nice -n 19 docker run --rm --init --name "tinkerglass-usb-lab-$1-$$" --cpus 4 --memory 6g --memory-swap 6g -u "$(id -u):$(id -g)" -e HOME=/tmp --tmpfs /tmp:exec,mode=1777 -v "$tree:/w:ro" "${@:2}"; }

[ -n "$(docker images -q "$image")" ] || { echo "builds the image $image"; nice -n 19 docker build -q -t "$image" - < "$lab/Dockerfile"; }

# what the kernel and the module are built from, and then the files themselves
from=$(cd "$lab" && cat ../kernel/*.c ../kernel/*.h ../kernel/Makefile module.sh ready.sh kernel.config usb.config | cksum)
files() { (cd "$ready" && cksum Image tg_ecm.ko busybox mksh lib/ld-linux-aarch64.so.1 lib/libc.so.6); }
fits() { [ -f "$ready/sums" ] && [ "$(head -1 "$ready/sums")" = "from $from" ] && [ "$(tail -n +2 "$ready/sums")" = "$(files 2> /dev/null)" ]; }
if fits; then say "kernel and module: ready, built from $from"; else
    say "kernel and module: built anew, for <ready> is not of $from"
    rm -f "$ready/sums"
    box ready -v "$ready:/ready" "$image" sh /w/os/plugins/usbnet/lab/ready.sh /w/os/plugins/usbnet/lab /ready > "$out/ready.txt" 2>&1 || { tail -20 "$out/ready.txt"; fail "the kernel or the module is not built: ready.txt"; }
    { echo "from $from"; files; } > "$ready/sums"; fits || fail "<ready> does not fit after the build"
fi
[ "${1:-}" != prepare ] || exit 0

names=$(sed -n 's/^if part \([a-z]*\); then$/\1/p' "$lab/away" | awk '!was[$0]++')
parts=${*:-$names}
for p in $parts; do echo "$names" | grep -qx "$p" || fail "no part $p in away"; cap "$p" > /dev/null || fail "no cap for part $p"; done

# patch 11 takes the refusal out of the plugin's source: what is right with the real core is read there
source=$tree/os/plugins/airdrop/src/lib.rs
why=$(sed -n 's/^const NOT_YET: Option<&str> = Some("\(.*\)");$/\1/p' "$source")
if [ -n "$why" ]; then say "this tree: patch 11 is out. The real core has to refuse: $why"
elif grep -q NOT_YET "$source"; then fail "NOT_YET in the plugin's source is not as all.sh knows it"
else say "this tree: patch 11 is in. With the real core the adapter has to go in"; fi

box build --network none -v "$cargo:/cargo" -v "$out/target:/t" -e CARGO_HOME=/cargo -e CARGO_TARGET_DIR=/t -e CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld -w /w/os "$image" \
    cargo build -q --locked --offline -j 4 --release --target aarch64-unknown-linux-musl -p tg-usbnet --example lab -p tg-core -p tg-plugins --bin tinkerglass_core --bin tinkerglass_plugins || fail "the programs are not built"
built=$out/target/aarch64-unknown-linux-musl/release stage=$out/stage
mkdir -p "$stage/core/bin"; cp "$built/examples/lab" "$stage/"; cp "$built/tinkerglass_core" "$built/tinkerglass_plugins" "$stage/core/bin/"
cp -r "$ready/Image" "$ready/tg_ecm.ko" "$ready/busybox" "$ready/mksh" "$ready/lib" "$lab/init" "$lab/more" "$lab/back" "$lab/away" "$tree/forks/tinkerglass/device/runtime/boot/boot.rc" "$stage/"
cp "$lab/../kernel/tg_ecm.ko" "$stage/other.ko"; echo "$why" > "$stage/refuses"

trap 'for p in $parts; do docker kill "tinkerglass-usb-lab-$p-$$" > /dev/null 2>&1 || true; done' INT TERM
for p in $parts; do
    ( code=0; began=$(date +%s); NAME=tinkerglass-usb-lab-$p-$$ IMAGE=$image CPUS=1 MEMORY=$(cap "$p")m LIMIT=${LIMIT:-1200} LOG=$out/away-$p.txt nice -n 19 sh "$lab/run.sh" "$stage" away "$p" > /dev/null || code=$?; echo "$(($(date +%s) - began))" > "$stage/took-$p"; echo "$code" > "$stage/rc-$p" ) &
done
wait
bad=0
for p in $parts; do
    log=$out/away-$p.txt; code=$(cat "$stage/rc-$p" 2> /dev/null || echo "none"); [ "$code" = 0 ] || bad=1
    say "part $p: rc $code, $(cat "$stage/took-$p" 2> /dev/null || echo '?') s, $(grep -c '^  ok: ' "$log" || true) ok, $(grep '^peak' "$log" || echo 'peak not known') of $(cap "$p")"
    { grep -E '^RED|FAILED|^  expected' "$log" || true; } | tee -a "$out/RESULT"
done
# no case may get lost between the parts: each headline of `away`, as far as it is fixed
if [ $# = 0 ]; then
    while IFS= read -r line; do grep -qF -- "$line" "$out"/away-*.txt || { say "RED: a case did not run: $line"; bad=1; }; done < <(sed -n 's/^ *echo "\(== [^"$]*\).*/\1/p' "$lab/away")
fi
[ $bad = 0 ] && say "usb lab: green" || say "usb lab: RED"
exit $bad
