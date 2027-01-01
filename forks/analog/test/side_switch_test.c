/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* view/side_switch.h: the other program is started only when all three of its files are there, by the same process, with its own hook. The
 * other program is this one again under its other name. */
#include "../view/side_switch.h"
#include <fcntl.h>
#include <stdlib.h>
#include <sys/stat.h>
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
        side_become(hook, ".");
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
    /* it ended without its word that all went well: twice, and it stays off until the goggles were off */
    CHECK(unlink(SIDE_TRY) == 0 && becomes("assets/radio_hook.bin") == 7 && becomes("assets/radio_hook.bin") == 7);
    CHECK(becomes("assets/radio_hook.bin") == 3 && access(SIDE_OFF, F_OK) == 0 && becomes("assets/radio_hook.bin") == 3);
    CHECK(unlink(SIDE_OFF) == 0 && access(SIDE_TRY, F_OK) != 0);
    for (int i = 0; i < 5; i++) { CHECK(becomes("assets/radio_hook.bin") == 7); side_well("."); }
    /* what an earlier start of the goggles left counts for nothing; a word that cannot be written: not tried */
    CHECK(side_put(".", SIDE_TRY, "boot-a 2") == 0 && becomes("assets/radio_hook.bin") == 7);
    side_well(".");
    CHECK(mkdir(SIDE_TRY, 0755) == 0 && becomes("assets/radio_hook.bin") == 3 && rmdir(SIDE_TRY) == 0);
    /* two antennas are out, until the radio is loaded again */
    CHECK(!side_marked(".", SIDE_OUT)); side_mark(".", SIDE_OUT); CHECK(side_marked(".", SIDE_OUT));
    side_unmark(".", SIDE_OUT); CHECK(!side_marked(".", SIDE_OUT));
    /* it failed in this start of the goggles: the usual one, until the next start */
    CHECK(side_off_say(".", "boot-a") == 0 && side_off(".", "boot-a") && !side_off(".", "boot-b") && !side_off("none", "boot-a") && !side_off(".", ""));
    char boot[64];
    side_boot(boot, sizeof boot);
    CHECK(boot[0] && becomes("assets/radio_hook.bin") == 7); side_well("."); CHECK(side_off_say(".", boot) == 0 && becomes("assets/radio_hook.bin") == 3);
    CHECK(unlink(SIDE_OFF) == 0 && becomes("assets/radio_hook.bin") == 7);
    CHECK(side_usual("/x/bin/analog_view_side", "/y/assets/radio_hook_side.bin", out, hook, sizeof out) == 0 && !strcmp(out, "/x/bin/analog_view") && !strcmp(hook, "/y/assets/radio_hook.bin"));
    CHECK(side_usual("/x/bin/analog_view", "/y/assets/radio_hook.bin", out, hook, sizeof out) < 0);
    CHECK(unlink("analog_view_side") == 0 && becomes("assets/radio_hook.bin") == 3);
    printf(fails ? "side_switch: FAILED\n" : "side_switch: ok\n");
    return fails != 0;
}
