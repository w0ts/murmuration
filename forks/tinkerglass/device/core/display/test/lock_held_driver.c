/* display.c's lock_held on a file nobody holds: while it is being removed, no new owner may get its lock (and lose the file). */
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/file.h>
#include <sys/types.h>
#include <unistd.h>

#define TG_LOG(...) ((void)0)
static int removed, got_it;
static int look_and_unlink(const char *path) {
    int fd = open(path, O_RDWR | O_CLOEXEC);
    got_it = flock(fd, LOCK_EX | LOCK_NB) == 0;
    close(fd);
    removed++;
    return unlink(path);
}
#define unlink look_and_unlink
#include LOCK_HELD
#undef unlink

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    int fd = open(argv[1], O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    if (fd < 0 || flock(fd, LOCK_EX | LOCK_NB)) return 2;
    printf("held %d", lock_held(argv[1], "popup"));
    printf(", there %d\n", access(argv[1], F_OK) == 0);
    close(fd);
    printf("only looked at %d", lock_held(argv[1], NULL));
    printf(", there %d\n", access(argv[1], F_OK) == 0);
    printf("let go %d", lock_held(argv[1], "popup"));
    printf(", there %d, removed %d, somebody got its lock %d\n", access(argv[1], F_OK) == 0, removed, got_it);
    return 0;
}
