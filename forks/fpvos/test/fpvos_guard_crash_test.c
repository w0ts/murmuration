/*
 * fpvos_guard_crash_test.c: after each look or session that was killed DJI's firmware is put back (preload/guard.c), however many there were
 * before. One that cannot be put back is tried three times, not for ever.
 *
 * Here `fpvos_view stock` is this program: it notes the call and takes the note away. The guard's rounds are called without their pauses.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
static char g_by_home[320] = "/nowhere";
#define FPVOS_BY_HOME g_by_home
#include <time.h>
static long g_later = 1000; /* the time in seconds: it passes only when this test says so */
static int t_clock(clockid_t id, struct timespec *t) {
    (void)id;
    t->tv_sec = g_later, t->tv_nsec = 0;
    return 0;
}
#define clock_gettime t_clock
#include "../preload/guard.c"

#include <assert.h>
#include <sys/file.h>

static int g_flies;
int stock_osd_flying(void) { return g_flies; }
int stock_osd_start(const tg_host *host) { (void)host; return -1; }
void stock_osd_session(int on) { (void)on; }
int stock_osd_in_session(void) { return 0; }
void stock_osd_watch(void) { }
void stock_osd_battery(int ours) { (void)ours; }
void stock_osd_front(const fpvos_front *f) { (void)f; }
void stock_osd_say(int what, int value) { (void)what; (void)value; }
void camera_view_start(const tg_host *host, const char *run, int (*runs)(void)) { (void)host; (void)run; (void)runs; }
void camera_view_step(void) { }
int camera_view_refused(void) { return 0; }
void record_start(const tg_host *host) { (void)host; }
void record_step(int on) { (void)on; }
void record_front(int takes) { (void)takes; }

static char g_dir[] = "/tmp/fpvos_guard_XXXXXX", g_note[300], g_calls[300], g_deaf[300];
static const fpvos_front g_nobody;

static void h_log(char level, const char *who, const char *fmt, ...) { (void)level; (void)who; (void)fmt; }

static int stock(void) { /* `fpvos_view stock` */
    const int fd = open(getenv("TEST_CALLS"), O_WRONLY | O_CREAT | O_APPEND, 0644);
    if (access(getenv("TEST_DEAF"), F_OK) != 0) (void)unlink(getenv("TEST_NOTE"));
    return fd >= 0 && write(fd, "x", 1) == 1 ? 0 : 1;
}

static int calls(void) {
    struct stat st;
    return stat(g_calls, &st) == 0 ? (int)st.st_size : 0;
}

/* The guard's rounds until it has started `stock` once more, and that has ended. How many rounds, -1: not within `most` */
static int back(int most) {
    const int was = calls();
    for (int i = 1; i <= most; i++) {
        restore_step(g_note, g_lock, &g_nobody);
        const int asked = i == most || access(g_note, F_OK) == 0;
        for (int k = 0; asked && k < 20 && calls() == was; k++) usleep(1000);
        if (calls() == was) continue;
        for (int k = 0; k < 2000 && access(g_note, F_OK) == 0 && access(g_deaf, F_OK) != 0; k++) usleep(1000);
        return i;
    }
    return -1;
}

/* Armed for so many rounds: nothing is to be tried. How often it was */
static int armed(int rounds) {
    const int was = calls();
    g_flies = 1;
    for (int i = 0; i < rounds; i++) restore_step(g_note, g_lock, &g_nobody);
    g_flies = 0;
    usleep(50000); /* one that was started has noted it by then */
    return calls() - was;
}

/* It has the lock, says that it only looks, and has our firmware on the radio. Then it is killed */
static void killed(const char *who) {
    char boot[64];
    const int fd = open(g_lock, O_RDWR | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    assert(fd >= 0 && flock(fd, LOCK_EX) == 0 && write(fd, who, strlen(who)) == (ssize_t)strlen(who));
    assert(read_text("/proc/sys/kernel/random/boot_id", boot, sizeof boot) == 0);
    FILE *f = fopen(g_note, "w");
    assert(f && fputs(boot, f) >= 0 && fclose(f) == 0);
    const int was = calls();
    for (int i = 0; i < 12; i++) restore_step(g_note, g_lock, &g_nobody);
    assert(calls() == was); /* not while it lives */
    close(fd);
}

/* ---- With a home screen that decides ----
 * What it asks for, run/radio/want: a whole request for another one, or for none, gives the radio back at once. One for fpvOS, one that is not whole,
 * or none that can be read keep it for 45 s, also when that home screen is away */
static char g_want[320];
static void wants(const char *source, const char *end) {
    char boot[64];
    assert(read_text("/proc/sys/kernel/random/boot_id", boot, sizeof boot) == 0);
    boot[strcspn(boot, "\n")] = 0;
    FILE *f = fopen(g_want, "w");
    assert(f && (!source || fprintf(f, "boot=%s\nseq=7\nsource=%s\nup=1\nchannel=CH 15\nmhz=5839%s", boot, source, end) > 0) && fclose(f) == 0);
}
/* Killed; the radio is to be kept for so many seconds, 0: not at all */
static int keeps(const char *what, int seconds) {
    int early = 0;
    for (int s = 0; s < seconds - 1; s++, g_later++) early += back(4) >= 0;
    g_later += seconds ? 1 : 0;
    const int late = back(4) < 0;
    if (early || late) printf("%s: %s\n", what, early ? "given back too early" : "given back too late");
    (void)unlink(g_note);
    for (int k = 0; k < 20; k++) restore_step(g_note, g_lock, &g_nobody);
    return early || late;
}
static int hangs(void);
static int with_home(void) {
    char dir[150];
    int bad = 0;
    snprintf(dir, sizeof dir, "%s/run", g_dir);
    snprintf(g_root, sizeof g_root, "%s", dir);
    assert(mkdir(dir, 0755) == 0);
    snprintf(g_by_home, sizeof g_by_home, "%s/by_home", dir);
    snprintf(dir + strlen(dir), sizeof dir - strlen(dir), "/radio");
    assert(mkdir(dir, 0755) == 0 && close(open(g_by_home, O_WRONLY | O_CREAT, 0644)) == 0);
    snprintf(g_want, sizeof g_want, "%s/want", dir);
    killed(""), bad += keeps("no request was ever read", 45);
    wants("fpvos", "\n"), killed(""), bad += keeps("asked for", 45);
    wants("fpvos", "\n"), killed(""), wants("fpvos", ""), bad += keeps("asked for, then cut", 45);
    wants("fpvos", "\n"), killed(""), wants(NULL, ""), bad += keeps("asked for, then empty", 45);
    wants("fpvos", "\n"), killed(""), (void)unlink(g_want), bad += keeps("asked for, then gone", 45);
    wants("fpvos", "\n"), killed(""), wants("none", "\n"), bad += keeps("none", 0);
    wants("fpvos", "\n"), killed(""), wants("analog", "\n"), bad += keeps("another one", 0);
    wants("none", "\n"), killed(""), wants("none", ""), bad += keeps("none, then cut", 0);
    wants("none", "\nsource=fpvos\n"), killed(""), bad += keeps("none, and an old one's end behind it", 0);
    /* asked for again after a none, and unreadable from the crash on: the later one stands */
    wants("fpvos", "\n"), killed(""), wants("none", ""), bad += keeps("a new one after none, then cut", 45);
    wants("fpvos", "\n"), killed("");
    if (armed(RETRY_ROUNDS * 2)) printf("an O4 aircraft is armed: tried, and that is refused\n"), bad++;
    bad += keeps("an O4 aircraft was armed: nothing waits after it", 0);
    wants("fpvos", "\n"), killed(""), bad += keeps("the next crash, nothing was armed", 45);
    bad += hangs();
    (void)unlink(g_want), (void)unlink(g_by_home);
    assert(rmdir(dir) == 0 && rmdir(g_root) == 0);
    snprintf(g_by_home, sizeof g_by_home, "/nowhere");
    return bad;
}

/* ---- One that hangs ----
 * A program that has the lock and says who runs: `how`: 'r' it runs, 's' it is stopped, 'm' its main thread hangs and hears no signal while another one
 * goes on, as with a picture, 'w' its main thread waits without an end, and SIGTERM wakes it */
static void *goes_on(void *arg) { (void)arg; for (;;) usleep(1000); return NULL; }
static void woken(int sig) { (void)sig; }
static fpvos_who hanging(char how) {
    const pid_t pid = fork();
    if (pid == 0) {
        pthread_t t;
        sigset_t all;
        const struct sigaction a = { .sa_handler = woken };
        if (how == 'r') goes_on(NULL);
        if (how == 'm') {
            sigfillset(&all);
            (void)pthread_sigmask(SIG_BLOCK, &all, NULL);
            assert(!pthread_create(&t, NULL, goes_on, NULL));
        } else if (how == 'w') (void)sigaction(SIGTERM, &a, NULL);
        pause();
        usleep(20000); /* it gives the radio back */
        _exit(7);
    }
    assert(pid > 0);
    usleep(50000);
    if (how == 's') assert(kill(pid, SIGSTOP) == 0);
    usleep(10000);
    return fpvos_who_now(pid);
}
/* The guard's rounds until it is gone. How many, -1: not within `most` */
static int gone(fpvos_who who, int most) {
    fpvos_stat s;
    for (int i = 1; i <= most; i++) {
        unhang_step(1, g_lock, g_deaf);
        usleep(3000);
        if (!fpvos_who_is(&who, &s)) return i;
    }
    return -1;
}
static int ended(fpvos_who who) { /* minus the signal, or its exit code */
    int st = 0;
    (void)kill((pid_t)who.pid, SIGKILL);
    assert(waitpid((pid_t)who.pid, &st, 0) == who.pid);
    unhang_step(0, g_lock, g_deaf);
    return WIFEXITED(st) ? WEXITSTATUS(st) : -WTERMSIG(st);
}
static int hangs(void) {
    enum { LONG = HANGS_ROUNDS * 2 };
    static const struct { const char *what; char session, receiver; const char *asks; int flies, from, to, how; } k[] = { /* from, to: within these rounds; to 0: it goes on */
        { "a session, nobody asks for DJI", 's', 0, "fpvos", 0, 0, 0, 0 },
        { "a session, no request that can be read", 's', 0, NULL, 0, 0, 0, 0 },
        { "a session, DJI is asked for", 's', 0, "none", 0, HANGS_ROUNDS, HANGS_ROUNDS + WAKES_ROUNDS + 3, -SIGKILL },
        { "a session, another receiver is asked for", 's', 0, "analog", 0, HANGS_ROUNDS, HANGS_ROUNDS + WAKES_ROUNDS + 3, -SIGKILL },
        { "a session, an O4 aircraft is armed", 's', 0, "none", 1, 0, 0, 0 },
        { "a session that runs", 'r', 0, "none", 0, 0, 0, 0 },
        { "a session that SIGTERM wakes", 'w', 0, "none", 0, HANGS_ROUNDS, HANGS_ROUNDS + WAKES_ROUNDS + 3, 7 },
        { "a receiver, its session runs", 'r', 's', "none", 0, 0, 0, 0 },
        { "a receiver alone, dead", 0, 's', "fpvos", 0, DEAD_ROUNDS, DEAD_ROUNDS + WAKES_ROUNDS + 3, -SIGKILL },
        { "a receiver alone, dead, an O4 aircraft is armed", 0, 's', "fpvos", 1, 0, 0, 0 },
        { "a receiver alone, a thread of it goes on", 0, 'm', "fpvos", 0, 0, 0, 0 },
        { "a receiver alone, a thread of it goes on, DJI is asked for", 0, 'm', "none", 0, HANGS_ROUNDS, HANGS_ROUNDS + WAKES_ROUNDS + 3, -SIGKILL },
        { "a receiver alone that runs", 0, 'r', "none", 0, 0, 0, 0 },
    };
    static const fpvos_who nobody;
    int bad = 0;
    for (size_t i = 0; i < sizeof k / sizeof k[0]; i++) {
        const fpvos_who s = k[i].session ? hanging(k[i].session) : nobody, r = k[i].receiver ? hanging(k[i].receiver) : nobody;
        const int fd = open(g_lock, O_RDWR | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
        assert(fd >= 0 && fpvos_who_say(fd, s, r) == 0 && close(fd) == 0);
        if (k[i].asks) wants(k[i].asks, "\n"); else (void)unlink(g_want);
        g_flies = k[i].flies;
        const fpvos_who one = k[i].receiver ? r : s;
        const int took = gone(one, LONG), how = ended(one);
        g_flies = 0;
        if (k[i].session && k[i].receiver) (void)ended(s);
        if (k[i].to ? took < k[i].from || took > k[i].to || how != k[i].how : took >= 0) printf("%s: gone after %d rounds, %d\n", k[i].what, took, how), bad++;
    }
    /* the file is an old one's, and its number another program's */
    fpvos_who other = hanging('s');
    const int fd = open(g_lock, O_RDWR | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    other.start--;
    assert(fd >= 0 && fpvos_who_say(fd, other, other) == 0 && close(fd) == 0);
    other.start++;
    wants("none", "\n");
    if (gone(other, LONG) >= 0) printf("another program was ended\n"), bad++;
    (void)ended(other);
    return bad;
}

int main(int argc, char **argv) {
    static const tg_host host = { .log = h_log };
    if (argc > 1 && !strcmp(argv[1], "stock")) return stock();
    int bad = 0;
    H = &host;
    assert(mkdtemp(g_dir));
    snprintf(g_note, sizeof g_note, "%s/radio", g_dir);
    snprintf(g_lock, sizeof g_lock, "%s/view.lock", g_dir);
    snprintf(g_calls, sizeof g_calls, "%s/calls", g_dir);
    snprintf(g_deaf, sizeof g_deaf, "%s/deaf", g_dir);
    setenv("TEST_NOTE", g_note, 1), setenv("TEST_CALLS", g_calls, 1), setenv("TEST_DEAF", g_deaf, 1);
    const ssize_t n = readlink("/proc/self/exe", g_bin, sizeof g_bin - 1);
    assert(n > 0);
    g_bin[n] = 0;
    static const char *const who[] = { FPVOS_LOCK_LOOKS "\n", "" };
    for (int i = 0; i < 12; i++) { /* 5 s after DJI's firmware is back the next one begins: six looks, six sessions */
        killed(who[i / 6]);
        const int took = back(RETRY_ROUNDS * 2);
        if (took < 0 || took > 4) { printf("killed %s %d: DJI's firmware %s (%d rounds)\n", i < 6 ? "look" : "session", i % 6 + 1, took < 0 ? "does not come back" : "comes late", took); bad++; }
        (void)unlink(g_note);
        for (int k = 0; k < 20; k++) restore_step(g_note, g_lock, &g_nobody);
    }
    /* An aircraft on DJI's link is armed for 2.5 minutes: nothing is tried, for it would be refused, and no try is used up */
    killed(who[1]);
    const int tried = armed(RETRY_ROUNDS * 5), after = back(8);
    if (tried || after < 0 || after > 4) { printf("armed: tried %d times, after that in round %d\n", tried, after); bad++; }
    bad += with_home();
    /* DJI's firmware does not come back: three times, 30 s apart */
    assert(close(open(g_deaf, O_WRONLY | O_CREAT, 0644)) == 0);
    killed(who[0]);
    const int first = back(8), second = back(RETRY_ROUNDS * 2), third = back(RETRY_ROUNDS * 2), more = back(RETRY_ROUNDS * 4);
    if (first < 0 || second <= RETRY_ROUNDS || third <= RETRY_ROUNDS || more >= 0) { printf("tries: %d, %d, %d, then %d\n", first, second, third, more); bad++; }
    (void)unlink(g_note), (void)unlink(g_lock), (void)unlink(g_calls), (void)unlink(g_deaf);
    assert(rmdir(g_dir) == 0);
    printf("fpvos_guard_crash_test: %s\n", bad ? "FAILED" : "ok");
    return bad != 0;
}
