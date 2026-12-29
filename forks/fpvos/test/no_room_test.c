/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* What radio_obey.h does when nothing can be written: the note that our firmware is on the radio is whole or not there, an earlier one of
 * this boot stays, and the holder of a lock can be asked to end without a file. The same file in each receiver.
 * cc -std=gnu11 -D_GNU_SOURCE -Wall -Wextra -Werror -DRADIO_ROOT='"/tmp/no_room"' -DRADIO_HOME_DIR='"/tmp/no_room/home"'
 *    -I<the folder of radio_obey.h> test/no_room_test.c */
#include "radio_obey.h"
#undef NDEBUG
#include <assert.h>
#include <sys/file.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <time.h>

#define NOTE RADIO_ROOT "/radio"
#define LOCK RADIO_ROOT "/view.lock"

/* No byte more in any file, as with a full storage: files can still be made and emptied */
static void room(int yes) {
    struct rlimit l;
    assert(getrlimit(RLIMIT_FSIZE, &l) == 0);
    l.rlim_cur = yes ? l.rlim_max : 0;
    assert(setrlimit(RLIMIT_FSIZE, &l) == 0);
}

/* Its service is gone and the note is there: the radio is kept for the home screen's next request, or given back */
static void kept_for_a_restart(void) {
    const radio_want mine = { .seq = 7, .source = "me", .channel = "R5", .up = 1 }, again = { .seq = 8, .source = "me", .channel = "R5" },
                     other = { .seq = 8, .source = "you" }, none = { .seq = 8, .source = RADIO_NONE }, look = { .seq = 7, .source = "me", .channel = RADIO_PROBE };
    const int64_t t = 1000;
    radio_gap g = { 0 };
    assert(!radio_give_back(&g, &mine, "me", 1, 1, 0, t) && !radio_give_back(&g, &mine, "me", 0, 0, 0, t));      /* it runs; DJI's is there */
    assert(!radio_give_back(&g, &mine, "me", 0, 1, 0, t));                                                       /* a crash */
    assert(!radio_give_back(&g, &mine, "me", 0, 1, 0, t + RADIO_KEEP_MS - 1) && radio_give_back(&g, &mine, "me", 0, 1, 0, t + RADIO_KEEP_MS));
    assert(!radio_give_back(&g, &again, "me", 0, 1, 0, t + RADIO_KEEP_MS));                                      /* asked once more: its time begins */
    assert(radio_give_back(&g, &again, "me", 0, 1, 0, t + 2 * RADIO_KEEP_MS));
    assert(!radio_give_back(&g, &again, "me", 1, 1, 0, t + 2 * RADIO_KEEP_MS) && !g.since);                      /* it came */
    assert(radio_give_back(&g, &other, "me", 0, 1, 0, t) && radio_give_back(&g, &none, "me", 0, 1, 0, t));
    assert(radio_give_back(&g, &look, "me", 0, 1, 0, t));
    assert(!radio_give_back(&g, &none, "me", 0, 1, 1, t) && !radio_give_back(&g, &mine, "me", 0, 1, 1, t + 9 * RADIO_KEEP_MS));    /* an armed aircraft: never */
    assert(radio_give_back(&g, &none, "me", 0, 1, 0, t));                                                        /* it has landed */
    assert(system("mkdir -p '" RADIO_ROOT "/run/radio'") == 0);
    assert(radio_text_store(RADIO_ROOT "/" RADIO_WHY_FILE, "seq=7\nsource=me\nwhy=The radio stopped\n") == 0);
    assert(radio_give_back(&g, &mine, "me", 0, 1, 0, t) && !radio_give_back(&g, &again, "me", 0, 1, 0, t));      /* it gave up; the next one has not */
    assert(rmdir(RADIO_HOME_DIR) == 0 && radio_give_back(&g, &again, "me", 0, 1, 0, t));                         /* no home screen */
}

int main(void) {
    char boot[64], text[80];
    signal(SIGXFSZ, SIG_IGN);
    assert(system("rm -rf '" RADIO_ROOT "' && mkdir -p '" RADIO_HOME_DIR "'") == 0);
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    assert(boot[0]);

    room(0);
    assert(radio_note_take(NOTE) == -1 && access(NOTE, F_OK) != 0 && access(NOTE ".tmp", F_OK) != 0);  /* the radio is not touched, nothing is left */
    room(1);
    assert(radio_text_store(NOTE, "another-boot\n") == 0);
    room(0);
    assert(radio_note_take(NOTE) == -1);
    room(1);
    assert(radio_note_take(NOTE) == 0 && radio_read(NOTE, text, sizeof text) > 0);
    text[strcspn(text, "\n")] = 0;
    assert(!strcmp(text, boot));
    room(0);
    assert(radio_note_take(NOTE) == 0);                 /* loaded again in the same session */
    room(1);
    assert(radio_read(NOTE, text, sizeof text) > 0 && !strncmp(text, boot, strlen(boot)));

    assert(radio_end_holder(LOCK, "no_room") == -1);    /* no lock there */
    int up[2];
    assert(pipe(up) == 0);
    const pid_t pid = fork();
    if (pid == 0) {
        const int fd = open(LOCK, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
        if (fd < 0 || flock(fd, LOCK_EX) != 0 || write(up[1], "1", 1) != 1) _exit(1);
        sleep(20);
        _exit(2);
    }
    assert(pid > 0 && read(up[0], text, 1) == 1);
    assert(radio_end_holder(LOCK, "another_program") == -1);
    assert(waitpid(pid, NULL, WNOHANG) == 0);
#ifdef __linux__
    int st;
    assert(radio_end_holder(LOCK, "no_room") == 0);
    assert(waitpid(pid, &st, 0) == pid && WIFSIGNALED(st) && WTERMSIG(st) == SIGTERM);
    assert(radio_end_holder(LOCK, "no_room") == -1);    /* nobody holds it */
#else
    kill(pid, SIGKILL);
    waitpid(pid, NULL, 0);
#endif
    kept_for_a_restart();
    assert(system("rm -rf '" RADIO_ROOT "'") == 0);
    printf("no_room_test: OK\n");
    return 0;
}
