#!/bin/sh
# inject_test on a real aarch64 Linux: a small virtual machine without a disk or a network. qemu-user cannot do ptrace.
# Needs qemu-system-aarch64, aarch64-linux-gnu-gcc and an arm64 kernel image.   inject_vm.sh <kernel> [-DBEFORE]
set -e
here=$(cd "$(dirname "$0")" && pwd) kernel=$1 before=$2 w=$(mktemp -d) L=/lib/aarch64-linux-gnu
trap 'rm -rf "$w"' EXIT
CC="aarch64-linux-gnu-gcc -std=gnu11 -O2 -g -Wall -Wextra -Werror"
mkdir -p "$w/r/proc" "$w/r/lib" "$w/r$L" "$w/r/t"
$CC $before -DLIBC='"/lib/aarch64-linux-gnu/libc.so.6"' -DLIBDL='"/lib/aarch64-linux-gnu/libc.so.6"' -no-pie -Wl,-Ttext-segment=0x400000 -Wl,-z,noseparate-code \
    -o "$w/r/t/inject_test" "$here/inject_test.c" "$here/../inject.c" -lpthread
$CC -shared -fPIC -o "$w/r/t/inject_part.so" "$here/inject_part.c" -lpthread
printf '#include <stdio.h>\n#include <sys/mount.h>\n#include <sys/wait.h>\n#include <sys/reboot.h>\n#include <unistd.h>\nint main(void) { int s = 1; mount("p", "/proc", "proc", 0, 0); if (!fork()) { execl("/t/inject_test", "inject_test", "/t", NULL); _exit(9); } while (wait(&s) < 0) {} printf("VM: %%d\\n", s); fflush(stdout); sync(); reboot(RB_POWER_OFF); }\n' >"$w/init.c"
$CC -static -o "$w/r/init" "$w/init.c"
S=$(dirname "$($CC -print-file-name=libc.so.6)")
cp -L "$S/libc.so.6" "$S/libm.so.6" "$w/r$L/"
cp -L "$S/ld-linux-aarch64.so.1" "$w/r/lib/"
(cd "$w/r" && find . | cpio -o -H newc 2>/dev/null | gzip -1) >"$w/i.gz"
timeout 600 qemu-system-aarch64 -M virt -cpu cortex-a57 -smp 2 -m 512 -nographic -net none -kernel "$kernel" -initrd "$w/i.gz" -append "console=ttyAMA0 quiet panic=-1" -no-reboot | tr -d '\r' | tee "$w/log"
grep -q '^VM: 0$' "$w/log"
