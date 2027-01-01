/* How often does the stand-in (src/spoof.c) read its settings, and does a change act at once? With a socket of our own in place of DJI's bus.
 * test/run.sh runs it.      SPDX-License-Identifier: AGPL-3.0-or-later */
#undef NDEBUG
#include <assert.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <sys/types.h>
#include <sys/un.h>

static int bus[2];
#ifdef __APPLE__     /* it has neither */
#define SOCK_CLOEXEC 0
#define SOCK_NONBLOCK 0
#endif
#define socket(a, b, c) ((void)(a), dup(bus[0]))
#define bind(fd, a, n) ((void)(a), (void)(n), 0)
#define sendto(fd, m, size, flags, a, n) ((void)(fd), (void)(m), (void)(a), (void)(n), (ssize_t)(size))
#define TG_PLATFORM "zv902"
#include "../src/spoof.c"

static atomic_int reads, latest, on = 1;

int __system_property_get(const char *name, char *value) {
    return (int)strlen(strcpy(value, !strcmp(name, "init.svc.dji_upgrade") ? "stopped" : !strcmp(name, "dji.upgrade_service") ? "0" : ""));
}

static int cfg_get(const char *mod, const char *key, char *out, int n) {
    (void)mod;
    atomic_fetch_add(&reads, 1);
    if (!strcmp(key, "version")) return snprintf(out, (size_t)n, "%s", atomic_load(&latest) ? "Latest" : "Stock");
    return snprintf(out, (size_t)n, "%d", atomic_load(&on));
}

static void quiet(char level, const char *mod, const char *format, ...) { (void)level, (void)mod, (void)format; }

static int path(int kind, const char *rel, char *out, int n) { return (void)kind, (void)rel, (void)out, (void)n, 0; }

static int says(const char *text, int ms) {
    for (;; ms -= 5) {
        const char *d = spoof_detail();
        if (text ? d && strstr(d, text) != NULL : !d) return 1;
        if (ms <= 0) return 0;
        usleep(5000);
    }
}

int main(void) {
    assert(socketpair(AF_UNIX, SOCK_DGRAM, 0, bus) == 0);
    static tg_host host;
    host.cfg_get = cfg_get;
    host.log = quiet;
    host.path = path;
    host.mod_id = "test";
    spoof_init(&host);
    assert(says("01.00.1600", 2000));

    /* 400 messages in about two seconds */
    const int before = atomic_load(&reads);
    for (int i = 0; i < 400; i++) {
        assert(send(bus[1], "x", 1, 0) == 1);
        usleep(5000);
    }
    const int read = atomic_load(&reads) - before;
    printf("%d reads for 400 messages\n", read);
    assert(read >= 3 && read <= 3 * 5);

    /* a change acts at once, not with the next second */
    for (int i = 0; i < 6; i++) {
        atomic_store(&latest, !(i & 1));
        spoof_changed();
        assert(says(i & 1 ? "01.00.1600" : "01.00.1700", 200));
        usleep(130000);
    }
    atomic_store(&on, 0);
    spoof_changed();
    assert(says(NULL, 200));
    atomic_store(&on, 1);
    spoof_changed();
    assert(says("01.00.1600", 200));
    puts("ok");
    return 0;
}
