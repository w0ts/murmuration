#!/bin/sh
# On a Linux computer with Docker: run.sh <folder> [more|back|away] [one|two|three|four|all]. In it: Image, tg_ecm.ko (for that kernel), other.ko (the goggles'), busybox (arm64),
# lab (examples/lab.rs), init, more, back, away, boot.rc (the goggles' start file); for more: out.sh (of the bench test); for away: core/ (bin and assets) and refuses (all.sh). Also mksh with lib/, if it is there.
# Starts the test machine and prints what it says, also into $LOG. It fails when a check is red, when the end is missing, or when the part did not run.
set -eu
cd "$1"
half=${2:-first} part=${3:-all} log=${LOG:-$PWD/log-${2:-first}-${3:-all}.txt} memory=${MEMORY:-2g}
{ docker run --rm --init --network none --name "${NAME:-tg-usbnet-lab-$half-$part-${BUILD:-new}}" -e LIMIT="${LIMIT:-1800}" -e half="$half" -e part="$part" -e build="${BUILD:-new}" --cpus "${CPUS:-2}" --memory "$memory" --memory-swap "$memory" -v "$PWD:/w:ro" "${IMAGE:-tinkerglass-usb-net}" sh -ec '
    r=/tmp/root; mkdir -p $r/bin $r/proc $r/sys $r/dev $r/tmp $r/lab $r/system/bin
    cp /w/busybox $r/bin/busybox
    for t in $(busybox --list | grep -vx busybox); do ln -sf busybox $r/bin/$t; done
    cp /w/lab $r/bin/; cp /w/tg_ecm.ko /w/other.ko $r/lab/; cp /w/init $r/init; cp /w/more /w/back /w/away /w/boot.rc $r/lab/
    for f in out.sh core refuses; do [ ! -e /w/$f ] || cp -r /w/$f $r/lab/; done
    [ ! -f /w/mksh ] || { cp /w/mksh $r/lab/; cp -r /w/lib $r/; }; ln -s /bin/busybox $r/system/bin/sh; [ ! -f /w/lab.old ] || cp /w/lab.old $r/bin/
    printf "#!/bin/sh\nexec /bin/insmod /lab/tg_ecm.ko\n" > $r/system/bin/insmod
    printf "#!/bin/sh\nexec /bin/busybox ip \"\$@\"\n" > $r/system/bin/ip
    chmod +x $r/init $r/bin/* $r/system/bin/*
    (cd $r && find . | cpio -o -H newc --quiet | gzip -1) > /tmp/root.gz
    code=0; nice -n 19 timeout $LIMIT qemu-system-aarch64 -M virt -cpu cortex-a53 -m 512 -smp 2 -nic none -nographic -kernel /w/Image \
        -initrd /tmp/root.gz -append "console=ttyAMA0 quiet panic=1 half=$half part=$part build=$build" || code=$?
    echo "peak of memory: $(($(cat /sys/fs/cgroup/memory.peak 2> /dev/null || echo 0) / 1048576)) MB"; exit $code' 2>&1 && echo "== the machine ended by itself" || echo "== the machine ended with $?"; } | sed -u 's/\r$//' | tee "$log"

bad=0
red() { echo "RED, $half $part: $1" | tee -a "$log"; bad=1; }
grep -q '^== the machine ended by itself' "$log" || red "it was ended, or did not start"
grep -q '^== done' "$log" || red "the end is missing"
n=$(grep -c FAILED "$log") || true
[ "$n" = 0 ] || red "checks that failed: $n"
if [ "$half" = away ]; then
    grep -q "^== part $part begins" "$log" && grep -q '^  ok: ' "$log" || red "the part did not run"
fi
exit $bad
