// Modules on /data (modules.c): what runs, what is left out, and what a start does after a failed one.
// Not shown here, only on the goggles: that DJI's own screen program loads a library from /data (seen there on 29 Dec with 0.5.0, one
// library, through a link, DJI's protection off), that a program starts from there, how long the check of the files takes, and a start
// at power-on. The UI here is a script: it gets LD_PRELOAD and loads nothing.
// SPDX-License-Identifier: AGPL-3.0-or-later
import assert from "node:assert/strict";
import { chmodSync, existsSync, mkdirSync, readFileSync, renameSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { execFileSync, spawn } from "node:child_process";
import { join } from "node:path";
import { device } from "../../../../host/core/src/contract.ts";
import { leftovers } from "../../../../host/leftovers.ts";
import { FAKE_RESCUE } from "./hostbuild.ts";
import { TGD, currentOf, describe, exited, installArmed, makeRoot, read, session, sha, sleep, stage, test, tgd, until, vendorRo, withEnv, type Root, type StageFile } from "./tgd.fixture.ts";

const HOME = "data/tinkerglass", MODS = `${HOME}/modules`, STATE = `${HOME}/state`;
const base = (offers = "offers start 3 2\n", more: StageFile[] = []): StageFile[] => [
  { path: "bin/tgd", data: readFileSync(TGD), mode: "0755", label: "exec" },
  { path: "lib/loader.so", data: "loader", label: "lib" },
  { path: "core/display.so", data: "display", label: "lib" },
  { path: "boot.rc", data: "service tinkerglass_boot /x\n", label: "file" },
  { path: "api", data: offers, label: "file" },
  { path: "menu", data: "", label: "file" },
  { path: device.files.rescue, data: FAKE_RESCUE, mode: "0755", label: "exec" },
  ...more,
];

/** The base, armed: the fixture's index without its demo mod. */
function root(offers?: string, more?: StageFile[]): Root {
  const r = makeRoot();
  mkdirSync(join(r.dir, "tmp"), { recursive: true });
  const st = stage(r, { files: base(offers, more) }), at = join(r.dir, HOME, "stage/index");
  writeFileSync(at, readFileSync(at, "utf8").split("\n").filter((l) => !/demo/.test(l)).join("\n"));
  const done = tgd(r, "commit", st);
  assert.equal(done.ok, true, done.error);
  assert.equal(tgd(r, "arm").ok, true);
  return r;
}

interface Mod { name: string; version?: string; needs?: string[]; offers?: string[]; sdk?: string; extra?: string[]; files?: Record<string, string | Buffer> }
/** Puts a module beside the others and gives its line in a set. */
function add(r: Root, m: Mod): string {
  const files = m.files ?? { [`${m.name}.so`]: `${m.name} ${m.version ?? "1.0.0"}` };
  const id = sha(JSON.stringify(m)).slice(0, 8), dir = `v${m.version ?? "1.0.0"}-${id}`, at = join(r.dir, MODS, m.name, dir);
  const list = ["tinkerglass-module 1", `version ${m.version ?? "1.0.0"}`, `id ${id}`, `sdk ${m.sdk ?? device.sdk}`,
    ...(m.needs ?? ["start 2"]).map((n) => `needs ${n}`), ...(m.offers ?? []).map((o) => `offers ${o}`)];
  for (const [f, data] of Object.entries(files)) {
    mkdirSync(join(at, f, ".."), { recursive: true });
    writeFileSync(join(at, f), data);
    const program = f.startsWith("bin/");
    chmodSync(join(at, f), program ? 0o755 : 0o644);
    list.push(`file ${f} ${program ? "0755 exec" : "0644 lib"} ${sha(data)} ${Buffer.byteLength(data)}`);
    if (f.endsWith(".so")) list.push(`preload ${f}`);
  }
  list.push(`mod ${m.name} ${m.version ?? "1.0.0"} hook`, `dir ${m.name}`, ...(m.extra ?? []));
  const text = list.join("\n") + "\n";
  writeFileSync(join(at, "list"), text);
  return `module ${m.name} ${dir} ${sha(text)}`;
}
const setText = (...lines: string[]) => ["tinkerglass-set 1", ...lines, "end"].join("\n") + "\n";
const put = (r: Root, f: string, text: string) => writeFileSync(join(r.dir, f), text);
const choose = (r: Root, ...lines: string[]) => put(r, `${MODS}/set`, setText(...lines));
const pathOf = (r: Root, line: string, f: string) => join(r.dir, MODS, line.split(" ")[1], line.split(" ")[2], f);
/** The count alone, without the hash it is for. */
const tries = (r: Root) => state(r, "module_tries").split(" ")[0];
const state = (r: Root, f: string) => read(r, `${STATE}/${f}`).trim();
const set = (r: Root) => read(r, `${MODS}/set`), good = (r: Root) => read(r, `${MODS}/set.good`);
const log = (r: Root) => read(r, `${HOME}/log/tinkerglass.log`);
const report = (r: Root) => read(r, `${HOME}/run/modules`).trim().split("\n").slice(1).map((l) => l.replace(/ v\S+/, ""));
const lastUi = (r: Root) => read(r, "ui.log").split("\n").filter((l) => l.startsWith("start")).at(-1) ?? "";
/** The modules (or mods of the version) the last UI was started with. */
const ran = (r: Root) => [...lastUi(r).matchAll(/\/(?:mods|tinkerglass\/modules)\/([^/]+)\//g)].map((m) => m[1]);
const versionDir = (r: Root) => join(r.dir, "vendor/tinkerglass", currentOf(r));
const healthy = (r: Root) => until(() => read(r, `${HOME}/run/session`).includes("healthy=1"));

function powerOff(r: Root) {
  for (const p of leftovers(r.dir)) try { process.kill(p.pid, "SIGKILL"); } catch (e) { if ((e as NodeJS.ErrnoException).code !== "ESRCH") throw e; }
  const run = `${HOME}/run`, mark = join(r.dir, "mounts", `${run}.tmpfs`);
  if (existsSync(mark)) {
    rmSync(join(r.dir, run), { recursive: true });
    renameSync(join(r.dir, "mounts", `${run}.under`), join(r.dir, run));
    unlinkSync(mark);
  }
  rmSync(join(r.dir, "tmp/tinkerglass-started"), { force: true });
  put(r, "props/ctl.log", "");
  put(r, "props/init.svc.dji_glasses", "running");
}
/** A start at power-on that becomes healthy, then the goggles go off. */
async function goodStart(r: Root, look = () => {}) {
  const c = session(r, "boot");
  await healthy(r);
  look();
  c.kill("SIGKILL");
  await exited(c);
  powerOff(r);
}
async function badStart(r: Root) {
  put(r, "ui.mode", "silent");
  await exited(session(r, "boot"));
  put(r, "ui.mode", "ok");
  powerOff(r);
}
async function cutStart(r: Root, at: string) {
  const c = session(withEnv(r, { TG_TEST_CUT: at }), "boot");
  await exited(c);
  assert.equal(c.signalCode, "SIGKILL", `tgd reached "${at}"`);
  await until(() => { powerOff(r); return leftovers(r.dir).length === 0; });
}

/** A power-on that ends in the rescue menu; `key` is what is chosen there. */
async function rescueStart(r: Root, key: string) {
  const before = read(r, "menu.log").split("start").length;
  const c = session(r, "boot");
  await until(() => read(r, "menu.log").split("start").length > before);
  put(r, "menu.send", key);
  await exited(c);
  powerOff(r);
}

describe("modules: what runs", () => {
  test("in the order of the set, from their own folders on /data, nothing put into the version; then remembered as good", async () => {
    const r = root();
    const home = add(r, { name: "home", offers: ["home 3 2"] }), rx = add(r, { name: "rx", needs: ["start 3", "home 2"] });
    choose(r, home, rx);
    const c = session(r, "boot");
    await healthy(r);
    const v = versionDir(r);
    assert.match(lastUi(r), new RegExp(`preload=${v}/lib/loader.so:${v}/core/display.so:${pathOf(r, home, "home.so")}:${pathOf(r, rx, "rx.so")} expect=3`));
    assert.equal(existsSync(join(v, "mods")), false);
    assert.ok(!existsSync(join(r.dir, `mounts/vendor/tinkerglass/${currentOf(r)}/mods.tmpfs`)));
    assert.ok(existsSync(join(r.dir, HOME, "run/rx")) && existsSync(join(r.dir, HOME, "data/rx")));
    assert.deepEqual(report(r), ["ran set", "module home runs", "module rx runs"]);
    await until(() => good(r) === set(r));
    assert.deepEqual([state(r, "attempts"), tries(r)], ["0", "0"]);
    assert.equal(tgd(r, "stop").ok, true);
    await exited(c);
    assert.ok(existsSync(pathOf(r, rx, "rx.so")), "the module itself stays");
    assert.equal(vendorRo(r), true);
  });

  test("the version of today, with its mods in it: no modules, whatever lies on /data", async () => {
    const r = makeRoot();
    installArmed(r);
    choose(r, add(r, { name: "home" }));
    await goodStart(r, () => assert.deepEqual(ran(r), ["demo"]));
    assert.equal(existsSync(join(r.dir, STATE, "module_tries")), false);
    const own = root(undefined, [{ path: "mods/own/x", data: "x" }]);
    choose(own, add(own, { name: "home" }));
    await goodStart(own, () => assert.deepEqual(ran(own), []));
    assert.match(log(own), /no modules: the version has mods\/own\/x itself/);
  });

  test("no set, an empty one, all of /data/tinkerglass/modules gone: the base alone, healthy", async () => {
    const r = root();
    await goodStart(r, () => assert.match(lastUi(r), /expect=1$/));
    mkdirSync(join(r.dir, MODS));
    choose(r);
    await goodStart(r, () => assert.match(lastUi(r), /expect=1$/));
    rmSync(join(r.dir, MODS), { recursive: true });
    await goodStart(r, () => assert.match(lastUi(r), /expect=1$/));
    assert.equal(state(r, "attempts"), "0");
  });

  test("/data wiped: DJI's screen, nothing of ours", async () => {
    const r = root();
    choose(r, add(r, { name: "home" }));
    rmSync(join(r.dir, HOME), { recursive: true });
    await exited(session(r, "boot"));
    assert.deepEqual([read(r, "ui.log"), read(r, "props/ctl.log")], ["", ""]);
  });
});

describe("modules: left out, the rest runs", () => {
  const cases: [string, (r: Root, line: string) => string | void, RegExp][] = [
    ["its folder is missing", (r, l) => rmSync(pathOf(r, l, "."), { recursive: true }), /^missing$/],
    ["a file is missing", (r, l) => rmSync(pathOf(r, l, "bad.so")), /damaged: bad\.so is missing/],
    ["a file is half written", (r, l) => writeFileSync(pathOf(r, l, "bad.so"), "ba"), /damaged: bad\.so has other content/],
    ["a file has one other byte", (r, l) => writeFileSync(pathOf(r, l, "bad.so"), "bad 1.0.1"), /damaged: bad\.so has other content/],
    ["a file has another mode", (r, l) => chmodSync(pathOf(r, l, "bad.so"), 0o600), /damaged: bad\.so has another mode/],
    ["its list is cut off", (r, l) => writeFileSync(pathOf(r, l, "list"), readFileSync(pathOf(r, l, "list"), "utf8").slice(0, 60)), /damaged: its list has other content/],
    ["it needs a newer base", (r) => add(r, { name: "bad", needs: ["start 4"] }), /^needs start 4$/],
    ["it needs one that is too old", (r) => add(r, { name: "bad", needs: ["start 1"] }), /^needs start 1$/],
    ["nobody offers what it needs", (r) => add(r, { name: "bad", needs: ["start 2", "home 1"] }), /^needs home 1$/],
    ["it does not say which base", (r) => add(r, { name: "bad", needs: [] }), /does not say which base/],
    ["a newer SDK", (r) => add(r, { name: "bad", sdk: "1.99.0" }), /SDK 1\.99\.0/],
    ["another SDK", (r) => add(r, { name: "bad", sdk: "2.0.0" }), /SDK 2\.0\.0/],
    ["a start file of its own", (r) => add(r, { name: "bad", extra: ["boot_rc bad.so"] }), /no boot_rc/],
    ["a path out of its folder", (r) => add(r, { name: "bad", extra: [`file ../x 0644 lib ${"0".repeat(64)} 1`] }), /bad path/],
    ["more libraries than there is room", (r) => {
      const files = Object.fromEntries(Array.from({ length: 31 }, (_, i) => [`l${i}.so`, `${i}`]));
      return add(r, { name: "bad", files });
    }, /too many files or libraries/],
  ];
  for (const [name, spoil, why] of cases)
    test(name, async () => {
      const r = root();
      const ok = add(r, { name: "home" });
      const first = add(r, { name: "bad" }), line = spoil(r, first) ?? first;
      choose(r, line, ok);
      await goodStart(r, () => {
        assert.deepEqual(ran(r), ["home"]);
        assert.match(report(r)[1].replace("module bad ", ""), why);
        assert.equal(report(r)[2], "module home runs");
      });
      assert.equal(good(r), "", "not remembered as good: a part is missing");
      assert.deepEqual([state(r, "attempts"), tries(r)], ["0", "0"]);
    });

  test("what needed it goes too, and what needed that; two that need each other run", async () => {
    const r = root();
    const home = add(r, { name: "home", offers: ["home 1 1"] });
    choose(r, add(r, { name: "c", needs: ["start 2", "b 1"] }), add(r, { name: "b", needs: ["start 2", "home 1"], offers: ["b 1 1"] }), home,
      add(r, { name: "x", needs: ["start 2", "y 1"], offers: ["x 1 1"] }), add(r, { name: "y", needs: ["start 2", "x 1"], offers: ["y 1 1"] }));
    writeFileSync(pathOf(r, home, "home.so"), "");
    await goodStart(r, () => assert.deepEqual(ran(r), ["x", "y"]));
  });

  test("a record this tgd does not know is skipped; a base whose offer cannot be read runs alone", async () => {
    const r = root();
    choose(r, add(r, { name: "home", extra: ["colour green and more words than any record here has got"] }));
    await goodStart(r, () => assert.deepEqual(ran(r), ["home"]));
    const b = root("offers start x\n");
    choose(b, add(b, { name: "home" }));
    await goodStart(b, () => assert.deepEqual([ran(b), report(b)], [[], ["ran set", "module home needs start 2"]]));
  });
});

describe("modules: after a failed start", () => {
  const two = (r: Root) => [add(r, { name: "home", version: "1.0.0" }), add(r, { name: "home", version: "2.0.0" })];

  test("a new set that fails twice: next the last good one, which then is the set again", async () => {
    const r = root(), [old, next] = two(r);
    choose(r, old);
    await goodStart(r);
    choose(r, next);
    await badStart(r);
    await badStart(r);
    assert.deepEqual([state(r, "attempts"), tries(r)], ["0", "2"]);
    await goodStart(r, () => assert.deepEqual(report(r), ["ran good", "module home runs"]));
    assert.equal(set(r), setText(old));
    await goodStart(r, () => assert.deepEqual(report(r), ["ran set", "module home runs"]));
  });

  test("the power goes in the first seconds of a new set: it has another try, with and without a good one before it", async () => {
    const r = root(), [old, next] = two(r);
    for (const line of [old, next]) {
      choose(r, line);
      await badStart(r);
      await goodStart(r, () => assert.deepEqual([report(r)[0], lastUi(r).includes(line.split(" ")[2])], ["ran set", true]));
      assert.equal(good(r), setText(line));
    }
  });

  test("set, good, rescue: 'Try again' starts from the beginning, 'Start without modules' stays until another set comes", async () => {
    const r = root(), [old, next] = two(r), third = add(r, { name: "home", version: "3.0.0" });
    choose(r, old);
    await goodStart(r);
    choose(r, next);
    const seen: string[] = [];
    for (let i = 0; i < 4; i++) { await badStart(r); seen.push(`${/\/(v\d)/.exec(lastUi(r).split("/modules/")[1] ?? "")?.[1]} ${state(r, "attempts")} ${tries(r)}`); }
    assert.deepEqual(seen, ["v2 0 1", "v2 0 2", "v1 0 3", "v1 0 4"]);
    await rescueStart(r, "a");
    assert.match(read(r, "menu.log"), /--why failed.*--modules 1/);
    assert.equal(tries(r), "0");
    for (let i = 0; i < 4; i++) await badStart(r);
    await rescueStart(r, "b");
    for (let i = 0; i < 3; i++) await goodStart(r, () => assert.deepEqual([ran(r), report(r)], [[], ["ran alone"]]));
    assert.equal(set(r), setText(next), "nothing of it is lost");
    choose(r, third);
    await goodStart(r, () => assert.deepEqual(report(r), ["ran set", "module home runs"]));
  });

  test("rescue is not answered: the base alone at the next power-on, then rescue again", async () => {
    const r = root();
    choose(r, add(r, { name: "home" }));
    await badStart(r);
    await badStart(r);
    const c = session(r, "boot");
    await until(() => read(r, "menu.log").includes("start"));
    c.kill("SIGKILL");
    await exited(c);
    powerOff(r);
    await goodStart(r, () => assert.deepEqual(report(r), ["ran alone"]));
    await rescueStart(r, "a");
    await goodStart(r, () => assert.deepEqual(ran(r), ["home"]));
  });

  test("the choice in rescue cannot be saved, or is cut off: nothing half done", async () => {
    const r = root();
    choose(r, add(r, { name: "home" }));
    await badStart(r);
    await badStart(r);
    await rescueStart(withEnv(r, { TG_TEST_FAIL: "module-count" }), "a");
    assert.deepEqual([tries(r), state(r, "rescue_tries"), state(r, "last_boot").includes("cannot save the choice")], ["2", "1", true]);
    put(r, `${STATE}/rescue_tries`, "0\n");
    await rescueStart(withEnv(r, { TG_TEST_CUT: "choice-modules" }), "a");
    assert.equal(tries(r), "0");
    await goodStart(r, () => assert.deepEqual(ran(r), ["home"]));
  });

  test("a chosen module is damaged and the good set is whole: that one runs. Neither is: what there is", async () => {
    const r = root(), [old, next] = two(r), rx = add(r, { name: "rx" });
    choose(r, old);
    await goodStart(r);
    choose(r, next, rx);
    writeFileSync(pathOf(r, next, "home.so"), "x");
    await goodStart(r, () => assert.deepEqual([ran(r), report(r)[0]], [["home"], "ran good"]));
    assert.equal(set(r), setText(old));
    choose(r, next, rx);                            // the same one again: it has its tries, too
    writeFileSync(pathOf(r, old, "home.so"), "x");
    await goodStart(r, () => assert.deepEqual([ran(r), report(r)[0]], [["rx"], "ran set"]));
    assert.equal(good(r), setText(old), "not remembered as good");
  });

  test("a folder others may write in, or that is a link: damaged. A pipe as the set does not hold the start up", async () => {
    const r = root(), line = add(r, { name: "home", files: { "home.so": "home", "sub/x": "x" } });
    choose(r, line);
    for (const at of [".", "sub", ".."]) {
      chmodSync(pathOf(r, line, at), 0o777);
      await goodStart(r, () => assert.match(report(r)[1], /not as it was made/, at));
      chmodSync(pathOf(r, line, at), 0o755);
    }
    renameSync(pathOf(r, line, "sub"), join(r.dir, "sub"));
    symlinkSync(join(r.dir, "sub"), pathOf(r, line, "sub"));
    await goodStart(r, () => assert.match(report(r)[1], /not as it was made/));
    unlinkSync(join(r.dir, MODS, "set"));
    execFileSync("mkfifo", [join(r.dir, MODS, "set")]);
    await rescueStart(r, "b");
    await goodStart(r, () => assert.deepEqual(report(r), ["ran alone"]));
  });

  test("they are read only when DJI's protection is off", async () => {
    const r = root(), line = add(r, { name: "home" });
    choose(r, line);
    await goodStart(r);
    const l = log(r);
    assert.ok(l.search(/permissive/i) >= 0 && l.search(/permissive/i) < l.search(/modules: 1 of 1 run/), l);
  });

  test("a set that is half written: the good one; both: rescue", async () => {
    const r = root(), [old, next] = two(r);
    choose(r, old);
    await goodStart(r);
    for (const cut of [setText(next).slice(0, 80), setText(next).replace("end\n", ""), "", "\0\0\0"]) {
      put(r, `${MODS}/set`, cut);
      await goodStart(r, () => assert.equal(report(r)[0], "ran good"));
      assert.equal(set(r), setText(old), "mended");
    }
    put(r, `${MODS}/set`, "x");
    put(r, `${MODS}/set.good`, "x");
    await rescueStart(r, "b");
    await goodStart(r, () => assert.deepEqual(ran(r), []));
  });

  test("the count cannot be read: rescue. It cannot be written: the base alone, and that start is counted as today", async () => {
    const r = root();
    choose(r, add(r, { name: "home" }));
    put(r, `${STATE}/module_tries`, "\0\0");
    await rescueStart(r, "a");
    await goodStart(r, () => assert.deepEqual(ran(r), ["home"]));
    put(r, "ui.mode", "silent");
    await exited(session(withEnv(r, { TG_TEST_FAIL: "module-count" }), "boot"));
    assert.deepEqual([ran(r), state(r, "attempts")], [[], "1"]);
  });

  test("where they are cannot be written down for the others: DJI's screen, counted, and the next start is as usual", async () => {
    const r = root();
    choose(r, add(r, { name: "home" }));
    await exited(session(withEnv(r, { TG_TEST_FAIL: "modules-report" }), "boot"));
    assert.equal(read(r, "ui.log"), "");
    assert.equal(read(r, `${HOME}/run/modules`), "", "no old one either");
    assert.deepEqual([state(r, "attempts"), tries(r)], ["0", "1"]);
    powerOff(r);
    await goodStart(r, () => assert.deepEqual(ran(r), ["home"]));
  });

  test("the storage is full, a module's folder cannot be made: counted, then rescue", async () => {
    const r = withEnv(root(), { TG_TEST_RUN_MOUNT_FAIL: "1", TG_TEST_RUN_FULL: "1" });
    choose(r, add(r, { name: "home" }));
    for (const n of ["1", "2"]) {
      await exited(session(r, "boot"));
      assert.deepEqual([read(r, "ui.log"), tries(r)], ["", n]);
      powerOff(r);
    }
    await rescueStart(r, "b");
    await goodStart(r, () => assert.deepEqual(ran(r), []));
  });

  test("no room for a new count: written over the old one", async () => {
    const r = root();
    choose(r, add(r, { name: "home" }));
    await goodStart(r);
    const full = withEnv(r, { TG_TEST_FAIL: "module-count-room" });
    await cutStart(full, "modules-counted");
    assert.equal(tries(r), "1");
    await goodStart(full, () => assert.deepEqual(ran(r), ["home"]));
    assert.equal(tries(r), "0");
  });

  test("the good set cannot be written: it runs all the same, and nothing is counted", async () => {
    const r = withEnv(root(), { TG_TEST_FAIL: "set-write" });
    choose(r, add(r, { name: "home" }));
    for (let i = 0; i < 2; i++) await goodStart(r, () => assert.deepEqual(ran(r), ["home"]));
    assert.deepEqual([good(r), tries(r)], ["", "0"]);
  });

  test("going back cannot be written: the good set keeps running, start after start", async () => {
    const r = root(), [old, next] = two(r);
    choose(r, old);
    await goodStart(r);
    choose(r, next);
    await badStart(r);
    await badStart(r);
    for (let i = 0; i < 3; i++) await goodStart(withEnv(r, { TG_TEST_FAIL: "set-write" }), () => assert.equal(report(r)[0], "ran good"));
    assert.equal(tries(r), "2");
  });

  test("a set a host wrote while the good one ran is not overwritten", async () => {
    const r = withEnv(root(), { TG_TEST_HEALTH_MS: "2500" }), [old, next] = two(r), third = add(r, { name: "home", version: "3.0.0" });
    choose(r, old);
    await goodStart(r);
    choose(r, next);
    await badStart(r);
    await badStart(r);
    const c = session(r, "boot");
    await until(() => read(r, `${HOME}/run/modules`).includes("ran good"));
    put(r, `${MODS}/set`, setText(third));
    await healthy(r);
    assert.equal(set(r), setText(third));
    c.kill("SIGKILL");
    await exited(c);
    powerOff(r);
    await goodStart(r, () => assert.equal(report(r)[0], "ran set"));
    assert.equal(good(r), setText(third), "it had its own tries");
  });
});

describe("modules: a chosen one does not run", () => {
  test("one that is there and cannot be read: a failed start with DJI's screen, not a damaged module; then as after any other", async () => {
    const r = root(), no = withEnv(r, { TG_TEST_FAIL: "module-read" });
    choose(r, add(r, { name: "home" }));
    for (const n of ["1", "2"]) {
      await exited(session(no, "boot"));
      assert.deepEqual([read(r, "ui.log"), tries(r), state(r, "attempts")], ["", n, "0"]);
      assert.match(state(r, "last_boot"), /the modules cannot be read/);
      powerOff(r);
    }
    await rescueStart(no, "a");
    await goodStart(r, () => assert.deepEqual(ran(r), ["home"]));
  });

  test("it is said on the screen, once, with the reason; not over a receiver's picture; nothing when all run", async () => {
    const said = (r: Root) => /--why module.*/.exec(read(r, "menu.log"))?.[0].replace(/ preload=.*/, "");
    const r = root(), home = add(r, { name: "home" }), rx = add(r, { name: "rx", version: "1.0.0" });
    choose(r, home, rx);
    writeFileSync(pathOf(r, rx, "rx.so"), "x");
    const c = session(r, "boot");
    await until(() => !!said(r));
    assert.equal(said(r), "--why module --part rx --reason damaged: rx.so has other content --instead 0");
    put(r, `${HOME}/run/reload.req`, "1");
    await until(() => read(r, "ui.log").split("start").length === 3);
    await healthy(r);
    assert.equal(tgd(r, "stop").ok, true);
    await exited(c);
    assert.equal(read(r, "menu.log").match(/--why module/g)?.length, 1);
    const all = root();
    choose(all, add(all, { name: "home" }));
    await goodStart(all, () => assert.equal(said(all), undefined));
  });
});

describe("modules: the power goes", () => {
  test("during a start: the try stays counted, nothing is half done", async () => {
    for (const at of ["modules-counted", "start-counted", "modules-named"]) {
      const r = root(), line = add(r, { name: "home" });
      choose(r, line);
      await cutStart(r, at);
      assert.deepEqual([state(r, "attempts"), tries(r)], ["0", "1"], at);
      assert.equal(readFileSync(pathOf(r, line, "home.so"), "utf8"), "home 1.0.0");
      await goodStart(r, () => assert.deepEqual(ran(r), ["home"], at));
    }
  });

  test("while a start is called good, and at each step of going back: the next one runs what works", async () => {
    const r = root(), old = add(r, { name: "home" });
    choose(r, old);
    await cutStart(r, "modules-good");
    await goodStart(r, () => assert.equal(report(r)[0], "ran set"));
    for (const at of ["modules-back", "modules-back-set"]) for (const fails of [2, 3]) {
      choose(r, add(r, { name: "home", version: "2.0.0" }));
      for (let i = 0; i < fails; i++) await badStart(r);
      await cutStart(r, at);
      await goodStart(r, () => assert.deepEqual([report(r)[1], ran(r)], ["module home runs", ["home"]], at));
      assert.deepEqual([set(r), good(r), tries(r)], [setText(old), setText(old), "0"], at);
    }
  });

  test("while a host adds a module: the old set runs", async () => {
    const r = root(), old = add(r, { name: "home" });
    choose(r, old);
    await goodStart(r);
    const next = add(r, { name: "rx" });
    rmSync(pathOf(r, next, "rx.so"));              // cut off before its last file
    put(r, `${MODS}/set.new`, setText(old, next).slice(0, 50));
    await goodStart(r, () => assert.deepEqual(ran(r), ["home"]));
  });
});

describe("modules: a session that runs", () => {
  test("a host changes them: the UI starts anew with the new ones, without DJI's in between", async () => {
    const r = root(), home = add(r, { name: "home" });
    choose(r, home);
    const c = session(r, "boot");
    await healthy(r);
    choose(r, home, add(r, { name: "rx" }));
    put(r, `${HOME}/run/switch.req`, "1\n");
    await until(() => ran(r).join() === "home,rx");
    await healthy(r);
    assert.ok(!/ctl\.start dji_glasses/.test(read(r, "props/ctl.log")));
    assert.deepEqual(report(r), ["ran set", "module home runs", "module rx runs"]);
    assert.equal(tgd(r, "stop").ok, true);
    await exited(c);
  });

  test("a second start changes nothing; stopped by a host before it is healthy: nothing is counted", async () => {
    const r = root();
    choose(r, add(r, { name: "home" }));
    const c = session(withEnv(r, { TG_TEST_HEALTH_MS: "20000" }), "boot");
    await until(() => read(r, "ui.log").includes("start"));
    assert.match(tgd(r, "start").line, /already running/);
    assert.deepEqual(report(r), ["ran set", "module home runs"]);
    assert.equal(tgd(r, "stop").ok, true);
    await exited(c);
    assert.deepEqual([state(r, "attempts"), tries(r), good(r)], ["0", "0", ""]);
  });

  test("a killed session's modules: the version is still whole, and removing it leaves the modules", async () => {
    const r = root(), line = add(r, { name: "home" });
    choose(r, line);
    const c = session(r, "boot");
    await healthy(r);
    c.kill("SIGKILL");
    await exited(c);
    for (const p of leftovers(r.dir)) process.kill(p.pid, "SIGKILL");
    await until(() => leftovers(r.dir).length === 0);
    const st = stage(r, { files: base() }), at = join(r.dir, HOME, "stage/index");
    writeFileSync(at, readFileSync(at, "utf8").split("\n").filter((l) => !/demo/.test(l)).join("\n"));
    assert.equal(tgd(r, "commit", st).ok, true);
    assert.doesNotMatch(log(r), /is not whole/);
    assert.equal(tgd(r, "uninstall").ok, true);
    assert.equal(readFileSync(pathOf(r, line, "home.so"), "utf8"), "home 1.0.0");
  });
});

describe("modules: programs and names", () => {
  test("the services' program is started from the module that brings it; a module's app ends with the session", async () => {
    const r = root();
    const core = `#!/bin/sh\necho "$0" >> "$TG_ROOT/core.log"\ntrap 'exit 0' TERM\nwhile [ -d "$TG_ROOT" ]; do sleep 0.05; done\n`;
    const sc = add(r, { name: "screencast", files: { "bin/tinkerglass_core": core } });
    const app = add(r, { name: "app", files: { "app.so": "app", "bin/app": readFileSync("/bin/sleep") } });
    choose(r, sc, app);
    const c = session(r, "boot");
    await healthy(r);
    await until(() => read(r, "core.log").trim() === pathOf(r, sc, "bin/tinkerglass_core"));
    const a = spawn(pathOf(r, app, "bin/app"), ["60"], { stdio: "ignore" }), other = spawn("/bin/sleep", ["60"], { stdio: "ignore" });
    await until(() => !!a.pid && !!other.pid);
    assert.equal(tgd(r, "stop").ok, true);
    await exited(a);
    assert.equal(a.signalCode, "SIGTERM");
    assert.equal(other.exitCode ?? other.signalCode, null, "a program that is not ours is left alone");
    other.kill();
    await exited(c);
  });

  test("menu and settings: the base's and each running module's own lines in one file; gone again with the base alone", async () => {
    const r = root(undefined, [{ path: "settings", data: "tinkerglass-settings\t1\nmod\tcore.x\tX\n", label: "file" }]);
    const of = (n: string, more = "") => ({ name: n, files: { [`${n}.so`]: n, menu: `${n}.0\t10\t${n}\t\t\tmods/${n}/bin/${n}\t\n`,
      settings: `tinkerglass-settings\t1\nmod\t${n}\t${n}\nbool\t${n}\ton\t1\tOn\n${more}` } });
    const home = add(r, of("home", "bool\tcore.x\tevil\t1\tE\nbool\thome2\tk\t1\tK\n")), rx = add(r, of("rx")), none = add(r, { name: "none" }), bad = add(r, of("bad"));
    writeFileSync(pathOf(r, bad, "bad.so"), "x");
    choose(r, home, rx, none, bad);
    await goodStart(r, () => {
      assert.equal(read(r, `${HOME}/run/modules.menu`), "home.0\t10\thome\t\t\tmods/home/bin/home\t\nrx.0\t10\trx\t\t\tmods/rx/bin/rx\t\n");
      assert.equal(read(r, `${HOME}/run/modules.settings`), ["tinkerglass-settings\t1", "mod\tcore.x\tX", "mod\thome\thome", "bool\thome\ton\t1\tOn", "mod\trx\trx", "bool\trx\ton\t1\tOn", ""].join("\n"));
      assert.deepEqual(tgd(r, "stop").ok, true);
    });
    choose(r);
    await goodStart(r, () => assert.deepEqual(["menu", "settings"].map((f) => existsSync(join(r.dir, HOME, `run/modules.${f}`))), [false, false]));
  });

  test("settings larger than their readers take: that module's are not in it, the rest runs", async () => {
    const r = root(undefined, [{ path: "settings", data: "tinkerglass-settings\t1\n", label: "file" }]);
    const big = add(r, { name: "big", files: { settings: `bool\tbig\tk\t1\t${"x".repeat(200)}\n`.repeat(400) } }), rx = add(r, { name: "rx", files: { settings: "mod\trx\tRX\n" } });
    choose(r, big, rx);
    await goodStart(r, () => assert.equal(read(r, `${HOME}/run/modules.settings`), "tinkerglass-settings\t1\nmod\trx\tRX\n"));
    assert.match(log(r), /module big: no room for its settings/);
  });

  test("they cannot be written: a failed start with DJI's screen, as when the folders cannot", async () => {
    const r = root(), no = withEnv(r, { TG_TEST_FAIL: "modules-lists" });
    choose(r, add(r, { name: "home" }));
    await exited(session(no, "boot"));
    assert.deepEqual([read(r, "ui.log"), tries(r), state(r, "attempts")], ["", "1", "0"]);
    powerOff(r);
    await goodStart(r, () => assert.deepEqual(ran(r), ["home"]));
  });

  test("a module that crashes the UI is named", async () => {
    const r = root(), line = add(r, { name: "home" });
    choose(r, line);
    writeFileSync(join(r.dir, "system/bin/dji_glasses"), `#!/bin/sh\necho "init ${pathOf(r, line, "home.so")}" > "$TG_ROOT/${HOME}/run/breadcrumb"\nkill -SEGV $$\n`);
    await exited(session(r, "boot"));
    assert.match(state(r, "last_crash"), /suspect=home; died during init/);
  });
});

// The menu, the console, the hub and the whole core.display: the module `core` brings them, and Home needs it. The base has a small
// core/display.so of its own, for the rescue menu and for itself.
describe("modules: the module core", () => {
  const HUB = `#!/bin/sh\necho "$0" >> "$TG_ROOT/hub.log"\ntrap 'exit 0' TERM\nwhile [ -d "$TG_ROOT" ]; do sleep 0.05; done\n`;
  const core = (r: Root, m: Partial<Mod> = {}) => add(r, { name: "core", needs: ["start 3"], offers: ["core 1 1"], extra: ["mod core.menu 9.0.0 core"], ...m,
    files: { "display.so": "the whole one", "menu.so": "menu", "bin/tinkerglass_hub": HUB, menu: "core.settings.0\t1\tnew\t\tcore/assets/i\tcore/bin/s\t\n",
      settings: "mod\tcore.display\tnew\nbool\tcore.display\tb\t1\tB\nmod\tcorex\tnot its own\n", ...m.files } });
  const home = (r: Root) => add(r, { name: "home", needs: ["start 3", "core 1"], offers: ["home 1 1"] });
  /** What the last UI was started with, without the folders above. */
  const libs = (r: Root) => (/preload=(\S*)/.exec(lastUi(r))?.[1] ?? "").split(":").map((l) => l.replace(versionDir(r), "base").replace(join(r.dir, MODS), "").replace(/\/v[^/]+/, ""));
  const BASE_ONLY = ["base/lib/loader.so", "base/core/display.so"];

  test("its screen library in the place of the base's, its hub, its lines for the base's; with the base alone the base's own", async () => {
    const r = root(undefined, [{ path: "settings", data: "tinkerglass-settings\t1\nmod\tcore.display\told\nbool\tcore.display\ta\t1\tA\n", label: "file" }]);
    choose(r, core(r), home(r));
    await goodStart(r, () => {
      assert.deepEqual(libs(r), ["base/lib/loader.so", "/core/display.so", "/core/menu.so", "/home/home.so"]);
      assert.match(lastUi(r), / expect=3/);
      assert.match(read(r, "hub.log"), /modules\/core\/v1\.0\.0-[0-9a-f]{8}\/bin\/tinkerglass_hub\n$/);
      assert.equal(read(r, `${HOME}/run/modules.settings`), "tinkerglass-settings\t1\nmod\tcore.display\tnew\nbool\tcore.display\tb\t1\tB\n");
      assert.equal(read(r, `${HOME}/run/modules.menu`), "core.settings.0\t1\tnew\t\tcore/assets/i\tcore/bin/s\t\n");
      assert.equal(tgd(r, "stop").ok, true);
    });
    choose(r);
    rmSync(join(r.dir, "hub.log"));
    await goodStart(r, () => assert.deepEqual([libs(r), existsSync(join(r.dir, "hub.log"))], [BASE_ONLY, false]));
  });

  const cases: [string, (r: Root, line: string) => string | void, RegExp][] = [
    ["missing", (r, l) => rmSync(pathOf(r, l, "."), { recursive: true }), /^missing$/],
    ["without its screen library", (r, l) => rmSync(pathOf(r, l, "display.so")), /damaged: display\.so is missing/],
    ["half written", (r, l) => writeFileSync(pathOf(r, l, "display.so"), "the wh"), /damaged: display\.so has other content/],
    ["too new for the base", (r) => core(r, { needs: ["start 4"] }), /^needs start 4$/],
    ["too old for the base", (r) => core(r, { needs: ["start 1"] }), /^needs start 1$/],
  ];
  for (const [name, spoil, why] of cases)
    test(`it is ${name}: the base alone, with its own screen library, and Home goes too`, async () => {
      const r = root(), first = core(r), line = spoil(r, first) ?? first;
      choose(r, line, home(r));
      await goodStart(r, () => {
        assert.deepEqual([libs(r), existsSync(join(r.dir, "hub.log"))], [BASE_ONLY, false]);
        assert.match(report(r)[1].replace("module core ", ""), why);
        assert.equal(report(r)[2], "module home needs core 1");
      });
    });

  test("too old for Home: Home alone is left out", async () => {
    const r = root();
    choose(r, core(r), add(r, { name: "home", needs: ["start 3", "core 2"] }));
    await goodStart(r, () => assert.deepEqual(libs(r), ["base/lib/loader.so", "/core/display.so", "/core/menu.so"]));
  });

  test("it keeps the screen dark: rescue comes with the base's own library; it crashes: its part is named", async () => {
    const r = root(), line = core(r);
    choose(r, line, home(r));
    await badStart(r);
    await badStart(r);
    assert.deepEqual(libs(r).slice(0, 2), ["base/lib/loader.so", "/core/display.so"]);
    await rescueStart(r, "b");
    assert.deepEqual(libs(r), BASE_ONLY);
    await goodStart(r, () => assert.deepEqual(libs(r), BASE_ONLY));
    const c = root(), l = core(c);
    choose(c, l);
    writeFileSync(join(c.dir, "system/bin/dji_glasses"), `#!/bin/sh\necho "init ${pathOf(c, l, "menu.so")}" > "$TG_ROOT/${HOME}/run/breadcrumb"\nkill -SEGV $$\n`);
    await exited(session(c, "boot"));
    assert.match(state(c, "last_crash"), /suspect=core\.menu; died during init/);
  });

  test("a base that has the menu and the hub itself: each once, the module's; and the link is always the base's", async () => {
    const link = `#!/bin/sh\necho "$0" >> "$TG_ROOT/link.log"\ntrap 'exit 0' TERM\nwhile [ -d "$TG_ROOT" ]; do sleep 0.05; done\n`;
    const r = root(undefined, [{ path: device.files.link, data: link, mode: "0755", label: "exec" }, { path: "core/menu.so", data: "old", label: "lib" }, { path: device.files.hub, data: "#!/bin/sh\nexit 3\n", mode: "0755", label: "exec" }]);
    choose(r, core(r, { files: { "bin/tinkerglass_link": "#!/bin/sh\nexit 4\n" } }));
    await goodStart(r, () => {
      assert.deepEqual(libs(r), ["base/lib/loader.so", "/core/display.so", "/core/menu.so"]);
      assert.match(read(r, "hub.log"), /modules\/core/);
    });
    assert.equal(read(r, "link.log").trim(), join(versionDir(r), device.files.link));
  });

  // On the goggles: healthy 35 s after the start, good two minutes later
  const slow = (r: Root) => withEnv(r, { TG_TEST_HEALTH_MS: "300", TG_TEST_SET_LASTED_MS: "2500" });
  const other = (r: Root) => { const [old, next] = ["1.0.0", "2.0.0"].map((version) => add(r, { name: "home", version })); put(r, `${MODS}/set.good`, setText(old)); choose(r, next); return [setText(old), setText(next)]; };

  test("healthy is not yet good: only a set that lasted is remembered", async () => {
    const r = slow(root()), [old, next] = other(r), c = session(r, "boot");
    await healthy(r);
    assert.deepEqual([good(r), tries(r), state(r, "attempts")], [old, "0", "0"]);
    await until(() => good(r) === next);
    assert.equal(tries(r), "0");
    c.kill("SIGKILL"); await exited(c); powerOff(r);
  });

  test("healthy, and then its screen ends again and again: a failed start, and after two the last good set", async () => {
    const r = slow(root()), [old, next] = other(r);
    for (const n of ["1", "2"]) {
      put(r, "ui.mode", "late-crash");
      assert.equal(await exited(session(r, "boot")), 1);
      assert.deepEqual([good(r), set(r), tries(r), state(r, "attempts")], [old, next, n, "0"]);
      powerOff(r);
    }
    put(r, "ui.mode", "ok");
    const c = session(r, "boot");
    await healthy(r);
    assert.match(lastUi(r), /\/home\/v1\.0\.0-/);
    assert.deepEqual([set(r), tries(r)], [old, "0"]);
    c.kill("SIGKILL"); await exited(c); powerOff(r);
  });

  test("the same in a load, which no power-on counts", async () => {
    const r = slow(root()), [old, next] = other(r);
    put(r, "ui.mode", "late-crash");
    assert.equal(await exited(session(r, "start")), 1);
    assert.deepEqual([good(r), set(r), tries(r)], [old, next, "1"]);
  });

  test("switched off before it has lasted: no failed start, however often", async () => {
    const r = slow(root()), [old, next] = other(r);
    for (let i = 0; i < 4; i++) {
      await goodStart(r);
      assert.deepEqual([good(r), set(r), tries(r)], [old, next, "0"]);
      assert.match(lastUi(r), /\/home\/v2\.0\.0-/);
    }
  });

  test("a try that Home counted before its restart goes back once the screen is healthy", async () => {
    const r = slow(root()), [old, next] = other(r);
    put(r, `${STATE}/module_tries`, `1 ${sha(next)}\n`);
    const c = session(r, "start");
    await healthy(r);
    assert.deepEqual([tries(r), good(r)], ["0", old]);
    await until(() => good(r) === next);
    assert.equal(tgd(r, "stop").ok, true);
    await exited(c);
  });

  test("starts that were cut short, with healthy ones between them, do not add up", async () => {
    const r = slow(root()), [old, next] = other(r);
    for (let i = 0; i < 3; i++) {
      await cutStart(r, "modules-counted");
      assert.equal(tries(r), "1");
      await goodStart(r);
      assert.deepEqual([set(r), good(r), tries(r)], [next, old, "0"]);
      assert.match(lastUi(r), /\/home\/v2\.0\.0-/);
    }
  });

  test("counted as failed, and the screen goes on: healthy once more does not take it back, only to last does", async () => {
    const r = withEnv(slow(root()), { TG_TEST_CRASH_WINDOW_MS: "0" }), [, next] = other(r);
    put(r, "ui.mode", "late-crash");
    const c = session(r, "start"), starts = () => read(r, "ui.log").split("\n").filter((l) => l.startsWith("start")).length;
    await until(() => /a failed start \(1\)/.test(log(r)));
    const n = starts();
    await until(() => starts() >= n + 2);       // the one in between was healthy
    assert.equal(tries(r), "1");
    put(r, "ui.mode", "ok");
    await until(() => good(r) === next, 12_000);
    assert.equal(tries(r), "0");
    assert.equal(tgd(r, "stop").ok, true);
    await exited(c);
  });

  test("another set is written meanwhile: neither its tries nor the last good one are touched", async () => {
    for (const mode of ["late-crash", "ok"]) {
      const r = withEnv(slow(root()), { TG_TEST_SET_LASTED_MS: "1500" }), [old] = other(r), third = setText(add(r, { name: "home", version: "3.0.0" })), its = `1 ${sha(third)}`;
      put(r, "ui.mode", mode);
      const c = session(r, "start");
      await healthy(r);
      put(r, `${MODS}/set`, third);
      put(r, `${STATE}/module_tries`, `${its}\n`);
      if (mode === "ok") { await sleep(2500); c.kill("SIGKILL"); }
      await exited(c);
      assert.deepEqual([set(r), good(r), state(r, "module_tries")], [third, old, its], mode);
      powerOff(r);
    }
  });

  test("back on the last good set, which then does not last: its first failed start, not the third", async () => {
    const r = slow(root()), [old, next] = other(r);
    put(r, `${STATE}/module_tries`, `2 ${sha(next)}\n`);
    put(r, "ui.mode", "late-crash");
    assert.equal(await exited(session(r, "boot")), 1);
    assert.deepEqual([set(r), state(r, "module_tries")], [old, `1 ${sha(old)}`]);
  });

  test("it has lasted, and only then its screen ends again and again: it stays the good one", async () => {
    const r = slow(root()), [, next] = other(r), c = session(r, "start");
    await until(() => good(r) === next);
    put(r, "ui.mode", "late-crash");
    process.kill(Number(/ui=(\d+)/.exec(read(r, `${HOME}/run/session`))![1]), "SIGKILL");
    assert.equal(await exited(c), 1);
    assert.deepEqual([good(r), tries(r)], [next, "0"]);
  });

  test("the time to last is one healthy screen's: it does not go on while the next one starts", async () => {
    const r = withEnv(slow(root()), { TG_TEST_HEALTH_MS: "700", TG_TEST_SET_LASTED_MS: "500" }), [old] = other(r);
    put(r, "ui.mode", "late-crash");
    assert.equal(await exited(session(r, "start")), 1);
    assert.deepEqual([good(r), tries(r)], [old, "1"]);
  });
});
