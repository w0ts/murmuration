/*
 * inject.h — load a library into a running aarch64 process and call one function in it.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef RVW_INJECT_H
#define RVW_INJECT_H

#include <signal.h>
#include <stddef.h>
#include <stdint.h>
#include <sys/types.h>

/* The newest live process whose /proc/<pid>/comm is `comm` (its first 15 characters: the
 * kernel keeps no more); 0 if there is none. */
pid_t inject_find(const char *comm);

/* Whether `pid` is still a live process named `comm`: one read of its stat, where
 * inject_find() reads every process's. */
int inject_alive(pid_t pid, const char *comm);

/* Whether a mapping of `pid` has `substr` in its path: 1 yes, 0 no, -1 process gone. */
int inject_maps_has(pid_t pid, const char *substr);

/* The nap of the target's main loop: the return address of the function that sleeps there, as an offset in `file`. */
struct inject_rest {
    const char *file;
    uint64_t back_at;
};

/* Stop the main thread of `pid` at that nap (no other thread is stopped), dlopen(lib, RTLD_NOW) in it, call sym(arg) and
 * resume it. The code called runs beside the target's other threads.
 * Waits up to `ready_ms` for libc/libdl to be mapped (a process that was just started).
 * 0 on success with the function's return value in *ret; -1 with a message in err (also when the target exits meanwhile); -2 when,
 * on top of that, the thread was cut short in a remote call or could not be given its registers back: the target is
 * then in an unknown state; -3: the main thread was not at its nap for a second. Nothing was done, try again later. */
int inject_call(pid_t pid, const struct inject_rest *rest, const char *lib, const char *sym, const char *arg, int ready_ms, long *ret,
                char *err, size_t errlen);

/* While *flag is set, inject_call() gives up early with -1 (or -2): a remote call that runs
 * gets a few hundred ms to return, then the thread is stopped, gets its registers back and
 * is detached as on any failure. NULL: no cancel. */
void inject_set_cancel(volatile sig_atomic_t *flag);

#endif
