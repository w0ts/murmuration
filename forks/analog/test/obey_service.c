// SPDX-License-Identifier: AGPL-3.0-or-later
/* For obey_test.c: the real service (view/service.c) as a process of its own, twenty times faster, with a radio that is
 * only a line in $OBEY_DIR/calls for each load and each return to stock. Its picture writes what $OBEY_DIR/air says. */
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#define RADIO_ROOT "root"               /* below the test's own directory, which it changes into */
#define RADIO_HOME_DIR "root/home"
#define RADIO_CHANGE_WAIT_MS 1000
#define SERVICE_MS(x) ((x) / 20 + 1)
#define SERVICE_SETTINGS "no-settings"
#define SERVICE_UP_MS() 0
#define SERVICE_DDR "devfreq"           /* not there: the memory clock is service_test.c's */
#include "../view/service.c"
#include "../view/ddr.c"
#include "../view/settings.c"

static volatile int g_quit;
static void on_quit(int s) { (void)s; g_quit = 1; }

/* The radio keeps its firmware when the service dies: a file, not a variable */
static void call(const char *what) {
    const int fd = open("calls", O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0600);
    if (fd < 0 || write(fd, what, strlen(what)) < 0) _exit(3);
    close(fd);
}
int radio_hooked(void) { return access("hooked", F_OK) == 0; }
int radio_load(const char *hook, const volatile int *stop) {
    (void)hook; (void)stop;
    call("load\n");
    usleep(150000);
    return access("no-load", F_OK) == 0 ? -1 : put("hooked", "");
}
int radio_stock(int wait) { (void)wait; usleep(150000); call("stock\n"); (void)unlink("hooked"); return 0; }
int radio_rest(void) {
    if (access("no-rest", F_OK) == 0) return -1;
    usleep(50000);
    call("rest\n");
    (void)unlink("hooked");
    return 0;
}
int radio_hold(void) { call("hold\n"); (void)unlink("hooked"); return 0; }      /* power save: off here, so it must not show up in the calls */
int gfsk_quiet(void) { return 0; }
void gfsk_back(void) { }
int capture_full(int on) { (void)on; return CAPTURE_OK; }
int trim_back(void) { return 0; }

static long long now_ms(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1000LL + t.tv_nsec / 1000000; }

static void picture(const char *status, const char *mhz, const char *name) {
    char air[64], t[256];
    if (get("air", air, sizeof air) <= 0) snprintf(air, sizeof air, "link=0\nvideo=0\nsignal_db=-95\n");
    snprintf(t, sizeof t, "state=viewing\n%schannel=%s\nfreq_mhz=%s\nstandard=PAL\nat=%lld\n", air, name, mhz, now_ms());
    if (put(status, t) != 0) _exit(1);
}

int main(int argc, char **argv) {
    const char *dir = getenv("OBEY_DIR");
    if (argc < 2 || !dir || chdir(dir) != 0) return 2;
    signal(SIGTERM, on_quit);
    if (!strcmp(argv[1], "serve")) return service(dir, dir, "/proc/self/exe", "hook", &g_quit);
    if (!strcmp(argv[1], "scan")) { call("scan\n"); if (put(argv[2], "state=live\nlink=0\n") != 0) return 1; while (!g_quit) usleep(5000); return 0; }
    if (argc != 9) return 2;
    call("picture\n");
    while (!g_quit) { alive_sign(atoi(argv[8])); picture(argv[4], argv[2], argv[6]); usleep(20000); }
    return 0;
}
