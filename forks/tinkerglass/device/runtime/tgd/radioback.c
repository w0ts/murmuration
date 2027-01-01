/*
 * radioback.c — DJI's radio after the last session.
 *
 * A receiver of ours takes the radio from DJI's service and gives it back at its end. When it dies, the core's receiver guard does
 * that (os/core/src/guard). At the end of a session the guard ends too, so it is started once more, alone, as soon as DJI's UI is on
 * its way: `tinkerglass_core guard-once`. It decides everything itself (nobody holds a receiver's lock, DJI's service is stopped, no
 * aircraft is linked), and ends at once when no receiver left a note.
 *
 * tgd waits for it at its very end, with no lock held: init ends everything that a service started when the service ends.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <signal.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

#include "session.h"

#define SWITCH "receiver_guard"         /* in config/, as for the guard of a session */
#ifdef TG_HOST
#define WAIT_MS tmo("TG_TEST_RADIOBACK_MS", 200000)
#else
#define WAIT_MS 200000                  /* it ends by itself after 190 s at most */
#endif

static char g_core[PATH_MAX];
static pid_t g_guard;

void radioback_core(const char *path) { snprintf(g_core, sizeof g_core, "%s", path); }

/* The core beside this tgd, for a session that did not get as far as its version */
static int own_core(void) {
    char exe[PATH_MAX];
    const ssize_t n = readlink("/proc/self/exe", exe, sizeof exe - 1);
    if (n <= 0) return 0;
    exe[n] = 0;
    const size_t tail = strlen("/" TG_FILE_TGD);
    if ((size_t)n <= tail || strcmp(exe + n - tail, "/" TG_FILE_TGD) != 0) return 0;
    exe[(size_t)n - tail] = 0;
    if (snprintf(g_core, sizeof g_core, "%s/%s", exe, TG_FILE_CORE) >= (int)sizeof g_core) return 0;
    char module[TGC_PATH_MAX];
    if (access(g_core, X_OK) != 0 && access(tgc_path(module, sizeof module, tgc_installed(exe, sizeof exe, TG_FILE_CORE)), X_OK) == 0)
        snprintf(g_core, sizeof g_core, "%s", module);      /* the services are a module, of the session before */
    return 1;
}

static void run_guard(void) {
    char log[TGC_PATH_MAX];
    setsid();
    signal(SIGTERM, SIG_DFL);
    signal(SIGPIPE, SIG_DFL);
    unsetenv("LD_PRELOAD");
    const int nul = open("/dev/null", O_RDWR);
    tgc_join(log, sizeof log, TG_PATH_LOG, TG_FILE_LOG);
    const int out = open(log, O_WRONLY | O_CREAT | O_APPEND, 0644);
    if (nul >= 0) { dup2(nul, 0); dup2(nul, 1); }
    if (out >= 0 || nul >= 0) dup2(out >= 0 ? out : nul, 2);
    if (nul > 2) close(nul);
    if (out > 2) close(out);
#ifdef TG_HOST
    execl(g_core, "tinkerglass_core", "guard-once", getenv("TG_ROOT"), (char *)NULL);
#else
    execl(g_core, "tinkerglass_core", "guard-once", (char *)NULL);
#endif
    _exit(127);
}

void radioback_start(void) {
    char p[TGC_PATH_MAX];
    tgc_join(p, sizeof p, TG_PATH_CONFIG, SWITCH);
    if (g_term || g_guard > 0 || !tgc_exists(p)) return;
    if (!g_core[0] && !own_core()) return;
    if (!tgc_exists(g_core)) return;
    const pid_t pid = fork();
    if (pid == 0) run_guard();
    if (pid < 0) tgc_log('E', "tgd", "nobody looks after the radio: %s", strerror(errno));
    else g_guard = pid;
}

void radioback_wait(void) {
    int status = 0;
    pid_t r = 0;
    if (g_guard <= 0) return;
    for (const int64_t end = tgc_mono_ms() + WAIT_MS; !g_term && tgc_mono_ms() < end; tgc_sleep_ms(100))
        if ((r = waitpid(g_guard, &status, WNOHANG)) != 0) break;
    if (r != g_guard) tgc_log('W', "tgd", "left before the look after the radio was over");
    else if (status != 0) {
        char why[64];
        describe(status, why, sizeof why);
        tgc_log('E', "tgd", "DJI's radio may not be back (%s): switch the goggles off and on before flying with a DJI aircraft", why);
    }
    g_guard = 0;
}
