/* display.c's own ui_read and lease_is, cut out by the test, with a pipe for a button device. Commands on stdin, one per line:
 * lease 0|1, busy 0|1, home 0|1 (it is installed), menu 0|1 (DJI's is open), at <ms>, key <code> <value>. A key's line is what DJI's UI got of it,
 * and whether Home was asked for. edge <n>: the worker's word on our left panel,
 * console 0|1: the setting "Joystick Left shortcut". */
#include <errno.h>
#include <fcntl.h>
#include <linux/input.h>
#include <linux/major.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/sysmacros.h>
#include <unistd.h>

#include "tg_contract.h"
#include "../keyfilter.h"
#include "../edge.h"

#define MAX_CLAIM 6
enum { HOME_BACK = 1, HOME_LEFT };
static volatile int g_hidden_now, g_alpha_now = 255, g_popup_now, g_ui_busy, g_active = 1, g_nclaim = 3;
static volatile int g_console_want, g_console_key, g_ui_home = 1, g_has_home = 1, g_home_want, g_edge_word, g_edge_want, g_edge_other;
static volatile long g_edge_at;
static long g_gap_until;
static unsigned g_claim[MAX_CLAIM] = { TG_KEY_UP_CODE, TG_KEY_DOWN_CODE, TG_KEY_RIGHT_CODE };
static long now_ms = 100000;
static long mono_ms(void) { return now_ms; }
static void worker_wake(void) {}

/* the pipe stands for a button device */
#undef S_ISCHR
#define S_ISCHR(m) ((void)(m), 1)
#undef major
#define major(d) ((void)(d), INPUT_MAJOR)
#undef minor
#define minor(d) ((void)(d), 64)
/* ... the goggles' joystick */
static long sys(long nr, int fd, unsigned long a, void *p) {
    if (nr != __NR_ioctl) return syscall(nr, fd, a, p);
    snprintf(p, 16, EDGE_JOYSTICK);
    return 0;
}
#define syscall(nr, fd, a, b) sys(nr, fd, (unsigned long)(a), (void *)(b))
enum { WHOLE = 1 };      /* not the base's small library */
#include UI_READ

int main(void) {
    int p[2];
    char line[80], what[16];
    if (pipe2(p, O_NONBLOCK)) return 2;
    while (fgets(line, sizeof line, stdin)) {
        int a = 0, b = 0;
        if (sscanf(line, "%15s %d %d", what, &a, &b) < 2) return 2;
        if (!strcmp(what, "lease")) lease_is(a);
        else if (!strcmp(what, "menu")) g_ui_home = !a;
        else if (!strcmp(what, "busy")) g_ui_busy = a;
        else if (!strcmp(what, "home")) g_has_home = a;
        else if (!strcmp(what, "console")) g_console_key = a;
        else if (!strcmp(what, "edge")) { g_edge_word = a; g_edge_at = now_ms; }
        else if (!strcmp(what, "at")) now_ms = 100000 + a;
        else if (!strcmp(what, "key")) {
            struct input_event e = { .type = EV_KEY, .code = (unsigned short)a, .value = b }, got[4];
            if (write(p[1], &e, sizeof e) != sizeof e) return 2;
            g_home_want = g_edge_want = g_edge_other = 0;
            ssize_t r = ui_read(p[0], got, sizeof got);
            if (r < 0 && errno != EAGAIN) return 2;
            printf("%s%s%s%s\n", r > 0 ? "got" : "kept", g_home_want == HOME_BACK ? " home" : g_home_want ? " settings" : "", g_edge_want == EDGE_LEFT ? " panel" : "", g_edge_other ? " other" : "");
        } else return 2;
    }
    return 0;
}
