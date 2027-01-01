// Back pressed at any time since power-on (/proc/interrupts), not only while tgd looks for its events. Run: pnpm test
// Not shown here, only on the goggles: that the count of `back_key` rises with a press.
// SPDX-License-Identifier: AGPL-3.0-or-later
import assert from "node:assert/strict";
import type { ChildProcess } from "node:child_process";
import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { FAKE_RESCUE } from "./hostbuild.ts";
import { device } from "../../../../host/core/src/contract.ts";
import { ctl, describe, exited as ends, installArmed, makeRoot, read, session, test, until, type Root } from "./tgd.fixture.ts";

const LINES = (back: string) => `           CPU0       CPU1       CPU2       CPU3
 33:      10512       2210          0          3     GICv2  27 Level     arch_timer
122:          7          0          0          0  gpio-dwapb1   3 Edge      not_back_key
${back}124:          9          0          0          0  gpio-dwapb0  28 Edge      5d_key
IPI0:      4411       1002        900        800       Rescheduling interrupts
`;
const back = (...cpus: number[]) => LINES(`123: ${cpus.map((n) => String(n).padStart(10)).join(" ")}  gpio-dwapb0  27 Edge      back_key\n`);
const log = (r: Root) => read(r, "data/tinkerglass/log/tinkerglass.log");
const state = (r: Root, f: string) => read(r, `data/tinkerglass/state/${f}`).trim();
const stopped = (r: Root) => ctl(r).includes("ctl.stop dji_glasses");

function root(interrupts: string | null, up = "17.42 60.11\n", rescue = false): Root {
  const r = makeRoot();
  installArmed(r, rescue ? { files: [{ path: "bin/tgd", data: "tgd", mode: "0755", label: "exec" }, { path: "lib/loader.so", data: "loader", label: "lib" }, { path: "core/display.so", data: "display", label: "lib" },
    { path: "boot.rc", data: "service tinkerglass_boot /x\n", label: "file" }, { path: device.files.rescue, data: FAKE_RESCUE, mode: "0755", label: "exec" }, { path: "mods/demo/demo.so", data: "demo", label: "lib" }] } : {});
  mkdirSync(join(r.dir, "proc"), { recursive: true });
  writeFileSync(join(r.dir, "proc/uptime"), up);
  if (interrupts !== null) writeFileSync(join(r.dir, "proc/interrupts"), interrupts);
  return r;
}
/** Its end, or a failed test: one that went on to the start runs until it is ended. */
async function exited(c: ChildProcess) {
  const late = setTimeout(() => c.kill("SIGTERM"), 20_000);
  await ends(c);
  clearTimeout(late);
}
async function stays(r: Root) {
  await exited(session(r, "boot"));
  assert.equal(stopped(r), false, "DJI's UI was never stopped");
  assert.match(state(r, "last_boot"), /bypassed: BACK/);
  assert.equal(state(r, "attempts"), "0", "not a failed start");
}
async function starts(r: Root) {
  const c = session(r, "boot");
  await until(() => stopped(r));
  c.kill("SIGTERM");
  await exited(c);
}

/** The next power-on; `starts` ends one before it is healthy, which is not what is looked at here */
const again = (r: Root, n: number) => {
  writeFileSync(join(r.dir, "proc/interrupts"), back(n));
  writeFileSync(join(r.dir, "data/tinkerglass/state/attempts"), "0\n");
  rmSync(join(r.dir, "props/ctl.log"), { force: true });
};
const LIMIT = { timeout: 60_000 };

describe("Back since power-on", () => {
  test("tapped three times before tgd was there, on any processor: DJI's screen", LIMIT, async () => {
    await stays(root(back(6, 0, 0, 0)));
    await stays(root(back(0, 3, 0, 4)));
  });

  test("one press by chance, also with bounces: as usual", LIMIT, async () => {
    await starts(root(back(2, 0, 0, 0)));
    await starts(root(back(3, 0, 2, 0)));
  });

  test("a line that reports by itself does not go round", LIMIT, async () => {
    const r = root(back(8, 0, 0, 0));
    const note = join(r.dir, "data/tinkerglass/state/back_count");
    await stays(r);
    again(r, 8);
    await starts(r);
    assert.match(log(r), /Back's count 8 does nothing: the start before had the same/);
    again(r, 10);
    await stays(r);
    again(r, 8);
    await stays(r);
    again(r, 10);        // another number each time, but the fourth in a row
    await starts(r);
    assert.ok(existsSync(note));
    again(r, 0);         // a start without Back: from the beginning
    await starts(r);
    assert.equal(existsSync(note), false);
    again(r, 10);
    await stays(r);
  });

  test("the note is damaged: it does nothing", LIMIT, async () => {
    const r = root(back(8, 0, 0, 0));
    writeFileSync(join(r.dir, "data/tinkerglass/state/back_count"), "x\n");
    await starts(r);
  });

  test("the rescue menu left without an answer, or by Try again: the next start is the usual one", LIMIT, async () => {
    for (const answer of [false, true]) {
      const r = root(back(8, 0, 0, 0), undefined, true);
      const c = session(r, "boot");
      await until(() => read(r, "menu.log").includes("start"));
      writeFileSync(join(r.dir, "menu.send"), "a");
      await exited(c);
      if (!answer) writeFileSync(join(r.dir, "data/tinkerglass/state/rescue_tries"), "1\n");      /* as when the goggles went off in the menu */
      rmSync(join(r.dir, "menu.log"));
      rmSync(join(r.dir, "menu.send"), { force: true });
      again(r, 8);
      await starts(r);
      assert.equal(read(r, "menu.log"), "", "no menu");
    }
  });

  test("not pressed; other keys do not count; no such line, no file: as usual", LIMIT, async () => {
    await starts(root(back(0, 0, 0, 0)));
    await starts(root(LINES("")));
    const none = root(null);
    await starts(none);
    assert.match(log(none), /Back's count cannot be read before the stop/);
  });

  test("a start long after power-on: the presses of the evening do not count", LIMIT, async () => {
    const r = root(back(40, 0, 0, 0), "3600.00 9000.00\n");
    await starts(r);
    assert.match(log(r), /Back's count not used at the look: 3600 s after power-on/);
  });

  test("pressed after the look and before the stop: seen", LIMIT, async () => {
    const r = root(back(0, 0, 0, 0));
    r.env.TG_TEST_SETTLE_MS = "15000";
    r.env.TG_TEST_STOCK_AGE_MS = "13000";
    const c = session(r, "boot");
    await until(() => /waiting 2000 ms before stopping it/.test(log(r)));
    writeFileSync(join(r.dir, "proc/interrupts"), back(6, 0, 0, 0));
    await exited(c);
    assert.equal(stopped(r), false);
    assert.match(state(r, "last_boot"), /bypassed: BACK/);
    assert.equal(state(r, "attempts"), "0");
  });

  test("with the rescue menu: that one, at the look and before the stop", LIMIT, async () => {
    for (const late of [false, true]) {
      const r = root(back(late ? 0 : 6, 0, 0, 0), undefined, true);
      if (late) Object.assign(r.env, { TG_TEST_SETTLE_MS: "15000", TG_TEST_STOCK_AGE_MS: "13000" });
      const c = session(r, "boot");
      if (late) {
        await until(() => /waiting 2000 ms before stopping it/.test(log(r)));
        writeFileSync(join(r.dir, "proc/interrupts"), back(6, 0, 0, 0));
      }
      await until(() => read(r, "menu.log").includes("start"));
      assert.match(read(r, "menu.log"), /--why back/);
      assert.equal(state(r, "attempts"), "0");
      writeFileSync(join(r.dir, "menu.send"), "a");
      await exited(c);
    }
  });
});

describe("Back since power-on: the note", () => {
  test("the last start had 8; 0 at the look, 8 again before the stop: nothing", LIMIT, async () => {
    const r = root(back(0, 0, 0, 0));
    writeFileSync(join(r.dir, "data/tinkerglass/state/back_count"), "81\n");
    r.env.TG_TEST_SETTLE_MS = "15000";
    r.env.TG_TEST_STOCK_AGE_MS = "13000";
    const c = session(r, "boot");
    await until(() => /waiting 2000 ms before stopping it/.test(log(r)));
    writeFileSync(join(r.dir, "proc/interrupts"), back(8, 0, 0, 0));
    await until(() => stopped(r) || /bypassed/.test(state(r, "last_boot")));
    assert.equal(stopped(r), true);
    c.kill("SIGTERM");
    await exited(c);
  });
  test("the note cannot be synced: the count does nothing", LIMIT, async () => {
    const r = root(back(8, 0, 0, 0));
    r.env.TG_TEST_FSYNC_FAIL = "1";
    const c = session(r, "boot");
    await until(() => /it cannot be noted/.test(log(r)) || c.exitCode !== null);
    assert.match(log(r), /it cannot be noted/);
    c.kill("SIGTERM");
    await exited(c);
  });
});
