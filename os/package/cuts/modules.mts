// The power goes at every write of a start with modules on /data (tgd/modules.c), with the real base and the real modules: what starts then?
// tsx modules.mts <base.zip> <folder of a small set> <folder of a full set> <tgd> <shim.so> <empty folder>      README.md
// The two folders: base/modules.mts makes them. Not here: the installing of the base itself (cuts.mts), and that DJI's screen loads the
// libraries. The screen is a script, and none of our programs run.
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import * as fs from "node:fs";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { leftovers, reap } from "../../../forks/tinkerglass/host/leftovers.ts";
import { baseVersion, copyAll, damage, env, fresh, installed, powerOn, read, type Version } from "./goggles.mts";
import { build, readDisks, readOps, same, statesOf, DISKS } from "./states.mts";

const [BASE, SMALL_SET, FULL_SET, TGD, SHIM, WORK] = process.argv.slice(2), JOBS = Number(process.env.JOBS ?? 4);
const DATA = "data/tinkerglass", MODULES = `${DATA}/modules`;
const setOf = (folder: string) => read(join(folder, "modules/set"));
const names = (set: string) => [...set.matchAll(/^module (\S+)/gm)].map((m) => m[1]);
const small = setOf(SMALL_SET), full = setOf(FULL_SET);
/** A set has its tries once: the way on is another one (or "Try again"), whole again if a folder was damaged. */
const other = small.split("\n").filter((l) => !l.startsWith("module pcdisplay ")).join("\n");

/** As the Mac does it: folders beside the others, then the set by a rename. */
function choose(d: string, set: string, from?: string): void {
  if (from) for (const name of names(set)) fs.cpSync(join(from, "modules", name), join(d, MODULES, name), { recursive: true });
  fs.mkdirSync(join(d, MODULES), { recursive: true });
  fs.writeFileSync(join(d, MODULES, "set.new"), set);
  fs.renameSync(join(d, MODULES, "set.new"), join(d, MODULES, "set"));
}
/** Which modules the last screen was started with, in their order. */
function ran(d: string): string {
  const last = read(join(d, "ui.log")).split("\n").filter((l) => l.startsWith("start")).at(-1) ?? "";
  const libraries = [...last.matchAll(/\/tinkerglass\/modules\/([^/]+)\//g)].map((m) => m[1]);
  const report = [...read(join(d, DATA, "run/modules")).matchAll(/^module (\S+) \S+ runs$/gm)].map((m) => m[1]);
  if (libraries.some((l) => !report.includes(l))) return "A LIBRARY THAT IS NOT IN THE REPORT";
  const all = report.join();
  return all === names(small).join() ? "the small set" : all === names(full).join() ? "the full set" : all === names(other).join() ? "another set" : all ? `only ${all}` : "the base alone";
}
async function on(d: string, known: Version[], back = false): Promise<string> {
  const what = await powerOn(d, known, back);
  return what.startsWith("ours") ? ran(d) : what;
}
/** Everything ends, as when the power goes. */
async function off(d: string): Promise<void> { reap(d); for (let i = 0; i < 100 && leftovers(d).length; i++) await sleep(20); }

/** One start at power-on, with every write noted; `key`: pressed in the rescue menu. */
async function start(d: string, notes: string, key?: string): Promise<void> {
  const clean = join(d, "clean-props");
  if (!fs.existsSync(clean)) copyAll(join(d, "props"), clean);
  for (const p of ["mounts", "ui.log", "menu.log", `${DATA}/run`]) fs.rmSync(join(d, p), { recursive: true, force: true });
  copyAll(clean, join(d, "props"));
  fs.writeFileSync(join(d, "props/init.svc.dji_glasses"), "running");
  const c = spawn(join(d, "vendor/tinkerglass/current/bin/tgd"), ["boot"], { env: env(d, { LD_PRELOAD: SHIM, SHIM_ROOT: d, SHIM_OUT: notes }), stdio: "ignore" });
  let sent = false;
  for (let i = 0; i < 1200 && c.exitCode === null && c.signalCode === null; i++) {
    await sleep(25);
    if (read(join(d, DATA, "run/session")).includes("healthy=1")) { await sleep(600); break; }
    if (key && !sent && read(join(d, "menu.log")).includes("start")) { fs.writeFileSync(join(d, "menu.send"), key); sent = true; }
  }
  if (key && !sent) throw new Error("the rescue menu did not come");
  await off(d);
  fs.rmSync(join(d, "menu.send"), { force: true });
}

const RIGHT = new Set(["the small set", "the full set", "the base alone", "rescue menu"]);
interface Case { name: string; after: string[]; set?: string; silent?: boolean; key?: string }
let bad = 0;

/** `d` goes on with it done. `after`: what may start at the next power-on, whatever was written. */
async function recorded(d: string, base: Version, c: Case): Promise<void> {
  const from = join(WORK, "before"), notes = join(WORK, "notes"), begun = Date.now();
  if (c.set) choose(d, c.set);
  fs.writeFileSync(join(d, "ui.mode"), c.silent ? "silent" : "ok");
  copyAll(d, from); fs.rmSync(notes, { recursive: true, force: true }); fs.mkdirSync(notes);
  await start(d, notes, c.key);
  fs.writeFileSync(join(d, "ui.mode"), "ok");
  const ops = readOps(notes);
  if (new Set(ops.map((o) => o.n)).size !== ops.length) throw new Error(`${c.name}: two programs noted at once`);
  const { states, end } = statesOf(readDisks(from), notes), real = readDisks(d), unseen = DISKS.filter((x) => !same(end[x], real[x]));
  const tally = new Map<string, number>(), odd: string[] = [];
  let next = 0;
  const worker = async (i: number) => {
    for (let s = states[next++]; s; s = states[next++]) {
      const at = (n: string) => { const x = join(WORK, `s${i}-${n}`); copyAll(join(WORK, "template"), x); build(s.disks, x); return x; };
      const plain = at("plain"), withBack = at("back"), known = [base];
      const one = await on(plain, known), two = await on(plain, known), back = await on(withBack, known, true), later = await on(withBack, known);
      choose(plain, other, SMALL_SET);
      const anew = await on(plain, known), harm = damage(plain, known);
      const key = `${one}, then ${two}; Back: ${back}, then ${later}; another set chosen: ${anew}${harm ? `; ${harm}` : ""}`;
      tally.set(key, (tally.get(key) ?? 0) + 1);
      if (!c.after.includes(one) || !RIGHT.has(two) || !back.startsWith("DJI") || !RIGHT.has(later) || anew !== "another set" || harm) odd.push(`${key}\n      ${s.at.slice(0, 2).join("; ")}`);
      for (const x of [plain, withBack]) fs.rmSync(x, { recursive: true, force: true });
    }
  };
  await Promise.all(Array.from({ length: JOBS }, (_, i) => worker(i)));
  bad += odd.length + unseen.length;
  console.log(`\n== ${c.name}: ${ops.length} writes, ${states.length} different states, ${Math.round((Date.now() - begun) / 1000)} s${unseen.length ? `; NOT ALL WRITES SEEN: ${unseen}` : ""}`);
  for (const [k, n] of [...tally].sort((a, b) => b[1] - a[1])) console.log(`${String(n).padStart(5)}  ${k}`);
  if (odd.length) console.log(["  look at:", ...odd.map((o) => `   ${o}`)].join("\n"));
}

const base = await baseVersion(BASE, TGD), d = join(WORK, "goggles");
fresh(join(WORK, "template")); copyAll(join(WORK, "template"), d);
await installed(d, base);
console.log(`the base: ${base.plan.files.length} files, ${base.plan.files.reduce((n, f) => n + f.data.length, 0)} bytes; alone: ${await on(d, [base])}`);
choose(d, full, FULL_SET); choose(d, small, SMALL_SET);
await recorded(d, base, { name: "the first start of the first set", after: ["the small set"] });
await recorded(d, base, { name: "a start as every day", after: ["the small set"] });
await recorded(d, base, { name: "the first start of a larger set", set: full, after: ["the full set"] });
const good = join(WORK, "good");
choose(d, small); await start(d, fs.mkdtempSync(join(WORK, "unused-"))); copyAll(d, good);       // both have run; the small one is the good one

await recorded(d, base, { name: "a new set, the screen stays dark: first try", set: full, silent: true, after: ["the full set"] });
await recorded(d, base, { name: "the second try", silent: true, after: ["the full set", "the small set"] });
await recorded(d, base, { name: "back to the last good one", after: ["the small set"] });

copyAll(good, d);
const file = join(d, MODULES, full.match(/^module fpvos (\S+)/m)![1].replace(/^/, "fpvos/"), "bin/fpvos_view");
choose(d, full); fs.truncateSync(file, 1000);
await recorded(d, base, { name: "a new set with a damaged file", after: ["the small set"] });

copyAll(good, d);
fs.rmSync(join(d, MODULES, names(small)[0]), { recursive: true });
const alone = ["the base alone"];
await recorded(d, base, { name: `${names(small)[0]}, which the others need, is gone: neither set is whole`, after: alone });

// the menu was up and the power went before the choice was kept: once the base alone, in case the menu itself does not work, then the menu again
for (const [key, name, after] of [["b", "Start without modules", ["rescue menu", "the base alone"]], ["a", "Try again", ["rescue menu", "the base alone", "the small set"]]] as const) {
  copyAll(good, d); fs.writeFileSync(join(d, "ui.mode"), "silent");
  for (let i = 0; i < 2; i++) await start(d, fs.mkdtempSync(join(WORK, "unused-")));
  await recorded(d, base, { name: `rescue: ${name}`, key, after: [...after] });
}
// Each module of the full set, one after the other: gone, half written, too old and too new for the base. What needs it goes with it, the rest
// runs; Back at power-on brings DJI's screen; and with a dark screen the rescue menu comes, whatever is wrong with the module.
interface Listed { needs: string[]; offers: string[] }
const listOf = (at: string, name: string) => join(at, MODULES, full.match(new RegExp(`^module (${name}) (\\S+)`, "m"))!.slice(1).join("/"), "list");
const spoils: Record<string, (at: string, name: string) => void> = {
  "gone": (at, name) => fs.rmSync(join(at, MODULES, name), { recursive: true }),
  "half written": (at, name) => { const f = join(listOf(at, name), "..", read(listOf(at, name)).match(/^(?:preload|file) (\S+\.so|bin\/\S+)/m)![1]); fs.truncateSync(f, Math.floor(fs.statSync(f).size / 2)); },
  "its list half written": (at, name) => { const f = listOf(at, name); fs.truncateSync(f, Math.floor(fs.statSync(f).size / 2)); },
  ...Object.fromEntries([["too old", 0], ["too new", 9]].map(([what, start]) => [what, (at: string, name: string) => {
    const f = listOf(at, name), was = read(f), now = was.replace(/^needs start \d+$/m, `needs start ${start}`), sha = (s: string) => createHash("sha256").update(s).digest("hex");
    fs.writeFileSync(f, now);
    choose(at, full.replace(sha(was), sha(now)));
  }])),
};
function runsWithout(gone: string): string {
  const lists = new Map<string, Listed>(names(full).map((n) => { const l = read(join(FULL_SET, listOf("", n).slice(DATA.length + 1))); return [n, { needs: [...l.matchAll(/^needs (\S+)/gm)].map((m) => m[1]), offers: [...l.matchAll(/^offers (\S+)/gm)].map((m) => m[1]) }]; }));
  lists.delete(gone);
  for (let n = -1; n !== lists.size;) {
    n = lists.size;
    const there = new Set(["start", ...[...lists.values()].flatMap((l) => l.offers)]);
    for (const [name, l] of lists) if (!l.needs.every((x) => there.has(x))) lists.delete(name);
  }
  return lists.size ? `only ${[...lists.keys()].join()}` : "the base alone";
}
const plans = names(full).flatMap((name) => Object.keys(spoils).map((what) => ({ name, what })));
console.log(`\n== every module spoilt: ${plans.length} cases`);
const never = join(WORK, "never"); copyAll(good, never); choose(never, full); fs.rmSync(join(never, MODULES, "set.good"));
let turn = 0;
await Promise.all(Array.from({ length: JOBS }, async () => {
  for (let p = plans[turn++]; p; p = plans[turn++]) {
    const at = join(WORK, `spoilt-${p.name}-${p.what.replaceAll(" ", "-")}`), want = runsWithout(p.name);
    copyAll(never, at); spoils[p.what](at, p.name);
    const one = await on(at, [base]), back = await on(at, [base], true);
    fs.writeFileSync(join(at, "ui.mode"), "silent");
    let dark = 0, then = "";
    for (; dark < 4 && then !== "rescue menu"; dark++) { await start(at, fs.mkdtempSync(join(WORK, "unused-"))); fs.writeFileSync(join(at, "ui.mode"), "ok"); const look = `${at}-look`; copyAll(at, look); then = await on(look, [base]); await off(look); fs.rmSync(look, { recursive: true, force: true }); fs.writeFileSync(join(at, "ui.mode"), "silent"); }
    const ok = one === want && back.startsWith("DJI") && then === "rescue menu";
    if (!ok) bad++;
    console.log(`${ok ? "  ok " : "  ODD"} ${p.name} ${p.what}: ${one}${one === want ? "" : ` (expected ${want})`}; Back: ${back}; ${dark} dark starts, then ${then}`);
    fs.rmSync(at, { recursive: true, force: true });
  }
}));
console.log(bad ? `\n${bad} to look at` : "\nnothing odd");
process.exit(bad ? 1 : 0);
