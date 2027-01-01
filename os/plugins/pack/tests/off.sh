#!/bin/sh
# What is off leaves nothing: tests/off.rs, on a Linux with docker. off.sh <folder with the built `off`, `test-pack` and
# `tinkerglass_core`>. Rules, routes and addresses only exist inside the containers. ONLY=<id>: one service.
# Built on a Mac: cargo zigbuild --target x86_64-unknown-linux-musl -p tg-core -p tg-plugins --bins --test off \
#     --features tg-plugins/airplay,tg-plugins/airplaytv,tg-plugins/firewall,tg-plugins/pcdisplay,tg-plugins/smbshare
# With Betaflight setup, which is left out of the package: also tg-plugins/betaflight
set -eu
folder=$(cd "$1" && pwd)
image=tg-off-test
packages="apk add -q --no-cache iproute2 procps bash"
printf 'FROM alpine:latest\nRUN %s && ln -sf bash /bin/sh\n' "$packages" | docker build -q -t $image-gate - >/dev/null
printf 'FROM alpine:latest\nRUN %s iptables iptables-legacy && ln -sf bash /bin/sh\n' "$packages" | docker build -q -t $image - >/dev/null
# the second has no iptables, as the goggles' kernel has not all of it: there the filter works another way
for kind in $image $image-gate; do
    only=${ONLY:-}
    if [ $kind = $image-gate ]; then
        case "$only" in "" | firewall) only=firewall ;; *) continue ;; esac
    fi
    echo "== $kind"
    docker run --rm --name "$kind" --init --memory 1g --cpus 2 --cap-add NET_ADMIN --cap-add NET_RAW \
        --sysctl net.ipv6.conf.all.disable_ipv6=1 -e ONLY="$only" -e TEST_FOLDER=/w -v "$folder:/w:ro" "$kind" sh -c '
        ip link add wlan0 type bridge && ip addr add 192.168.77.50/24 dev wlan0 && ip link set wlan0 up
        ping -c 1 -W 2 "$(ip route | sed -n "s/^default via \([^ ]*\).*/\1/p")" >/dev/null || true
        nice -n 19 /w/off'
done
