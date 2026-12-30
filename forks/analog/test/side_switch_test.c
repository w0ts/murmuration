/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* view/side_switch.h: the other program is started only when all three of its files are there, by the same process, with its own hook. The
 * other program is this one again under its other name. */
#include "../view/side_switch.h"
#include <fcntl.h>
#include <stdlib.h>
#include <sys/wait.h>

static int fails;
#define CHECK(c) do { if (!(c)) { fails++; printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); } } while (0)

static void touch(const char *name) { const int fd = open(name, O_WRONLY | O_CREAT, 0644); CHECK(fd >= 0); close(fd); }

/* What becomes of a service that asks: 7: it is the other program, 3: it went on as it was */
static int becomes(const char *hook)
{
    int st = 0;
    fflush(NULL);
    const pid_t p = fork();
    if (p == 0) {
        char pid[16];
        snprintf(pid, sizeof pid, "%d", (int)getpid());
        setenv("ASKED", pid, 1);
        side_become(hook);
        _exit(3);
    }
    CHECK(waitpid(p, &st, 0) == p && WIFEXITED(st));
    return WEXITSTATUS(st);
}

int main(int argc, char **argv)
{
    if (argc == 3 && !strcmp(argv[1], "serve")) {
        /* the command line still names analog_view: entry.c ends and looks after its service by that */
        const int same = atoi(getenv("ASKED") ? getenv("ASKED") : "0") == (int)getpid();
        return same && strstr(argv[0], "analog_view") && !strcmp(argv[2], "assets/" SIDE_HOOK) ? 7 : 1;
    }
    char out[320], hook[320];
    CHECK(side_beside("a/b/radio_hook.bin", SIDE_HOOK, out, sizeof out) == 0 && !strcmp(out, "a/b/" SIDE_HOOK));
    CHECK(side_beside("radio_hook.bin", SIDE_HOOK, out, sizeof out) < 0 && side_beside("a/b/c", SIDE_HOOK, out, 8) < 0);

    CHECK(becomes("assets/radio_hook.bin") == 3);           /* no images */
    touch("assets/" SIDE_HOOK);
    CHECK(becomes("assets/radio_hook.bin") == 3);           /* not the second core's */
    CHECK(side_files("./none", "assets/radio_hook.bin", out, hook, sizeof out) < 0);
    touch("assets/" SIDE_CP_HOOK);
    CHECK(becomes("assets/radio_hook.bin") == 7);
    CHECK(becomes("elsewhere/radio_hook.bin") == 3);
    CHECK(unlink("analog_view_side") == 0 && becomes("assets/radio_hook.bin") == 3);
    printf(fails ? "side_switch: FAILED\n" : "side_switch: ok\n");
    return fails != 0;
}
