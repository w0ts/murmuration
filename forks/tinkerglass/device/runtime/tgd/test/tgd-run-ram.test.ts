// run/ in RAM (runram.c), with a simulated mount: what lay below waits in mounts/data/tinkerglass/run.under.
// SPDX-License-Identifier: AGPL-3.0-or-later
import assert from "node:assert/strict";
import { closeSync, existsSync, lstatSync, mkdirSync, openSync, readFileSync, readlinkSync, renameSync, rmSync, statSync, symlinkSync, unlinkSync, utimesSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { describe, exited, installArmed, makeRoot, read, session, stage, test, tgd, triggerPresent, until, withEnv, type Root } from "./tgd.fixture.ts";

const HOME = "data/tinkerglass", RUN = `${HOME}/run`, UNDER = "mounts/data/tinkerglass/run.under";
const inRam = (r: Root) => existsSync(join(r.dir, "mounts/data/tinkerglass/run.tmpfs"));
const log = (r: Root) => read(r, `${HOME}/log/tinkerglass.log`);
const put = (r: Root, p: string, text: string) => { const f = join(r.dir, RUN, p); mkdirSync(join(f, ".."), { recursive: true }); writeFileSync(f, text); };
const healthy = (r: Root) => until(() => read(r, `${RUN}/session`).includes("healthy=1"));
/** A power-off: the simulated RAM is gone, and /tmp. */
function powerOff(r: Root) {
  if (inRam(r)) {
    rmSync(join(r.dir, RUN), { recursive: true });
    renameSync(join(r.dir, UNDER), join(r.dir, RUN));
    unlinkSync(join(r.dir, "mounts/data/tinkerglass/run.tmpfs"));
  }
  rmSync(join(r.dir, "tmp/tinkerglass-started"), { force: true });
}
function root(): Root {
  const r = makeRoot();
  mkdirSync(join(r.dir, "tmp"), { recursive: true });
  installArmed(r);
  return r;
}

describe("run in RAM", () => {
  test("power-on: empty, with the folders, the held lock and links for the logs; old files stay below", async () => {
    const r = root();
    put(r, "fpvos/radio", "an older start\n");
    put(r, "switch.req", "1\n");
    const c = session(r, "boot");
    await healthy(r);
    assert.ok(inRam(r));
    assert.equal(existsSync(join(r.dir, RUN, "fpvos/radio")), false);
    assert.equal(read(r, `${UNDER}/fpvos/radio`), "an older start\n");
    assert.ok(statSync(join(r.dir, RUN, "demo")).isDirectory());
    assert.equal(statSync(join(r.dir, RUN)).mode & 0o7777, 0o771);
    assert.equal(readlinkSync(join(r.dir, RUN, "analog/service.log")), join(r.dir, HOME, "log/analog.service.log"));
    writeFileSync(join(r.dir, RUN, "analog/service.log"), "a flight\n");
    assert.match(tgd(r, "start").line, /already running/);
    assert.equal(tgd(r, "stop").ok, true);
    await exited(c);
    powerOff(r);
    assert.equal(read(r, `${HOME}/log/analog.service.log`), "a flight\n");
    assert.equal(existsSync(join(r.dir, RUN, "switch.req")), false, "taken once, not again at every power-on");
  });

  test("a second session in the same power-on: the same folder, never mounted twice", async () => {
    const r = root();
    let c = session(r, "boot");
    await healthy(r);
    put(r, "radio/dji", "lost=2\n");
    tgd(r, "stop");
    await exited(c);
    c = session(r, "start");
    await healthy(r);
    assert.equal(read(r, `${RUN}/radio/dji`), "lost=2\n");
    assert.equal(log(r).split("run is in RAM").length, 2);
    tgd(r, "stop");
    await exited(c);
  });

  test("not the first session since power-on: what is there moves along, with its times", async () => {
    const r = root();
    let c = session(withEnv(r, { TG_TEST_RUN_MOUNT_FAIL: "1" }), "boot");
    await healthy(r);
    assert.equal(inRam(r), false);
    assert.match(log(r), /run stays on flash: mount/);
    assert.equal(read(r, `${HOME}/state/attempts`).trim(), "0");
    tgd(r, "stop");
    await exited(c);
    put(r, "radio/dji", "lost=2\n");
    put(r, "big/picture", "x".repeat(300000));
    put(r, "demo/own.log", "old");
    symlinkSync("/tmp/x", join(r.dir, RUN, "demo/link"));
    utimesSync(join(r.dir, RUN, "radio/dji"), 1000, 1000);
    c = session(r, "boot");      // a boot again, but not the first
    await healthy(r);
    assert.ok(inRam(r));
    assert.equal(read(r, `${RUN}/radio/dji`), "lost=2\n");
    assert.equal(statSync(join(r.dir, RUN, "radio/dji")).mtimeMs, 1000000);
    for (const no of ["big/picture", "demo/own.log", "demo/link"]) assert.throws(() => lstatSync(join(r.dir, RUN, no)), no);
    tgd(r, "stop");
    await exited(c);
  });

  test("one step fails: flash as before, nothing left behind, and the session runs", async () => {
    for (const env of [{ TG_TEST_RUN_PUT_FAIL: "1" }, { TG_TEST_FAIL: "ram-carry" }]) {
      const r = root();
      put(r, "radio/dji", "lost=1\n");
      const c = session(withEnv(r, env), "start");
      await healthy(r);
      assert.equal(inRam(r), false);
      assert.equal(existsSync(join(r.dir, "mounts/run.new")), false);
      assert.equal(read(r, `${RUN}/radio/dji`), "lost=1\n");
      assert.match(tgd(r, "start").line, /already running/);
      tgd(r, "stop");
      await exited(c);
    }
  });

  test("something is open below run: it stays on flash", async () => {
    const r = root();
    put(r, "home/lock", "");
    const fd = openSync(join(r.dir, RUN, "home/lock"), "r");
    try {
      const c = session(r, "start");
      await healthy(r);
      assert.equal(inRam(r), false);
      assert.match(log(r), /run stays on flash: in use: .*home\/lock \(pid \d+\)/);
      tgd(r, "stop");
      await exited(c);
    } finally { closeSync(fd); }
  });

  test("a folder that an update made only in RAM, and a full storage at the next power-on: ours still starts; without the mount DJI's own, not counted", async () => {
    for (const mount of [true, false]) {
      const r = root();
      let c = session(r, "boot");
      await healthy(r);
      assert.equal(tgd(r, "commit", stage(r, { version: "2", extra: ["dir late"] })).ok, true);
      assert.ok(existsSync(join(r.dir, RUN, "late")));
      tgd(r, "stop");
      await exited(c);
      powerOff(r);
      assert.equal(existsSync(join(r.dir, RUN, "late")), false, "only in RAM");
      c = session(withEnv(r, { TG_TEST_RUN_FULL: "1", ...(mount ? {} : { TG_TEST_RUN_MOUNT_FAIL: "1" }) }), "boot");
      if (mount) {
        await healthy(r);
        assert.ok(statSync(join(r.dir, RUN, "late")).isDirectory());
        tgd(r, "stop");
        await exited(c);
      } else {
        await exited(c);
        assert.equal(read(r, `${HOME}/state/attempts`).trim(), "0");
        assert.match(read(r, `${HOME}/state/last_boot`), /skipped: a folder is missing/);
        assert.match(log(r), /run\/late missing, stock UI/);
      }
    }
  });

  test("a detached start: \"started\" comes when run is in RAM, so a stop right after it is found there", async () => {
    const r = root();
    put(r, "stop.req", "stop\n");
    const res = tgd(withEnv(r, { TG_TEST_SETTLE_MS: "20000", TG_TEST_STOCK_AGE_MS: "300" }), "start", "--detach");
    assert.equal(res.detached, true);
    assert.ok(inRam(r));
    assert.doesNotMatch(log(r), /run stays on flash/);
    assert.equal(existsSync(join(r.dir, RUN, "stop.req")), false, "the old one is gone");
    assert.match(tgd(r, "start", "--detach").line, /^already running/);
    assert.equal(tgd(r, "stop").ok, true);
    assert.match(log(r), /stop requested before the stock UI was stopped/);
    assert.equal(read(r, "ui.log"), "", "ours never ran");
  });

  test("uninstall takes it off", async () => {
    const r = root();
    const c = session(r, "boot");
    await healthy(r);
    assert.equal(tgd(r, "uninstall").ok, true);
    await exited(c);
    assert.equal(inRam(r), false);
    assert.equal(existsSync(join(r.dir, RUN)), false);
  });

  test("power cut while a count is written over the old one, and a broken digit: never zero", async () => {
    const r = withEnv(root(), { TG_TEST_FAIL: "count-room", TG_TEST_CUT: "count-over" });
    await exited(session(r, "boot"));
    assert.equal(read(r, `${HOME}/state/attempts`), "1\n", "counted before anything ran");
    for (const broken of ["\0\0", "", "\xff\n", "x\n", "-1\n", "9\n"]) {
      const b = root();
      writeFileSync(join(b.dir, HOME, "state/attempts"), broken, "latin1");
      await exited(session(b, "boot"));
      assert.equal(read(b, "ui.log"), "", JSON.stringify(broken));
      assert.match(read(b, `${HOME}/state/last_boot`), /paused/, JSON.stringify(broken));
    }
  });

  test("no room for a new count: good starts give theirs back, bad ones are counted all the same", async () => {
    const r = withEnv(root(), { TG_TEST_FAIL: "count-room" });
    for (let i = 0; i < 3; i++) {
      const c = session(r, "boot");
      await until(() => read(r, `${HOME}/state/last_boot`).includes("ok"));
      assert.equal(readFileSync(join(r.dir, HOME, "state/attempts"), "utf8"), "0\n");
      tgd(r, "stop");
      await exited(c);
      powerOff(r);
      rmSync(join(r.dir, HOME, "state/last_boot"));
    }
    writeFileSync(join(r.dir, "ui.mode"), "silent");
    for (let i = 0; i < 2; i++) { await exited(session(r, "boot")); powerOff(r); }
    assert.equal(read(r, `${HOME}/state/attempts`), "2\n");
    assert.equal(triggerPresent(r), false, "a real fault still ends in DJI's own system");
  });
});
