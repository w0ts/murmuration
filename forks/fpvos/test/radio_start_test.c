// SPDX-License-Identifier: AGPL-3.0-or-later
/* cc -std=gnu11 -O1 -Wall -Wextra -o /tmp/t radio_start_test.c && /tmp/t
 * The switches of the quick start, and that its stopwatch counts on in the next program (radio_start.h) */
#define _GNU_SOURCE
#define RADIO_SLOW_FILE g_file
static char g_file[64];
#include <sys/stat.h>
#include "../include/radio_start.h"

static int failed;
#define CHECK(x) do { if (!(x)) { printf("line %d: %s\n", __LINE__, #x); failed = 1; } } while (0)

static void says(const char *text) {
    FILE *f = fopen(g_file, "w");
    fputs(text, f);
    fclose(f);
}

int main(void) {
    snprintf(g_file, sizeof g_file, "/tmp/slow_start.%d", (int)getpid());
    CHECK(radio_quick("console") && radio_quick("scan"));               /* no file: all quick */
    says("scan reset\n");
    CHECK(!radio_quick("scan") && !radio_quick("reset") && radio_quick("poll") && radio_quick("console"));
    says("scanner");
    CHECK(radio_quick("scan"));
    says("all");
    CHECK(!radio_quick("poll") && !radio_quick("console"));
    unlink(g_file);
    mkdir(g_file, 0700);                                               /* there, and not readable: the old way */
    CHECK(!radio_quick("poll"));
    rmdir(g_file);

    radio_slow_now(1);
    CHECK(!radio_quick("poll"));
    radio_slow_now(0);
    setenv(RADIO_SLOW_ENV, "1", 1);
    CHECK(!radio_quick("poll"));
    unsetenv(RADIO_SLOW_ENV);
    CHECK(radio_quick("poll"));

    radio_start_begin();
    const int64_t from = *radio_start_at();
    radio_start_hand_on();
    *radio_start_at() = 0;                                              /* the next program */
    radio_start_mark("test");
    CHECK(from > 0 && *radio_start_at() == from);
    puts(failed ? "radio_start: FAILED" : "radio_start: ok");
    return failed;
}
