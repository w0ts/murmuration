/*
 * inject.c — a minimal aarch64 ptrace injector (bionic, API 28+).
 *
 * Only the target's main thread is stopped (PTRACE_SEIZE + PTRACE_INTERRUPT, no signal is sent), all others run on. A stop ends an
 * epoll_wait() with EINTR, however short it is, and DJI's video encoder takes that for a broken encoder: with every thread
 * stopped, each loading made it start anew, and one ended the service (2026-12-30).
 *
 * As the others run, the main thread must hold no lock when it is borrowed: it is taken only in the nap of its own main loop, told by
 * the system call AND the address the nap returns to (struct inject_rest). Anywhere else it is let go at once, as it was.
 *
 * Remote calls run on that thread: pc = the function, lr = 0, so the return faults at pc 0, which is the "call finished"
 * marker. Strings go into a page the target mmap()s for us. Then it gets its registers back and is detached: pc is at the nap's svc
 * again, so the nap begins anew and returns 0.
 *
 * If this program is killed meanwhile, the kernel detaches the thread and lets it run (PTRACE_O_EXITKILL is not set): before
 * the first call and after the last one as if nothing had been; during a call it returns to address 0 and the service ends.
 *
 * Function addresses come from the target's /proc/<pid>/maps (where libc and
 * libdl are mapped) and the on-disk ELF (the symbol's offset).
 *
 * Needs ptrace on the target: the goggles' policy gives our domain none, so this
 * relies on tinkerglass sessions running SELinux permissive.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "inject.h"

#include <dirent.h>
#include <dlfcn.h>
#include <elf.h>
#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/ptrace.h>
#include <sys/syscall.h>
#include <sys/uio.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#ifndef PTRACE_SEIZE
#define PTRACE_SEIZE 0x4206
#endif
#ifndef PTRACE_INTERRUPT
#define PTRACE_INTERRUPT 0x4207
#endif
#ifndef PTRACE_GETREGSET
#define PTRACE_GETREGSET 0x4204
#endif
#ifndef PTRACE_SETREGSET
#define PTRACE_SETREGSET 0x4205
#endif
#ifndef NT_PRSTATUS
#define NT_PRSTATUS 1
#endif

#ifndef PTRACE_EVENT_STOP
#define PTRACE_EVENT_STOP 128
#endif

#ifndef LIBC                            /* test/inject_test.c has others */
#define LIBC "/system/lib64/libc.so"
#define LIBDL "/system/lib64/libdl.so"
#endif
#define SVC_0 0xd4000001u               /* the instruction */
#define REST_TRIES 20                   /* looks for the main thread at its nap */
#define REST_MS 50                      /* between two */
#define CALL_MS 5000
/* A remote call still running when the caller cancels gets this long to come back: a dlopen
 * cut short keeps the target's linker lock, and its next dlopen hangs. */
#define CANCEL_GRACE_MS 300
#define PAGE 4096

struct regs {                 /* struct user_pt_regs */
    uint64_t x[31], sp, pc, pstate;
};

struct thread {
    pid_t tid;
    int stopped;              /* in a ptrace stop right now */
    uint64_t owed;            /* signals that came during our calls, one bit each: it gets them afterwards */
    struct regs saved;
};

static char *g_err;
static size_t g_errlen;
static int g_unrestored;      /* the thread may be left with borrowed registers, or in the middle of a call */
static volatile sig_atomic_t *g_cancel;

void inject_set_cancel(volatile sig_atomic_t *flag) { g_cancel = flag; }
static int cancelled(void) { return g_cancel && *g_cancel; }

static void fail(const char *fmt, ...) {
    if (!g_err || !g_errlen || g_err[0]) return;   /* keep the first, it is the cause */
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(g_err, g_errlen, fmt, ap);
    va_end(ap);
}

static long ms_since(const struct timespec *t0) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (t.tv_sec - t0->tv_sec) * 1000L + (t.tv_nsec - t0->tv_nsec) / 1000000L;
}

static void sleep_ms(long ms) {
    struct timespec ts = {ms / 1000, (ms % 1000) * 1000000L};
    nanosleep(&ts, NULL);
}

/* ---- /proc ---------------------------------------------------------------- */

static int read_small(const char *path, char *buf, size_t len) {
    int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return -1;
    ssize_t n = read(fd, buf, len - 1);
    close(fd);
    if (n <= 0) return -1;
    buf[n] = 0;
    return (int)n;
}

pid_t inject_find(const char *comm) {
    DIR *d = opendir("/proc");
    if (!d) return 0;
    pid_t best = 0;
    struct dirent *e;
    while ((e = readdir(d))) {
        if (e->d_name[0] < '1' || e->d_name[0] > '9') continue;
        char p[sizeof e->d_name + 16], b[512];
        snprintf(p, sizeof p, "/proc/%s/comm", e->d_name);
        if (read_small(p, b, sizeof b) < 0) continue;
        b[strcspn(b, "\n")] = 0;
        if (strncmp(b, comm, 15)) continue;             /* the kernel keeps 15 characters */
        snprintf(p, sizeof p, "/proc/%s/stat", e->d_name);
        if (read_small(p, b, sizeof b) < 0) continue;
        const char *s = strrchr(b, ')');
        if (s && (s[2] == 'Z' || s[2] == 'X')) continue;   /* exiting: its maps are going */
        pid_t pid = (pid_t)atoi(e->d_name);
        if (pid > best) best = pid;                         /* a restarting service: the newest */
    }
    closedir(d);
    return best;
}

int inject_alive(pid_t pid, const char *comm) {
    char p[64], b[512];
    snprintf(p, sizeof p, "/proc/%d/stat", (int)pid);
    if (pid <= 0 || read_small(p, b, sizeof b) < 0) return 0;
    const char *o = strchr(b, '('), *c = strrchr(b, ')');
    if (!o || !c || c[1] != ' ' || c[2] == 'Z' || c[2] == 'X') return 0;
    size_t n = (size_t)(c - o - 1);
    return n == strnlen(comm, 15) && !strncmp(o + 1, comm, n);
}

int inject_maps_has(pid_t pid, const char *substr) {
    char p[64], line[512];
    snprintf(p, sizeof p, "/proc/%d/maps", (int)pid);
    FILE *f = fopen(p, "re");
    if (!f) return -1;
    int found = 0;
    while (!found && fgets(line, sizeof line, f)) found = strstr(line, substr) != NULL;
    fclose(f);
    return found;
}

/* ---- symbol addresses ------------------------------------------------------ */

static int pread_all(int fd, void *buf, size_t len, off_t off) {
    return pread(fd, buf, len, off) == (ssize_t)len ? 0 : -1;
}

/* The file offset and vaddr of the executable PT_LOAD, and st_value of `name`. */
static int elf_lookup(const char *path, const char *name, uint64_t *seg_off, uint64_t *seg_vaddr, uint64_t *value) {
    int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return -1;
    int rc = -1;
    Elf64_Ehdr eh;
    Elf64_Phdr *ph = NULL;
    Elf64_Shdr *sh = NULL;
    Elf64_Sym *syms = NULL;
    char *str = NULL;
    if (pread_all(fd, &eh, sizeof eh, 0) || memcmp(eh.e_ident, ELFMAG, SELFMAG) || eh.e_phentsize != sizeof *ph ||
        eh.e_shentsize != sizeof *sh)
        goto out;
    ph = calloc(eh.e_phnum, sizeof *ph);
    sh = calloc(eh.e_shnum, sizeof *sh);
    if (!ph || !sh || pread_all(fd, ph, eh.e_phnum * sizeof *ph, (off_t)eh.e_phoff) ||
        pread_all(fd, sh, eh.e_shnum * sizeof *sh, (off_t)eh.e_shoff))
        goto out;
    int x = -1;
    for (int i = 0; i < eh.e_phnum && x < 0; i++)
        if (ph[i].p_type == PT_LOAD && (ph[i].p_flags & PF_X)) x = i;
    int ds = -1;
    for (int i = 0; i < eh.e_shnum && ds < 0; i++)
        if (sh[i].sh_type == SHT_DYNSYM) ds = i;
    if (x < 0 || ds < 0 || sh[ds].sh_link >= eh.e_shnum || !sh[ds].sh_entsize) goto out;
    const Elf64_Shdr *ss = &sh[sh[ds].sh_link];
    syms = malloc(sh[ds].sh_size);
    str = malloc(ss->sh_size + 1);
    if (!syms || !str || pread_all(fd, syms, sh[ds].sh_size, (off_t)sh[ds].sh_offset) ||
        pread_all(fd, str, ss->sh_size, (off_t)ss->sh_offset))
        goto out;
    str[ss->sh_size] = 0;
    for (size_t i = 0; i < sh[ds].sh_size / sh[ds].sh_entsize; i++) {
        if (syms[i].st_shndx == SHN_UNDEF || !syms[i].st_value || syms[i].st_name >= ss->sh_size) continue;
        if (strcmp(str + syms[i].st_name, name)) continue;
        *seg_off = ph[x].p_offset;
        *seg_vaddr = ph[x].p_vaddr;
        *value = syms[i].st_value;
        rc = 0;
        break;
    }
out:
    free(str);
    free(syms);
    free(sh);
    free(ph);
    close(fd);
    return rc;
}

/* Where offset 0 of the file `path` is mapped in `pid` */
static int remote_base(pid_t pid, const char *path, uint64_t *base) {
    char p[64], line[512];
    snprintf(p, sizeof p, "/proc/%d/maps", (int)pid);
    FILE *f = fopen(p, "re");
    if (!f) return -1;
    int rc = -1;
    while (rc < 0 && fgets(line, sizeof line, f)) {
        unsigned long long a;
        unsigned long o;
        char file[300] = "";
        if (sscanf(line, "%llx-%*x %*s %lx %*s %*s %299s", &a, &o, file) != 3 || o || strcmp(file, path)) continue;
        *base = a;
        rc = 0;
    }
    fclose(f);
    return rc;
}

/* Where `name` of the module `path` is in `pid`: the load bias comes from the mapping of the
 * executable segment (matched on its file offset), the offset from the file. */
static int remote_sym(pid_t pid, const char *path, const char *name, uint64_t *addr) {
    uint64_t off, vaddr, value;
    if (elf_lookup(path, name, &off, &vaddr, &value) < 0) return -1;
    char p[64], line[512];
    snprintf(p, sizeof p, "/proc/%d/maps", (int)pid);
    FILE *f = fopen(p, "re");
    if (!f) return -1;
    int rc = -1;
    while (fgets(line, sizeof line, f)) {
        unsigned long long a, b;
        unsigned long o;
        char perms[8], file[300] = "";
        if (sscanf(line, "%llx-%llx %7s %lx %*s %*s %299s", &a, &b, perms, &o, file) < 4) continue;
        if (strcmp(file, path) || !strchr(perms, 'x') || o != off) continue;
        *addr = a - vaddr + value;
        rc = 0;
        break;
    }
    fclose(f);
    return rc;
}

/* ---- ptrace ---------------------------------------------------------------- */

/* Once cancelled, a wait ends `grace` ms later at the latest. */
static int wait_stop(pid_t tid, long timeout_ms, int *st, long grace) {
    struct timespec t0;
    clock_gettime(CLOCK_MONOTONIC, &t0);
    for (;;) {
        pid_t r = waitpid(tid, st, __WALL | WNOHANG);
        if (r == tid) return 0;
        if (r < 0 && errno != EINTR) return -1;
        long el = ms_since(&t0);
        if (cancelled() && el + grace < timeout_ms) timeout_ms = el + grace;
        if (el >= timeout_ms) {
            errno = cancelled() ? ECANCELED : ETIMEDOUT;
            return -1;
        }
        sleep_ms(1);
    }
}

/* After PTRACE_INTERRUPT, without a limit: a thread that stops later than we look for it would stay stopped as long as we live.
 * -1: it is gone. */
static int wait_interrupted(pid_t tid, int *st) {
    pid_t r;
    while ((r = waitpid(tid, st, __WALL)) < 0 && errno == EINTR) {}
    return r == tid && WIFSTOPPED(*st) ? 0 : -1;
}

static int get_regs(pid_t tid, struct regs *r) {
    struct iovec io = {r, sizeof *r};
    return ptrace(PTRACE_GETREGSET, tid, (void *)NT_PRSTATUS, &io) < 0 ? -1 : 0;
}

static int set_regs(pid_t tid, const struct regs *r) {
    struct iovec io = {(void *)r, sizeof *r};
    return ptrace(PTRACE_SETREGSET, tid, (void *)NT_PRSTATUS, &io) < 0 ? -1 : 0;
}

/* Asleep in nanosleep()? Looked at without touching it: a thread that is still starting up must not be stopped at all. */
static int naps(pid_t pid) {
    char p[64], b[256];
    snprintf(p, sizeof p, "/proc/%d/syscall", (int)pid);
    return read_small(p, b, sizeof b) > 0 && atoi(b) == SYS_nanosleep && b[0] >= '0' && b[0] <= '9';
}

/* Is the stopped thread at the nap of its main loop: about to (re)start nanosleep(), called by a function whose caller is the
 * place we know? Both x29 and what it points to are the sleeping function's own frame. */
static int at_rest(const struct regs *r, int memfd, uint64_t place) {
    uint32_t insn = 0;
    uint64_t back = 0;
    return r->x[8] == SYS_nanosleep && pread(memfd, &insn, sizeof insn, (off_t)r->pc) == (ssize_t)sizeof insn && insn == SVC_0 &&
           pread(memfd, &back, sizeof back, (off_t)(r->x[29] + 8)) == (ssize_t)sizeof back && back == place;
}

/* Killed in its stop: its parent, init, hears of the end only once we have. */
static void collect(struct thread *t) {
    int st;
    pid_t r;
    while ((r = waitpid(t->tid, &st, __WALL)) == t->tid ? WIFSTOPPED(st) : errno == EINTR) {}
    t->stopped = 0;
}

/* Lets a stopped thread go, with this signal or 0. -1: it was killed meanwhile and is gone */
static int detach(struct thread *t, long sig) {
    if (ptrace(PTRACE_DETACH, t->tid, NULL, (void *)sig) == 0 || errno != ESRCH) return 0;
    collect(t);
    return -1;
}

/* One try to take the main thread at its nap. 0: it is stopped there; 1: not there, and let go as it was; -1: an error */
static int stop_main(struct thread *t, int memfd, uint64_t place) {
    if (!naps(t->tid)) return 1;
    if (ptrace(PTRACE_SEIZE, t->tid, NULL, NULL) < 0) {
        fail("ptrace(SEIZE, %d): %s", (int)t->tid, strerror(errno));
        return -1;
    }
    int st;
    ptrace(PTRACE_INTERRUPT, t->tid, NULL, NULL);
    if (wait_interrupted(t->tid, &st) < 0) {
        fail("process %d is gone", (int)t->tid);
        return -1;
    }
    /* A signal on its way in came first: it goes on to the thread. */
    const int ours = st >> 8 == (SIGTRAP | PTRACE_EVENT_STOP << 8);
    if (ours && get_regs(t->tid, &t->saved) == 0 && at_rest(&t->saved, memfd, place)) {
        t->stopped = 1;
        return 0;
    }
    if (detach(t, st >> 16 ? 0 : WSTOPSIG(st)) == 0) return 1;
    fail("process %d is gone", (int)t->tid);
    return -1;
}

/* Stop a thread we let run (a remote call that did not come back): 0 once it is stopped,
 * 1 if it is gone. */
static int restop(struct thread *t) {
    if (t->stopped) return 0;
    int st;
    ptrace(PTRACE_INTERRUPT, t->tid, NULL, NULL);
    if (wait_interrupted(t->tid, &st) < 0) return 1;
    if (st >> 16 == 0 && WSTOPSIG(st) != SIGSEGV) t->owed |= 1ull << WSTOPSIG(st);
    t->stopped = 1;
    return 0;
}

/* The thread stops and has its own registers again: 0. 1: the process is gone, which is no unknown state: the next one is a new one.
 * -1: it lives with ours. */
static int give_back(struct thread *t) {
    if (restop(t)) return 1;
    if (set_regs(t->tid, &t->saved) == 0) return 0;
    if (errno != ESRCH) return -1;
    collect(t);
    return 1;
}

static void resume(pid_t pid, struct thread *t) {
    /* DETACH needs a stopped tracee */
    const int r = give_back(t);
    if (r > 0) return;                                  /* its number may be another process's soon */
    if (r < 0) g_unrestored = 1;
    if (detach(t, 0)) return;
    for (int sig = 1; sig < 64; sig++)
        if (t->owed >> sig & 1) syscall(SYS_tgkill, pid, t->tid, sig);
    /* a thread that died while we traced it is ours to reap, or it stays a zombie */
    int st;
    while (waitpid(t->tid, &st, __WALL | WNOHANG) > 0) {}
}

/* One call on thread t with the stack at sp; *ret = x0. */
static int call(struct thread *t, uint64_t sp, uint64_t fn, const uint64_t *args, int nargs, uint64_t *ret) {
    struct regs r = t->saved;
    r.pc = fn;
    r.sp = sp;
    r.x[30] = 0;
    for (int i = 0; i < 8; i++) r.x[i] = i < nargs ? args[i] : 0;
    int rc = -1, back;
    if (set_regs(t->tid, &r) < 0 || ptrace(PTRACE_CONT, t->tid, NULL, NULL) < 0) {
        fail("start of a remote call: %s", strerror(errno));
        goto out;
    }
    t->stopped = 0;
    struct timespec t0;
    clock_gettime(CLOCK_MONOTONIC, &t0);
    long limit = CALL_MS;
    for (;;) {
        int st;
        if (cancelled() && limit == CALL_MS) limit = ms_since(&t0) + CANCEL_GRACE_MS;
        long left = (limit < CALL_MS ? limit : CALL_MS) - ms_since(&t0);
        if (left <= 0 || wait_stop(t->tid, left, &st, CANCEL_GRACE_MS) < 0) {
            fail(cancelled() ? "cancelled during a remote call" : "remote call did not return");
            goto out;
        }
        if (!WIFSTOPPED(st)) {
            fail("the target exited during a remote call");
            goto out;
        }
        t->stopped = 1;
        const int sig = WSTOPSIG(st), event = st >> 16;
        struct regs cur;
        if (get_regs(t->tid, &cur) < 0) goto out;
        /* DJI's signals are not ours to swallow: init's SIGTERM is one */
        if (!event && sig > 0 && sig < 64 && !(cur.pc == 0 && sig == SIGSEGV)) t->owed |= 1ull << sig;
        if (cur.pc == 0) {
            *ret = cur.x[0];
            rc = 0;
            goto out;
        }
        if (!event && (sig == SIGSEGV || sig == SIGBUS || sig == SIGILL || sig == SIGABRT || sig == SIGTRAP)) {
            t->owed &= ~(1ull << sig);                  /* of our own making */
            fail("remote call faulted (signal %d at %#llx)", sig, (unsigned long long)cur.pc);
            goto out;
        }
        if (ptrace(PTRACE_CONT, t->tid, NULL, NULL) == 0) t->stopped = 0;
    }
out:
    /* A call that timed out is abandoned where it is: the thread is stopped and gets its
     * registers back. What it was in the middle of may still hold the loader's lock: an unknown state. */
    back = give_back(t);
    if (back < 0 || (back == 0 && rc < 0)) g_unrestored = 1;
    if (back > 0) fail("the target exited during a remote call");
    return back == 0 ? rc : -1;
}

static int poke(int memfd, uint64_t addr, const char *s) {
    size_t n = strlen(s) + 1;
    return pwrite(memfd, s, n, (off_t)addr) == (ssize_t)n ? 0 : -1;
}

int inject_call(pid_t pid, const struct inject_rest *rest, const char *lib, const char *sym, const char *arg, int ready_ms, long *ret,
                char *err, size_t errlen) {
    g_err = err;
    g_errlen = errlen;
    g_unrestored = 0;
    if (err && errlen) err[0] = 0;
    if (strlen(lib) >= PAGE || strlen(sym) >= PAGE || (arg && strlen(arg) >= PAGE)) {
        fail("argument too long");
        return -1;
    }
    /* A process seized while its linker still maps segments cannot make progress:
     * wait until libc and libdl are there before stopping it. */
    uint64_t f_mmap = 0, f_munmap = 0, f_dlopen = 0, f_dlsym = 0;
    struct timespec t0;
    clock_gettime(CLOCK_MONOTONIC, &t0);
    while (remote_sym(pid, LIBC, "mmap", &f_mmap) < 0 || remote_sym(pid, LIBC, "munmap", &f_munmap) < 0 ||
           remote_sym(pid, LIBDL, "dlopen", &f_dlopen) < 0 || remote_sym(pid, LIBDL, "dlsym", &f_dlsym) < 0) {
        if (kill(pid, 0) < 0 && errno == ESRCH) {
            fail("process %d is gone", (int)pid);
            return -1;
        }
        if (cancelled()) {
            fail("cancelled");
            return -1;
        }
        if (ms_since(&t0) >= ready_ms) {
            fail("libc/libdl not mapped in %d", (int)pid);
            return -1;
        }
        sleep_ms(2);
    }

    struct thread main_thread = {.tid = pid}, *t = &main_thread;
    uint64_t page = 0, x, place;
    char p[64];
    int rc = -1;
    if (remote_base(pid, rest->file, &place) < 0) {
        fail("%s is not mapped in %d", rest->file, (int)pid);
        return -1;
    }
    place += rest->back_at;
    snprintf(p, sizeof p, "/proc/%d/mem", (int)pid);
    const int memfd = open(p, O_RDWR | O_CLOEXEC);
    if (memfd < 0) {
        fail("%s: %s", p, strerror(errno));
        return -1;
    }
    for (int tries = 0;; tries++) {
        const int s = stop_main(t, memfd, place);
        if (s == 0) break;
        if (s > 0 && (cancelled() || tries + 1 >= REST_TRIES)) fail(cancelled() ? "cancelled" : "main thread not at the nap");
        if (s < 0 || cancelled() || tries + 1 >= REST_TRIES) {
            close(memfd);
            return s < 0 ? -1 : -3;
        }
        sleep_ms(REST_MS);
    }
    /* below the interrupted sp, 16-aligned, clear of the red zone */
    uint64_t sp = (t->saved.sp - 0x800) & ~(uint64_t)0xf;
    uint64_t a_mmap[6] = {0, 3 * PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, (uint64_t)-1, 0};
    if (call(t, sp, f_mmap, a_mmap, 6, &page) < 0) goto out;
    if (!page || page == (uint64_t)-1) {
        page = 0;
        fail("remote mmap failed");
        goto out;
    }
    if (poke(memfd, page, lib) || poke(memfd, page + PAGE, sym) || (arg && poke(memfd, page + 2 * PAGE, arg))) {
        fail("write to %d: %s", (int)pid, strerror(errno));
        goto out;
    }
    uint64_t handle, fn;
    uint64_t a_open[2] = {page, RTLD_NOW};
    if (call(t, sp, f_dlopen, a_open, 2, &handle) < 0) goto out;
    if (!handle) {
        fail("dlopen(%s) failed in %d", lib, (int)pid);
        goto out;
    }
    uint64_t a_sym[2] = {handle, page + PAGE};
    if (call(t, sp, f_dlsym, a_sym, 2, &fn) < 0) goto out;
    if (!fn) {
        fail("%s not found in %s", sym, lib);
        goto out;
    }
    uint64_t a_fn[1] = {arg ? page + 2 * PAGE : 0};
    if (call(t, sp, fn, a_fn, 1, &x) < 0) goto out;
    *ret = (long)(int)x;                                /* the arm functions return int */
    rc = 0;
out:
    if (page && !g_unrestored && !cancelled()) {        /* cancelled: the 3 pages stay */
        uint64_t a_unmap[2] = {page, 3 * PAGE}, ignored;
        call(t, (t->saved.sp - 0x800) & ~(uint64_t)0xf, f_munmap, a_unmap, 2, &ignored);
    }
    close(memfd);
    resume(pid, t);
    return g_unrestored ? -2 : rc;
}
