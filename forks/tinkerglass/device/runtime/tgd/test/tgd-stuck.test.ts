// Host tests for the end of a session when a process cannot be collected (stuck in a driver, so not even
// SIGKILL ends it), when the terminal it was started from goes, and when the core leaves services behind:
// DJI's UI comes back every time. Fixtures in tgd.fixture.ts.
// Run: pnpm test (or tsx --test device/runtime/tgd/test/tgd-stuck.test.ts)
import assert from "node:assert/strict";
import { spawn, type ChildProcess } from "node:child_process";
import { existsSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { device } from "../../../../host/core/src/contract.ts";
import { leftovers } from "../../../../host/leftovers.ts";
import { FAKE_HUB, FAKE_RESCUE } from "./hostbuild.ts";
import { TGD, makeRoot, type Root, stage, type StageFile, tgd, read, ctl, sleep, until, session, sessions, exited, installArmed, healthyNow, describe, test } from "./tgd.fixture.ts";

const put = (r: Root, f: string, text = "") => writeFileSync(join(r.dir, f), text);
const log = (r: Root) => read(r, "data/tinkerglass/log/tinkerglass.log");
const starts = (r: Root, f: string) => read(r, f).split("\n").filter((l) => l.startsWith("start"));
const djiIsBack = (r: Root) => /ctl\.start dji_glasses\n$/.test(ctl(r));
const inTime = (c: ChildProcess, ms = 15000) => Promise.race([exited(c), sleep(ms).then(() => assert.fail("tgd still waits"))]);
const zombie = (pid: number) => { try { return / Z /.test(readFileSync(`/proc/${pid}/stat`, "utf8")); } catch { return false; } };
const free = (r: Root) => { for (const f of readdirSync(r.dir)) if (f.startsWith("stuck.")) rmSync(join(r.dir, f)); };

/** Logs its start; with <name>.stuck it cannot be collected. */
const program = (name: string) => `#!/bin/sh
R="$TG_ROOT"
echo "start pid=$$" >> "$R/${name}.log"
[ -e "$R/${name}.stuck" ] && : > "$R/stuck.$$"
trap 'exit 0' TERM
while [ -d "$R" ]; do sleep 0.05; done
`;
function files(version: string, core = program("core")): StageFile[] {
  return [
    { path: "bin/tgd", data: readFileSync(TGD), mode: "0755", label: "exec" },
    { path: "lib/loader.so", data: "loader", label: "lib" },
    { path: "core/display.so", data: "display", label: "lib" },
    { path: "mods/demo/demo.so", data: `demo ${version}`, label: "lib" },
    { path: "boot.rc", data: "service tinkerglass_boot /x\n", label: "file" },
    { path: "menu", data: "", label: "file" },
    { path: device.files.core, data: core, mode: "0755", label: "exec" },
    { path: device.files.core_plugins, data: readFileSync("/bin/sleep"), mode: "0755", label: "exec" },
    { path: device.files.rescue, data: FAKE_RESCUE, mode: "0755", label: "exec" },
  ];
}
const commit = (r: Root, version: string, core?: string, ...args: string[]) => {
  const c = tgd(r, "commit", stage(r, { version, files: files(version, core), hub: program("hub"), link: program("link") }), ...args);
  assert.equal(c.ok, true, c.error);
};
function rescueRoot(): Root {
  const r = makeRoot();
  installArmed(r, { rescue: FAKE_RESCUE });
  put(r, "data/tinkerglass/state/attempts", "2\n");
  return r;
}
async function inRescue(r: Root) {
  const c = session(r, "boot");
  await until(() => starts(r, "menu.log").length > 0);
  return c;
}

describe("a process that cannot be collected", () => {
  test("the rescue menu: DJI's UI comes back", async () => {
    const r = rescueRoot();
    put(r, "menu.mode", "stuck");
    const c = await inRescue(r);
    put(r, "menu.send", "d");
    assert.equal(await inTime(c), 0);
    assert.ok(djiIsBack(r));
    assert.match(log(r), /the rescue menu \(pid \d+\) does not end/);
  });

  test("the rescue UI: DJI's UI comes back", async () => {
    const r = rescueRoot();
    put(r, "ui.mode", "stuck");
    const c = await inRescue(r);
    put(r, "menu.send", "d");
    assert.equal(await inTime(c), 0);
    assert.ok(djiIsBack(r));
  });

  test("the UI: tgd stop works; after a reload it is collected later and the new UI is supervised", async () => {
    const r = makeRoot();
    commit(r, "1.0.0");
    put(r, "ui.mode", "stuck");
    const c = session(r, "start");
    await until(() => healthyNow(r));
    const old = Number(/pid=(\d+)/.exec(starts(r, "ui.log")[0])![1]);
    rmSync(join(r.dir, "ui.mode"));
    put(r, "data/tinkerglass/run/reload.req", "reload\n");
    await until(() => starts(r, "ui.log").length === 2, 12000);
    await until(() => zombie(old));
    free(r);
    await until(() => !existsSync(`/proc/${old}`));
    await until(() => healthyNow(r));
    assert.equal(read(r, "data/tinkerglass/state/last_crash"), "", "its end is no crash of the new one");
    put(r, "ui.mode", "stuck");
    put(r, "data/tinkerglass/run/reload.req", "reload\n");
    await until(() => starts(r, "ui.log").length === 3);
    await until(() => healthyNow(r));
    assert.equal(tgd(r, "stop").ok, true);
    assert.equal(await inTime(c), 0);
    assert.ok(djiIsBack(r));
  });

  for (const what of ["stop", "uninstall"]) {
    test(`all three core processes: tgd ${what} works, and they do not add up`, async () => {
      const r = makeRoot();
      commit(r, "1.0.0");
      r.env.TG_TEST_HUB_STOP_MS = "300";
      r.env.TG_TEST_KILL_WAIT_MS = "2000";
      for (const f of ["hub", "link", "core"]) put(r, `${f}.stuck`);
      const c = session(r, "start");
      await until(() => ["hub", "link", "core"].every((f) => starts(r, `${f}.log`).length === 1));
      await until(() => healthyNow(r));
      const t = Date.now(), done = tgd(r, what);
      assert.equal(done.ok, true, done.error);
      assert.ok(Date.now() - t < 5000, `${Date.now() - t} ms`);
      assert.equal(await inTime(c), 0);
      assert.ok(djiIsBack(r));
    });
  }

  test("the core: a switch to a new version starts the new UI", async () => {
    const r = makeRoot();
    commit(r, "1.0.0");
    r.env.TG_TEST_HUB_STOP_MS = "300";
    put(r, "core.stuck");
    const c = session(r, "start");
    await until(() => starts(r, "core.log").length === 1 && healthyNow(r));
    rmSync(join(r.dir, "core.stuck"));
    commit(r, "2.0.0");
    put(r, "data/tinkerglass/run/switch.req", "switch\n");
    await until(() => starts(r, "ui.log").length === 2 && starts(r, "core.log").length === 2);
    assert.equal(tgd(r, "stop").ok, true);
    assert.equal(await inTime(c), 0);
  });
});

describe("the terminal goes (SIGHUP)", () => {
  for (const [what, args] of [["the rescue rehearsal", ["start", "--rescue"]], ["a plain start", ["start"]]] as const) {
    test(`${what}: an orderly stop, DJI's UI`, async () => {
      const r = makeRoot();
      installArmed(r, { rescue: FAKE_RESCUE, hub: FAKE_HUB });
      r.env.TG_TEST_SETTLE_MS = "2500";
      const c = spawn(TGD, args, { env: r.env, stdio: "ignore" });
      sessions.push(c);
      await until(() => starts(r, args.length > 1 ? "menu.log" : "hub.log").length === 1);
      const t = Date.now();
      c.kill("SIGHUP");
      assert.equal(await inTime(c), 0);
      assert.ok(Date.now() - t > 1000, "a UI that just started is not stopped at once: the goggles stay on");
      assert.ok(djiIsBack(r));
      assert.equal(leftovers(r.dir).length, 0);
    });
  }

  test("before DJI's UI was stopped: it stays", async () => {
    const r = makeRoot();
    installArmed(r, { rescue: FAKE_RESCUE });
    r.env.TG_TEST_SETTLE_MS = "3000";
    r.env.TG_TEST_STOCK_AGE_MS = "0";
    const c = spawn(TGD, ["start", "--rescue"], { env: r.env, stdio: "ignore" });
    sessions.push(c);
    await until(() => /ms before stopping it/.test(log(r)));
    c.kill("SIGHUP");
    assert.equal(await inTime(c), 0);
    assert.equal(ctl(r), "");
  });
});

describe("the core and its services", () => {
  /** Never ends by itself, and its service neither. */
  const HUNG = `#!/bin/sh
echo "start pid=$$" >> "$TG_ROOT/core.log"
"$(dirname "$0")/tinkerglass_plugins" 3600 &
echo $! > "$TG_ROOT/service.pid"
trap '' TERM
while [ -d "$TG_ROOT" ]; do sleep 0.05; done
`;
  test("a core that had to be killed leaves no service running", async () => {
    const r = makeRoot();
    commit(r, "1.0.0", HUNG);
    r.env.TG_TEST_HUB_STOP_MS = "300";
    r.env.TG_TEST_SERVICES_MS = "500";
    const c = session(r, "start");
    await until(() => existsSync(join(r.dir, "service.pid")) && healthyNow(r));
    assert.equal(tgd(r, "stop").ok, true);
    assert.equal(await inTime(c), 0);
    assert.match(log(r), /core did not stop in 300 ms, killed/);
    assert.match(log(r), /a service \(pid \d+\) outlived the core, killed/);
    assert.equal(leftovers(r.dir).length, 0);
  });

  test("rescue never starts the core, and a normal start after it does", async () => {
    const r = makeRoot();
    commit(r, "1.0.0");
    assert.equal(tgd(r, "arm").ok, true);
    put(r, "data/tinkerglass/state/attempts", "2\n");
    const c = await inRescue(r);
    await sleep(500);
    put(r, "menu.send", "d");
    assert.equal(await inTime(c), 0);
    assert.equal(starts(r, "core.log").length, 0);
    put(r, "data/tinkerglass/state/attempts", "0\n");
    const next = session(r, "boot");
    await until(() => starts(r, "core.log").length === 1);
    tgd(r, "stop");
    await inTime(next);
  });
});
