# For the lab (all.sh): builds its programs, its kernel and the module, and runs the test machines
FROM rust:1-slim-bookworm
RUN apt-get update -q && apt-get install -qy --no-install-recommends bc bison build-essential busybox-static ca-certificates cpio curl flex gcc-aarch64-linux-gnu kmod libc6-dev-arm64-cross libssl-dev patch qemu-system-arm xz-utils && rm -rf /var/lib/apt/lists/*
RUN rustup target add aarch64-unknown-linux-musl
