#!/bin/sh
# The three kernel tests, on a Linux with docker: kernel.sh <folder with the built `kernel`, `gate`, `ports`, `firewall-apart`, outside.py
# and newcomer.py>. Two containers on docker's own network: one is the goggles, one the internet. Rules and routes only exist
# inside the first.
# Built on a Mac: cargo zigbuild --target x86_64-unknown-linux-musl -p plugin-firewall --bins --test kernel --test gate --test ports
set -eu
folder=$(cd "$1" && pwd)
image=tg-firewall-test
goggles=tg-firewall-goggles
outside=tg-firewall-outside
trap 'docker rm -f $goggles $outside >/dev/null 2>&1' EXIT
packages="apk add -q --no-cache iproute2 python3 procps"
printf 'FROM alpine:latest\nRUN %s\n' "$packages" | docker build -q -t $image-gate - >/dev/null
printf 'FROM alpine:latest\nRUN %s iptables iptables-legacy\n' "$packages" | docker build -q -t $image - >/dev/null
limits="--memory 1g --cpus 2 --cap-add NET_ADMIN --sysctl net.ipv6.conf.all.disable_ipv6=0"
docker run -d --name $outside $limits -v "$folder:/w:ro" $image sh -c '
    ip addr add 203.0.113.10/32 dev lo; ip addr add 203.0.113.11/32 dev lo
    ip -6 addr add 2001:db8::10/128 dev lo nodad; ip -6 addr add 2001:db8::11/128 dev lo nodad
    ip -6 addr add fd00:7::3/64 dev eth0 nodad
    exec python3 /w/outside.py 203.0.113.10 2001:db8::10' >/dev/null
address=$(docker inspect -f '{{.NetworkSettings.Networks.bridge.IPAddress}}' $outside)
echo "== with the kernel's queue"
docker run --rm --name $goggles $limits -e OUTSIDE="$address" -e TEST_FOLDER=/w -v "$folder:/w:ro" $image sh -c '
    ip -6 addr add fd00:7::2/64 dev eth0 nodad
    ip route add 203.0.113.0/24 via $OUTSIDE
    ip -6 route add 2001:db8::/64 via fd00:7::3
    sleep 1; exec nice -n 19 /w/kernel'
echo "== without it: no iptables, no IPv6"
docker run --rm --name $goggles --memory 1g --cpus 2 --cap-add NET_ADMIN --sysctl net.ipv6.conf.all.disable_ipv6=1 \
    -e NO_IPV6=1 -e OUTSIDE="$address" -e TEST_FOLDER=/w -v "$folder:/w:ro" $image-gate sh -c '
    ip route replace default via $OUTSIDE
    sleep 1; nice -n 19 /w/gate && exec nice -n 19 /w/ports'
echo "== without the right to change the network: the kernel refuses"
docker run --rm --name $goggles --memory 1g --cpus 2 --cap-drop NET_ADMIN -e NO_RIGHTS=1 -e OUTSIDE="$address" -e TEST_FOLDER=/w -v "$folder:/w:ro" $image-gate \
    nice -n 19 /w/ports
