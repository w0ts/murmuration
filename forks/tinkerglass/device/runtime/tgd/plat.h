/* Platform layer of tgd: everything that differs between the goggles and the
 * host test build (-DTG_HOST). SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef PLAT_H
#define PLAT_H

#include <stddef.h>

int plat_prop_get(const char *name, char *out, size_t n);   /* length, 0 if unset */
int plat_prop_set(const char *name, const char *value);     /* 0 ok */

/* Remount a mount point read-write (rw=1) or read-only (rw=0). */
int plat_remount(const char *mountpoint, int rw);
/* 1 read-only, 0 read-write, -1 unknown */
int plat_is_ro(const char *mountpoint);

/* This process's SELinux context (/proc/self/attr/current), or "" if unknown.
 * Logged once by `tgd boot`: it is the proof of which domain init started us in. */
int plat_self_context(char *out, size_t n);

/* Set the SELinux label of a file (no-op in host builds). */
int plat_set_label(const char *path, const char *label);
/* Current label of a file (no symlink follow); length, or -1 if unknown.
 * Host builds always answer -1. */
int plat_get_label(const char *path, char *out, size_t n);

/* RAM installs: a tmpfs over the vendor root. Host builds simulate the mount with a marker
 * file under $TG_ROOT/mounts/; what was below waits there (`<dir>.under`) until the umount. */
int plat_is_tmpfs(const char *path);                 /* 1 yes, 0 no */
int plat_mount_tmpfs(const char *path, long bytes);  /* 0 ok */
int plat_umount(const char *path);                   /* lazy (MNT_DETACH); 0 ok */

/* A tmpfs over run/ (runram.c), ready before anybody sees it: filled at the path given back in `stage`, then put over `run`
 * in one step. Where the kernel cannot make a mount that hangs nowhere, it is made at `at` (an existing folder). Host builds simulate it as above,
 * or mount in earnest with $TG_TEST_MOUNTS (a container with the right to). */
int plat_is_ram_over(const char *run);               /* 1: `run` is a file system of its own, in RAM */
int plat_ram_make(const char *at, long bytes, int files, char *stage, size_t n);   /* 0 ok */
int plat_ram_put(const char *stage, const char *run);                              /* 0 ok */
void plat_ram_drop(const char *stage);               /* before it was put */

/* Bytes still free for us on the filesystem at `mountpoint`; LLONG_MAX if unknown (a write
 * then reports a full filesystem). Host builds: a simulated tmpfs has its mount size
 * ($TG_TEST_RAM_BYTES if set) minus its content; with $TG_TEST_VENDOR_BYTES, other paths have
 * that minus the files below them (as on the goggles, what a tmpfs hides counts, not its content). */
long long plat_free_bytes(const char *mountpoint);

/* 1 if the key is held or used (pressed, released) during the next window_ms. */
int plat_key_bypass(int code, long window_ms, long still_ms);
/* Reports of Back's line since the kernel started: two for a press and its release, more with bounces. -1: not known (pressed.h) */
long plat_back_count(void);
/* The key from now on, beside other work: 0 if no device opens. used: 1 if it was used since the last look or is down (a key
 * that is only held: needs permissive), -1 if a device has ended */
int plat_key_watch(int code);
int plat_key_watch_used(void);
int plat_key_watch_reads(void);     /* 1: the last look could read which keys are down, on every device */
void plat_key_watch_end(void);
/* 1 if DJI's UI (its process id) has shown a picture since power-on and has no connection to the secure part of the chip now */
int plat_ui_ready(int pid);

/* Start / stop an init service by name (ctl.start / ctl.stop). */
int plat_service(const char *name, int start);
/* "running", "stopped", ... (init.svc.<name>); empty if unknown */
int plat_service_state(const char *name, char *out, size_t n);

#endif
