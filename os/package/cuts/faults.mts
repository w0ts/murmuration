// What else can go wrong with the whole file: damaged, full, or the cable pulled. Every case ends with switching on.
// node faults.mjs <0.5.0 package> <whole file> <tgd of 0.5.0> <new tgd> <shim.so> <empty folder> <link> [case ...]    README.md
import { fork } from "node:child_process";
import * as fs from "node:fs";
import { join } from "node:path";
import { reap } from "../../../forks/tinkerglass/host/leftovers.ts";
import { readWhole, type Whole } from "../../../forks/tinkerglass/host/core/src/whole.ts";
import { pulled, PULLS } from "./cable.mts";
import { copyAll, current, damage, fresh, installed, must, powerOn, receipt, run, session, stage, STAGE, VENDOR, versions, type Files, type Said, type Version } from "./goggles.mts";
import { readDisks, readOps, same, sha } from "./states.mts";

const [OLD, WHOLE, TGD_OLD, TGD_NEW, SHIM, WORK, LINK, ...only] = process.argv.slice(2);
const JOBS = Number(process.env.JOBS ?? 4), SHARD = process.env.SHARD;
interface Answer { key: string; odd: boolean }
type Finding = Answer & { at: string };
/** `keys`: the same list in every worker. `one` has the folder `d` for itself. */
interface Case { name: string; keys: () => string[]; one: (key: string, d: string) => Promise<Answer> | Answer }

const files: Files = await versions({ old: OLD, whole: WHOLE, tgdOld: TGD_OLD, tgdNew: TGD_NEW, link: LINK });
const { old, whole } = files, known = [files.older, old, whole, files.next];
const START = join(WORK, "start"), GOOD = join(WORK, "good"), UNPROVEN = join(WORK, "unproven");
const range = (n: number) => Array.from({ length: n }, (_, i) => String(i));
const isOurs = (x: string) => known.some((v) => x === `ours ${v.name}`);
const vendorSame = (a: string, b: string) => same(readDisks(a).vendor, readDisks(b).vendor);

async function updatedAgain(d: string): Promise<string> {
  const r = run(d, whole, ["commit", stage(d, whole)]);
  if (r.code !== 0) return `${r.code} ${r.line}`;
  must(run(d, whole, ["arm"]), "arm");
  const on = await powerOn(d, known);
  return on === `ours ${whole.name}` ? damage(d, known) : on;
}
/** Switched on, twice, and with Back; then the update once more, with nothing wrong. */
async function afterwards(d: string): Promise<Answer> {
  const b = `${d}-back`; copyAll(d, b);
  const back = await powerOn(b, known, true), one = await powerOn(d, known), two = await powerOn(d, known), bad = damage(d, known);
  fs.rmSync(b, { recursive: true, force: true });
  const again = await updatedAgain(d);
  return { key: `${one}, then ${two}; Back: ${back}${bad ? `; ${bad}` : ""}; the update again: ${again || "good"}`,
    odd: !isOurs(one) || !isOurs(two) || !back.startsWith("DJI") || !!bad || !!again };
}

// ---- damaged ----
const HARM = {
  short: (x: Uint8Array) => x.slice(0, Math.floor(x.length / 2)),
  flipped: (x: Uint8Array) => { const y = x.slice(); y[Math.floor(y.length / 2)] ^= 1; return y; },
  missing: () => null,
};
type Harm = keyof typeof HARM;
const harms = (paths: string[]) => paths.flatMap((p) => Object.keys(HARM).map((h) => `${h} ${p}`));
const split = (key: string): [Harm, string] => { const i = key.indexOf(" "); return [key.slice(0, i) as Harm, key.slice(i + 1)]; };
const kind = (path: string) => (/^(boot\.rc|index|bin\/.*|core\/bin\/tinkerglass_rescue|lib\/loader\.so)$/.test(path) ? path : "any other file");

const FLIPS = 600, CUTS = 120;
function contents(w: Whole): string {
  const each = (all: Iterable<[string, Uint8Array]>) => [...all].map(([p, x]) => `${p} ${sha(Buffer.from(x))}`).sort();
  return sha(JSON.stringify([w.meta, w.bundle.meta, each(w.bundle.files), each(Object.entries(w.texts))]));
}
let right = "";
async function packageFile(key: string): Promise<Answer> {
  const zip = new Uint8Array(fs.readFileSync(WHOLE)), i = Number(key), flips = i < FLIPS;
  right ||= contents(await readWhole(zip));
  // spread over the file; every third one in its table of contents
  const at = zip.length - 1 - ((Math.imul(i + 1, 2654435761) >>> 0) % (i % 3 === 0 ? 40_000 : zip.length));
  const broken = flips ? zip.slice() : zip.slice(0, Math.floor(((i - FLIPS + 0.5) / CUTS) * zip.length));
  if (flips) broken[at] ^= 1 << (i % 8);
  const what = flips ? "one bit" : "shortened";
  let read: Whole;
  try { read = await readWhole(broken); } catch { return { key: `${what}: refused`, odd: false }; }
  const isSame = contents(read) === right;
  return { key: `${what}: ${isSame ? "read, all contents the same" : "READ WITH OTHER CONTENTS"}`, odd: !isSame };
}
function transferred(key: string, d: string): Answer {
  const [harm, path] = split(key);
  copyAll(START, d);
  const r = run(d, whole, ["commit", stage(d, whole, (p, x) => (p === path ? HARM[harm](x) : x))]), stays = vendorSame(START, d);
  return { key: `${harm}: ${r.code === 0 ? "INSTALLED" : "refused"}, /vendor ${stays ? "as before" : "CHANGED"}`, odd: r.code === 0 || !stays };
}
function harmed(d: string, v: Version, key: string): string {
  const [harm, path] = split(key), p = join(d, VENDOR, v.plan.dir, path), x = HARM[harm](new Uint8Array(fs.readFileSync(p))), mode = fs.statSync(p).mode;
  fs.rmSync(p);
  if (x) { fs.writeFileSync(p, x); fs.chmodSync(p, mode); }
  return path;
}
async function damagedNow(key: string, d: string): Promise<Answer> {
  copyAll(GOOD, d);
  const path = harmed(d, whole, key), b = `${d}-back`; copyAll(d, b);
  const back = await powerOn(b, known, true), one = await powerOn(d, known), again = await updatedAgain(d);
  fs.rmSync(b, { recursive: true, force: true });
  return { key: `${key.split(" ")[0]}, ${kind(path)}: ${one}; Back: ${back}; the update again: ${again || "good"}`, odd: one.startsWith("NOTHING") || !back.startsWith("DJI") || !!again };
}
async function damagedTarget(key: string, d: string): Promise<Answer> {
  copyAll(GOOD, d);
  const path = harmed(d, old, key), r = run(d, whole, ["rollback"]), on = await powerOn(d, known), bad = damage(d, known);
  return { key: `${key.split(" ")[0]}, ${kind(path)}: ${r.code === 0 ? "gone back" : "refused"}; ${on}${bad ? "; A DAMAGED FILE IS IN USE" : ""}`, odd: !isOurs(on) || !!bad };
}

// ---- full ----
const NEW_THINGS = ["create", "write", "mkdir", "symlink"];
interface Doing { from: string; args: (d: string) => string[]; live?: boolean }
const DOING: Record<string, Doing> = {
  update: { from: START, args: (d) => ["commit", stage(d, whole)] },
  "noted as good": { from: UNPROVEN, args: (d) => ["settle", whole.plan.dir, receipt(d), "arm"], live: true },
  "back at once": { from: UNPROVEN, args: (d) => ["revert", whole.plan.dir, receipt(d), old.plan.dir] },
  rollback: { from: GOOD, args: () => ["rollback"] },
};
const fullEnv = (d: string, disk: string, k: string) => ({ LD_PRELOAD: SHIM, SHIM_ROOT: d, SHIM_FULL: k, SHIM_FULL_FS: disk });
async function done(d: string, s: Doing, more: NodeJS.ProcessEnv): Promise<Said> {
  copyAll(s.from, d);
  const stop = s.live ? await session(d, whole) : null, r = run(d, whole, s.args(d), more);
  await stop?.();
  return r;
}
/** From 1 to the number of writes there, which `prepare` counted. */
function writesOf(name: string, disk: string): string[] {
  const all = JSON.parse(fs.readFileSync(join(WORK, "writes.json"), "utf8")) as Record<string, number>;
  return range(all[`${name} ${disk}`]).map((i) => String(Number(i) + 1));
}
const fullCase = (name: string, disk: string): Case => ({
  name: `${disk} full from each write on: ${name}`, keys: () => writesOf(name, disk),
  one: async (k, d) => {
    const r = await done(d, DOING[name], fullEnv(d, disk, k)), then = await afterwards(d);
    return { key: `${r.code === 0 ? "done" : "refused"}; ${then.key}`, odd: then.odd };
  },
});
const startOdd = (on: string, back: string, then: Answer) => then.odd || on.startsWith("NOTHING") || (back === "back" && !on.startsWith("DJI"));
async function startsFull(key: string, d: string): Promise<Answer> {
  const [disk, from, back] = key.split(" ");
  copyAll(from === "good" ? GOOD : UNPROVEN, d);
  const on = await powerOn(d, known, back === "back", fullEnv(d, disk, "1")), then = await afterwards(d);
  // /cache has what starts us at power-on: when that cannot be written again, DJI starts from then on, until the next update
  const dji = disk === "/cache" && then.key.startsWith("DJI (not armed), then DJI (not armed); Back: DJI") && then.key.endsWith(": good");
  return { key: `${key}: ${on}; with room again: ${then.key}`, odd: startOdd(on, back, { ...then, odd: then.odd && !dji }) };
}
/** The boundary is one byte: found by halving. */
function byTheByte(_: string, d: string): Answer {
  const size = (v: Version) => v.plan.files.reduce((sum, f) => sum + f.data.length, 0);
  const tried = (bytes: number) => {
    copyAll(START, d);
    const r = run(d, whole, ["commit", stage(d, whole)], { TG_TEST_VENDOR_BYTES: String(bytes) });
    return { ok: r.code === 0, line: r.line, stays: vendorSame(START, d) };
  };
  let low = size(old), high = size(old) + size(files.older) + size(whole) + 64 * 1024 * 1024;
  while (high - low > 1) { const mid = Math.floor((low + high) / 2); if (tried(mid).ok) high = mid; else low = mid; }
  const no = tried(low), yes = tried(high);
  return { key: `${high} bytes: ${yes.ok ? "installed" : "REFUSED"}, ${high - size(old) - size(whole)} more than the two versions; one byte less: ${no.line}, /vendor ${no.stays ? "as before" : "CHANGED"}`, odd: !yes.ok || no.ok || !no.stays };
}
/** /data on a small disk that is really full, also for `run` and `log`, which the others leave out. SMALL: where that disk is. */
async function reallyFull(key: string, d: string): Promise<Answer> {
  const small = process.env.SMALL!, [from, left, back] = key.split(" "), data = join(d, "data"), fill = join(small, "fill");
  copyAll(from === "good" ? GOOD : UNPROVEN, d);
  await powerOn(d, known); reap(d);
  for (const x of fs.readdirSync(small)) fs.rmSync(join(small, x), { recursive: true, force: true });
  copyAll(data, join(small, "data")); fs.rmSync(data, { recursive: true }); fs.symlinkSync(join(small, "data"), data);
  const st = fs.statfsSync(small);
  fs.writeFileSync(fill, Buffer.alloc(Math.max(0, st.bavail * st.bsize - Number(left))));
  const on = await powerOn(d, known, back === "back");
  fs.rmSync(fill); fs.rmSync(data); copyAll(join(small, "data"), data);
  const then = await afterwards(d);
  return { key: `${from}, ${left} bytes left${back === "back" ? ", Back" : ""}: ${on}; with room again: ${then.key}`, odd: startOdd(on, back, then) };
}

const paths = (v: Version) => v.plan.files.map((f) => f.path), ONBACK = ["on", "back"], BOTH = ["good", "unproven"];
const CASES: Case[] = [
  { name: "the package file damaged", keys: () => range(FLIPS + CUTS), one: packageFile },
  { name: "a file damaged on the way", keys: () => harms([...paths(whole), "index"]), one: transferred },
  { name: "a file of the running version damaged", keys: () => harms(paths(whole)), one: damagedNow },
  { name: "a file of the version to go back to damaged", keys: () => harms(paths(old)), one: damagedTarget },
  { name: "/vendor nearly full", keys: () => ["to the byte"], one: byTheByte },
  ...["update", "back at once", "rollback"].map((n) => fullCase(n, "/vendor")),
  ...Object.keys(DOING).map((n) => fullCase(n, "/data")),
  { name: "a full disk while it starts", keys: () => ["/data", "/vendor", "/cache"].flatMap((x) => BOTH.flatMap((y) => ONBACK.map((z) => `${x} ${y} ${z}`))), one: startsFull },
  { name: "the cable pulled", keys: () => PULLS, one: (key, d) => pulled({ key, d, from: START, link: LINK, whole: files.wholes[0], version: whole, known }) },
];
/** There is one small disk: one after the other. */
const ALONE: Case = { name: "/data really full while it starts", keys: () => BOTH.flatMap((x) => [0, 4096, 20480].flatMap((n) => ONBACK.map((b) => `${x} ${n} ${b}`))), one: reallyFull };

async function answered(c: Case, key: string, d: string): Promise<Finding> {
  try { return { ...await c.one(key, d), at: key }; }
  catch (e) { return { key: `BROKE OFF: ${(e as Error).message}`, odd: true, at: key }; }
  finally { reap(d); fs.rmSync(d, { recursive: true, force: true }); }
}
async function shard(): Promise<void> {
  const [i, n] = SHARD!.split("/").map(Number), c = CASES.find((x) => x.name === process.env.CASE)!;
  for (const [k, key] of c.keys().entries()) {
    if (k % n !== i) continue;
    const f = await answered(c, key, join(WORK, `f${i}`));
    await new Promise<void>((ok, fail) => process.send!(f, (e: Error | null) => (e ? fail(e) : ok())));
  }
  process.exit(0);        // a link that was cut may still wait for its answer
}
async function shared(c: Case): Promise<Finding[]> {
  const found: Finding[] = [], n = Math.min(JOBS, c.keys().length);
  await Promise.all(Array.from({ length: n }, (_, i) => new Promise<void>((ok, fail) => {
    const p = fork(process.argv[1], process.argv.slice(2), { env: { ...process.env, SHARD: `${i}/${n}`, CASE: c.name } });
    p.on("message", (m) => found.push(m as Finding));
    p.on("exit", (code) => (code === 0 ? ok() : fail(new Error(`${c.name}: a worker ended with ${code}`))));
  })));
  return found;
}

async function prepare(): Promise<void> {
  const d = join(WORK, "goggles"), notes = join(WORK, "notes"), counts: Record<string, number> = {};
  fresh(d); await installed(d, files.older); await installed(d, old); copyAll(d, START);
  must(run(d, whole, ["commit", stage(d, whole)]), "update"); fs.rmSync(join(d, STAGE), { recursive: true, force: true }); copyAll(d, UNPROVEN);
  const stop = await session(d, whole); must(run(d, whole, ["settle", whole.plan.dir, receipt(d), "arm"]), "settle"); await stop(); copyAll(d, GOOD);
  for (const [name, s] of Object.entries(DOING)) {
    fs.rmSync(notes, { recursive: true, force: true }); fs.mkdirSync(notes);
    must(await done(d, s, { LD_PRELOAD: SHIM, SHIM_ROOT: d, SHIM_OUT: notes }), name);
    for (const disk of ["/vendor", "/data"]) counts[`${name} ${disk}`] = readOps(notes).filter((o) => NEW_THINGS.includes(o.op) && o.path.startsWith(disk)).length;
  }
  fs.writeFileSync(join(WORK, "writes.json"), JSON.stringify(counts));
  console.log(`${whole.name} is ${current(GOOD)}; writes:`, JSON.stringify(counts));
}
function told(name: string, found: Finding[], asked: number, ms: number): number {
  const tally = new Map<string, number>(), odd = found.filter((f) => f.odd);
  for (const f of found) tally.set(f.key, (tally.get(f.key) ?? 0) + 1);
  console.log(`\n== ${name}: ${found.length} of ${asked}, ${Math.round(ms / 1000)} s`);
  for (const [k, n] of [...tally].sort((a, b) => b[1] - a[1]).slice(0, 40)) console.log(`${String(n).padStart(5)}  ${k}`);
  if (odd.length) console.log([`  ${odd.length} to look at:`, ...odd.slice(0, 12).map((f) => `   ${f.at}: ${f.key}`)].join("\n"));
  return odd.length + asked - found.length;
}
async function main(): Promise<void> {
  await prepare();
  let bad = 0;
  for (const c of [...CASES, ALONE]) {
    if (only.length && !only.some((o) => c.name.includes(o))) continue;
    const start = Date.now(), keys = c.keys(), found: Finding[] = [];
    if (c === ALONE) for (const key of keys) found.push(await answered(c, key, join(WORK, "alone")));
    else found.push(...await shared(c));
    bad += told(c.name, found, keys.length, Date.now() - start);
  }
  console.log(bad ? `\n${bad} to look at` : "\nnothing odd");
  process.exit(bad ? 1 : 0);
}
await (SHARD ? shard() : main());
