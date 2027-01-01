// fpvOS can transmit and may not yet (forks/fpvos/include/fpvos_tx_lock.h). Its two programs that could say in the built file whether the lock
// is closed. The one rule for all ways out of the build and to the goggles: every plan of an install (plan.ts), pack-all, base/modules.mts.
const MOD = "mods/fpvos/", PROGRAMS = ["bin/fpvos_view", "assets/fpvos_l1c_standalone.bin"];
const CLOSED = "fpvos-tx-lock 1 closed", OTHER = /fpvos-tx-lock (?!1 closed)/;

type Files = Iterable<readonly [path: string, data: Uint8Array]>;

/** The files, by their path in a package (mods/<id>/...), with which fpvOS could transmit: one of its programs that is not there or does not
 *  say "closed", under another plugin's name too, and any file that says something else, also beside "closed". */
export function openLock(files: Files): string[] {
  const all = new Map(files), its = [...all.keys()].some((p) => p.startsWith(MOD)) ? PROGRAMS.map((p) => MOD + p) : [];
  const said = (path: string) => new TextDecoder("latin1").decode(all.get(path) ?? new Uint8Array());
  return [...new Set([...its, ...all.keys()])].filter((path) => {
    const text = said(path), isProgram = PROGRAMS.some((p) => path.endsWith(`/${p}`));
    return (isProgram && !text.includes(CLOSED)) || OTHER.test(text);
  });
}

/** Why these files go no further; null: they may. BENCH_TX=1 lets an open lock pass, for part B of the heat bench only, and `say` tells it.
 *  A build with that word and a closed lock ends: the word was left set, and the next open lock would pass unseen. */
export function txRule(files: Files, say: (s: string) => void, o: { env?: { BENCH_TX?: string }; isBuild?: boolean } = {}): string | null {
  const all = [...files], open = openLock(all), isBench = (o.env ?? (typeof process !== "undefined" ? process.env : {})).BENCH_TX === "1";
  if (!open.length) return o.isBuild && isBench && all.some(([p]) => p.startsWith(MOD)) ? "BENCH_TX=1 is set, but the lock of fpvOS is closed: unset BENCH_TX" : null;
  const what = open.map((p) => p.replace(MOD, "")).join(", ");
  if (!isBench) return `fpvos could transmit: ${what} without "${CLOSED}" or with more than that. Only for part B of the heat bench: BENCH_TX=1`;
  say(`fpvos\tCAN TRANSMIT (${what}): only for part B of the heat bench`);
  return null;
}

/** /vendor stays over off and on, and nothing of the heat bench goes there: BENCH_TX=1 opens memory and the modules in /data only. */
export function neverInVendor(files: Iterable<{ path: string; data: Uint8Array }>): void {
  const open = openLock([...files].map((f) => [f.path, f.data] as const));
  if (open.length) throw new Error(`fpvos could transmit (${open.join(", ")}): it never goes into /vendor, with BENCH_TX=1 neither`);
}
