/* bypass.h on a pipe instead of a button: <dir> <window ms> <still ms>, events "<ms from now> <value>" on
 * stdin. A pipe knows no EVIOCGKEY, like the real buttons under enforcing. Prints the answer and the time. */
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

#include "tgc.h"
#include "../bypass.h"

int main(int argc, char **argv) {
    if (argc != 4) return 2;
    char p[300];
    snprintf(p, sizeof p, "%s/event0", argv[1]);
    int fd = open(p, O_RDWR);
    if (fd < 0) return 2;
    int64_t from = tgc_mono_ms();
    if (fork() == 0) {
        long at;
        int value;
        while (scanf("%ld %d", &at, &value) == 2) {
            while (tgc_mono_ms() - from < at) usleep(1000);
            struct input_event ev = { .type = EV_KEY, .code = 158, .value = value };
            if (write(fd, &ev, sizeof ev) != (ssize_t)sizeof ev) return 1;
        }
        return 0;
    }
    int r = bypass_watch(argv[1], 158, atol(argv[2]), atol(argv[3]));
    printf("%d %lld\n", r, (long long)(tgc_mono_ms() - from));
    return 0;
}
