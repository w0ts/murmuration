// Mac: makes modules for /data out of the parts of a built package. modules.mts <whole or built .zip> <out folder> <id>[,<id>...] ...
// One argument, one set: <out>/<ids>/modules/<id>/v<version>-<id8>/ with its list, menu and settings, and <out>/<ids>/modules/set.
// A receiver's programs must know the base's mark `by_home`: without it they would start by themselves once Home is a module. A package
// from before that is refused; REHEARSAL=1 takes it, for made-up goggles only, where no program of ours runs.
// fpvOS can transmit and may not yet: a package in which its lock is open or not there is refused, with REHEARSAL=1 too. BENCH_TX=1 takes it, only
// for the package of part B of the heat bench (forks/fpvos/include/fpvos_tx_lock.h; the rule: host/cli/src/txlock.ts).
// `core`: the menu, the console, the hub and the whole core.display, which the base has not (host/cli/src/build.ts, NOT_IN_BASE); Home is
// opened through that menu and needs it. WHOLE_BASE=1: for a base that has them. Home API 1 is offered by `home` and needed by every other part (API.md). The services offer `guard`, which gives DJI its radio back: no receiver without it.
// Each module has its licence texts and SOURCE.txt in licences/<id>/ (texts.mts); those of Rust are once in `home`, which all others need. A
// package without them is refused, but for REHEARSAL=1.
// OLD=</whole/path/of/a/set>, the version before: a module in which nothing else changed keeps the SOURCE.txt it had there, and with it its
// name, so it is not sent again. It stays true: these bytes were built from that source. Not for modules that are given to others. SPDX-License-Identifier: AGPL-3.0-or-later
import { chmodSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { txRule } from "../forks/tinkerglass/host/cli/src/txlock.ts";
import { readBundle, sha256Hex, type Bundle } from "../forks/tinkerglass/host/core/src/bundle.ts";
import { dirName, preloadPath } from "../forks/tinkerglass/host/core/src/mod/manifest.ts";
import { menuText, settingsText } from "../forks/tinkerglass/host/core/src/plan.ts";
import { readWhole } from "../forks/tinkerglass/host/core/src/whole.ts";
import { lacking, moduleTexts, sumsOf, type Texts } from "./texts.mts";

/** Each receiver's programs that can start the radio (those with radio_obey.h). */
const OBEY: Record<string, string[]> = {
  analog: ["analog.so", "bin/analog_view"], fpvos: ["fpvos.so", "bin/channels", "bin/fpvos_view"],
};
const CORE = ["core.display", "core.menu", "core.settings", "core.hub"];
const MARK = "/vendor/tinkerglass/current/by_home";
const [zip, out, ...sets] = process.argv.slice(2);
if (!zip || !out || !sets.length) throw new Error("modules.mts <package.zip> <out folder> <id>[,<id>...] ...");
const bytes = new Uint8Array(readFileSync(zip)), utf8 = (s: string) => new TextEncoder().encode(s);
const { bundle, texts, sums }: { bundle: Bundle; texts: Texts; sums: Record<string, string> } = await readWhole(bytes).then((w) => ({ ...w, sums: sumsOf(w.texts, w.meta.exchanged) }), async () => ({ bundle: await readBundle(bytes, "local"), texts: {}, sums: {} }));

/** SOURCE.txt of the module in OLD, when that one's list differs from this one in nothing else and it says the same of where the source is; null: it is another module. */
function sourceBefore(id: string, list: string, now: Uint8Array): Uint8Array | null {
  const at = process.env.OLD && join(process.env.OLD, "modules"), dir = at && new RegExp(`^module ${id} (\\S+) `, "m").exec(readFileSync(join(at, "set"), "utf8"))?.[1];
  if (!at || !dir) return null;
  const source = `licences/${id}/SOURCE.txt`, rest = (text: string) => text.split("\n").filter((l) => !l.startsWith("id ") && !l.startsWith(`file ${source} `)).join("\n");
  const old = readFileSync(join(at, id, dir, "list"), "utf8"), first = (d: Uint8Array) => new TextDecoder().decode(d).split("\n")[0];
  if (!old.includes(`\nfile ${source} `) || rest(old) !== rest(list)) return null;
  const said = new Uint8Array(readFileSync(join(at, id, dir, source)));
  return first(said) === first(now) ? said : null;
}

/** Gives its line in the set. */
async function module(id: string, to: string): Promise<string> {
  const ids = id === "core" ? CORE : [id], folder = id === "core" ? "core/" : `mods/${id}/`;
  const parts = ids.map((i) => bundle.meta.mods.find((m) => m.manifest.id === i) ?? (() => { throw new Error(`${i} is not in ${zip}`); })());
  const inside = (path: string) => {
    if (!path.startsWith(folder)) throw new Error(`${path} is not in ${folder}`);
    return path.slice(folder.length);
  };
  const files = parts.flatMap((p) => p.files).map((f) => ({ path: inside(f.path), mode: f.mode, label: f.label as string, data: bundle.files.get(f.path)! }));
  if (OBEY[id] && !process.env.REHEARSAL) {
    const blind = OBEY[id].filter((path) => !files.some((f) => f.path === path && Buffer.from(f.data).includes(MARK)));
    if (blind.length) throw new Error(`${id} would start by itself: ${blind.join(", ")} does not know ${MARK}. Build the package from this tree`);
  }
  const why = txRule(files.map((f) => [`mods/${id}/${f.path}`, f.data] as const), console.log, { isBuild: true });
  if (why) throw new Error(why);
  const menu = menuText(parts), settings = settingsText(parts);
  if (menu) files.push({ path: "menu", mode: "0644", label: "file", data: utf8(menu) });
  if (settings.split("\n").length > 2) files.push({ path: "settings", mode: "0644", label: "file", data: utf8(settings) });
  const own = moduleTexts(texts, { id, version: parts[0].manifest.version, whole: bundle.meta.version, files: files.map((f) => f.path), sums, isWholeBase: !!process.env.WHOLE_BASE }), lacks = lacking(id, own);
  if (lacks.length && !process.env.REHEARSAL) throw new Error(`${id}: ${zip} has no text for ${lacks.join(", ")}. Give the whole package, made with texts`);
  for (const [path, data] of Object.entries(own)) files.push({ path, mode: "0644", label: "file", data });
  const listed = async () => {
    const lines = (await Promise.all(files.map(async (f) => `file ${f.path} ${f.mode} ${f.label} ${await sha256Hex(f.data)} ${f.data.length}`))).sort();
    // part of the name as well: the same files with other needs are another module
    const apis = ["needs start 1", ...(id === "core" ? ["offers core 1 1"] : id === "home" ? [...(process.env.WHOLE_BASE ? [] : ["needs core 1"]), "offers home 1 1"] : ["needs home 1"]),
      ...(id === "screencast" ? ["offers guard 1 1"] : OBEY[id] ? ["needs guard 1"] : [])];
    const { version } = parts[0].manifest, id8 = (await sha256Hex(utf8([...apis, ...lines].join("\n")))).slice(0, 8), dir = `v${version}-${id8}`;
    const list = ["tinkerglass-module 1", `version ${version}`, `id ${id8}`, `sdk ${bundle.meta.sdk}`, ...apis, ...lines,
      ...parts.filter((p) => p.manifest.build?.preload).map((p) => `preload ${inside(preloadPath(p.manifest.id))}`),
      ...parts.map((p) => `mod ${p.manifest.id} ${p.manifest.version} ${id === "core" ? "core" : "mod"}`), ...parts.map((p) => `dir ${dirName(p.manifest.id)}`)].join("\n") + "\n";
    return { dir, list };
  };
  let made = await listed();
  const source = files.find((f) => f.path === `licences/${id}/SOURCE.txt`), before = source && sourceBefore(id, made.list, source.data);
  if (before && source) { source.data = before; made = await listed(); }
  const { dir, list } = made;
  const at = join(to, "modules", id, dir);
  for (const f of files) {
    mkdirSync(dirname(join(at, f.path)), { recursive: true });
    writeFileSync(join(at, f.path), f.data);
    chmodSync(join(at, f.path), parseInt(f.mode, 8));
  }
  writeFileSync(join(at, "list"), list);
  console.log(`${id}\t${dir}\t${files.length} files\t${files.reduce((n, f) => n + f.data.length, 0)} bytes`);
  return `module ${id} ${dir} ${await sha256Hex(utf8(list))}`;
}

for (const set of sets) {
  const to = join(out, set.replaceAll(",", "+")), lines: string[] = [];
  for (const id of set.split(",")) lines.push(await module(id, to));
  writeFileSync(join(to, "modules/set"), ["tinkerglass-set 1", ...lines, "end"].join("\n") + "\n");
}
