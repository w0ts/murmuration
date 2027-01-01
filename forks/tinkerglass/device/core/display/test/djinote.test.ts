// djinote.c: the base says by itself whether a DJI aircraft is linked, armed or lost, and never more than is known.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { linuxC } from "../../../../host/testing.ts";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../../host/leftovers.ts";

const { after, before, test } = linuxC;

const HERE = dirname(fileURLToPath(import.meta.url));
const DEVICE = resolve(HERE, "../../..");
const TMP = tmpDir("djinote-");
const BIN = join(TMP, "djinote");
const CFLAGS = ["-O1", "-g", "-Wall", "-Wextra", "-Werror", "-std=gnu11", "-DTG_HOST", `-I${DEVICE}/sdk`, `-I${DEVICE}/runtime/common`];
before(() => {
  execFileSync("cc", [...CFLAGS, "-shared", "-fPIC", "-o", join(TMP, "libdji.so"), resolve(HERE, "djinote_lib.c")]);
  execFileSync("cc", ["-O1", "-std=gnu11", "-DTG_HOST", `-I${DEVICE}/sdk`, "-c", "-o", join(TMP, "tgc.o"), join(DEVICE, "runtime/common/tgc.c")]);
  execFileSync("cc", [...CFLAGS, "-rdynamic", "-o", BIN, resolve(HERE, "djinote_driver.c"), resolve(HERE, "../djinote.c"),
    join(TMP, "tgc.o"), `-L${TMP}`, "-ldji", `-Wl,-rpath,${TMP}`, "-ldl", "-lpthread"]);
});
after(() => rmSync(TMP, { recursive: true, force: true }));

const pure = (lines: string[], was = "") =>
  execFileSync(BIN, ["pure"], { input: lines.join("\n") + "\n", env: { ...process.env, WAS: was } }).toString().trim().split("\n");

test("nobody is linked: only when DJI's radio itself has said it twice", () => {
  assert.deepEqual(pure(["s 0 0 - 5000"]), ["-1 -1 0 0"], "the UI begins with 'not connected': that says nothing");
  assert.deepEqual(pure(["s 0 0 6 500"]), ["-1 -1 0 0"], "once");
  assert.deepEqual(pure(["s 0 0 6 1500"]), ["0 0 0 1"]);
  assert.deepEqual(pure(["s 0 0 4 5000"]), ["-1 -1 0 0"], "the radio says linked, the UI does not");
  assert.deepEqual(pure(["s 0 0 6 1500", "s 0 0 - 3000", "s 0 0 6 1500"]), ["0 0 0 1", "-1 -1 0 1", "0 0 0 1"], "the radio falls silent");
  assert.deepEqual(pure(["s -1 0 6 5000"]), ["-1 -1 0 0"], "the UI cannot be asked");
});

test("a linked aircraft is armed or not known, never disarmed", () => {
  assert.deepEqual(pure(["s 1 0 4 1000", "s 1 1 4 1000", "s 1 0 4 1000"]), ["1 -1 0 1", "1 1 0 1", "1 -1 0 1"]);
});

test("a loss stays until one is linked again, and armed stays for 10 s", () => {
  assert.deepEqual(pure(["s 1 1 4 1000", "s 0 1 6 5000", "s 0 1 6 6000", "s 0 0 6 600000", "s 1 0 4 500", "s 0 0 6 2000"]),
    ["1 1 0 1", "0 1 1 1", "0 -1 1 1", "0 -1 1 1", "1 -1 0 1", "0 -1 2 1"]);
});

test("what the UI before this one left", () => {
  const nobody = ["begin 1", "s 0 0 6 1500"];
  assert.deepEqual(pure(nobody, "linked=1\narmed=-1\nlost=0\nlosses=2\n"), ["0 -1 3 1"], "it was linked: it may be flying");
  assert.deepEqual(pure(nobody, "linked=0\narmed=-1\nlost=2\nlosses=2\n"), ["0 -1 2 1"], "the loss is still open");
  assert.deepEqual(pure(nobody, "linked=0\narmed=0\nlost=0\nlosses=1\n"), ["0 0 0 1"]);
  assert.deepEqual(pure(nobody, "linked=-1\narmed=-1\nlost=0\nlosses=0\n"), ["0 0 0 1"], "not known before: known now");
});

const BOOT = existsSync("/proc/sys/kernel/random/boot_id") ? readFileSync("/proc/sys/kernel/random/boot_id", "utf8").trim() : "";
let n = 0;
function real(lines: string[], o: { was?: string; library?: string } = {}) {
  const root = join(TMP, `root${n++}`), file = join(root, "data/tinkerglass/run/radio/dji");
  mkdirSync(join(root, "data/tinkerglass/run"), { recursive: true });
  if (o.was !== undefined) { mkdirSync(dirname(file)); writeFileSync(file, o.was); }
  return execFileSync(BIN, ["real", ...(o.library ? [o.library] : [])], { input: lines.join("\n") + "\n", env: { ...process.env, TG_ROOT: root } }).toString().trim().split("\n");
}

const at = (said: string) => Number(/ at=(\d+)/.exec(said)?.[1]);
const inMemory = (dir: string) => execFileSync("stat", ["-f", "-c", "%T", dir]).toString().trim() === "tmpfs";
test("the time goes on while nothing changes, in memory only: the readers take an old word for unknown", () => {
  const [first, second] = real(["0 0 6 1500", "0 0 6 5000"]), went = at(second!) - at(first!);
  if (inMemory(TMP)) assert.ok(went >= 2000 && went <= 6500, `${went} ms`);
  else assert.equal(went, 0, "not on flash");
});

test("in the UI: nothing before anything is known, then the file as goggles.sh and Home read it", () => {
  const [before, free, linked, lost] = real(["0 0 -1 600", "0 0 6 1500", "1 0 4 600", "0 0 6 1500"]);
  assert.match(before!, /\|none$/);
  const pid = free!.split("|")[0];
  assert.equal(free, `${pid}|boot=${BOOT} pid=${pid} linked=0 armed=0 lost=0 aloft=0 losses=0 unit=0 owes=0 type=0 aircraft= heard=1 by=base at=${at(free!)} `);
  assert.ok(Math.abs(Number(readFileSync("/proc/uptime", "utf8").split(" ")[0]) * 1000 - at(free!)) < 60000, "since power-on");
  assert.match(linked!, / linked=1 armed=-1 lost=0 /);
  assert.match(lost!, / linked=0 armed=-1 lost=1 aloft=0 losses=1 unit=0 owes=1 /);
});

test("a loss says whether its motors were on, also to the UI after this one", () => {
  assert.match(real(["1 1 4 600", "0 0 6 1500"])[1]!, / linked=0 armed=1 lost=1 aloft=1 /);
  const was = (rest: string) => `boot=${BOOT}\npid=1\n${rest}`;
  assert.match(real(["0 0 6 1500"], { was: was("linked=1\narmed=1\nlost=0\naloft=0\nlosses=0\n") })[0]!, / lost=1 aloft=1 /);
  assert.match(real(["0 0 6 1500"], { was: was("linked=0\narmed=-1\nlost=1\naloft=1\nlosses=1\n") })[0]!, / lost=1 aloft=1 /);
  assert.match(real(["0 0 6 1500"], { was: was("linked=0\narmed=-1\nlost=1\naloft=0\nlosses=1\n") })[0]!, / lost=1 aloft=0 /);
});

test("a file of this power-on counts, one of an earlier power-on does not", () => {
  const was = (boot: string) => `boot=${boot}\npid=1\nlinked=1\narmed=-1\nlost=0\nlosses=0\n`;
  assert.match(real(["0 0 6 1500"], { was: was(BOOT) })[0]!, / linked=0 armed=-1 lost=1 /);
  assert.match(real(["0 0 6 1500"], { was: was("other") })[0]!, / linked=0 armed=0 lost=0 /);
});

test("with Home's library in the UI the base writes nothing", () => {
  for (const at of ["mods/home/lib", "modules/home/v1.0.0-0123abcd/lib"]) {
    mkdirSync(join(TMP, at), { recursive: true });
    cpSync(join(TMP, "libdji.so"), join(TMP, at, "home.so"));
    assert.match(real(["0 0 6 1500"], { library: join(TMP, at, "home.so") })[0]!, /\|none$/, at);
    assert.match(real(["0 0 6 1500"], { library: join(TMP, at, "home.so"), was: "x=1\n" })[0]!, /\|x=1$/, at);
  }
});
