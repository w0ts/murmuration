/*
 * The tinkerglass USB mode.
 *
 * Adds tinkerglass' own interfaces after DJI's stock ones:
 *   0-1 RNDIS, 2 mass storage, 3 DJI bulk, 4 DUML  (as in DJI's own mode)
 *   5-7 placeholders without endpoints (DJI Assistant claims 3-7 by number)
 *   8 ADB, 9-10 the two link interfaces
 * The link interfaces are identical (a host claims the lowest free one). The mode
 * name contains mass_storage because DJI's vold exports the SD card only then;
 * RNDIS serves USB-host streamers as in stock. boot.rc holds the init side:
 * dji.tinkerglass.usb=1 creates and mounts the functions and starts tg-usbd
 * (it holds their ep0); sys.usb.config=<mode> links and binds them; its none
 * action removes our links again, so DJI's own modes (the DUML ADB enable)
 * come back clean. ADB is part of the mode, so after a boot start
 * the goggles need no DUML enable.
 *
 * On by default; `tgd usb off` turns it off from the next boot (state file
 * usb_mode = "off"). A boot session enters it after every boot gate (kill
 * switch, firmware build, the BACK bypass, the attempt ladder), in a detached
 * child so the UI start never waits. A host session (no boot start) can enter
 * it on request: `tgd usb switch`, run in the session's domain, loads boot.rc
 * into init first when a boot has not (the functions and tg-usbd come from it),
 * has init start the switch as a service (`tgd usb enter`: stopping adbd kills
 * everything in its cgroup, so no child of an ADB shell can do it) and answers
 * before the switch, which drops the host's USB connection for a few seconds; the goggles come back as the same USB device, now in the mode,
 * and stay in it until the next power-cycle. Safety: the mode is only entered
 * once tg-usbd's endpoints exist, and if it does not bind, the previous mode
 * comes back.
 *
 * The SD card at the cable: vold lends it when a computer is there and sys.usb.config contains
 * mass_storage. It looks at that moment only, and takes a lent card back whatever the name is.
 * So "it stays in the goggles" is another name for the same mode (config_keeps): the computer sees
 * a card reader without a card, all else is as before, and a changed setting never touches a card
 * that is lent. A power-cycle drops the name, and the end of a session puts DJI's way back. Not by
 * DJI's own persist.dji.storage.exportable: that outlives us, and vold then never takes back a
 * card that is lent.
 *
 * The name on the computer (macOS and Windows show the product text): the goggles' own name, the one that the hotspot and the network
 * have; the core keeps it in a file of its own (goggles_name.rs). DJI's is "Goggles3-<serial number>". The serial number stays in its own field, by which computers and adb know the device. Our
 * host tools tell the goggles from a drone by the word "goggle" in this text, so a name without it gets it behind. It is written only
 * while USB is detached, on the way into our mode, so a new name counts from the next power-on, and a session that runs keeps its USB. DJI's text comes back when our mode does
 * not bind; else ours stays until the goggles are switched off.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdio.h>
#include <string.h>
#include <strings.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>

#include "tgd.h"

#ifdef TG_FLAT
/* The flat layout (Goggles N3) has no USB mode of ours: init takes no such request under enforcing. */
int usb_mode_enabled(void) { return 0; }
int usb_mode_active(void) { return 0; }
int usb_old_rc_loaded(void) { return 0; }
void usb_mode_start(void) {}
void usb_card_apply(int ours) { (void)ours; }
#else

#define GADGET_UDC "/sys/kernel/config/usb_gadget/g1/UDC"
#define GADGET_PRODUCT "/sys/kernel/config/usb_gadget/g1/strings/0x409/product"
#define PRODUCT_MAX 127  /* the kernel takes 126 bytes */
#define NAME_FILE TG_PATH_DATA "/core/goggles_name"
/* As the network service has it (its name.rs): when none was chosen, and how long it may be, in bytes and in letters */
#define OWN_NAME "Goggles"
enum { OWN_NAME_BYTES = 32, OWN_NAME_LETTERS = 20 };
#define PROP_MAX 92   /* PROP_VALUE_MAX */
#define FFS_DIR "/dev/usb-ffs/"
/* the placeholders have no endpoints; tg-usbd writes their descriptors before these exist */
static const char *const EPS[] = {
    FFS_DIR TG_USB_FUNCTIONS_LINK0 "/ep2",
    FFS_DIR TG_USB_FUNCTIONS_LINK1 "/ep2",
};

static void setting_path(char *p, size_t n) { tgc_join(p, n, TG_PATH_STATE, TG_FILE_USB_MODE); }

int usb_mode_enabled(void) {
    char p[TGC_PATH_MAX], v[16] = "";
    setting_path(p, sizeof p);
    if (tgc_read(p, v, sizeof v) < 0) return 1;
    return strncmp(v, "off", 3) != 0;
}

/* Either name of our mode */
static int is_ours(const char *config) { return !strcmp(config, TG_USB_CONFIG_MODE) || !strcmp(config, TG_USB_CONFIG_KEEPS); }

/* Without a choice it stays: a recording or a copy goes on when a computer comes. "computer" is written only by a choice */
static int card_stays(void) {
    char p[TGC_PATH_MAX], v[16] = "";
    tgc_join(p, sizeof p, TG_PATH_STATE, TG_FILE_USB_CARD);
    return tgc_read(p, v, sizeof v) <= 0 || strncmp(v, "computer", 8) != 0;
}

/* Only from one name of our mode to the other: DJI's modes are DJI's. init lets its own services do it, but not
 * an ADB shell, also when SELinux is permissive (seen on the goggles): -1 then. */
static int name_mode(int stays) {
    const char *want = stays ? TG_USB_CONFIG_KEEPS : TG_USB_CONFIG_MODE;
    char now[PROP_MAX] = "";
    plat_prop_get("sys.usb.config", now, sizeof now);
    if (!is_ours(now) || !strcmp(now, want)) return 0;
    if (plat_prop_set("sys.usb.config", want) == 0) return 0;
    tgc_log('W', "usb", "init does not let this program say who gets the SD card");
    return -1;
}

void usb_card_apply(int ours) { (void)name_mode(ours && card_stays()); }

static int eps_ready(void) {
    char p[TGC_PATH_MAX];
    for (size_t i = 0; i < sizeof EPS / sizeof EPS[0]; i++)
        if (!tgc_exists(P(p, EPS[i]))) return 0;
    return 1;
}

int usb_mode_active(void) {
    char udc[64] = "", state[PROP_MAX] = "";
    plat_prop_get("sys.usb.state", state, sizeof state);
    if (!is_ours(state)) return 0;
    char p[TGC_PATH_MAX];
    P(p, GADGET_UDC);
    return tgc_read(p, udc, sizeof udc) > 0 && udc[0] != '\n';
}

#define LAYOUT_PROP "dji.tinkerglass.usb_layout"   /* boot.rc sets it to the contract's usb.layout */

static int ffs_exists(const char *name) {
    char p[TGC_PATH_MAX];
    return tgc_exists(P(p, name));
}

/* The layout the installed boot.rc records ("" for one from before layouts), else this build's.
 * Not simply this build's: a host's server compiles this file and is often newer than the
 * installed version. */
static void installed_layout(char *out, size_t n) {
    static const char key[] = "setprop " LAYOUT_PROP " ";
    char p[TGC_PATH_MAX], rc[16384];
    snprintf(out, n, "%s", TG_USB_LAYOUT);
    if (tgc_read(P(p, TG_PATH_BOOT_RC), rc, sizeof rc) <= 0) return;
    const char *v = strstr(rc, key);
    v = v ? v + sizeof key - 1 : "";
    snprintf(out, n, "%.*s", (int)strcspn(v, " \r\n"), v);
}

/* Has init set up the functions from an rc with another layout than `want`? The rc's setup action
 * records its layout first; an rc with another one knows no handler for this mode. Parsing the new
 * rc would not help: its dji.tinkerglass.usb=1 action does not fire again, the property already
 * is 1. */
static int loaded_other_than(const char *want) {
    char v[PROP_MAX] = "";
    if (!ffs_exists(FFS_DIR TG_USB_FUNCTIONS_LINK0)) return 0;
    plat_prop_get(LAYOUT_PROP, v, sizeof v);
    return strcmp(v, want) != 0;
}

/* An update without a restart: what a restart would load differs from what init runs. */
int usb_old_rc_loaded(void) {
    char want[PROP_MAX];
    installed_layout(want, sizeof want);
    return loaded_other_than(want);
}

/* Which boot.rc has init parsed? 1 this version's, -1 one with another layout, 0 none. A boot
 * start parsed one (ctl.loadrc) even when it never set up the functions (BACK bypass, USB mode
 * off); a host session may not have. Set up: the recorded layout tells. Not set up: the rc answers
 * a ping with its layout (older ones with 1). */
static int rc_state(void) {
    char v[PROP_MAX] = "";
    if (loaded_other_than(TG_USB_LAYOUT)) return -1;
    if (ffs_exists(FFS_DIR TG_USB_FUNCTIONS_LINK0)) return 1;
    plat_prop_set("dji.tinkerglass.pong", "0");
    plat_prop_set("dji.tinkerglass.ping", "0");
    plat_prop_set("dji.tinkerglass.ping", "1");
    for (int i = 0; i < 15; i++) {
        plat_prop_get("dji.tinkerglass.pong", v, sizeof v);
        if (v[0] && strcmp(v, "0")) return strcmp(v, TG_USB_LAYOUT) ? -1 : 1;
        tgc_sleep_ms(100);
    }
    return 0;
}

/* rc_state, after asking init to parse the file when none is loaded (no boot start). */
static int ensure_rc(void) {
    int s = rc_state();
    if (s) return s;
    tgc_log('I', "usb", "boot.rc is not loaded (no boot start): asking init to parse it");
    if (plat_prop_set("ctl.loadrc", TG_PATH_BOOT_RC) < 0) {
        tgc_log('W', "usb", "cannot ask init to load boot.rc");
        return 0;
    }
    tgc_sleep_ms(500);
    s = rc_state();
    if (!s) tgc_log('W', "usb", "init did not load boot.rc");
    return s;
}

static int is_bound(void) {
    char p[TGC_PATH_MAX], udc[64] = "";
    return tgc_read(P(p, GADGET_UDC), udc, sizeof udc) < 0 || (udc[0] && udc[0] != '\n');
}

/* Only while no USB is bound: the kernel frees the old text at once, and a computer may read it at any other time. No new file in
 * its place, as tgc_write_str makes one: it is the kernel's */
static int write_product(const char *text) {
    char p[TGC_PATH_MAX];
    if (is_bound()) { errno = EBUSY; return -1; }
    int fd = open(P(p, GADGET_PRODUCT), O_WRONLY | O_TRUNC | O_CLOEXEC);
    if (fd < 0) return -1;
    const ssize_t len = (ssize_t)strlen(text), done = write(fd, text, (size_t)len);
    const int why = done < 0 ? errno : EIO;
    close(fd);
    if (done != len) { errno = why; return -1; }
    return 0;
}

static int is_plain(char c) {
    return (c >= '0' && c <= '9') || (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c && strchr(" -'._", c)) || (c & 0x80);
}

/* What the computer shows: the goggles' name, without what the network service leaves out of it, and "Goggles" in it */
static void product_name(char *out, size_t n) {
    char p[TGC_PATH_MAX], set[128] = "", name[OWN_NAME_BYTES + 1];
    if (tgc_read(P(p, NAME_FILE), set, sizeof set) < 0) set[0] = 0;
    set[strcspn(set, "\n")] = 0;
    size_t k = 0, len;
    int letters = 0;
    for (const char *s = set; *s && letters < OWN_NAME_LETTERS; s += len) {
        for (len = 1; (s[len] & 0xc0) == 0x80;) len++;              /* the bytes of one letter */
        if (!is_plain(*s) || (*s == ' ' && (!k || name[k - 1] == ' '))) continue;
        if (k + len > OWN_NAME_BYTES) break;
        memcpy(name + k, s, len);
        k += len;
        letters++;
    }
    while (k && name[k - 1] == ' ') k--;
    name[k] = 0;
    if (!k) snprintf(name, sizeof name, "%s", OWN_NAME);
    int has = 0;
    for (const char *p = name; *p && !has; p++) has = !strncasecmp(p, "goggle", 6);
    snprintf(out, n, "%s%s", name, has ? "" : " Goggles");
}

/* `was`: what stood there, "" when it was left alone */
static void show_name(const char *want, char *was, size_t n) {
    char p[TGC_PATH_MAX], now[PRODUCT_MAX] = "";
    was[0] = 0;
    if (tgc_read(P(p, GADGET_PRODUCT), now, sizeof now) <= 0) return;
    now[strcspn(now, "\n")] = 0;
    if (!strcmp(now, want)) return;
    if (write_product(want) < 0) { tgc_log('W', "usb", "the name for computers: %s", strerror(errno)); return; }
    snprintf(was, n, "%s", now);
}

#define OLD_RC "an older boot.rc is loaded; restart the goggles once"

static void enter(void) {
    char was[PROP_MAX] = "";
    plat_prop_get("sys.usb.config", was, sizeof was);
    if (is_ours(was)) { usb_card_apply(1); return; }
    int rc = ensure_rc();
    if (rc <= 0) { tgc_log('W', "usb", "%sUSB stays %s", rc < 0 ? OLD_RC ". " : "", was); return; }
    if (plat_prop_set("dji.tinkerglass.usb", "1") < 0) {
        tgc_log('W', "usb", "cannot request the functions; USB stays %s", was);
        return;
    }
    int64_t t0 = tgc_mono_ms();
    while (!eps_ready() && tgc_mono_ms() - t0 < 5000) tgc_sleep_ms(100);
    if (!eps_ready()) {
        tgc_log('W', "usb", "tg-usbd not ready after 5 s; USB stays %s", was);
        return;
    }
    /* before USB is off: only the writing is left for then */
    char name[PRODUCT_MAX], djis[PRODUCT_MAX];
    product_name(name, sizeof name);
    tgc_log('I', "usb", "functions ready after %ld ms; switching USB %s -> %s", (long)(tgc_mono_ms() - t0), was, TG_USB_CONFIG_MODE);
    plat_prop_set("sys.usb.config", "none");
    tgc_sleep_ms(1000);
    show_name(name, djis, sizeof djis);
    plat_prop_set("sys.usb.config", TG_USB_CONFIG_MODE);
    /* at once: init binds by the name it was given, and vold reads this one when the computer is there */
    usb_card_apply(1);
    t0 = tgc_mono_ms();
    while (!usb_mode_active() && tgc_mono_ms() - t0 < 8000) tgc_sleep_ms(200);
    if (usb_mode_active()) {
        tgc_log('I', "usb", "USB mode bound after %ld ms", (long)(tgc_mono_ms() - t0));
        return;
    }
    tgc_log('W', "usb", "USB mode did not bind; back to %s", was);
    plat_prop_set("sys.usb.config", "none");
    tgc_sleep_ms(1000);
    if (djis[0] && write_product(djis) < 0) tgc_log('W', "usb", "DJI's name for computers: %s", strerror(errno));
    plat_prop_set("sys.usb.config", was[0] ? was : TG_USB_CONFIG_STOCK);
}

/* Enter the mode in a detached child (about 15 s at most), so the caller never waits. */
static void enter_detached(void) {
    pid_t c = fork();
    if (c < 0) { tgc_log('W', "usb", "fork: cannot switch USB"); return; }
    if (c > 0) { waitpid(c, NULL, 0); return; }
    /* child: detach once more so the supervisor never has to reap it */
    if (fork() != 0) _exit(0);
    /* it may run for ~15 s: hold none of the session's files, above all not its lock (flock
     * locks are shared across fork), or the next start in that time finds a session running */
    for (int fd = 3; fd < 1024; fd++) close(fd);
    int null = open("/dev/null", O_RDWR | O_CLOEXEC);
    if (null >= 0) { dup2(null, 0); dup2(null, 1); dup2(null, 2); if (null > 2) close(null); }
    enter();
    _exit(0);
}

void usb_mode_start(void) {
    if (!usb_mode_enabled()) {
        tgc_log('I', "usb", "USB mode off (tgd usb on); USB stays as DJI set it");
        return;
    }
    enter_detached();
}

#define SWITCH_SERVICE "tinkerglass_usbswitch"

/* tgd usb enter (the init service of boot.rc, started by `usb switch`): the switch itself, after
 * a short delay so the host can put SELinux back over the ADB link it is about to lose. It has
 * to run under init: `sys.usb.config=none` makes init stop adbd and kill everything in its
 * cgroup, setsid children of an ADB shell included, which would leave USB unbound. */
static int cmd_usb_enter(void) {
    tgc_log('I', "usb", "switching in 3000 ms (init service)");
    tgc_sleep_ms(3000);
    enter();
    printf("%s\n", usb_mode_active() ? "in the tinkerglass USB mode" : "not in the tinkerglass USB mode (see the log)");
    return 0;
}

/* tgd usb switch: enter the mode now, in a host session. Has init start the switch as a service
 * (never in this process or a child: see cmd_usb_enter) and answers first. */
static int cmd_usb_switch(void) {
    if (!usb_mode_enabled()) return tgd_fail("the USB mode is off (tgd usb on)");
    if (usb_mode_active()) {
        printf("already in the tinkerglass USB mode\n");
        return 0;
    }
    tgc_log('I', "usb", "USB mode requested by the host");
    int rc = ensure_rc();
    if (rc < 0) return tgd_fail(OLD_RC);
    if (!rc) return tgd_fail("init cannot load boot.rc (see tgd log, usb)");
    plat_service(SWITCH_SERVICE, 1);
    char st[32] = "";
    for (int i = 0; i < 20 && !st[0]; i++) {
        tgc_sleep_ms(100);
        plat_service_state(SWITCH_SERVICE, st, sizeof st);
    }
    if (!st[0]) return tgd_fail("init has no " SWITCH_SERVICE " service: an older boot.rc is loaded; restart the goggles once");
    printf("switching to the tinkerglass USB mode in about 3 s: ADB drops for a few seconds\n");
    return 0;
}

#define VOLD "/dev/socket/vold"
#define LENT "/sys/kernel/config/usb_gadget/g1/functions/mass_storage.0/lun.0/file"

static int is_lent(void) {
    char p[TGC_PATH_MAX], v[64] = "";
    return tgc_read(P(p, LENT), v, sizeof v) > 0 && v[0] && v[0] != '\n';
}

#define CARD "/mnt/media_rw/sdcard0/"

/* Has this process a file on the card open? A folder does not count: that is no copy. */
static int uses_card(const char *fds) {
    char card[TGC_PATH_MAX], link[TGC_PATH_MAX + 600], to[TGC_PATH_MAX];
    P(card, CARD);
    DIR *d = opendir(fds);
    if (!d) return 0;                  /* it has ended */
    int uses = 0;
    for (struct dirent *e; !uses && (e = readdir(d));) {
        struct stat st;
        snprintf(link, sizeof link, "%s/%s", fds, e->d_name);
        ssize_t n = readlink(link, to, sizeof to - 1);
        if (n <= 0) continue;
        to[n] = 0;
        uses = !strncmp(to, card, strlen(card)) && stat(link, &st) == 0 && S_ISREG(st.st_mode);
    }
    closedir(d);
    return uses;
}

/* vold ends whoever has a file on the card open: a recording or a copy would be cut. 1 also when nobody can tell. */
static int card_in_use(void) {
    char proc[TGC_PATH_MAX], fds[TGC_PATH_MAX + 300];
    DIR *all = opendir(P(proc, "/proc"));
    if (!all) return 1;
    int uses = 0;
    for (struct dirent *e; !uses && (e = readdir(all));) {
        if (e->d_name[0] < '1' || e->d_name[0] > '9') continue;
        snprintf(fds, sizeof fds, "%s/%s/fd", proc, e->d_name);
        uses = uses_card(fds);
    }
    closedir(all);
    return uses;
}

/* What vold does by itself when a computer comes: with a computer there and the card mounted, it is lent. */
static int ask_vold_to_lend(void) {
    static const char ask[] = "7334 volume attach_pc";     /* with its zero */
    struct sockaddr_un a = { .sun_family = AF_UNIX };
    char p[TGC_PATH_MAX];
    P(p, VOLD);
    if (strlen(p) >= sizeof a.sun_path) { errno = ENAMETOOLONG; return -1; }
    strcpy(a.sun_path, p);
    int s = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
    if (s < 0) return -1;
    int ok = connect(s, (struct sockaddr *)&a, sizeof a) == 0 && send(s, ask, sizeof ask, MSG_NOSIGNAL) == (ssize_t)sizeof ask;
    int err = errno;
    /* vold tells everybody everything: what counts is the card itself */
    for (int64_t t0 = tgc_mono_ms(); ok && !is_lent() && tgc_mono_ms() - t0 < 10000;) {
        char said[256];
        struct pollfd f = { .fd = s, .events = POLLIN };
        if (poll(&f, 1, 200) > 0 && read(s, said, sizeof said) <= 0) break;
    }
    close(s);
    errno = err;
    return ok ? 0 : -1;
}

/* tgd usb card once: until the computer ejects it or the cable goes. Then it is as chosen again. */
static int lend_once(void) {
    if (is_lent()) { printf("the computer has the SD card\n"); return 0; }
    if (!usb_mode_active()) return tgd_fail("not in the tinkerglass USB mode");
    if (card_in_use()) return tgd_fail("SD card in use: recording, copy or video");
    if (name_mode(0) < 0) return tgd_fail("refused by init for this caller: use Home, Settings, Recordings");
    int asked = ask_vold_to_lend(), err = errno, lent = is_lent();
    usb_card_apply(1);
    if (asked < 0) return tgd_fail("SD card service not responding: %s", strerror(err));
    if (!lent) return tgd_fail("SD card not given to computer");
    tgc_log('I', "usb", "the SD card is lent to the computer once");
    printf("the computer has the SD card\n");
    return 0;
}

/* tgd usb card [goggles|computer|once]: counts from the next time a computer comes */
static int cmd_usb_card(const char *to) {
    char p[TGC_PATH_MAX];
    tgc_join(p, sizeof p, TG_PATH_STATE, TG_FILE_USB_CARD);
    if (to && !strcmp(to, "once")) return lend_once();
    if (to && strcmp(to, "computer") && strcmp(to, "goggles")) return tgd_fail("usage: tgd usb card [goggles|computer|once]");
    /* both are written: a choice stays when what counts without one changes */
    if (to && tgc_write_str(p, to) < 0) return tgd_fail("cannot write %s", p);
    if (to && name_mode(card_stays()) < 0) return tgd_fail("saved for the next start only: refused by init for this caller, use Home");
    printf("SD card over USB: %s\n", card_stays() ? "goggles" : "computer");
    return 0;
}

/* tgd usb [on|off|switch]: the setting takes effect at the next boot start */
int cmd_usb(const char *arg, const char *card) {
    char p[TGC_PATH_MAX];
    if (arg && !strcmp(arg, "card")) return cmd_usb_card(card);
    if (arg && !strcmp(arg, "switch")) return cmd_usb_switch();
    if (arg && !strcmp(arg, "enter")) return cmd_usb_enter();
    setting_path(p, sizeof p);
    if (arg && !strcmp(arg, "off")) {
        if (tgc_write_atomic(p, "off\n", 4, 0644) < 0) return tgd_fail("cannot write %s", p);
        tgc_log('I', "usb", "USB mode off from the next boot");
    } else if (arg && !strcmp(arg, "on")) {
        if (unlink(p) < 0 && tgc_exists(p)) return tgd_fail("cannot remove %s", p);
        tgc_log('I', "usb", "USB mode on from the next boot");
    } else if (arg) {
        return tgd_fail("usage: tgd usb [on|off|switch|card]");
    }
    char cfg[PROP_MAX] = "";
    plat_prop_get("sys.usb.config", cfg, sizeof cfg);
    printf("USB mode %s at boot start, %s now (sys.usb.config %s)%s\n", usb_mode_enabled() ? "on" : "off",
           usb_mode_active() ? "active" : "not active", cfg,
           usb_old_rc_loaded() ? "; restart the goggles once: an older boot.rc is loaded" : "");
    return 0;
}
#endif
