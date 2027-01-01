// The licence texts of a module and of the base, out of those of the whole package, and where the source is.    SPDX-License-Identifier: AGPL-3.0-or-later
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { gzipSync } from "node:zlib";

export type Texts = Record<string, Uint8Array>;
/** A sum for each source folder, from tools/source_sums.py. */
export type Sums = Record<string, string>;
export interface Plan { repository: string; version_file: string; with: string[]; folders: Record<string, string[]>; not_public: Record<string, string[]>; left_out: string[] }
export const PUBLIC = JSON.parse(readFileSync(new URL("public.json", import.meta.url), "utf8")) as Plan;
/** How SOURCE.txt begins. */
export const KEPT = "NOT TO BE PASSED ON", SOURCE = "Source:";
export const BASE_SOURCE = "licences/base/SOURCE.txt";
const RUST = "licences/rust/", CRATES = "rust-crates.txt", LIBRARY = "COPYRIGHT-library.html", SUMS = "licences/source-sums.json";
const TG = "licences/tinkerglass/";
/** Where the whole package has a module's texts, when not under its id. pcdisplay is a plugin of tinkerglass itself, under its two. */
const FROM: Record<string, string[]> = { core: [TG], screencast: ["licences/services/"], pcdisplay: [`${TG}LICENSE`, `${TG}NOTICE`] };
const utf8 = (s: string) => new TextEncoder().encode(s);

/** A folder (its name ends with /) or one text, under another folder. */
function taken(texts: Texts, from: string, to: string): Texts {
  const cut = from.lastIndexOf("/") + 1, isIt = (path: string) => (from.endsWith("/") ? path.startsWith(from) : path === from);
  return Object.fromEntries(Object.entries(texts).filter(([path]) => isIt(path)).map(([path, data]) => [to + path.slice(cut), data]));
}
const merged = (all: Texts[]): Texts => Object.assign({}, ...all) as Texts;
/** The two large ones are packed: the start program reads every file of a module at each start. */
const packed = (texts: Texts): Texts => Object.fromEntries(Object.entries(texts).map(([path, data]) => (path.endsWith(CRATES) || path.endsWith(LIBRARY) ? [`${path}.gz`, new Uint8Array(gzipSync(data, { level: 9 }))] : [path, data])));

/** Has every line of this module public source? files: those of the module, by their path in it. */
export const isPublic = (id: string, files: string[], plan = PUBLIC) => id in plan.folders && !(plan.not_public[id] ?? []).some((f) => files.includes(f));
export const foldersOf = (id: string, plan = PUBLIC) => [...plan.folders[id], ...plan.with];

/** Of this tree as it is now. */
export function sumsNow(tree: string): Sums {
  const r = spawnSync("python3", ["-B", join(tree, "tools/source_sums.py"), tree], { encoding: "utf8" });
  if (r.status !== 0) throw new Error(`source_sums.py: ${r.stderr || String(r.error ?? "")}`);
  return JSON.parse(r.stdout) as Sums;
}
/** Of the source that the whole package was built from; none when a part of it was exchanged since. */
export const sumsOf = (texts: Texts, exchanged: string[]): Sums => (texts[SUMS] && !exchanged.length ? JSON.parse(new TextDecoder().decode(texts[SUMS])) as Sums : {});

export interface Made { id: string; version: string; whole: string; files: string[]; sums: Sums }
export function sourceText(m: Made): string {
  if (!isPublic(m.id, m.files)) return `${KEPT}: the source of this module (${m.id} ${m.version}) is not public.\n`;
  const sums = foldersOf(m.id).map((f) => `Sum of ${f}: ${m.sums[f] ?? "not known"}\n`);
  return `${SOURCE} ${PUBLIC.repository}\nVersion: ${m.whole} (in ${PUBLIC.version_file} there)\nThis module: ${m.id} ${m.version}\n${sums.join("")}`;
}
export function readSource(text: string): { isKept: boolean; isWhole: boolean; version: string; sums: Sums } {
  return { isKept: text.startsWith(KEPT), isWhole: text.startsWith(SOURCE), version: /^Version: (\S+)/m.exec(text)?.[1] ?? "",
    sums: Object.fromEntries([...text.matchAll(/^Sum of (\S+): ([0-9a-f]{64})$/gm)].map((m) => [m[1], m[2]])) };
}

/** By their path in the module. */
export function moduleTexts(texts: Texts, m: Made & { isWholeBase: boolean }): Texts {
  const own = `licences/${m.id}/`, isHome = m.id === "home";
  return merged([
    ...(FROM[m.id] ?? [own]).map((from) => taken(texts, from, own)),
    taken(texts, `${TG}NOTICE`, TG),
    ...(isHome ? [packed(merged([taken(texts, `licences/${CRATES}`, RUST), taken(texts, "licences/rust-library/", RUST)]))] : []),
    // the base with the menu in it has no module `core`
    ...(isHome && m.isWholeBase ? [taken(texts, TG, "licences/core/")] : []),
    ...(m.id === "screencast" ? [{ [`${own}RUST.txt`]: utf8(`The licence texts of the Rust crates in here and of Rust's library are in the module home, in ${RUST}\n`) }] : []),
    { [`${own}SOURCE.txt`]: utf8(sourceText(m)) },
  ]);
}
/** What a module's texts lack. */
export const lacking = (id: string, there: Texts) =>
  [`licences/${id}/LICENSE`, `licences/${id}/NOTICE`, `${TG}NOTICE`, ...(id === "home" ? [`${RUST}${CRATES}.gz`, `${RUST}${LIBRARY}.gz`] : [])].filter((path) => !there[path]);

/** Beside the base's files in its zip: tinkerglass's, and those of our core. */
export function baseTexts(texts: Texts): Texts {
  const out = merged([taken(texts, TG, TG), taken(texts, "licences/services/LICENSE", "licences/core/"), taken(texts, "licences/services/core/", "licences/core/")]);
  const lacks = [`${TG}LICENSE`, `${TG}NOTICE`, "licences/core/LICENSE", "licences/core/NOTICE"].filter((path) => !out[path]);
  if (lacks.length) throw new Error(`the whole package has no text for ${lacks.join(", ")}`);
  return out;
}
