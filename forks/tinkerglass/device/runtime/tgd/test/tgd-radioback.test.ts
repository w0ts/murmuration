// Host tests for DJI's radio at the end of a session (radioback.c): the guard is started once, after DJI's UI, and tgd waits for
// it. What the guard itself does: os/core/tests/guard.rs. Fixtures in tgd.fixture.ts.
// Run: pnpm test (or tsx --test device/runtime/tgd/test/tgd-radioback.test.ts)
import assert from "node:assert/strict";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { device } from "../../../../host/core/src/contract.ts";
import { TGD, ctl, describe, exited, healthyNow, makeRoot, read, type Root, session, sleep, stage, type StageFile, test, tgd, until, withEnv } from "./tgd.fixture.ts";

const put = (r: Root, f: string, text = "") => { mkdirSync(dirname(join(r.dir, f)), { recursive: true }); writeFileSync(join(r.dir, f), text); };
const SWITCH = "data/tinkerglass/config/receiver_guard";
const looks = (r: Root) => read(r, "once.log").split("\n").filter((l) => l.startsWith("start"));
const log = (r: Root) => read(r, "data/tinkerglass/log/tinkerglass.log");

/** The core, and with "guard-once" the guard alone: it writes down what it finds, and takes as long as once.takes says. */
const CORE = `#!/bin/sh
R="$TG_ROOT"
if [ "$1" = guard-once ]; then
  echo "start root=$2 preload=$LD_PRELOAD ui=$(tail -n 1 "$R/props/ctl.log" 2>/dev/null) lock=$([ -e "$R/data/tinkerglass/run/session" ] && echo held)" >> "$R/once.log"
  echo "said by the guard" >&2
  sleep "$(cat "$R/once.takes" 2>/dev/null || echo 0)"
  echo "end" >> "$R/once.log"
  [ ! -e "$R/once.fails" ]; exit
fi
echo "start pid=$$" >> "$R/core.log"
trap 'exit 0' TERM
while [ -d "$R" ]; do sleep 0.05; done
`;
const files = (): StageFile[] => [
  { path: "bin/tgd", data: readFileSync(TGD), mode: "0755", label: "exec" },
  { path: "lib/loader.so", data: "loader", label: "lib" },
  { path: "core/display.so", data: "display", label: "lib" },
  { path: "mods/demo/demo.so", data: "demo 1", label: "lib" },
  { path: "boot.rc", data: "service tinkerglass_boot /x\n", label: "file" },
  { path: "menu", data: "", label: "file" },
  { path: device.files.core, data: CORE, mode: "0755", label: "exec" },
];
async function running(guarded: boolean, base = makeRoot()) {
  const c = tgd(base, "commit", stage(base, { files: files() }));
  assert.equal(c.ok, true, c.error);
  if (guarded) put(base, SWITCH);
  const child = session(base, "start");
  await until(() => healthyNow(base));
  return { r: base, child };
}

describe("DJI's radio at the end of a session", () => {
  test("a stop: DJI's UI first, then the guard once, and tgd waits for it", async () => {
    const { r, child } = await running(true);
    put(r, "once.takes", "2");
    assert.equal(looks(r).length, 0);
    assert.equal(tgd(r, "stop").ok, true);
    await until(() => looks(r).length === 1);
    assert.match(ctl(r), /ctl\.start dji_glasses\n$/);
    await sleep(500);
    assert.equal(child.exitCode, null, "init would end the guard with tgd");
    await exited(child);
    assert.match(read(r, "once.log"), /^start root=\S+ preload= .*\nend\n$/);
    assert.ok(read(r, "once.log").includes(`root=${r.dir} `));
    assert.match(log(r), /said by the guard/);
    assert.doesNotMatch(log(r), /radio may not be back/);
  });

  test("a new session may start while the last tgd still waits", async () => {
    const { r, child } = await running(true);
    put(r, "once.takes", "4");
    tgd(r, "stop");
    await until(() => looks(r).length === 1);
    const next = session(r, "start");
    await until(() => healthyNow(r));
    assert.equal(child.exitCode, null);
    tgd(r, "stop");
    await exited(child);
    await exited(next);
  });

  test("without its switch nothing is started", async () => {
    const { r, child } = await running(false);
    tgd(r, "stop");
    await exited(child);
    assert.equal(looks(r).length, 0);
  });

  test("DJI's UI crashes again and again: the guard once, and a failure is said", async () => {
    const { r, child } = await running(true);
    put(r, "once.fails");
    put(r, "ui.mode", "crash");
    const ui = /ui=(\d+)/.exec(read(r, "data/tinkerglass/run/session"));
    assert.ok(ui);
    process.kill(Number(ui[1]), "SIGKILL");
    await exited(child);
    assert.equal(looks(r).length, 1);
    assert.match(log(r), /DJI's radio may not be back \(.*\): switch the goggles off and on/);
  });

  test("init ends the session (a shutdown): no guard, and no wait", async () => {
    const { r, child } = await running(true);
    child.kill("SIGTERM");
    await exited(child);
    assert.equal(looks(r).length, 0);
  });

  test("a guard that hangs does not hold tgd for ever", async () => {
    const { r, child } = await running(true, withEnv(makeRoot(), { TG_TEST_RADIOBACK_MS: "600" }));
    put(r, "once.takes", "3");
    tgd(r, "stop");
    await exited(child);
    assert.match(log(r), /left before the look after the radio was over/);
    await until(() => read(r, "once.log").includes("end"));
  });
});
