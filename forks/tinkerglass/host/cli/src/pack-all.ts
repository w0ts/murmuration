// `tg dev pack-all`: builds the core and every part of os/package/parts.json into the one package (os/PACKAGE.md).
import { execFileSync } from "node:child_process";
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { readBundle, type Bundle } from "../../core/src/bundle.ts";
import { exchangePart, hasCutFixes, partsOf, readWhole, wholeForTry, writeWhole, type Whole } from "../../core/src/whole.ts";
import { packIcons } from "../../core/src/icon.ts";
import { makePlan } from "../../core/src/plan.ts";
import { checkTogether } from "../../core/src/together.ts";
import { localBuildRelease } from "../../core/src/mod/plan.ts";
import { writeModRelease } from "../../core/src/mod/release.ts";
import { build } from "./build.ts";
import { act, dev, int, ROOT } from "./registry.ts";
import { txRule } from "./txlock.ts";

interface Part { dir: string; id: string; make?: string; tryWithout?: string | string[] }
interface RawPart { dir: string; make?: string; try_without?: string | string[]; only_with?: string; unless?: string }
interface Parts { name: string; version: string; services: Part & { env: Record<string, string> }; parts: Part[] }
type Log = (s: string) => void;

const oneLine = (file: string, form: RegExp): string => {
  const text = readFileSync(file, "utf8").trim();
  if (!form.test(text)) throw new Error(`${file}: ${JSON.stringify(text)} is not possible`);
  return text;
};

/** What parts.json, NAME and VERSION say. `home`: the project's root. A part with `only_with` is left out unless `env` has that, and so is
 * a service that is named there: its word is empty then, as build.sh takes every other one as on. */
export function readParts(home: string, env: NodeJS.ProcessEnv = process.env): Parts {
  const at = join(home, "os/package"), raw = JSON.parse(readFileSync(join(at, "parts.json"), "utf8")) as {
    services: { dir: string; env?: Record<string, string>; only_with?: string[]; try_without?: string[] }; parts: RawPart[];
  };
  const part = (p: RawPart): Part => {
    const dir = join(home, p.dir), file = join(dir, "mod.json");
    if (!existsSync(file)) throw new Error(`parts.json: ${p.dir} has no mod.json`);
    return { dir, id: (JSON.parse(readFileSync(file, "utf8")) as { id: string }).id, ...(p.make ? { make: p.make } : {}), ...(p.try_without ? { tryWithout: p.try_without } : {}) };
  };
  const switched = Object.fromEntries((raw.services.only_with ?? []).map((word) => [word, env[word] === "1" ? "1" : ""]));
  const services = part({ dir: raw.services.dir, ...(raw.services.try_without ? { try_without: raw.services.try_without } : {}) }), parts = raw.parts.filter((p) => (!p.only_with || env[p.only_with] === "1") && !(p.unless && env[p.unless] === "0")).map(part);
  const ids = [services, ...parts].map((p) => p.id), twice = ids.find((id, i) => ids.indexOf(id) !== i);
  if (twice) throw new Error(`parts.json: ${twice} is there twice`);
  return {
    name: oneLine(join(at, "NAME"), /^[A-Za-z0-9][A-Za-z0-9 ._-]{0,39}$/),
    version: oneLine(join(at, "VERSION"), /^\d+\.\d+\.\d+(-[a-z0-9][a-z0-9.-]{0,23})?$/),
    services: { ...services, env: { ...raw.services.env, ...switched } }, parts,
  };
}

export const fileName = (name: string, version: string) => `${name.toLowerCase().replaceAll(/[ ._]+/g, "-")}-${version}.zip`;

/** The assets a try leaves out: those named in parts.json, or by the part's own list (.txt) or script (light.py), the one place for it.
 * A name with a ? behind it may be missing: it comes from another computer. */
export function triedWithout(part: Part, bundle: Bundle): string[] {
  if (!part.tryWithout) return [];
  if (Array.isArray(part.tryWithout)) return part.tryWithout.map((name) => ({ path: `mods/${part.id}/assets/${name.replace(/\?$/, "")}`, mayMiss: name.endsWith("?") }))
    .filter((x) => !x.mayMiss || bundle.files.has(x.path)).map((x) => x.path);
  const own = join(part.dir, part.tryWithout);
  if (own.endsWith(".txt"))
    return readFileSync(own, "utf8").split("\n").map((l) => l.trim()).filter((l) => l && !l.startsWith("#")).map((l) => `mods/${part.id}/${l}`);
  const ask = "import importlib.util as u,json,sys;s=u.spec_from_file_location('l',sys.argv[1]);m=u.module_from_spec(s);s.loader.exec_module(m);print(json.dumps([p for p in json.load(sys.stdin) if not m.stays(p)]))";
  const at = `mods/${part.id}/assets/`, all = [...bundle.files.keys()].filter((path) => path.startsWith(at));
  const out = JSON.parse(execFileSync("python3", ["-B", "-c", ask, own], { input: JSON.stringify(all), encoding: "utf8" })) as string[];
  if (!out.length) throw new Error(`${part.tryWithout} leaves nothing out of ${part.id}`);
  return out;
}

/** Into a folder of its own, with their mod.json: another build of the services may run at the same time. */
function buildServices(p: Parts, work: string, log: Log): string {
  const to = join(work, "services");
  mkdirSync(to);
  copyFileSync(join(p.services.dir, "mod.json"), join(to, "mod.json"));
  log(`services: ${Object.entries(p.services.env).map(([k, v]) => `${k}=${v}`).join(" ")}`);
  execFileSync("sh", [join(p.services.dir, "build.sh")], { env: { ...process.env, ...p.services.env, OUT: join(to, "out") }, stdio: ["ignore", "ignore", "inherit"] });
  return to;
}

/** The folder to build a part from: its own, or a copy with the assets that are made and not kept. */
async function folderOf(part: Part, work: string, log: Log): Promise<string> {
  if (!part.make) return part.dir;
  const to = join(work, part.id);
  cpSync(part.dir, to, { recursive: true });
  const { default: make } = await import(pathToFileURL(join(part.dir, part.make)).href) as { default: (dir: string) => Record<string, Uint8Array> };
  const made = Object.entries(make(part.dir));
  for (const [name, data] of made) writeFileSync(join(to, "assets", name), data);
  log(`${part.id}: ${made.length} assets made`);
  return to;
}

function textsIn(folder: string, at = folder): Record<string, Uint8Array> {
  return Object.assign({}, ...readdirSync(at).map((name) => {
    const file = join(at, name);
    return statSync(file).isDirectory() ? textsIn(folder, file) : { [`licences/${relative(folder, file)}`]: new Uint8Array(readFileSync(file)) };
  })) as Record<string, Uint8Array>;
}

/** Every text, or no file: texts.py ends with an error when one is missing. */
function licences(home: string, work: string): Record<string, Uint8Array> {
  const to = join(work, "licences");
  execFileSync("python3", ["-B", join(home, "tools/onepackage/texts.py"), to], { stdio: ["ignore", "inherit", "inherit"] });
  return textsIn(to);
}

/** What may not be on the goggles, or not together, does not become a package. */
function checkParts(files: Bundle["files"], log: Log): void {
  checkTogether(files);
  const why = txRule(files, log, { isBuild: true });
  if (why) throw new Error(why);
}

const buildParts = async (dirs: string[], version: string, work: string, { jobs, log }: PackOpts): Promise<Bundle> => {
  const out = join(work, "build"), r = await build(ROOT, { parts: dirs, bare: true, version, out, jobs, log });
  for (const w of r.warnings) log(`warning: ${w}`);
  return readBundle(new Uint8Array(readFileSync(resolve(ROOT, r.zip))), "local");
};

export interface PackOpts { home: string; out: string; only?: string; from?: string; builtServices?: boolean; jobs?: number; log: Log }

async function packWhole(o: PackOpts, p: Parts, work: string): Promise<Whole> {
  const services = o.builtServices ? p.services.dir : buildServices(p, work, o.log);
  const all = [p.services, ...p.parts], bundle = await packIcons(await buildParts([services, ...await Promise.all(p.parts.map((x) => folderOf(x, work, o.log)))], p.version, work, o));
  checkParts(bundle.files, o.log);
  return { bundle, texts: licences(o.home, work),
    meta: { schema: 1, name: p.name, version: p.version, exchanged: [], try_without: all.flatMap((x) => triedWithout(x, bundle)) } };
}

async function packOne(o: PackOpts, p: Parts, work: string): Promise<Whole> {
  const part = [p.services, ...p.parts].find((x) => x.id === o.only);
  if (!part || !o.from) throw new Error(`${o.only} is not in parts.json`);
  const before = await readWhole(new Uint8Array(readFileSync(o.from)));
  const dir = part.id === p.services.id && !o.builtServices ? buildServices(p, work, o.log) : await folderOf(part, work, o.log);
  const fresh = await packIcons(await buildParts([dir], before.meta.version, work, o));
  const after = await exchangePart(before, fresh, part.id, triedWithout(part, fresh));
  checkParts(after.bundle.files, o.log);
  return after;
}

/** Builds in a folder of its own, reads the file again as the installer will, and only then gives it its place. */
export async function packAll(o: PackOpts): Promise<{ file: string; whole: Whole }> {
  const p = readParts(o.home);
  mkdirSync(o.out, { recursive: true });
  const work = mkdtempSync(join(o.out, "pack-"));
  try {
    const zip = writeWhole(o.only ? await packOne(o, p, work) : await packWhole(o, p, work));
    const whole = await readWhole(zip), name = fileName(p.name, whole.meta.version), made = join(work, name), file = join(o.out, name);
    await wholeForTry(whole); // each part's own list is read for that: one that is not true ends here, not at the goggles
    writeFileSync(made, zip);
    // says what is missing, and then there is no file
    execFileSync("python3", ["-B", join(o.home, "tools/licences.py"), made], { stdio: ["ignore", "inherit", "inherit"] });
    renameSync(made, file);
    return { file, whole };
  } finally { rmSync(work, { recursive: true, force: true }); }
}

/** Some parts as packages of their own, all from the same sources: `<id>.zip` each, the services as services.zip. */
export async function packParts(o: PackOpts, ids: string[]): Promise<string[]> {
  const p = readParts(o.home), all = [p.services, ...p.parts];
  const wanted = ids.map((id) => { const x = all.find((y) => y.id === id || y === p.services && id === "services"); if (!x) throw new Error(`${id} is not in parts.json`); return x; });
  mkdirSync(o.out, { recursive: true });
  const work = mkdtempSync(join(o.out, "pack-"));
  try {
    const dirs = await Promise.all(wanted.map((x) => (x === p.services ? buildServices(p, work, o.log) : folderOf(x, work, o.log))));
    const bundle = await buildParts(dirs, p.version, work, o);
    checkParts(bundle.files, o.log);
    const made = await Promise.all(partsOf(bundle).map(async (m) => {
      const { mod } = await localBuildRelease(bundle, m), id = m.manifest.id;
      return { file: join(o.out, `${id === p.services.id ? "services" : id}.zip`), zip: writeModRelease(mod.meta, mod.files, mod.panel, mod.images) };
    }));
    for (const { file, zip } of made) writeFileSync(file, zip);     // none before all are good
    return made.map(({ file }) => file);
  } finally { rmSync(work, { recursive: true, force: true }); }
}

dev.command("pack-parts").description("build some parts of os/package/parts.json as packages of their own, from the same sources")
  .argument("<ids...>", "services, pcdisplay, …")
  .requiredOption("--out <dir>", "write them here")
  .option("--jobs <n>", "compilers at a time (default: as many as this computer has cores)", int(1))
  .action(act<{ out: string; jobs?: number }>(async ({ args: ids, opts, out, json }) => {
    const files = await packParts({ home: resolve(ROOT, "../.."), out: resolve(opts.out), jobs: opts.jobs, log: json ? () => {} : (s) => out(s) }, ids);
    out(files.join("\n"), { ok: true, files });
  }));

dev.command("pack-all").description("build the core and every part of os/package/parts.json into the one package, for tg update")
  .option("--out <dir>", "write it here (default: out/whole)")
  .option("--only <id>", "build only this part and put it into the package of --from")
  .option("--from <file>", "the package that gets the part of --only")
  .option("--jobs <n>", "compilers at a time (default: as many as this computer has cores)", int(1))
  .option("--built-services", "take the services as they are in os/package/out")
  .action(act<{ out?: string; only?: string; from?: string; builtServices?: boolean; jobs?: number }>(async ({ opts, out, json }) => {
    if (!opts.only !== !opts.from) throw new Error("--only and --from belong together");
    const home = resolve(ROOT, "../..");
    const { file, whole } = await packAll({ home, out: resolve(opts.out ?? join(ROOT, "out/whole")), only: opts.only, from: opts.from,
      builtServices: opts.builtServices, jobs: opts.jobs, log: json ? () => {} : (s) => out(s) });
    const ids = partsOf(whole.bundle).map((m) => m.manifest.id), plan = await makePlan(whole.bundle, { mods: ids, bootStart: false }, null);
    const bytes = plan.files.reduce((sum, f) => sum + f.data.length, 0), cuts = hasCutFixes(whole.bundle);
    out([`${file}: ${whole.meta.name} ${whole.meta.version}, ${ids.length} parts, ${bytes} bytes on the goggles, ${Object.keys(whole.texts).length} licence texts`,
      ...(cuts ? [] : ["note: only for a try from memory: this tree's tgd lacks the power cut fixes (tgd-1-cuts.patch)"])].join("\n"),
    { ok: true, file, version: whole.meta.version, parts: ids, bytes, cutFixes: cuts });
  }));
