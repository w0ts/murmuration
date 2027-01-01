// analog.conf when the quick bar or the channel list saves a channel in it: one that cannot be read stays, of a damaged one there is a
// copy beside it first, and what waits for the lock of both files does not wait for that copy (conf_take.h).
import assert from "node:assert/strict";
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { chmodSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { linuxC } from "../../../host/testing.ts";
import { tmpDir } from "../../../host/leftovers.ts";

const { after, before, test } = linuxC;
const DIR = resolve(dirname(fileURLToPath(import.meta.url))), MOD = resolve(DIR, ".."), REPO = resolve(DIR, "../../..");
const CONTRACT = JSON.parse(readFileSync(join(REPO, "contract/device.json"), "utf8"));
const { analog_dir: DATA, log: LOG, run: RUN } = CONTRACT.paths;
const TMP = tmpDir("tg-conf-take-");
// the keys that tune: the list opens on the channel of the conf; in the bar OK is on the channel
const WAYS = [["channels", "OK"], ["quickbar", "UP,OK,BACK"]] as const;

before(() => {
  for (const [name] of WAYS) {
    const { src } = JSON.parse(readFileSync(join(MOD, "mod.json"), "utf8")).build.bins[name] as { src: string[] };
    execFileSync("cc", [
      "-DTG_HOST", "-O1", "-Wall", "-Wextra", "-Wno-unused-parameter", "-Wno-format-truncation", "-std=gnu11",
      "-I", join(REPO, "device/sdk"), "-I", join(REPO, "device/runtime/common"), "-I", join(REPO, "device/lib/ui"),
      "-o", join(TMP, name), ...src.map((f) => join(MOD, f)), join(REPO, "device/lib/ui/ui.c"),
      join(REPO, "device/lib/ui/draw.c"), join(REPO, "device/runtime/common/tgc.c"), "-lm", "-lpthread",
    ], { stdio: "inherit" });
  }
});
after(() => rmSync(TMP, { recursive: true, force: true }));

function root(conf: string) {
  const r = mkdtempSync(join(TMP, "root-"));
  for (const d of [DATA, LOG, join(RUN, "analog"), join(RUN, dirname(CONTRACT.files.popup))]) mkdirSync(join(r, d), { recursive: true });
  const file = join(r, DATA, "analog.conf");
  writeFileSync(file, conf);
  return { r, file, dir: join(r, DATA) };
}
const env = (r: string, keys: string) => ({ ...process.env, TG_ROOT: r, TG_RUN_ROOT: join(r, RUN), TG_UI_KEYS: keys, TG_UI_FONTS: join(REPO, "device/lib/ui/font") });
function run(r: string, name: string, keys: string, before = "") {
  const p = spawnSync("sh", ["-c", `${before} exec ${join(TMP, name)}`], { env: env(r, keys), encoding: "utf8", timeout: 20000 });
  assert.equal(p.status, 0, `${name}: ${p.stdout ?? ""}${p.stderr ?? ""}`);
}
/** But for the list's own lock */
const left = (dir: string) => readdirSync(dir).filter((n) => n !== "list.lock").sort();
const text = (file: string) => readFileSync(file, "utf8");
const has = (file: string, ...lines: string[]) => lines.forEach((l) => assert.ok(text(file).split("\n").includes(l), `${l} in ${JSON.stringify(text(file).slice(0, 300))}`));
/** For this power-on, and never in analog.conf (mode_now.h) */
const isOn = (r: string) => {
  assert.equal(text(join(r, RUN, "analog/analog.on")).trim(), text("/proc/sys/kernel/random/boot_id").trim());
  assert.ok(!text(join(r, DATA, "analog.conf")).includes("mode=1"));
};
const HEAD = "mode=0\nband=R\nchannel=4\nfreq_mhz=5806\n";

for (const [name, keys] of WAYS) {
  test(`${name}: a whole one keeps its other lines, and there is no copy`, () => {
    const { r, file, dir } = root(`# by hand\n${HEAD}theme=Ember\n`);
    run(r, name, keys);
    has(file, "# by hand", "theme=Ember", "mode=0", "locked=1");
    isOn(r);
    assert.deepEqual(left(dir), ["analog.conf"]);
  });

  test(`${name}: "on" of an older Analog goes`, () => {
    const { r, file } = root(`${HEAD.replace("mode=0", "mode=1")}theme=Ember\n`);
    run(r, name, keys);
    has(file, "mode=0", "theme=Ember", "locked=1");
    isOn(r);
  });

  test(`${name}: one that cannot be read stays`, () => {
    const { r, file, dir } = root(`${HEAD}theme=Ember\n`);
    chmodSync(file, 0);
    run(r, name, keys);
    chmodSync(file, 0o644);
    assert.equal(text(file), `${HEAD}theme=Ember\n`);
    assert.deepEqual(left(dir), ["analog.conf"]);
  });

  test(`${name}: of a damaged one there is a copy, and its good lines stay`, () => {
    for (const [was, good, gone] of [
      [`${HEAD}\0\0\0\ntheme=Ember\n`, ["theme=Ember"], "\0"],
      ["\0".repeat(200), [], "\0"],
      [`${HEAD}theme=Ember\nscan_ba`, ["theme=Ember"], "scan_ba"],
      [`${HEAD}theme=Emb`, ["theme=Emb"], "\0"],
      [`${HEAD}scan_bands=\0\ntheme=Ember\n`, ["theme=Ember"], "scan_bands"],
    ] as [string, string[], string][]) {
      const { r, file, dir } = root(was);
      run(r, name, keys);
      has(file, "locked=1", ...good);
      isOn(r);
      assert.ok(!text(file).includes(gone));
      assert.equal(text(`${file}.broken`), was);
      assert.deepEqual(left(dir), ["analog.conf", "analog.conf.broken"]);
    }
  });
}

// The home screen's choice R1 is sent and not in analog.conf yet: OK on R5, which is there still, is a choice as well (mode_now.h)
for (const [name, keys] of [["channels", "OK"], ["quickbar", "OK,BACK"]] as const) {
  test(`${name}: back to the channel that analog.conf still has`, () => {
    const { r, file } = root(HEAD), now = join(r, RUN, "analog"), home = "set-mode analog band R ch 1 freq 5658\n";
    writeFileSync(join(now, "analog.cmd"), home);
    writeFileSync(join(now, "analog.home"), "1");
    run(r, name, keys);
    assert.equal(text(join(now, "analog.cmd")), `${home}set-mode analog band R ch 5 freq 5806\n`);
    assert.equal(text(join(now, "analog.home")), "");
    has(file, "channel=4", "freq_mhz=5806");
  });
}

test("quickbar: OK on the channel that is on tunes nothing", () => {
  const { r } = root(HEAD);
  run(r, "quickbar", "OK,BACK");
  assert.deepEqual(readdirSync(join(r, RUN, "analog")), []);
});

test("with no room for the copy the damaged one stays", () => {
  const was = `${HEAD}\0\n${"x=y\n".repeat(1000)}`, { r, file, dir } = root(was);
  run(r, "channels", "OK", "trap '' XFSZ; ulimit -f 1;");
  assert.equal(text(file), was);
  assert.deepEqual(left(dir), ["analog.conf"]);
});

test("who wants the lock does not wait for the copy: it is made before", async () => {
  const src = join(TMP, "take.c"), bin = join(TMP, "take");
  writeFileSync(src, `#include "conf_take.h"\nint main(int n, char **a) { char t[8192]; return n == 2 && conf_take(a[1], t, sizeof t) >= 0 ? 0 : 3; }\n`);
  execFileSync("cc", ["-DTG_HOST", "-Wall", "-Wextra", "-std=gnu11", "-D_GNU_SOURCE", "-I", MOD, "-I", join(REPO, "device/sdk"), "-I", join(REPO, "device/runtime/common"),
    "-o", bin, src, join(REPO, "device/runtime/common/tgc.c")], { stdio: "inherit" });
  const was = `${HEAD}\0\ntheme=Ember\n`, { r, file } = root(was), lock = join(r, RUN, "analog/files.lock");
  const take = () => spawnSync(bin, [file], { env: env(r, ""), timeout: 20000 }).status;
  const holder = spawn("flock", ["--no-fork", lock, "sh", "-c", "echo held; exec sleep 20"], { stdio: ["ignore", "pipe", "ignore"] });
  try {
    await new Promise((done) => holder.stdout.once("data", done));
    assert.equal(take(), 3);
  } finally {
    holder.kill();
  }
  assert.equal(text(file), was);
  assert.equal(text(`${file}.broken`), was);
  await new Promise((done) => (holder.exitCode ?? holder.signalCode) === null ? holder.on("exit", done) : done(0));
  assert.equal(take(), 0);
});

test("both at once: one copy, and a whole file with the good lines", async () => {
  for (let i = 0; i < 10; i++) {
    const { r, file, dir } = root(`${HEAD}\0\ntheme=Ember\n`);
    const ends = await Promise.all(WAYS.map(([name, keys]) => new Promise((done) => {
      spawn(join(TMP, name), [], { env: env(r, keys), stdio: "ignore" }).on("exit", done);
    })));
    assert.deepEqual(ends, [0, 0]);
    has(file, "theme=Ember", "locked=1");
    isOn(r);
    assert.equal(text(file).split("\n").filter((l) => l.startsWith("channel=")).length, 1);
    assert.deepEqual(left(dir), ["analog.conf", "analog.conf.broken"]);
  }
});
