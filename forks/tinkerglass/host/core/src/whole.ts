// The one package: everything that goes onto the goggles in one bundle with one version (os/PACKAGE.md). Beside the
// bundle's own files it has whole.json (what follows) and licences/, which stay on this side.
import { strFromU8, strToU8, unzipSync, zipSync } from "fflate";
import { readBundle, sha256Hex, writeBundle, type Bundle, type BundleMod } from "./bundle.ts";
import { device } from "./contract.ts";
import { composeLocalMods, readLocalModRelease } from "./mod/compose.ts";
import { isCore } from "./mod/manifest.ts";
import { localBuildRelease, localPlatformBundle } from "./mod/plan.ts";
import { writeModRelease } from "./mod/release.ts";
import { crc32 } from "./png.ts";

const META = "whole.json";
const TEXTS = "licences/";
const MTIME = new Date("2026-01-01T00:00:00Z");
/** What only a tgd says that has all of an update on the disk before it switches to it (tgd install.c, on_disk). */
const CUT_FIXES = "cannot sync /vendor (";

export interface WholeMeta {
  schema: 1;
  /** the product, as a person reads it */
  name: string;
  version: string;
  /** what a try from memory leaves out, for its size limit: paths of the bundle */
  try_without: string[];
  /** parts exchanged since the whole was built: such a file was never tested as one */
  exchanged: string[];
}

export interface Whole {
  meta: WholeMeta;
  bundle: Bundle;
  /** licence texts by file name, `licences/…` */
  texts: Record<string, Uint8Array>;
}

export const partsOf = (bundle: Bundle) => bundle.meta.mods.filter((m) => !isCore(m.manifest.id));

const strings = (v: unknown): v is string[] => Array.isArray(v) && v.every((s) => typeof s === "string");

function parseMeta(data: Uint8Array): WholeMeta {
  const m = JSON.parse(strFromU8(data)) as Partial<WholeMeta> | null;
  if (m?.schema !== 1 || typeof m.name !== "string" || !m.name.trim() || typeof m.version !== "string" || !strings(m.try_without) || !strings(m.exchanged))
    throw new Error(`invalid ${META}`);
  return { schema: 1, name: m.name, version: m.version, try_without: m.try_without, exchanged: m.exchanged };
}

function check({ meta, bundle, texts }: Whole): void {
  if (meta.version !== bundle.meta.version) throw new Error(`${META} says ${meta.version}, the files are ${bundle.meta.version}`);
  if (!partsOf(bundle).length) throw new Error("only the core is in this file, none of the parts");
  if (!Object.keys(texts).length) throw new Error("no licence texts in this file");
  const missing = meta.try_without.find((path) => !bundle.files.has(path));
  if (missing) throw new Error(`${META} names ${missing}, which is not there`);
}

/** The sum over the whole file, as the zip's own comment: the hashes inside do not cover names, texts and settings. It finds
 *  damage, not somebody's change. */
const SUM_BYTES = "crc32=01234567".length;
const DAMAGED = "this file is damaged, or was changed after tg dev pack-all made it: get it again";
const sumOf = (zip: Uint8Array) => `crc32=${crc32(zip.subarray(0, zip.length - SUM_BYTES)).toString(16).padStart(8, "0")}`;

function withSum(zip: Uint8Array): Uint8Array {
  const out = new Uint8Array(zip.length + SUM_BYTES);
  out.set(zip);
  new DataView(out.buffer).setUint16(zip.length - 2, SUM_BYTES, true);     // the length of the comment ends a zip without one
  out.set(strToU8(sumOf(out)), zip.length);
  return out;
}

/** Reads and checks the file. Anything else than the one package is refused: `tg update` removes what is not in it. */
export async function readWhole(zip: Uint8Array): Promise<Whole> {
  // the sum first: nothing of a damaged file is looked at any closer
  const isWhole = zip.length > SUM_BYTES && strFromU8(zip.subarray(-SUM_BYTES), true) === sumOf(zip);
  if (!isWhole && /^crc32=/.test(strFromU8(zip.subarray(-SUM_BYTES), true))) throw new Error(DAMAGED);
  const bundle = await readBundle(zip, "local");
  const beside = unzipSync(zip, { filter: (f) => f.name === META || f.name.startsWith(TEXTS) && !f.name.endsWith("/") });
  const { [META]: meta, ...texts } = beside;
  if (!meta) throw new Error("this is a single package, not the one with everything (tg dev pack-all makes that)");
  if (!isWhole) throw new Error(DAMAGED);
  const whole = { meta: parseMeta(meta), bundle, texts };
  check(whole);
  return whole;
}

export function writeWhole(whole: Whole): Uint8Array {
  check(whole);
  const inner = unzipSync(writeBundle(whole.bundle.meta, whole.bundle.files));
  return withSum(zipSync({ ...inner, [META]: strToU8(JSON.stringify(whole.meta, null, 2) + "\n"), ...whole.texts }, { level: 9, mtime: MTIME }));
}

/** Is an update safe when the power goes in the middle of it? The tgd in the file does the writing. */
export function hasCutFixes(bundle: Bundle): boolean {
  const tgd = bundle.files.get(device.files.tgd);
  return !!tgd && new TextDecoder("latin1").decode(tgd).includes(CUT_FIXES);
}

/** A part with its files changed (null: left out). The list it has of its own (release.json) is written again with them: with the old one it
 *  would be refused as damaged. */
export async function partAgain(bundle: Bundle, part: BundleMod, change: (path: string, data: Uint8Array) => Uint8Array | null): Promise<{ part: BundleMod; files: Map<string, Uint8Array> }> {
  const { mod } = await localBuildRelease(bundle, part);
  const files = new Map([...mod.files].flatMap(([path, was]): [string, Uint8Array][] => { const data = change(path, was); return data ? [[path, data]] : []; }));
  const list = await Promise.all(mod.meta.files.filter((f) => files.has(f.path)).map(async (f) => {
    const data = files.get(f.path)!;
    return { ...f, size: data.length, sha256: await sha256Hex(data) };
  }));
  const release = await readLocalModRelease(writeModRelease({ ...mod.meta, files: list }, files, mod.panel, mod.images));
  const one = await composeLocalMods(localPlatformBundle(bundle), [release]), made = one.meta.mods[one.meta.mods.length - 1];
  return { part: made, files: new Map(made.files.map((f) => [f.path, one.files.get(f.path)!])) };
}

/** For a try from memory: the same version and the same files, without those that are marked. Only the lists of the parts
 *  they were in are written again. */
export async function wholeForTry({ meta, bundle }: Whole): Promise<Bundle> {
  const without = new Set(meta.try_without);
  const files = new Map(bundle.files), mods = [...bundle.meta.mods];
  for (const [at, part] of mods.entries()) {
    if (!part.files.some((f) => without.has(f.path))) continue;
    const again = await partAgain(bundle, part, (path, data) => without.has(path) ? null : data);
    mods[at] = again.part;
    for (const f of part.files) files.delete(f.path);
    for (const [path, data] of again.files) files.set(path, data);
  }
  return { ...bundle, files, meta: { ...bundle.meta, mods } };
}

/** `0.6.0-dev` with another Analog is `0.6.0-dev.analog`, `0.6.0` is `0.6.0-dev.analog` too: never taken for what was tested. */
export function exchangedVersion(version: string, id: string): string {
  const mark = id.replaceAll("_", "-");
  const [, dev] = version.split("-dev");
  if (dev?.split(".").includes(mark)) return version;
  const next = dev === undefined ? `${version}-dev.${mark}` : `${version}.${mark}`;
  if (next.length > 48) throw new Error(`${next} is too long a version: build the whole anew`);
  return next;
}

/** One part anew, everything else byte for byte as it is, also its place: the order of the menu's rows comes from it. */
export async function exchangePart(whole: Whole, from: Bundle, id: string, tryWithout: string[]): Promise<Whole> {
  const fresh = partsOf(from).find((m) => m.manifest.id === id);
  const old = whole.bundle.meta.mods.find((m) => m.manifest.id === id);
  if (!fresh || !old || isCore(id)) throw new Error(`${id} is not a part of ${whole.meta.version}`);
  if (from.meta.sdk !== whole.bundle.meta.sdk) throw new Error(`${id} was built for another tinkerglass (SDK ${from.meta.sdk}): build the whole anew`);
  const gone = new Set(old.files.map((f) => f.path));
  const files = new Map([...whole.bundle.files].filter(([path]) => !gone.has(path)));
  for (const f of fresh.files) files.set(f.path, from.files.get(f.path)!);
  const version = exchangedVersion(whole.meta.version, id);
  return {
    texts: whole.texts,
    meta: { ...whole.meta, version, exchanged: [...new Set([...whole.meta.exchanged, id])],
      try_without: [...whole.meta.try_without.filter((path) => !gone.has(path)), ...tryWithout] },
    bundle: { ...whole.bundle, files, meta: { ...whole.bundle.meta, version, mods: whole.bundle.meta.mods.map((m) => m === old ? fresh : m) } },
  };
}
