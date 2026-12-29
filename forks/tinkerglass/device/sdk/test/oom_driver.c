/* Host test driver for tg_oom.h: raises its own score to each argument in turn, prints what it is then */
#include "tg_oom.h"

int main(int argc, char **argv) {
    for (int i = 1; i < argc; i++) {
        tg_oom_raise(atoi(argv[i]));
        char t[16] = "";
        const int fd = open("/proc/self/oom_score_adj", O_RDONLY);
        if (fd < 0 || read(fd, t, sizeof t - 1) < 0) return 1;
        close(fd);
        printf("%d\n", atoi(t));
    }
    return 0;
}
