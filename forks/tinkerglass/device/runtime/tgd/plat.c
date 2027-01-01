/* SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE      /* O_PATH */
#endif
#include "plat.h"
#include "pressed.h"

#include <dirent.h>
#include <errno.h>
#include <limits.h>
#include <fcntl.h>
#include <stdio.h>
#include <poll.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#ifndef TG_HOST
#include <sys/klog.h>
#endif
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <sys/syscall.h>
#include <unistd.h>

#include "tgc.h"

#ifdef __linux__
#include <sys/vfs.h>
#endif
#ifndef TG_HOST
#include <sys/system_properties.h>
#include <sys/xattr.h>
#include "bypass.h"
#endif
#define TMPFS_MAGIC_ 0x01021994

int plat_service(const char *name, int start) {
#ifdef TG_FLAT
    /* what DJI's own rc starts and stops the stock UI by; ctl.* needs permissive */
    if (!strcmp(name, TG_INIT_UI_SERVICE)) return plat_prop_set(TG_INIT_TRIGGER_PROPERTY, start ? "1" : "0");
#endif
    return plat_prop_set(start ? "ctl.start" : "ctl.stop", name);
}

int plat_service_state(const char *name, char *out, size_t n) {
    char prop[128];
    snprintf(prop, sizeof prop, "init.svc.%s", name);
    return plat_prop_get(prop, out, n);
}

#ifdef __linux__
/* ---- run/ in RAM: the goggles, and a container ------------------------------ */

static int ram_is_over(const char *run) {
    char up[TGC_PATH_MAX];
    struct statfs fs;
    struct stat st, above;
    snprintf(up, sizeof up, "%s/..", run);
    return statfs(run, &fs) == 0 && (unsigned long)fs.f_type == TMPFS_MAGIC_ && stat(run, &st) == 0 && stat(up, &above) == 0 &&
           st.st_dev != above.st_dev;
}

/* The calls of Linux 5.2 that make a mount which hangs nowhere yet: by number, no C library here has them. The numbers are the same on ARM and x86 */
enum { NR_MOVE_MOUNT = 429, NR_FSOPEN, NR_FSCONFIG, NR_FSMOUNT };
enum { FS_CLOEXEC = 1, FS_SET_STRING = 1, FS_CREATE = 6, MOUNT_CLOEXEC = 1, ATTR_NOSUID = 2, ATTR_NODEV = 4, FROM_FD = 4 };
static int g_loose = -1;                /* that mount, until it is put or dropped */

static int ram_loose(long bytes, int files) {
    char size[24], inodes[16], mode[16];
#ifdef TG_HOST
    if (getenv("TG_TEST_RUN_NO_LOOSE")) { errno = ENOSYS; return -1; }      /* a kernel before 5.2 */
#endif
    snprintf(size, sizeof size, "%ld", bytes);
    snprintf(inodes, sizeof inodes, "%d", files);
    snprintf(mode, sizeof mode, "%o", TG_TREE_DATA_MODE);
    const int fs = (int)syscall(NR_FSOPEN, "tmpfs", FS_CLOEXEC);
    if (fs < 0) return -1;
    (void)syscall(NR_FSCONFIG, fs, FS_SET_STRING, "source", "tmpfs", 0);        /* only a name, for /proc/mounts */
    const int ok = syscall(NR_FSCONFIG, fs, FS_SET_STRING, "size", size, 0) == 0 && syscall(NR_FSCONFIG, fs, FS_SET_STRING, "nr_inodes", inodes, 0) == 0 &&
                   syscall(NR_FSCONFIG, fs, FS_SET_STRING, "mode", mode, 0) == 0 && syscall(NR_FSCONFIG, fs, FS_CREATE, NULL, NULL, 0) == 0;
    const int m = ok ? (int)syscall(NR_FSMOUNT, fs, MOUNT_CLOEXEC, ATTR_NOSUID | ATTR_NODEV) : -1, err = errno;
    close(fs);
    errno = err;
    return m;
}

/* The loose mount first: nobody can see it before it is put, and it was never below `at`. The goggles refused the other way at its last step
 * (2026-12-28, "Invalid argument"; kernel 5.4.123-rt59, every mount shared) */
static int ram_make(const char *at, long bytes, int files, char *stage, size_t n) {
    char opts[96];
    if (g_loose < 0 && (g_loose = ram_loose(bytes, files)) < 0) tgc_log('W', "tgd", "run in RAM: no loose mount (%s), one on run/ui instead", strerror(errno));
    if (g_loose >= 0) { snprintf(stage, n, "/proc/self/fd/%d/.", g_loose); return 0; }      /* "/.": the folder itself, also for calls that follow no link */
    snprintf(opts, sizeof opts, "mode=%o,size=%ld,nr_inodes=%d", TG_TREE_DATA_MODE, bytes, files);
    snprintf(stage, n, "%s", at);
    return mount("tmpfs", at, "tmpfs", MS_NODEV | MS_NOSUID, opts);
}

static int ram_put(const char *stage, const char *run) {
    char self[64];
    if (g_loose >= 0) {
        if (syscall(NR_MOVE_MOUNT, g_loose, "", AT_FDCWD, run, FROM_FD) != 0) return -1;
        close(g_loose);
        g_loose = -1;
        return 0;
    }
    int fd = open(stage, O_PATH | O_DIRECTORY | O_CLOEXEC);
    if (fd < 0) return -1;
    int rc = mount(stage, run, NULL, MS_BIND, NULL), err = errno;
    /* the first one lies hidden below now, where only the descriptor still leads */
    snprintf(self, sizeof self, "/proc/self/fd/%d", fd);
    if (rc == 0 && umount2(self, MNT_DETACH) < 0) tgc_log('W', "tgd", "run in RAM: its first mount stays: %s", strerror(errno));
    close(fd);
    errno = err;
    return rc;
}

static void ram_drop(const char *stage) {
    if (g_loose < 0) { umount2(stage, MNT_DETACH | UMOUNT_NOFOLLOW); return; }
    close(g_loose);                     /* it ends with its last file */
    g_loose = -1;
}
#endif

#ifndef TG_HOST
int plat_is_ram_over(const char *run) { return ram_is_over(run); }
int plat_ram_make(const char *at, long bytes, int files, char *stage, size_t n) { return ram_make(at, bytes, files, stage, n); }
int plat_ram_put(const char *stage, const char *run) { return ram_put(stage, run); }
void plat_ram_drop(const char *stage) { ram_drop(stage); }

/* ---- device ------------------------------------------------------------- */

int plat_prop_get(const char *name, char *out, size_t n) {
    char v[PROP_VALUE_MAX];
    int len = __system_property_get(name, v);
    if (len < 0) len = 0;
    snprintf(out, n, "%s", v);
    return len;
}

int plat_prop_set(const char *name, const char *value) {
    return __system_property_set(name, value) == 0 ? 0 : -1;
}

int plat_remount(const char *mountpoint, int rw) {
    unsigned long flags = MS_REMOUNT | (rw ? 0 : MS_RDONLY);
    if (mount(NULL, mountpoint, NULL, flags, NULL) == 0) return 0;
    tgc_log('E', "tgd", "remount %s %s failed: %s", mountpoint, rw ? "rw" : "ro", strerror(errno));
    return -1;
}

int plat_is_ro(const char *mountpoint) {
    struct statvfs st;
    if (statvfs(mountpoint, &st) < 0) return -1;
    return (st.f_flag & ST_RDONLY) ? 1 : 0;
}

int plat_self_context(char *out, size_t n) {
    int fd = open("/proc/self/attr/current", O_RDONLY | O_CLOEXEC);
    if (fd < 0) { out[0] = 0; return -1; }
    ssize_t r = read(fd, out, n - 1);
    close(fd);
    if (r <= 0) { out[0] = 0; return -1; }
    out[r] = 0;
    out[strcspn(out, "\n")] = 0;
    return 0;
}

int plat_set_label(const char *path, const char *label) {
    if (lsetxattr(path, "security.selinux", label, strlen(label) + 1, 0) == 0) return 0;
    tgc_log('E', "tgd", "label %s as %s failed: %s", path, label, strerror(errno));
    return -1;
}

int plat_get_label(const char *path, char *out, size_t n) {
    if (n < 2) return -1;
    ssize_t r = lgetxattr(path, "security.selinux", out, n - 1);
    if (r <= 0) return -1;
    out[r] = 0;
    while (r > 0 && out[r - 1] == 0) r--;   /* the kernel includes the NUL */
    return (int)r;
}

int plat_is_tmpfs(const char *path) {
    struct statfs st;
    return statfs(path, &st) == 0 && (unsigned long)st.f_type == TMPFS_MAGIC_;
}

int plat_mount_tmpfs(const char *path, long bytes) {
    char opts[64];
    snprintf(opts, sizeof opts, "mode=%o,size=%ld", TG_TREE_VENDOR_MODE, bytes);
    /* not nosuid: the kernel refuses a domain change on exec from a nosuid mount, and a RAM try
     * must run in the boot domain like /vendor (which isn't nosuid either). No setuid files:
     * tgd sets every mode itself (0755/0644). */
    if (mount("tmpfs", path, "tmpfs", MS_NODEV, opts) == 0) return 0;
    tgc_log('E', "tgd", "mount tmpfs on %s failed: %s", path, strerror(errno));
    return -1;
}

int plat_umount(const char *path) {
    if (umount2(path, MNT_DETACH | UMOUNT_NOFOLLOW) == 0) return 0;
    tgc_log('E', "tgd", "umount %s failed: %s", path, strerror(errno));
    return -1;
}

long long plat_free_bytes(const char *mountpoint) {
    struct statvfs st;
    if (statvfs(mountpoint, &st) < 0) return LLONG_MAX;
    return (long long)st.f_bavail * (long long)st.f_frsize;
}

int plat_key_bypass(int code, long window_ms, long still_ms) {
    return bypass_watch(TG_PATH_INPUT_DIR, code, window_ms, still_ms);
}

long plat_back_count(void) { return pressed_count("/proc/interrupts", "back_key"); }

static bypass_dev g_watch[BYPASS_DEVS];
static int g_watched, g_watch_code;

int plat_key_watch(int code) {
    g_watch_code = code;
    g_watched = bypass_open(TG_PATH_INPUT_DIR, g_watch);
    return g_watched > 0;
}

int plat_key_watch_used(void) {
    int used = 0, ended = 0;
    for (int i = 0; i < g_watched; i++) {
        g_watch[i].readable = 1;        /* it was not while enforcing */
        used |= bypass_look(&g_watch[i], g_watch_code) || g_watch[i].down;
        struct pollfd f = { .fd = g_watch[i].fd, .events = POLLIN };
        if (poll(&f, 1, 0) > 0 && (f.revents & (POLLERR | POLLHUP | POLLNVAL))) ended = 1;
    }
    return used ? 1 : ended ? -1 : 0;
}

int plat_key_watch_reads(void) {
    for (int i = 0; i < g_watched; i++) if (!g_watch[i].readable) return 0;
    return g_watched > 0;
}

void plat_key_watch_end(void) {
    for (int i = 0; i < g_watched; i++) close(g_watch[i].fd);
    g_watched = 0;
}

/* The kernel's log says when the plane DJI's UI draws on had its first picture. Only DJI's UI has drawn there when tgd starts. */
static int ui_has_drawn(void) {
    static int drawn;
    if (drawn) return 1;
    const int size = klogctl(10 /* SYSLOG_ACTION_SIZE_BUFFER */, NULL, 0);
    char *log = size > 0 ? malloc((size_t)size + 1) : NULL;
    if (!log) return 0;
    const int n = klogctl(3 /* SYSLOG_ACTION_READ_ALL */, log, size);
    if (n > 0) {
        log[n] = 0;
        drawn = strstr(log, "gfx0: lcdc display 1st frame") != NULL;
    }
    free(log);
    return drawn;
}

int plat_ui_ready(int pid) {
    char dir[64], link[PATH_MAX], to[PATH_MAX];
    snprintf(dir, sizeof dir, "/proc/%d/fd", pid);
    DIR *d = pid > 0 && ui_has_drawn() ? opendir(dir) : NULL;
    if (!d) return 0;
    int secure = 0;
    struct dirent *e;
    while (!secure && (e = readdir(d))) {
        snprintf(link, sizeof link, "%s/%s", dir, e->d_name);
        const ssize_t n = readlink(link, to, sizeof to - 1);
        if (n <= 0) continue;
        to[n] = 0;
        secure = !strncmp(to, "/dev/tee", 8);
    }
    closedir(d);
    return !secure;
}

#else
/* ---- host tests: properties, mounts and keys are files under $TG_ROOT --- */

static void prop_path(char *out, size_t n, const char *name) {
    char abs[TGC_PATH_MAX];
    snprintf(abs, sizeof abs, "/props/%s", name);
    tgc_path(out, n, abs);
}

int plat_prop_get(const char *name, char *out, size_t n) {
    char p[TGC_PATH_MAX];
    prop_path(p, sizeof p, name);
    long r = tgc_read(p, out, n);
    if (r <= 0) { if (n) out[0] = 0; return 0; }
    if (out[r - 1] == '\n') out[--r] = 0;
    return (int)r;
}

int plat_prop_set(const char *name, const char *value) {
    char p[TGC_PATH_MAX], dir[TGC_PATH_MAX];
    tgc_path(dir, sizeof dir, "/props");
    tgc_mkdirs(dir, 0755);
#ifdef TG_FLAT
    if (!strcmp(name, TG_INIT_TRIGGER_PROPERTY)) return plat_prop_set(strcmp(value, "1") ? "ctl.stop" : "ctl.start", TG_INIT_UI_SERVICE);
#endif
    /* simulated init: ctl.start/ctl.stop flip init.svc.<name> */
    if (!strcmp(name, "ctl.start") || !strcmp(name, "ctl.stop")) {
        char svc[160];
        snprintf(svc, sizeof svc, "init.svc.%s", value);
        prop_path(p, sizeof p, svc);
        tgc_write_str(p, !strcmp(name, "ctl.start") ? "running" : "stopped");
        /* record the request for tests */
        char log[TGC_PATH_MAX], line[256];
        tgc_path(log, sizeof log, "/props/ctl.log");
        snprintf(line, sizeof line, "%s %s\n", name, value);
        int fd = open(log, O_WRONLY | O_CREAT | O_APPEND, 0644);
        if (fd >= 0) { ssize_t w = write(fd, line, strlen(line)); (void)w; close(fd); }
        return 0;
    }
    if (getenv("TG_TEST_PROP_REFUSED")) return -1;
    prop_path(p, sizeof p, name);
    return tgc_write_str(p, value);
}

static void mount_flag(char *out, size_t n, const char *mountpoint) {
    char abs[TGC_PATH_MAX];
    snprintf(abs, sizeof abs, "/mounts%s.rw", mountpoint);
    tgc_path(out, n, abs);
}

int plat_remount(const char *mountpoint, int rw) {
    char p[TGC_PATH_MAX], dir[TGC_PATH_MAX];
    char rofail[TGC_PATH_MAX];
    tgc_path(rofail, sizeof rofail, "/mounts/ro-fail");
    if (getenv("TG_TEST_REMOUNT_FAIL") || (!rw && tgc_exists(rofail))) return -1;
    mount_flag(p, sizeof p, mountpoint);
    snprintf(dir, sizeof dir, "%s", p);
    *strrchr(dir, '/') = 0;
    tgc_mkdirs(dir, 0755);
    {
        char log[TGC_PATH_MAX], line[TGC_PATH_MAX + 8];
        tgc_path(log, sizeof log, "/mounts/remount.log");
        snprintf(line, sizeof line, "%s %s\n", mountpoint, rw ? "rw" : "ro");
        int fd = open(log, O_WRONLY | O_CREAT | O_APPEND, 0644);
        if (fd >= 0) { ssize_t w = write(fd, line, strlen(line)); (void)w; close(fd); }
    }
    if (rw) return tgc_write_str(p, "rw");
    unlink(p);
    return 0;
}

int plat_is_ro(const char *mountpoint) {
    char p[TGC_PATH_MAX];
    mount_flag(p, sizeof p, mountpoint);
    return tgc_exists(p) ? 0 : 1;
}

int plat_self_context(char *out, size_t n) { snprintf(out, (size_t)n, "host"); return 0; }

int plat_set_label(const char *path, const char *label) {
    (void)path; (void)label;
    return 0;
}

int plat_get_label(const char *path, char *out, size_t n) {
    (void)path; (void)out; (void)n;
    return -1;
}

/* path is a real (host) path; the marker and the underlay are named after the device path */
static void mount_file(char *out, size_t n, const char *path, const char *suffix) {
    char abs[TGC_PATH_MAX];
    const char *root = getenv("TG_ROOT");
    const char *dev = path;
    if (root && *root && !strncmp(path, root, strlen(root))) dev = path + strlen(root);
    snprintf(abs, sizeof abs, "/mounts%s%s", dev, suffix);
    tgc_path(out, n, abs);
}

int plat_is_tmpfs(const char *path) {
    char p[TGC_PATH_MAX];
    mount_file(p, sizeof p, path, ".tmpfs");
    return tgc_exists(p);
}

int plat_mount_tmpfs(const char *path, long bytes) {
    char p[TGC_PATH_MAX], under[TGC_PATH_MAX], dir[TGC_PATH_MAX];
    if (getenv("TG_TEST_MOUNT_FAIL")) return -1;
    mount_file(p, sizeof p, path, ".tmpfs");
    mount_file(under, sizeof under, path, ".under");
    snprintf(dir, sizeof dir, "%s", p);
    *strrchr(dir, '/') = 0;
    tgc_mkdirs(dir, 0755);
    if (rename(path, under) < 0 || mkdir(path, 0755) < 0) return -1;
    char v[32];
    const char *test = getenv("TG_TEST_RAM_BYTES");
    snprintf(v, sizeof v, "%ld\n", test ? atol(test) : bytes);
    return tgc_write_str(p, v);
}

#ifdef __linux__
#define IN_EARNEST (getenv("TG_TEST_MOUNTS") != NULL)
#else
#define IN_EARNEST 0
#define ram_is_over(run) 0
#define ram_make(at, bytes, files, stage, n) (-1)
#define ram_put(stage, run) (-1)
#endif

int plat_is_ram_over(const char *run) { return IN_EARNEST ? ram_is_over(run) : plat_is_tmpfs(run); }

int plat_ram_make(const char *at, long bytes, int files, char *stage, size_t n) {
    if (getenv("TG_TEST_RUN_MOUNT_FAIL")) { errno = EPERM; return -1; }
    if (IN_EARNEST) return ram_make(at, bytes, files, stage, n);
    char dir[TGC_PATH_MAX];
    tgc_path(dir, sizeof dir, "/mounts/run.new");
    tgc_rm_rf(dir);
    snprintf(stage, n, "%s", dir);
    return tgc_mkdirs(dir, 0755);
}

int plat_ram_put(const char *stage, const char *run) {
    if (getenv("TG_TEST_RUN_PUT_FAIL")) { errno = EINVAL; return -1; }
    if (IN_EARNEST) return ram_put(stage, run);
    char p[TGC_PATH_MAX], under[TGC_PATH_MAX], dir[TGC_PATH_MAX];
    mount_file(p, sizeof p, run, ".tmpfs");
    mount_file(under, sizeof under, run, ".under");
    snprintf(dir, sizeof dir, "%s", p);
    *strrchr(dir, '/') = 0;
    if (tgc_mkdirs(dir, 0755) < 0 || rename(run, under) < 0 || rename(stage, run) < 0) return -1;
    return tgc_write_str(p, "1\n");
}

void plat_ram_drop(const char *stage) {
#ifdef __linux__
    if (IN_EARNEST) { ram_drop(stage); return; }
#endif
    tgc_rm_rf(stage);
}

/* A tmpfs takes its content with it; what it covered shows again. */
int plat_umount(const char *path) {
    char p[TGC_PATH_MAX], under[TGC_PATH_MAX];
#ifdef __linux__
    if (IN_EARNEST && ram_is_over(path)) return umount2(path, MNT_DETACH | UMOUNT_NOFOLLOW);
#endif
    mount_file(p, sizeof p, path, ".tmpfs");
    mount_file(under, sizeof under, path, ".under");
    if (!tgc_exists(p) || tgc_rm_rf(path) < 0) return -1;
    if (tgc_exists(under) && rename(under, path) < 0) return -1;
    return unlink(p);
}

/* `hidden`: a simulated tmpfs counts as what it hides (for the filesystem below it) */
static long long tree_bytes(const char *p, int hidden) {
    struct stat st;
    if (lstat(p, &st) < 0) return 0;
    if (!S_ISDIR(st.st_mode)) return S_ISREG(st.st_mode) ? st.st_size : 0;
    char c[TGC_PATH_MAX];
    if (hidden && plat_is_tmpfs(p)) {
        mount_file(c, sizeof c, p, ".under");
        return tree_bytes(c, 1);
    }
    DIR *d = opendir(p);
    if (!d) return 0;
    long long sum = 0;
    struct dirent *e;
    while ((e = readdir(d))) {
        if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue;
        snprintf(c, sizeof c, "%s/%s", p, e->d_name);
        sum += tree_bytes(c, 1);
    }
    closedir(d);
    return sum;
}

long long plat_free_bytes(const char *mountpoint) {
    char p[TGC_PATH_MAX], m[TGC_PATH_MAX];
    tgc_path(p, sizeof p, mountpoint);
    if (plat_is_tmpfs(p)) {
        mount_file(m, sizeof m, p, ".tmpfs");
        return tgc_read_long(m, 0) - tree_bytes(p, 0);
    }
    const char *cap = getenv("TG_TEST_VENDOR_BYTES");
    if (cap) return atoll(cap) - tree_bytes(p, 1);
    struct statvfs st;
    if (statvfs(p, &st) < 0) return LLONG_MAX;
    return (long long)st.f_bavail * (long long)st.f_frsize;
}

static int g_late;        /* Back was used beside the start (plat_key_watch_used) */

int plat_key_bypass(int code, long window_ms, long still_ms) {
    (void)window_ms;
    if (g_late) return getenv("TG_TEST_LATE_STILL") ? 2 : 1;
    const char *k = getenv("TG_TEST_KEY_HELD");
    if (!k || atoi(k) != code) return 0;
    return still_ms > 0 && getenv("TG_TEST_KEY_STILL") ? 2 : 1;
}

long plat_back_count(void) {
    char p[TGC_PATH_MAX];
    return pressed_count(tgc_path(p, sizeof p, "/proc/interrupts"), "back_key");
}

int plat_key_watch(int code) {
    char p[TGC_PATH_MAX];
    (void)code;
    return !tgc_exists(tgc_path(p, sizeof p, "/no_keys"));
}
void plat_key_watch_end(void) {}
int plat_key_watch_reads(void) {
    char p[TGC_PATH_MAX];
    return !tgc_exists(tgc_path(p, sizeof p, "/keys_unreadable"));
}

int plat_key_watch_used(void) {
    char p[TGC_PATH_MAX];
    g_late = tgc_exists(tgc_path(p, sizeof p, "/key_late"));
    return tgc_exists(tgc_path(p, sizeof p, "/keys_end")) ? -1 : g_late;
}

int plat_ui_ready(int pid) {
    char p[TGC_PATH_MAX];
    (void)pid;
    return !tgc_exists(tgc_path(p, sizeof p, "/ui_not_ready"));
}

#endif
