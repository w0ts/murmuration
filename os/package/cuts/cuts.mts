// The power goes at every write of an update with the whole file, and of the ways back: what starts then?
// BASE=1: the whole file is the base for modules (base/out/base.zip) instead.
// node cuts.mjs <0.5.0 package> <whole file> <tgd of 0.5.0> <new tgd> <shim.so> <empty folder> [case ...]    README.md
import { fork } from "node:child_process";
import * as fs from "node:fs";
import { join } from "node:path";
import { baseVersion, copyAll, damage, earlier, fresh, installed, must, powerOn, receipt, run, session, stage, STAGE, VENDOR, versions, type Files, type Version } from "./goggles.mts";
import { build, readDisks, same, DISKS, statesOf, type State } from "./states.mts";

const [OLD, WHOLE, TGD_OLD, TGD_NEW, SHIM, WORK, ...only] = process.argv.slice(2);
const JOBS = Number(process.env.JOBS ?? 4), SHARD = process.env.SHARD;
interface Finding { key: string; odd: boolean; at: string }

/** What one state gives: twice switched on, once with Back as the first thing, and the update done again. */
async function tried(s: State, d: string, known: Version[], target: Version): Promise<Omit<Finding, "at">> {
  const from = join(WORK, "template");
  const at = (name: string) => { const x = `${d}-${name}`; copyAll(from, x); build(s.disks, x); return x; };
  const withBack = at("back"), plain = at("plain"), anew = at("anew");
  const back = await powerOn(withBack, known, true), later = await powerOn(withBack, known);
  const one = await powerOn(plain, known), two = await powerOn(plain, known), bad = damage(plain, known);
  const r = run(anew, target, ["commit", stage(anew, target)]);
  let again = r.code === 0 ? "" : `${r.code} ${r.line}`;
  if (!again) { must(run(anew, target, ["arm"]), "arm"); const on = await powerOn(anew, known); again = on === `ours ${target.name}` ? damage(anew, known) : on; }
  for (const x of [withBack, plain, anew]) fs.rmSync(x, { recursive: true, force: true });
  const ours = (x: string) => x.startsWith("ours ") && known.some((v) => x === `ours ${v.name}`);
  const odd = !(ours(one) || one === "rescue menu") || !(ours(two) || two === "rescue menu") || !ours(later) || !back.startsWith("DJI") || !!bad || !!again;
  return { odd, key: `${one}, then ${two}; Back: ${back}, then ${later}${bad ? `; ${bad}` : ""}; the update again: ${again || "good"}` };
}

interface Case { name: string; from: string; notes: string; target: string }
const all = (f: Files) => [f.older, f.old, f.whole, f.next];

async function shard(files: Files): Promise<void> {
  const [i, n] = SHARD!.split("/").map(Number), c = JSON.parse(process.env.CASE!) as Case, target = all(files).find((v) => v.name === c.target)!;
  const { states } = statesOf(readDisks(c.from), c.notes);
  for (const [k, s] of states.entries()) {
    if (k % n !== i) continue;
    const f: Finding = { ...await tried(s, join(WORK, `s${i}`), all(files), target), at: `${s.at.length} cuts, first: ${s.at.slice(0, 2).join("; ")}` };
    await new Promise<void>((ok, fail) => process.send!(f, (e: Error | null) => (e ? fail(e) : ok())));
  }
  process.disconnect!();
}

async function swept(c: Case): Promise<Finding[]> {
  const found: Finding[] = [];
  await Promise.all(Array.from({ length: JOBS }, (_, i) => new Promise<void>((ok, fail) => {
    const p = fork(process.argv[1], process.argv.slice(2), { env: { ...process.env, SHARD: `${i}/${JOBS}`, CASE: JSON.stringify(c) } });
    p.on("message", (m) => found.push(m as Finding));
    p.on("exit", (code) => (code === 0 ? ok() : fail(new Error(`${c.name}: a worker ended with ${code}`))));
  })));
  return found;
}

let bad = 0;
/** One command of tgd with every write noted, then each state it can leave. `d` goes on with it done. */
async function recorded(name: string, d: string, v: Version, args: string[], target: Version, more: NodeJS.ProcessEnv = {}): Promise<void> {
  const c: Case = { name, from: join(WORK, "case-before"), notes: join(WORK, "case-notes"), target: target.name }, start = Date.now();
  copyAll(d, c.from); fs.rmSync(c.notes, { recursive: true, force: true }); fs.mkdirSync(c.notes);
  must(run(d, v, args, { ...more, LD_PRELOAD: SHIM, SHIM_ROOT: d, SHIM_OUT: c.notes }), name);
  if (only.length && !only.includes(name)) return;
  const { ops, states, end } = statesOf(readDisks(c.from), c.notes), real = readDisks(d);
  const differ = DISKS.filter((x) => !same(end[x], real[x]));
  const found = await swept(c), tally = new Map<string, number>();
  for (const f of found) tally.set(f.key, (tally.get(f.key) ?? 0) + 1);
  const odd = found.filter((f) => f.odd);
  bad += odd.length + differ.length + Number(found.length !== states.length);
  console.log(`\n== ${name}: ${ops.length} writes, ${states.length} different states, ${found.length} tried, ${Math.round((Date.now() - start) / 1000)} s${differ.length ? `; NOT ALL WRITES SEEN: ${differ}` : ""}`);
  for (const [k, n] of [...tally].sort((a, b) => b[1] - a[1])) console.log(`${String(n).padStart(5)}  ${k}`);
  if (odd.length) console.log(["  look at:", ...odd.slice(0, 30).map((f) => `   ${f.key}\n      ${f.at}`)].join("\n"));
}

async function updateAndBack(label: string, d: string, from: Version, to: Version, more: NodeJS.ProcessEnv = {}): Promise<void> {
  const kept = (name: string) => { const x = join(WORK, name); copyAll(d, x); return x; };
  stage(d, to);
  await recorded(`${label}: update`, d, to, ["commit", STAGE], to, more);
  const unproven = kept("unproven");
  const stop = await session(d, to);
  await recorded(`${label}: noted as good`, d, to, ["settle", to.plan.dir, receipt(d), "arm"], to);
  await stop();
  const good = kept("good");
  copyAll(unproven, d); await recorded(`${label}: not healthy, back at once`, d, to, ["revert", to.plan.dir, receipt(d), from.plan.dir], to);
  copyAll(good, d); await recorded(`${label}: rollback`, d, to, ["rollback"], to);
  copyAll(good, d); await recorded(`${label}: rollback-from by hand`, d, to, ["rollback-from", to.plan.dir, from.plan.dir], to);
  await recorded(`${label}: arm after it`, d, to, ["arm"], to);
  copyAll(good, d);
}

/** The base runs and 0.5.0 is gone from the goggles: it comes back from the Mac's copy, by its own start program. */
async function fromCopy(d: string, old: Version): Promise<void> {
  fs.rmSync(join(d, VENDOR, old.plan.dir), { recursive: true });
  stage(d, old);
  await recorded("0.5.0 back from the Mac's copy", d, old, ["commit", STAGE], old);
  const stop = await session(d, old);
  await recorded("0.5.0 back from the Mac's copy: noted as good", d, old, ["settle", old.plan.dir, receipt(d), "arm"], old);
  await stop();
}

async function main(files: Files): Promise<void> {
  const d = join(WORK, "goggles"), { older, old, whole, next } = files;
  fresh(join(WORK, "template")); copyAll(join(WORK, "template"), d);
  await installed(d, older); await installed(d, old);
  const start = join(WORK, "start"); copyAll(d, start);
  const size = (v: Version) => v.plan.files.reduce((sum, f) => sum + f.data.length, 0);
  for (const v of all(files)) console.log(`${v.name}: ${v.plan.dir}, ${v.plan.files.length} files, ${size(v)} bytes`);
  console.log("before:", await powerOn(d, all(files)), "/ with Back:", await powerOn(d, all(files), true)); copyAll(start, d);
  // room for the new one only once 0.4.0 is gone: that goes first then
  await updateAndBack("0.5.0 to the whole", d, old, whole, { TG_TEST_VENDOR_BYTES: String(size(old) + size(whole) + 5 * 1024 * 1024) });
  if (process.env.BASE) await fromCopy(d, old); else await updateAndBack("the whole to the next", d, whole, next);
  console.log(bad ? `\n${bad} to look at` : "\nnothing odd");
}

async function withBase(): Promise<Files> {
  const base = await baseVersion(WHOLE, TGD_NEW);
  return { ...await earlier(OLD, TGD_OLD), whole: base, next: base, wholes: [] };
}
const files = process.env.BASE ? await withBase() : await versions({ old: OLD, whole: WHOLE, tgdOld: TGD_OLD, tgdNew: TGD_NEW });
if (SHARD) await shard(files); else { await main(files); process.exit(bad ? 1 : 0); }
