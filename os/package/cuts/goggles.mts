// Made-up goggles with the real files of a package on them. The programs that would run are this computer's: tgd from the
// source, DJI's screen, the link, the hub and the rescue menu as small scripts. Everything else is byte for byte the package's.
import { execFileSync, spawn, spawnSync } from "node:child_process";
import * as fs from "node:fs";
import { dirname, join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { FAKE_HUB, FAKE_LINK, FAKE_RESCUE, fakeEnv, makeFakeRoot } from "../../../forks/tinkerglass/device/runtime/tgd/test/hostbuild.ts";
import { readBundle, sha256Hex, type Bundle } from "../../../forks/tinkerglass/host/core/src/bundle.ts";
import { device } from "../../../forks/tinkerglass/host/core/src/contract.ts";
import { makePlan, type Plan } from "../../../forks/tinkerglass/host/core/src/plan.ts";
import { partsOf, readWhole, type Whole } from "../../../forks/tinkerglass/host/core/src/whole.ts";
import { leftovers, reap } from "../../../forks/tinkerglass/host/leftovers.ts";
import { sha } from "./states.mts";

export const VENDOR = "vendor/tinkerglass", STATE = "data/tinkerglass/state", STAGE = "/data/tinkerglass/stage";
const CACHE = "cache/upgrade_test", FIRMWARE = "01.00.1600", PLATFORM = "zv902";
const text = (s: string) => new TextEncoder().encode(s);
export const read = (p: string) => { try { return fs.readFileSync(p, "utf8"); } catch { return ""; } };
export const current = (d: string) => { try { return fs.readlinkSync(join(d, VENDOR, "current")); } catch { return ""; } };
export const receipt = (d: string) => read(join(d, STATE, "install_id")).split(" ")[1];
export function copyAll(a: string, b: string): void { fs.rmSync(b, { recursive: true, force: true }); execFileSync("cp", ["-a", a, b]); }

/** One version as it is installed: its tgd as a program of this computer, and what the computer sends. */
export interface Version { name: string; tgd: string; plan: Plan }

async function ownPrograms(bundle: Bundle, tgd: string, link?: string): Promise<Bundle> {
  const own = new Map<string, Uint8Array>([[device.files.tgd, new Uint8Array(fs.readFileSync(tgd))], [device.files.link, link ? new Uint8Array(fs.readFileSync(link)) : text(FAKE_LINK)],
    [device.files.rescue, text(FAKE_RESCUE)]]);
  for (const path of bundle.files.keys()) if (path.endsWith("/tinkerglass_hub")) own.set(path, text(FAKE_HUB));
  const put = async <T extends { path: string; sha256: string; size: number }>(e: T): Promise<T> => {
    const data = own.get(e.path);
    return data ? { ...e, sha256: await sha256Hex(data), size: data.length } : e;
  };
  const files = new Map([...bundle.files].map(([p, d]): [string, Uint8Array] => [p, own.get(p) ?? d]));
  const mods = await Promise.all(bundle.meta.mods.map(async (m) => ({ ...m, files: await Promise.all(m.files.map(put)) })));
  return { ...bundle, files, meta: { ...bundle.meta, runtime: { files: await Promise.all(bundle.meta.runtime.files.map(put)) }, mods } };
}

const without = (bundle: Bundle, version: string, gone: string[]): Bundle => ({ ...bundle, meta: { ...bundle.meta, version, mods: bundle.meta.mods.filter((m) => !gone.includes(m.manifest.id)) } });
async function version(name: string, bundle: Bundle, tgd: string): Promise<Version> {
  const plan = await makePlan(bundle, { mods: partsOf(bundle).map((m) => m.manifest.id), bootStart: true }, FIRMWARE, PLATFORM);
  return { name, tgd, plan };
}

/** The base for modules, from its own package (tg dev build --base). */
export const baseBundle = async (zip: string, tgd: string, link?: string): Promise<Bundle> => ownPrograms(await readBundle(new Uint8Array(fs.readFileSync(zip)), "local"), tgd, link);
export const baseVersion = async (zip: string, tgd: string): Promise<Version> => version("the base", await baseBundle(zip, tgd), tgd);
/** The two earlier versions alone. */
export async function earlier(zip: string, tgd: string): Promise<{ older: Version; old: Version }> {
  const old = await ownPrograms(await readBundle(new Uint8Array(fs.readFileSync(zip)), "local"), tgd);
  // they are from before the lock of fpvOS, which a plan now asks for (host/core/src/txlock.ts): on made-up goggles they are what is there already
  const was = process.env.BENCH_TX;
  process.env.BENCH_TX = "1";
  try {
    return { older: await version("0.4.0", without(old, "0.4.0", ["pcdisplay", "sounds"]), tgd), old: await version("0.5.0", without(old, "0.5.0", []), tgd) };
  } finally { if (was === undefined) delete process.env.BENCH_TX; else process.env.BENCH_TX = was; }
}

export interface Files { older: Version; old: Version; whole: Version; next: Version; wholes: Whole[] }
/** Two earlier versions of ten and more packages, the whole file, and the whole after it, without its wide camera view. */
export async function versions(o: { old: string; whole: string; tgdOld: string; tgdNew: string; link?: string }): Promise<Files> {
  const { older, old } = await earlier(o.old, o.tgdOld);
  const w = await readWhole(new Uint8Array(fs.readFileSync(o.whole))), bundle = await ownPrograms(w.bundle, o.tgdNew, o.link);
  const next = without(bundle, "0.6.1-dev", ["realview_wide"]);
  const files = new Map([...next.files].filter(([p]) => !p.startsWith("mods/realview_wide/")));
  return { older, old, whole: await version("the whole", bundle, o.tgdNew), next: await version("the next whole", next, o.tgdNew),
    wholes: [{ ...w, bundle }, { ...w, bundle: { ...next, files }, meta: { ...w.meta, version: "0.6.1-dev" } }] };
}

export function stage(d: string, v: Version, change: (path: string, data: Uint8Array) => Uint8Array | null = (_, x) => x): string {
  const at = join(d, STAGE);
  fs.rmSync(at, { recursive: true, force: true });
  fs.mkdirSync(at, { recursive: true });
  for (const f of v.plan.files) {
    const p = join(at, "files", f.path), data = change(f.path, f.data);
    if (!data) continue;
    fs.mkdirSync(dirname(p), { recursive: true });
    fs.writeFileSync(p, data);
    fs.chmodSync(p, parseInt(f.entry.mode, 8));
  }
  const index = change("index", text(v.plan.index));
  if (index) fs.writeFileSync(join(at, "index"), index);
  return STAGE;
}

export const env = (d: string, more: NodeJS.ProcessEnv = {}): NodeJS.ProcessEnv => ({ ...fakeEnv(d), TG_TEST_HEALTH_MS: "300", TG_TEST_BYPASS_MS: "50", ...more });
export interface Said { code: number | null; line: string }
export function run(d: string, v: Version, args: string[], more: NodeJS.ProcessEnv = {}): Said {
  const p = spawnSync(v.tgd, args, { env: env(d, more), encoding: "utf8", timeout: 120000 });
  return { code: p.status, line: (p.stdout ?? "").trim().split("\n").pop() ?? "" };
}
export function must(r: Said, what: string): void { if (r.code !== 0) throw new Error(`${what}: ${r.code} ${r.line}`); }

const isHealthy = (d: string) => read(join(d, "data/tinkerglass/run/session")).includes("healthy=1");
/** A session of the installed version; the answer ends it. */
export async function session(d: string, v: Version): Promise<() => Promise<void>> {
  fs.writeFileSync(join(d, STATE, "usb_mode"), "off\n");
  const c = spawn(v.tgd, ["start"], { env: env(d), stdio: "ignore" });
  for (let i = 0; i < 400 && !isHealthy(d); i++) await sleep(50);
  if (!isHealthy(d)) throw new Error("no healthy session");
  return async () => { run(d, v, ["stop"]); for (let i = 0; i < 200 && c.exitCode === null; i++) await sleep(50); };
}
export async function installed(d: string, v: Version): Promise<void> {
  must(run(d, v, ["commit", stage(d, v)]), `install ${v.name}`);
  const stop = await session(d, v);
  must(run(d, v, ["settle", v.plan.dir, receipt(d), "arm"]), `settle ${v.name}`);
  await stop();
}
export function fresh(d: string): void { fs.rmSync(d, { recursive: true, force: true }); fs.mkdirSync(d, { recursive: true }); makeFakeRoot(d); fs.mkdirSync(join(d, "cache"), { recursive: true }); }

/** Is what `current` names there with each file as it was sent? A made-up screen would not notice a cut one. */
export function damage(d: string, known: Version[]): string {
  const dir = current(d), v = known.find((x) => x.plan.dir === dir);
  if (!v) return dir ? `current names ${dir}` : "";
  const bad = v.plan.files.find((f) => { try { return sha(fs.readFileSync(join(d, VENDOR, dir, f.path))) !== f.entry.sha256; } catch { return true; } });
  return bad ? `${bad.path} is damaged` : "";
}

/** DJI's upgrade_test reads its two files and deletes them; is a command of ours in them? */
function trigger(d: string): boolean {
  const block = join(d, CACHE, "UP_INFO_BLK_UP_TEST_SAVED_CMD"), info = join(d, CACHE, "upgrade_info");
  const command = read(block), tags = read(info), size = /^upgrade_tag:[^\n]*\nvalue:0x([0-9a-f]+)/m.exec(tags);
  fs.rmSync(block, { force: true });
  if (size) fs.writeFileSync(info, tags.replace(size[0] + "\n", ""));
  return !!size && parseInt(size[1], 16) === command.length && command.includes("boot.rc");
}

/** Switched on: what is on the screen then? `back`: Back tapped until DJI's screen is there. `more`: for tgd (a full disk). */
export async function powerOn(d: string, known: Version[], back = false, more: NodeJS.ProcessEnv = {}): Promise<string> {
  const clean = join(d, "clean-props");
  if (!fs.existsSync(clean)) copyAll(join(d, "props"), clean);
  // a version in memory goes; what it covered shows again
  const under = join(d, "mounts/vendor/tinkerglass.under");
  if (fs.existsSync(under)) { fs.rmSync(join(d, VENDOR), { recursive: true, force: true }); fs.renameSync(under, join(d, VENDOR)); }
  for (const p of ["mounts", "ui.log", "menu.log", "data/tinkerglass/run"]) fs.rmSync(join(d, p), { recursive: true, force: true });
  copyAll(clean, join(d, "props"));
  fs.writeFileSync(join(d, "props/init.svc.dji_glasses"), "running");
  if (!trigger(d)) return "DJI (not armed)";
  if (!known.some((v) => sha(read(join(d, VENDOR, "boot.rc"))) === v.plan.files.find((f) => f.path === "boot.rc")!.entry.sha256)) return "DJI (no start file)";
  const tgd = join(d, VENDOR, "current/bin/tgd");
  try { fs.accessSync(tgd, fs.constants.X_OK); } catch { return "DJI (no tgd)"; }
  if (fs.existsSync(join(d, STATE)) && !fs.existsSync(join(d, STATE, "usb_mode"))) try { fs.writeFileSync(join(d, STATE, "usb_mode"), "off\n"); } catch { /* a full disk */ }
  const c = spawn(tgd, ["boot"], { env: env(d, { ...(back ? { TG_TEST_KEY_HELD: "158", TG_TEST_KEY_STILL: "1" } : {}), ...more }), stdio: "ignore" });
  let gone = false, what = "";
  c.once("exit", () => (gone = true)); c.once("error", () => (gone = true));
  for (let i = 0; i < 800 && !what; i++) {
    await sleep(25);
    if (isHealthy(d)) what = `ours ${known.find((v) => v.plan.dir === current(d))?.name ?? current(d)}`;
    else if (read(join(d, "menu.log")).includes("start")) { await sleep(300); what = "rescue menu"; }
    else if (gone) what = read(join(d, "props/init.svc.dji_glasses")).startsWith("running") ? "DJI" : "NOTHING";
  }
  // a full disk: the session cannot note that it is healthy. tgd still has a screen of ours up then: a bad one it ends
  if (!what && read(join(d, "ui.log")) && leftovers(d).some((p) => p.cmd.includes("dji_glasses"))) what = `ours ${known.find((v) => v.plan.dir === current(d))?.name}, not noted`;
  if (what.startsWith("ours")) await sleep(300);      // the attempt is given back
  reap(d);
  return what || "NOTHING (hangs)";
}
