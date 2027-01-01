// The one place where the settings menu, the link and tgd write a part's settings (tgc_cfg_set): a file that cannot be read is never
// taken for an empty one, and of a damaged one there is a copy beside it first.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { ccSanitized, linuxC } from "../../../../host/testing.ts";
import { tmpDir } from "../../../../host/leftovers.ts";

const { before, after, beforeEach, test } = linuxC;
const root = resolve(dirname(fileURLToPath(import.meta.url)), "../../../..");
const tmp = tmpDir("cfg-set-"), driver = join(tmp, "cfg_set"), folder = join(tmp, "data/tinkerglass/config"), file = join(folder, "example.conf");
const keys = ["a", "b", "c", "d"];

before(() => {
  ccSanitized(driver, join(root, "device/runtime/common/test/cfg_set.c"), ["-DTG_HOST", "-O1", "-g", "-Wall", "-Wextra", "-Wno-format-truncation", "-std=gnu11",
    "-I", join(root, "device/sdk"), "-I", join(root, "device/runtime/common")]);
  mkdirSync(join(tmp, "vendor/tinkerglass/current"), { recursive: true });
  writeFileSync(join(tmp, "vendor/tinkerglass/current/settings"),
    `tinkerglass-settings\t1\nmod\texample\tExample\n${keys.map((k) => `int\texample\t${k}\t0\t${k}\t0|9999|1|\n`).join("")}string\texample\tname\t\tName\n` +
    "mod\tdoor\tDoor\n" +
    "bool\tdoor\tgps\t1\tGPS\t\nlive\tdoor\tgps\nunsure\tdoor\tgps\t0\n" +
    "enum\tdoor\tpower\t200 mW\tPower\t25 mW|200 mW\nunsure\tdoor\tpower\t25 mW\nwhen\tdoor\tpower\tgps\t1\n" +
    "int\tdoor\tvolume\t50\tVolume\t0|100|1|\nlive\tdoor\tvolume\n" +
    // a list with unsure values that the settings do not have
    "mod\tbad\tBad\n" +
    "bool\tbad\ton\t1\tOn\t\nunsure\tbad\ton\tmaybe\n" +
    "enum\tbad\tpower\t200 mW\tPower\t25 mW|100 mW|200 mW\nunsure\tbad\tpower\t5 mW\n" +
    "int\tbad\tvolume\t50\tVolume\t0|100|1|\n");
});
beforeEach(() => { rmSync(join(tmp, "data"), { recursive: true, force: true }); mkdirSync(folder, { recursive: true }); });
after(() => rmSync(tmp, { recursive: true, force: true }));

const env = (more = {}) => ({ ...process.env, TG_ROOT: tmp, ...more });
const set = (key: string, value: string, more = {}) => execFileSync(driver, ["set", "example", key, value], { env: env(more), encoding: "utf8" }).trim();
const door = join(folder, "door.conf");
const see = (more = {}) => execFileSync(driver, ["get", "door", "gps,power,volume", "x"], { env: env(more), encoding: "utf8" });
const setDoor = (key: string, value: string) => execFileSync(driver, ["set", "door", key, value], { env: env(), encoding: "utf8" }).trim();
const text = (name = file) => readFileSync(name, "utf8");
const copies = () => readdirSync(folder).filter((n) => n !== ".lock" && n !== "example.conf").sort();

test("a missing file is no fault, an empty one has no copy, and a whole one keeps its other lines", () => {
  assert.equal(set("a", "1"), "0");
  assert.equal(text(), "a=1\n");
  writeFileSync(file, "");
  assert.equal(set("b", "2"), "0");
  writeFileSync(file, "# by hand\nother=x\nb=2\n");
  assert.equal(set("b", "3"), "0");
  assert.equal(text(), "# by hand\nother=x\nb=3\n");
  assert.deepEqual(copies(), []);
});

test("one that cannot be read stays, the caller hears why, and the next try goes through", () => {
  writeFileSync(file, "a=1\nb=2\n");
  chmodSync(file, 0);
  assert.match(set("a", "5"), /^-1 EACCES /);
  chmodSync(file, 0o644);
  assert.equal(text(), "a=1\nb=2\n");
  assert.equal(set("a", "5"), "0");
  assert.equal(text(), "a=5\nb=2\n");
  assert.deepEqual(copies(), []);
  assert.match(set("a", "6", { BAD_AFTER: "4" }), /^-1 EIO /, "it breaks off after the first line");
  assert.equal(text(), "a=5\nb=2\n");
  rmSync(file);
  mkdirSync(file);
  assert.match(set("a", "5"), /^-1 EISDIR /);
});

test("of a damaged one there is a copy beside it, once for each, and its good lines stay", () => {
  const long = "a=1\n" + "x=y\n".repeat(3000) + "b=2\n";
  const cases: [string, string, string][] = [
    ["\0".repeat(200), "a=5\n", "zeros"],
    ["b=2\n\0\0\0\nname=me\nc=3\n", "b=2\nname=me\nc=3\na=5\n", "zeros in the middle"],
    ["b=2\nname=m\0\nc=3\n", "b=2\nc=3\na=5\n", "a zero in a line"],
    ["b=2\nname=me\nc=1", "b=2\nname=me\nc=1\na=5\n", "cut in a value: what counts now goes on counting"],
    ["b=2\nna", "b=2\na=5\n", "cut in a key"],
    ["nothing\n", "a=5\n", "no line of ours"],
  ];
  cases.forEach(([was, now, why], n) => {
    writeFileSync(file, was);
    assert.equal(set("a", "5"), "0", why);
    assert.equal(text(), now, why);
    const copy = `${file}.broken${n ? n + 1 : ""}`;
    assert.equal(text(copy), was, why);
    assert.equal(set("d", "1"), "0");                       // over a whole one: no copy
    assert.equal(copies().length, n + 1, why);
  });
  writeFileSync(file, cases[1][0]);                         // the same again has its copy
  assert.equal(set("a", "5"), "0");
  assert.equal(copies().length, cases.length);
  writeFileSync(file, long);
  assert.equal(set("d", "1"), "0", "too long: what the readers see of it, whole lines");
  assert.equal(text(`${file}.broken7`), long);
  assert.ok(text().length <= 8191 && text().length > 8100 && text().startsWith("a=1\nx=y\n") && text().endsWith("x=y\nd=1\n"), text().slice(-20));
});

test("no copy is written over, and with no name left nothing is written", () => {
  const names = ["", ...Array.from({ length: 98 }, (_, n) => String(n + 2))].map((n) => `${file}.broken${n}`);
  names.forEach((n, i) => writeFileSync(n, `old ${i}`));
  writeFileSync(file, "\0\0");
  assert.match(set("a", "5"), /^-1 EEXIST /);
  assert.equal(text(), "\0\0");
  names.forEach((n, i) => assert.equal(text(n), `old ${i}`));
});

test("on a full storage the file is as it was, and no half copy or half file is left", () => {
  for (const was of ["a=1\nb=2\n", "b=2\n\0\0\0\nc=3\n", "\0".repeat(200)]) for (const room of [0, 3, 14, 16]) {
    writeFileSync(file, was);
    const said = set("a", "1234", { FULL_AFTER: String(room) });
    if (said === "0") { assert.equal(text(), "a=1234\nb=2\n"); continue; }
    assert.match(said, /^-1 ENOSPC /, JSON.stringify([was, room]));
    assert.equal(text(), was);
    for (const c of copies()) assert.equal(text(join(folder, c)), was, "a whole copy or none");
    rmSync(`${file}.broken`, { force: true });
  }
});

test("a copy has the rights of the file", () => {
  writeFileSync(file, "\0\0");
  chmodSync(file, 0o640);
  assert.equal(set("a", "5"), "0");
  assert.equal(statSync(`${file}.broken`).mode & 0o777, 0o640);
});

test("writers at once lose nothing of each other, also when they find it damaged", async () => {
  writeFileSync(file, "name=me\n\0\0\n");
  const said = await Promise.all(keys.map((k) => new Promise<string>((done) => {
    const p = spawn(driver, ["many", "example", k, "2000"], { env: env() });
    let out = "";
    p.stdout.on("data", (d) => { out += d; });
    p.on("close", () => done(out.trim()));
  })));
  assert.deepEqual(said, keys.map(() => "0"));
  assert.deepEqual(text().trim().split("\n").sort(), ["a=2000", "b=2000", "c=2000", "d=2000", "name=me"]);
  assert.deepEqual(copies(), ["example.conf.broken"]);
  assert.ok(existsSync(join(folder, ".lock")));
});

test("without the lock nothing is written", () => {
  writeFileSync(file, "a=1\n");
  writeFileSync(join(folder, ".lock"), "");
  chmodSync(join(folder, ".lock"), 0);
  assert.match(set("a", "5"), /^-1 EACCES /);
  assert.equal(text(), "a=1\n");
});

// gps and power open something: 1 and 200 mW as delivered, 0 and 25 mW while nobody knows what was stored
const GOOD = "gps=0\npower=25 mW\nvolume=20\n", OPEN = "gps=1\npower=200 mW\nvolume=20\n";
const DAMAGED: [string, string][] = [
  ["\0".repeat(GOOD.length), "zeros"], ["gps=1\n\0\0\0\0\n", "zeros behind the first line"], ["volume=20\npow", "cut in a key"],
  ["volume=20\npower=20", "cut in a value"], ["", "empty"], ["# only this", "no end"], ["volume=20\n\xff\xff\n", "ones"],
];

test("what was surely read counts, open or closed, and a missing file or line is as delivered", () => {
  assert.equal(see(), "gps=1\npower=200 mW\nvolume=50\n");
  for (const t of [GOOD, OPEN]) { writeFileSync(door, t); assert.equal(see(), t); }
  writeFileSync(door, "volume=20\n");
  assert.equal(see(), "gps=1\npower=200 mW\nvolume=20\n");
  assert.equal(setDoor("volume", "30"), "0");
  assert.equal(text(door), "volume=30\n", "nothing is closed in a whole file");
});

test("a damaged file: the closed values, and they are written with the next change, whoever makes it", () => {
  for (const [was, why] of DAMAGED) for (const looked of [true, false]) {
    writeFileSync(door, Buffer.from(was, "latin1"));
    if (looked) assert.match(see(), /^gps=0\npower=25 mW\n/, why);
    assert.equal(setDoor("volume", "30"), "0", why);
    assert.equal(see(), "gps=0\npower=25 mW\nvolume=30\n", `${why}, saved by somebody else`);
    assert.equal(text(door).split("\n").filter((l) => /^(gps|power)=/.test(l)).length, 2, why);
  }
});

test("a damaged file: what is set itself counts, the other one closes", () => {
  for (const [was, why] of DAMAGED) {
    writeFileSync(door, Buffer.from(was, "latin1"));
    assert.equal(setDoor("gps", "1"), "0", why);
    assert.match(see(), /^gps=1\npower=25 mW\n/, why);
  }
});

test("one that cannot be read: the closed values, nothing is written, and what is in it counts again afterwards", () => {
  writeFileSync(door, OPEN);
  chmodSync(door, 0);
  assert.equal(see(), "gps=0\npower=25 mW\nvolume=50\n");
  assert.match(setDoor("volume", "30"), /^-1 EACCES /);
  chmodSync(door, 0o644);
  assert.equal(see({ BAD_AFTER: "6" }), "gps=0\npower=25 mW\nvolume=50\n", "it breaks off after the first line");
  assert.equal(see(), OPEN);
  rmSync(door);
  mkdirSync(door);
  assert.match(see(), /^gps=0\npower=25 mW\n/, "a folder in its place");
});

test("an empty value or one there is not closes that setting only", () => {
  for (const v of ["", "maybe", "25"]) {
    writeFileSync(door, `gps=${v}\npower=200 mW\nvolume=20\n`);
    assert.equal(see(), "gps=0\npower=200 mW\nvolume=20\n", v);
    writeFileSync(door, `gps=1\npower=${v}\nvolume=20\n`);
    assert.equal(see(), "gps=1\npower=25 mW\nvolume=20\n", v);
    assert.equal(setDoor("volume", "30"), "0");
    assert.equal(see(), "gps=1\npower=25 mW\nvolume=30\n", v);
  }
});

test("an unsure value that is none itself: off, what is still there, or the first; never as delivered", () => {
  const file = join(folder, "bad.conf"), run = (...a: string[]) => execFileSync(driver, a, { env: env(), encoding: "utf8" });
  const look = () => run("get", "bad", "on,power", "x");
  for (const [was, now] of [["\0\0", "25 mW"], ["", "25 mW"], ["on=1\npower=100 mW\nvol", "100 mW"], ["on=1\npower=\n\0\n", "25 mW"]]) {
    writeFileSync(file, was);
    assert.equal(look(), `on=0\npower=${now}\n`, JSON.stringify(was));
    run("set", "bad", "volume", "20");
    assert.equal(look(), `on=0\npower=${now}\n`, `${JSON.stringify(was)}, saved by somebody else`);
  }
  writeFileSync(file, "on=\npower=1 W\n");
  assert.equal(look(), "on=0\npower=25 mW\n");
});

test("a link that leads to nothing is not a missing file", () => {
  symlinkSync(join(tmp, "nowhere"), door);
  assert.match(see(), /^gps=0\npower=25 mW\n/);
  assert.equal(setDoor("volume", "30"), "0");
  assert.equal(see(), "gps=0\npower=25 mW\nvolume=30\n");
});

test("a writer that hangs is waited for some seconds, then nothing is written; its lock stays its own", async () => {
  writeFileSync(file, "a=1\n");
  const holder = spawn("flock", ["--no-fork", join(folder, ".lock"), "sh", "-c", "echo held; exec sleep 30"], { stdio: ["ignore", "pipe", "ignore"] });
  try {
    await new Promise((done) => holder.stdout!.once("data", done));
    const began = Date.now();
    assert.match(set("a", "5"), /^-1 ETIMEDOUT /);
    const took = Date.now() - began;
    assert.ok(took >= 2900 && took < 8000, `${took} ms`);
    assert.equal(text(), "a=1\n");
    assert.match(set("a", "5"), /^-1 ETIMEDOUT /, "it is still held");
    holder.kill();
    await new Promise((done) => holder.once("exit", done));
    assert.equal(set("a", "6"), "0");
  } finally {
    holder.kill();
  }
  assert.equal(text(), "a=6\n");
});

test("a text that would damage the file is refused, and the file stays as it is", () => {
  writeFileSync(file, "a=1\nname=me\n");
  // bytes, as a program gets them: the shell makes them
  const raw = (octal: string) => execFileSync("sh", ["-c", `exec "$0" set example name "$(printf '${octal}.')"`, driver], { env: env(), encoding: "utf8" }).trim();
  for (const bad of ["\\001", "a\\nb", "a\\rb", "a\\tb", "\\033[1m", "\\177", "caf\\351", "\\370", "\\377", "\\303", "\\302\\205", "\\300\\200", "\\355\\240\\200", "\\364\\220\\200\\200", "\\340\\200\\200"]) {
    assert.match(raw(bad), /^-1 EILSEQ /, bad);
    assert.equal(text(), "a=1\nname=me\n", bad);
  }
  for (const good of ["Caf\u00e9", "\u7a7f\u8d8a\u673a", "\u{1f681} one", "a|b = #c", ""]) {
    assert.equal(set("name", good), "0", good);
    assert.equal(text(), `a=1\nname=${good}\n`);
  }
  // one that is too long ends before a character
  for (const before of ["", "x", "xx", "xxx"]) {
    assert.equal(set("name", before + "\u{1f681}".repeat(40)), "0");
    assert.match(text(), new RegExp(`^a=1\\nname=${before}(\u{1f681})+\\n$`, "u"));
  }
  assert.deepEqual(copies(), []);
});

test("what a killed writer left is cleared once that process is gone, and nothing else", async () => {
  const analog = join(tmp, "data/tinkerglass/data/analog"), other = join(tmp, "elsewhere");
  mkdirSync(analog, { recursive: true });
  mkdirSync(other, { recursive: true });
  const dead = spawn("true"), lives = process.pid;
  await new Promise((done) => dead.once("exit", done));
  const gone = dead.pid!;
  const here = { [folder]: [`example.conf.tmp.${gone}`, `door.conf.copy.${gone}`], [analog]: [`analog.conf.copy.${gone}`, `picture.conf.tmp.${gone}`] };
  const stay = {
    [folder]: ["example.conf", "example.conf.broken", "example.conf.broken2", `example.conf.broken.${gone}`, `example.conf.tmp.${lives}`, `example.conf.copy.${lives}`, "example.conf.tmp.", "example.conf.tmp.12x",
      `example.conf.tmp.0${gone}`, "example.conf.tmp.0", "example.conf.tmp.99999999999", `example.txt.tmp.${gone}`, `.conf.tmp.${gone}`, `my file.conf.tmp.${gone}`, "example.conf.tmp"],
    [analog]: ["analog.conf", "analog.conf.broken", `other.conf.tmp.${gone}`, `take.wav.copy.${gone}`, "analog.conf.tmp"],
  };
  for (const [dir, names] of [...Object.entries(here), ...Object.entries(stay)]) for (const n of names) writeFileSync(join(dir, n), "a=1\n");
  writeFileSync(join(other, "x"), "x");
  symlinkSync(join(other, "x"), join(folder, `linked.conf.tmp.${gone}`));
  mkdirSync(join(folder, `folder.conf.tmp.${gone}`));
  const clear = () => execFileSync(driver, ["clear", "x", "x", "x"], { env: env() });
  clear();
  assert.deepEqual(readdirSync(folder).sort(), [...stay[folder], `linked.conf.tmp.${gone}`, `folder.conf.tmp.${gone}`].sort());
  assert.deepEqual(readdirSync(analog).sort(), stay[analog].sort());
  // a folder that is a link to somewhere else, itself or further up
  for (const link of [analog, dirname(analog)]) {
    rmSync(join(tmp, "data/tinkerglass/data"), { recursive: true, force: true });
    mkdirSync(dirname(link), { recursive: true });
    mkdirSync(join(other, "analog"), { recursive: true });
    for (const dir of [other, join(other, "analog")]) writeFileSync(join(dir, `analog.conf.tmp.${gone}`), "a=1\n");
    symlinkSync(other, link);
    clear();
    for (const dir of [other, join(other, "analog")]) assert.ok(existsSync(join(dir, `analog.conf.tmp.${gone}`)), link);
  }
  rmSync(other, { recursive: true, force: true });
});
