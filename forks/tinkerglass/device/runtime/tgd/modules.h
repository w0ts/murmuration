/* Modules: parts of the product that lie on /data, each in its own folder, and run from there,
 * beside the version on /vendor (the base). Nothing is mounted and nothing linked: tgd names their folders in
 * LD_PRELOAD and for the programs it starts, and writes them to run/modules for all others (tgc_installed).
 * Only with a base that takes them: its index lists the file `api` (what the base offers, "offers start 1 1")
 * and nothing below mods/.
 *
 *   /data/tinkerglass/modules/<name>/v<version>-<id>/list    a module's list (index.h), its files beside it
 *   /data/tinkerglass/modules/set                            what runs; replaced as a whole, by a rename
 *   /data/tinkerglass/modules/set.good                       the last one that started well and lasted, written by tgd
 *
 *   tinkerglass-set 1
 *   module <name> v<version>-<id> <sha256 of its list>       in the order they are loaded
 *   end
 *
 * A module whose files are not as listed, whose SDK does not fit or whose needs nobody offers is left out,
 * and then what needed it; if anything is, `set.good` runs instead when that is whole. A start with modules
 * that fails, or whose screen ends three times before it has lasted for two minutes, is counted in state/module_tries, not in state/attempts: twice `set`, twice `set.good`, then the
 * rescue menu, which offers "Try again" and "Start without modules". The base alone runs by itself only when
 * there is no rescue. The count is of one `set`, by its hash: a host writes another `set`, by a rename, and
 * that one has all its tries. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef MODULES_H
#define MODULES_H

#include "index.h"

#ifndef TG_FLAT
int modules_taken(const idx_t *x);     /* 1: this base takes modules */
void modules_look(const idx_t *x);     /* reads what is chosen, and its failed starts. First of all; the others know nothing without it */
int modules_stored(void);              /* 1: this base takes modules, and some were chosen */
int modules_failed(void);              /* 1: the last start with modules failed */
int modules_used_up(void);             /* 1: all their tries are, and nobody has chosen the base alone */
/* Which modules this start runs. count (a start at power-on): its try is counted, on disk, before anything
 * of the modules themselves is read. 0: the base alone, and nothing was counted. */
int modules_choose(int count);
/* Checks them, and adds those that run to the base's index. DJI's protection must be off. -1: one is there and
 * cannot be read, which says nothing about it: a failed start. */
int modules_load(idx_t *x);
/* The first chosen one that does not run, NULL for none; *instead: the last ones that worked run in its place */
const char *modules_missed(const char **why, int *instead);
int modules_run(void);                 /* 1: at least one runs */
/* 1: `rel` is a running module's, out: its file. "mods/<name>/...", or a file of the version that the module `core` brings anew
 * ("core/..."): the menu, the console, the hub and the whole core.display. The version's own of these, as far as it has them, are for
 * the base alone and the rescue menu; the link is always the version's */
int modules_path(const char *rel, char *out, size_t n);
int modules_report(void);              /* run/modules: what runs, and why another does not; run/modules.menu, .settings. -1: they cannot be found by others */
void modules_healthy(void);            /* the UI is healthy with them: this start is no failed one so far, and those before are forgotten */
void modules_lasted(void);             /* ... and stayed so: remembered as good, and all tries again */
void modules_did_not_last(void);       /* healthy, and then its UI ended again and again: a failed start all the same */
void modules_give_back(void);          /* the try, unless it was answered */
void modules_keep_count(void);         /* modules_give_back does nothing from here on */
int modules_again(void);               /* all tries from the beginning; -1 when that cannot be written */
int modules_alone(void);               /* the base alone from now on, until another set comes or modules_again; -1 as above */
#else
static inline int modules_taken(const idx_t *x) { (void)x; return 0; }
static inline void modules_look(const idx_t *x) { (void)x; }
static inline int modules_stored(void) { return 0; }
static inline int modules_failed(void) { return 0; }
static inline int modules_used_up(void) { return 0; }
static inline int modules_choose(int count) { (void)count; return 0; }
static inline int modules_load(idx_t *x) { (void)x; return 0; }
static inline const char *modules_missed(const char **why, int *instead) { *why = ""; *instead = 0; return NULL; }
static inline int modules_run(void) { return 0; }
static inline void modules_healthy(void) {}
static inline void modules_lasted(void) {}
static inline void modules_did_not_last(void) {}
static inline void modules_give_back(void) {}
static inline int modules_again(void) { return 0; }
static inline int modules_alone(void) { return 0; }
static inline int modules_path(const char *rel, char *out, size_t n) { (void)rel; (void)out; (void)n; return 0; }
#endif

#endif
