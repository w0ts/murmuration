// Host tests for tgd's rescue mode (rescue.c): how a boot gets there, every way it can fail, and
// how it is left. Fixtures in tgd.fixture.ts; the menu is a script (FAKE_RESCUE).
// Run: pnpm test (or tsx --test device/runtime/tgd/test/tgd-rescue.test.ts)
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, readlinkSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { FAKE_HUB, FAKE_LINK, FAKE_RESCUE } from "./hostbuild.ts";
import { leftovers } from "../../../../host/leftovers.ts";
import { TGD, makeRoot, type Root, stage, tgd, read, ctl, sleep, until, session, sessions, exited, installArmed, triggerPresent, memWord, vendorEntries, withEnv, withHealthy, describe, test } from "./tgd.fixture.ts";
import { MEM_B } from "./hostbuild.ts";

const STATE = "data/tinkerglass/state", WANT = "data/tinkerglass/run/radio/want";
const state = (r: Root, f: string) => read(r, `${STATE}/${f}`).trim();
const put = (r: Root, f: string, text: string) => writeFileSync(join(r.dir, f), text);
const setState = (r: Root, f: string, text: string) => put(r, `${STATE}/${f}`, text);
const lastBoot = (r: Root) => state(r, "last_boot").replace(/^\S+ /, "");
const uiStarts = (r: Root) => read(r, "ui.log").split("\n").filter((l) => l.startsWith("start"));
const menuStarts = (r: Root) => read(r, "menu.log").split("\n").filter((l) => l.startsWith("start"));
const boot = (r: Root) => exited(session(r, "boot"));
/** DJI's own UI: never stopped, or started again as the last thing. */
const stockUi = (r: Root) => !/ctl\.stop dji_glasses/.test(ctl(r)) || /ctl\.start dji_glasses\n$/.test(ctl(r));
const RESCUE_UI = /preload=[^: ]*\/lib\/loader\.so:[^: ]*\/core\/display\.so expect=1$/;

function armed(opts: Parameters<typeof stage>[1] = {}): Root {
  const r = makeRoot();
  installArmed(r, { rescue: FAKE_RESCUE, ...opts });
  return r;
}
/** Armed, and the last two starts failed. */
function failedTwice(opts: Parameters<typeof stage>[1] = {}): Root {
  const r = armed(opts);
  setState(r, "attempts", "2\n");
  return r;
}
/** A boot into rescue whose menu is up. */
async function inRescue(r: Root) {
  const c = session(r, "boot");
  await until(() => menuStarts(r).length > 0);
  return c;
}
async function choose(r: Root, key: string) {
  const c = await inRescue(r);
  put(r, "menu.send", key);
  await exited(c);
}
function killLeft(r: Root) {
  for (const p of leftovers(r.dir)) {
    try { process.kill(p.pid, "SIGKILL"); }
    catch (e) { if ((e as NodeJS.ErrnoException).code !== "ESRCH") throw e; }   // it ended by itself since the listing
  }
}
/** The power is cut when tgd reaches `at`: it is killed there, and so is all it started. */
async function cutAt(r: Root, at: string, look = () => {}) {
  r.env.TG_TEST_CUT = at;
  const c = session(r, "boot");
  await exited(c);
  delete r.env.TG_TEST_CUT;
  assert.equal(c.signalCode, "SIGKILL", `tgd reached "${at}"`);
  look();
  // until nothing is left: one that is just being started can be missed (4 of 150 on Linux)
  await until(() => { killLeft(r); return leftovers(r.dir).length === 0; });
  writeFileSync(join(r.dir, "props/ctl.log"), "");       // the next power-on: init starts DJI's UI
  put(r, "props/init.svc.dji_glasses", "running");
}

describe("rescue: getting there", () => {
  test("a normal start clears both counters", async () => {
    const r = armed();
    setState(r, "attempts", "1\n");
    setState(r, "rescue_tries", "1\n");
    const c = session(r, "boot");
    await until(() => lastBoot(r) === "ok");
    assert.deepEqual([state(r, "attempts"), state(r, "rescue_tries")], ["0", "0"]);
    assert.match(uiStarts(r)[0], /mods\/demo\/demo\.so expect=2/);
    assert.equal(menuStarts(r).length, 0);
    tgd(r, "stop");
    await exited(c);
  });

  test("two failed starts: the next boot is rescue, with only the loader and core.display", async () => {
    const r = armed({ hub: FAKE_HUB, link: FAKE_LINK });
    put(r, "ui.mode", "silent");
    await boot(r);
    assert.match(lastBoot(r), /retrying on the next boot/);
    await boot(r);
    assert.equal(state(r, "attempts"), "2");
    assert.match(lastBoot(r), /rescue mode on the next boot/);
    assert.equal(triggerPresent(r), true, "the next boot still reaches tgd");
    assert.equal(stockUi(r), true);
    rmSync(join(r.dir, "ui.mode"));
    for (const f of ["ui.log", "hub.log", "link.log"]) put(r, f, "");
    const c = await inRescue(r);
    assert.equal(uiStarts(r).length, 1);
    assert.match(uiStarts(r)[0], RESCUE_UI);
    assert.match(menuStarts(r)[0], /args=.*--why failed.* preload=$/);
    assert.deepEqual([read(r, "hub.log"), read(r, "link.log")], ["", ""], "no core process either");
    assert.equal(state(r, "rescue_tries"), "1", "counted, and nobody has answered");
    assert.equal(memWord(r, MEM_B), 0x01000000, "permissive, as for any session");
    tgd(r, "stop");
    await exited(c);
    assert.equal(stockUi(r), true);
  });

  test("Back at power-on: rescue, and the start with the mods is not counted", async () => {
    const r = armed();
    r.env.TG_TEST_KEY_HELD = "158";
    const c = await inRescue(r);
    assert.match(uiStarts(r)[0], RESCUE_UI);
    assert.match(menuStarts(r)[0], /--why back/);
    assert.equal(state(r, "attempts"), "0");
    tgd(r, "stop");
    await exited(c);
  });

  test("Back late in a faster start (start_keys): rescue all the same, also after a power cut; still used: DJI's UI", async () => {
    const late = (attempts = "0") => {
      const r = armed();
      put(r, "data/tinkerglass/state/attempts", `${attempts}\n`);
      mkdirSync(join(r.dir, "data/tinkerglass/config"), { recursive: true });
      put(r, "data/tinkerglass/config/home.conf", "start_settle=13\nstart_keys=1\n");
      Object.assign(r.env, { TG_TEST_SETTLE_MS: "15000", TG_TEST_STOCK_AGE_MS: "20000", TG_TEST_BYPASS_MS: "3000" });
      put(r, "key_late", "");
      return r;
    };
    const r = late();
    const c = await inRescue(r);
    assert.match(uiStarts(r)[0], RESCUE_UI);
    assert.match(menuStarts(r)[0], /--why back/);
    assert.equal(uiStarts(r).length, 1, "the mods never ran");
    assert.deepEqual([state(r, "attempts"), state(r, "rescue_tries"), existsSync(join(r.dir, STATE, "start_settle"))], ["0", "1", false]);
    tgd(r, "stop");
    await exited(c);
    // the device ended: a whole look, which finds Back
    const ends = late();
    put(ends, "keys_end", "");
    const e = await inRescue(ends);
    assert.match(read(ends, "data/tinkerglass/log/tinkerglass.log"), /a key device ended: looking for Back/);
    tgd(ends, "stop");
    await exited(e);
    // at the moment of the stop, or after it: the normal start goes on
    const over = late();
    rmSync(join(over.dir, "key_late"));
    const o = session(over, "boot");
    await until(() => ctl(over).includes("ctl.stop dji_glasses"));
    put(over, "key_late", "");
    await until(() => lastBoot(over) === "ok");
    assert.equal(menuStarts(over).length, 0);
    o.kill("SIGKILL");
    await exited(o);
    killLeft(over);
    const cut = late();
    await cutAt(cut, "rescue-late", () => assert.equal(ctl(cut), "", "DJI's UI was not stopped"));
    assert.deepEqual([state(cut, "attempts"), state(cut, "rescue_tries"), triggerPresent(cut)], ["0", "1", true]);
    const still = late();
    still.env.TG_TEST_LATE_STILL = "1";
    await boot(still);
    assert.deepEqual([read(still, "ui.log"), read(still, "menu.log"), ctl(still)], ["", "", ""]);
    assert.match(lastBoot(still), /^bypassed/);
    assert.deepEqual([state(still, "attempts"), state(still, "rescue_tries"), triggerPresent(still)], ["0", "0", true]);
  });

  test("Back again after an unanswered rescue: DJI's own UI, untouched, for as long as Back is held", async () => {
    const r = armed();
    r.env.TG_TEST_KEY_HELD = "158";
    put(r, "menu.mode", "mute");
    await boot(r);
    put(r, "ui.log", ""); put(r, "props/ctl.log", "");
    for (let i = 0; i < 2; i++) {
      await boot(r);
      assert.deepEqual([read(r, "ui.log"), ctl(r)], ["", ""]);
      assert.match(lastBoot(r), /^bypassed/);
      assert.equal(triggerPresent(r), true, "a boot without Back starts normally");
    }
    delete r.env.TG_TEST_KEY_HELD;
    const c = session(r, "boot");
    await until(() => lastBoot(r) === "ok");
    assert.equal(state(r, "rescue_tries"), "0");
    tgd(r, "stop");
    await exited(c);
  });

  test("the earlier version is read after the SELinux switch, while DJI's UI still runs", async () => {
    const r = failedTwice();
    await cutAt(r, "rescue-described", () => {
      assert.equal(memWord(r, MEM_B), 0x01000000, "permissive");
      assert.equal(ctl(r), "", "DJI's UI was not stopped");
    });
  });

  test("no earlier version: the log says why", async () => {
    const r = failedTwice();
    await choose(r, "d");
    assert.match(read(r, "data/tinkerglass/log/tinkerglass.log"), /no earlier version is kept beside v/);
  });

  test("Back still in use some seconds later: DJI's UI, nothing of ours runs and nothing is written", async () => {
    for (const set of [armed, failedTwice]) {
      const r = set();
      r.env.TG_TEST_KEY_HELD = "158";
      r.env.TG_TEST_KEY_STILL = "1";
      const before = [state(r, "attempts"), state(r, "rescue_tries")];
      for (let i = 0; i < 2; i++) {
        await boot(r);
        assert.deepEqual([read(r, "ui.log"), read(r, "menu.log"), ctl(r)], ["", "", ""]);
        assert.match(lastBoot(r), /^bypassed/);
        assert.equal(memWord(r, MEM_B), 0x01000100, "still enforcing");
        assert.deepEqual([state(r, "attempts"), state(r, "rescue_tries")], before);
        assert.equal(triggerPresent(r), true);
      }
    }
  });

  describe("start_held: Back held from power-on", () => {
    const LOOKS = { TG_TEST_SETTLE_MS: "15000", TG_TEST_STOCK_AGE_MS: "20000", TG_TEST_BYPASS_MS: "3000" };
    const held = (attempts = "0", conf = "start_held=1\nstart_keys=1\nstart_settle=13\n") => {
      const r = armed();
      setState(r, "attempts", `${attempts}\n`);
      mkdirSync(join(r.dir, "data/tinkerglass/config"), { recursive: true });
      put(r, "data/tinkerglass/config/home.conf", conf);
      Object.assign(r.env, LOOKS, { TG_TEST_LATE_STILL: "1" });
      return r;
    };
    /** Not a stop: that lets a UI get 15 s old first. */
    const cut = async (r: Root, c: ReturnType<typeof session>) => { c.kill("SIGKILL"); await exited(c); killLeft(r); };

    test("it opens the menu however long it is held, seen early or late, also after failed starts", async () => {
      const early = (r: Root) => Object.assign(r.env, { TG_TEST_KEY_HELD: "158", TG_TEST_KEY_STILL: "1" });
      const late = (r: Root) => put(r, "key_late", "");
      for (const see of [early, late]) for (const attempts of ["0", "1"]) for (const conf of [undefined, "start_held=1\n"]) {
        const r = held(attempts, conf);
        see(r);
        const c = await inRescue(r);
        assert.match(uiStarts(r)[0], RESCUE_UI);
        assert.equal(uiStarts(r).length, 1, "the mods never ran");
        assert.match(menuStarts(r)[0], /--why back .*--held 1/);
        assert.deepEqual([state(r, "attempts"), state(r, "rescue_tries")], [attempts, "1"]);
        await cut(r, c);
      }
      const r = held("2");
      early(r);
      const c = await inRescue(r);
      assert.match(menuStarts(r)[0], /--why back .*--held 1/);
      await cut(r, c);
    });

    test("no menu: DJI's UI by itself, and it does not loop however often Back is held", async () => {
      for (const mode of ["crash", "mute", "die", "hang"]) {
        const r = held("0", "start_held=1\n");
        r.env.TG_TEST_SETTLE_MS = "0";
        put(r, "key_late", "");
        put(r, "menu.mode", mode);
        await boot(r);
        assert.equal(stockUi(r), true, mode);
        assert.equal(menuStarts(r).length, 1, mode);
        assert.equal(state(r, "rescue_tries"), "1", `${mode}: a held Back is no answer`);
        for (let i = 0; i < 2; i++) {
          put(r, "ui.log", ""); put(r, "props/ctl.log", "");
          await boot(r);
          assert.deepEqual([read(r, "ui.log"), ctl(r)], ["", ""], `${mode}: DJI's UI, untouched`);
          assert.match(lastBoot(r), /^bypassed/);
          assert.deepEqual([state(r, "attempts"), state(r, "rescue_tries"), triggerPresent(r)], ["0", "1", true]);
        }
        assert.equal(menuStarts(r).length, 1, mode);
      }
    });

    test("nobody holds it: a normal start", async () => {
      const r = held("1", "start_held=1\n");
      r.env.TG_TEST_SETTLE_MS = "0";
      const c = session(r, "boot");
      await until(() => lastBoot(r) === "ok");
      assert.equal(menuStarts(r).length, 0);
      tgd(r, "stop");
      await exited(c);
    });
  });

  test("the earlier gates stay ahead of rescue: kill switch, not armed, charger boot, new firmware", async () => {
    const gates: [string, (r: Root) => void][] = [
      ["kill switch", (r) => tgd(r, "safe", "on")],
      ["not armed", (r) => rmSync(join(r.dir, STATE, "armed"))],
      ["charger", (r) => put(r, "sys/devices/platform/soc/soc:bootmode/bootmode", "1\n")],
      ["firmware", (r) => put(r, "props/ro.build.display.id", "new-build")],
    ];
    for (const [what, set] of gates) {
      const r = failedTwice();
      r.env.TG_TEST_KEY_HELD = "158";
      set(r);
      await boot(r);
      assert.deepEqual([read(r, "ui.log"), read(r, "menu.log"), ctl(r), state(r, "rescue_tries")], ["", "", "", "0"], what);
    }
  });

  test("a stale receiver request is gone, and stays gone", async () => {
    const r = failedTwice();
    mkdirSync(join(r.dir, "data/tinkerglass/run/radio"), { recursive: true });
    put(r, WANT, "boot=x\nseq=1\nsource=analog\nup=1\nchannel=R1\nmhz=5658\n");
    await choose(r, "a");
    assert.equal(existsSync(join(r.dir, WANT)), false);
  });

  test("a receiver request that cannot be removed: no rescue, DJI's own UI", async () => {
    const r = failedTwice();
    mkdirSync(join(r.dir, WANT, "x"), { recursive: true });
    await boot(r);
    assert.deepEqual([read(r, "ui.log"), ctl(r)], ["", ""]);
  });
});

describe("rescue: when it fails, DJI's own UI and no loop", () => {
  /** After a failed rescue: DJI's UI now and at the next power-ons, without any code of ours. */
  async function djiFromHere(r: Root, why: RegExp) {
    assert.equal(stockUi(r), true, "DJI's UI is back");
    assert.match(lastBoot(r), why);
    assert.equal(state(r, "rescue_tries"), "1");
    assert.equal(leftovers(r.dir).length, 0);
    assert.equal(triggerPresent(r), false, "boot start pauses at once");
    put(r, "props/ctl.log", "");
    const before = uiStarts(r).length;
    for (let i = 0; i < 3; i++) await boot(r);
    assert.equal(uiStarts(r).length, before, "nothing of ours starts again");
    assert.equal(ctl(r), "", "DJI's UI is never touched again");
    assert.equal(triggerPresent(r), false);
    assert.match(lastBoot(r), /paused/);
  }
  const cases: [string, (r: Root) => void, RegExp][] = [
    ["the UI crashes", (r) => put(r, "ui.mode", "crash"), /rescue failed: dji_glasses killed by signal 11/],
    ["the UI hangs", (r) => put(r, "ui.mode", "silent"), /rescue failed: .*no report from the loader/],
    ["the menu ends before its first picture", (r) => put(r, "menu.mode", "crash"), /rescue failed: the menu ended/],
    ["the menu ends after it", (r) => put(r, "menu.mode", "die"), /rescue failed: the menu ended/],
    ["the menu never shows", (r) => put(r, "menu.mode", "mute"), /rescue failed: the menu did not show/],
    ["the menu hangs", (r) => put(r, "menu.mode", "hang"), /rescue failed: the menu hangs/],
  ];
  for (const [what, set, why] of cases) {
    test(what, async () => {
      const r = failedTwice();
      set(r);
      assert.equal(await boot(r), 1);
      assert.equal(uiStarts(r).length, 1, "one try, no restarts");
      await djiFromHere(r, why);
    });
  }

  test("the UI dies after the menu was up", async () => {
    const r = failedTwice();
    const c = await inRescue(r);
    process.kill(Number(/pid=(\d+)/.exec(uiStarts(r)[0])![1]), "SIGSEGV");
    assert.equal(await exited(c), 1);
    await djiFromHere(r, /rescue failed: dji_glasses/);
  });

  test("the menu program is missing, or not in the index: DJI's UI is never touched", async () => {
    const gone = failedTwice(), old = failedTwice({ rescue: undefined });
    rmSync(join(gone.dir, "vendor/tinkerglass", readlinkSync(join(gone.dir, "vendor/tinkerglass/current")), "core/bin/tinkerglass_rescue"));
    for (const r of [gone, old]) {
      await boot(r);
      assert.deepEqual([read(r, "ui.log"), ctl(r)], ["", ""]);
      assert.match(lastBoot(r), /paused/);
      assert.equal(triggerPresent(r), false);
      assert.equal(state(r, "rescue_tries"), "0");
    }
  });

  test("the SELinux switch fails: DJI's UI untouched, and it counts", async () => {
    const r = failedTwice();
    rmSync(join(r.dir, "dev/mem"));
    await boot(r);
    assert.deepEqual([read(r, "ui.log"), ctl(r)], ["", ""]);
    assert.equal(state(r, "rescue_tries"), "1");
    await boot(r);
    assert.equal(triggerPresent(r), false);
  });

  for (const at of ["rescue-counted", "rescue-planted", "rescue-stock-stopped", "rescue-ui", "rescue-menu", "rescue-shown"]) {
    test(`power cut at ${at}: the next power-on is DJI's own UI`, async () => {
      const r = failedTwice();
      await cutAt(r, at);
      assert.equal(state(r, "rescue_tries"), "1");
      const before = uiStarts(r).length;
      await boot(r);
      assert.equal(uiStarts(r).length, before);
      assert.equal(ctl(r), "");
      assert.equal(triggerPresent(r), false);
    });
  }

  test("power cut between counting a normal start and starting it: twice, then rescue", async () => {
    const r = armed();
    await cutAt(r, "start-counted");
    assert.equal(state(r, "attempts"), "1");
    await cutAt(r, "start-counted");
    assert.equal(state(r, "attempts"), "2");
    const c = await inRescue(r);
    tgd(r, "stop");
    await exited(c);
  });

  test("a rescue count that is missing, damaged or out of range means no rescue", async () => {
    for (const v of [null, "", "rubbish\n", "0x\n", "-1\n", "7\n", "\0\0\0\0"]) {
      const r = failedTwice();
      if (v === null) rmSync(join(r.dir, STATE, "rescue_tries")); else setState(r, "rescue_tries", v);
      await boot(r);
      assert.deepEqual([read(r, "ui.log"), ctl(r)], ["", ""], JSON.stringify(v));
      assert.match(lastBoot(r), /paused/);
      assert.equal(triggerPresent(r), false);
    }
  });

  test("a start count that is missing or damaged means rescue, never the mods", async () => {
    for (const v of [null, "", "rubbish\n", "-1\n", "\0\0"]) {
      const r = armed();
      if (v === null) rmSync(join(r.dir, STATE, "attempts")); else setState(r, "attempts", v);
      await choose(r, "d");
      assert.equal(uiStarts(r).length, 1, JSON.stringify(v));
      assert.match(uiStarts(r)[0], RESCUE_UI);
    }
  });

  test("a count that cannot be written: DJI's UI untouched, for rescue and for a normal start", async () => {
    for (const [file, set] of [["rescue_tries", failedTwice], ["attempts", armed]] as const) {
      const r = set();
      // readable, but nothing can replace it: the name of the temporary file is taken by a folder
      setState(r, file, `${state(r, file)}\n\n`);
      const blocked = spawn("sh", ["-c", `mkdir -p "${join(r.dir, STATE, file)}.tmp.$$/x"; exec "$0" boot`, TGD], { env: { ...r.env }, stdio: "ignore" });
      sessions.push(blocked);
      await exited(blocked);
      assert.deepEqual([read(r, "ui.log"), ctl(r)], ["", ""], file);
    }
  });

  test("a full disk: DJI's UI untouched at every power-on", async () => {
    for (const set of [failedTwice, armed]) {
      const r = set();
      for (let i = 0; i < 3; i++) {
        // no file can grow: every write fails, creating files does not
        const c = spawn("sh", ["-c", `trap "" XFSZ; ulimit -f 0; exec "$0" boot`, TGD], { env: { ...r.env }, stdio: "ignore" });
        sessions.push(c);
        await exited(c);
        assert.deepEqual([read(r, "ui.log"), ctl(r)], ["", ""]);
      }
    }
  });
});

describe("rescue: leaving it", () => {
  test("try again: restarts, and the next boot is a normal start with one try", async () => {
    const r = failedTwice();
    await choose(r, "a");
    assert.match(read(r, "data/tinkerglass/log/tinkerglass.log"), /rebooting the goggles/);
    assert.deepEqual([state(r, "attempts"), state(r, "rescue_tries")], ["1", "0"]);
    assert.equal(triggerPresent(r), true);
    assert.equal(stockUi(r), true, "a restart that never comes leaves DJI's UI");
    put(r, "ui.log", "");
    const c = session(r, "boot");
    await until(() => lastBoot(r) === "ok");
    assert.match(uiStarts(r)[0], /demo\.so expect=2/);
    assert.deepEqual([state(r, "attempts"), state(r, "rescue_tries")], ["0", "0"]);
    tgd(r, "stop");
    await exited(c);
  });

  test("try again and it fails again: one boot, then rescue", async () => {
    const r = failedTwice();
    await choose(r, "a");
    put(r, "ui.mode", "silent");
    await boot(r);
    assert.match(lastBoot(r), /rescue mode on the next boot/);
    rmSync(join(r.dir, "ui.mode"));
    put(r, "menu.log", "");
    await choose(r, "d");
    assert.equal(menuStarts(r).length, 1);
  });

  test("last working version: rolled back, a fresh count, restart", async () => {
    const r = makeRoot();
    assert.equal(tgd(r, "commit", stage(r, { version: "1.0.0", rescue: FAKE_RESCUE })).ok, true);
    const good = readlinkSync(join(r.dir, "vendor/tinkerglass/current"));
    assert.equal(tgd(r, "commit", stage(r, { version: "2.0.0", rescue: FAKE_RESCUE })).ok, true);
    tgd(r, "arm");
    setState(r, "attempts", "2\n");
    await choose(r, "v");
    assert.match(menuStarts(r)[0], new RegExp(`--earlier ${good.replaceAll(".", "\\.")}`));
    assert.equal(readlinkSync(join(r.dir, "vendor/tinkerglass/current")), good);
    assert.deepEqual([state(r, "attempts"), state(r, "rescue_tries")], ["0", "0"]);
    assert.equal(existsSync(join(r.dir, "mounts/vendor.rw")), false, "/vendor is read-only again");
    assert.match(read(r, "data/tinkerglass/log/tinkerglass.log"), /rebooting the goggles/);
  });

  /** Version 2 fails to start, version 1 is still there. */
  function twoVersions(): { r: Root; good: string } {
    const r = makeRoot();
    assert.equal(tgd(r, "commit", stage(r, { version: "1.0.0", rescue: FAKE_RESCUE })).ok, true);
    const good = readlinkSync(join(r.dir, "vendor/tinkerglass/current"));
    assert.equal(tgd(r, "commit", stage(r, { version: "2.0.0", rescue: FAKE_RESCUE })).ok, true);
    tgd(r, "arm");
    setState(r, "attempts", "2\n");
    return { r, good };
  }

  test("last working version, but a host installed another one meanwhile: that one stays", async () => {
    const { r, good } = twoVersions();
    const c = await inRescue(r);
    assert.equal(tgd(r, "commit", stage(r, { version: "3.0.0", rescue: FAKE_RESCUE })).ok, true);
    const now = readlinkSync(join(r.dir, "vendor/tinkerglass/current"));
    rmSync(join(r.dir, "vendor/tinkerglass", good), { recursive: true });   // one other version is left: the failing one
    put(r, "menu.send", "v");
    assert.equal(await exited(c), 1);
    assert.equal(readlinkSync(join(r.dir, "vendor/tinkerglass/current")), now);
    assert.equal(stockUi(r), true);
  });

  test("last working version, swapped but /vendor not read-only again: it counts as done", async () => {
    const { r, good } = twoVersions();
    const c = await inRescue(r);
    put(r, "mounts/ro-fail", "");
    put(r, "menu.send", "v");
    assert.equal(await exited(c), 0);
    assert.equal(readlinkSync(join(r.dir, "vendor/tinkerglass/current")), good);
    assert.deepEqual([state(r, "attempts"), state(r, "rescue_tries")], ["0", "0"]);
    assert.equal(triggerPresent(r), true, "the earlier version starts at the next power-on");
  });

  /** The next power-on starts the current version as usual, with one try. */
  async function startsNormally(r: Root) {
    put(r, "ui.log", ""); put(r, "menu.log", "");
    put(r, "props/ctl.log", "");
    const c = session(r, "boot");
    await until(() => lastBoot(r) === "ok");
    assert.equal(menuStarts(r).length, 0);
    assert.deepEqual([state(r, "attempts"), state(r, "rescue_tries")], ["0", "0"]);
    tgd(r, "stop");
    await exited(c);
  }
  const currentOf = (r: Root) => readlinkSync(join(r.dir, "vendor/tinkerglass/current"));

  test("power cut after the switch to the earlier version: that one starts at the next power-on", async () => {
    const { r, good } = twoVersions();
    const c = cutAt(r, "rolled-back");
    await until(() => menuStarts(r).length > 0);
    put(r, "menu.send", "v");
    await c;
    assert.equal(currentOf(r), good);
    await startsNormally(r);
  });

  /** Nobody can change /vendor until the returned function is called. */
  async function holdVendor(r: Root) {
    const locked = join(r.dir, "locked"), release = join(r.dir, "release");
    const c = spawn("flock", [join(r.dir, "vendor"), "sh", "-c", ': > "$1"; while [ ! -e "$2" ]; do sleep 0.05; done', "sh", locked, release], { stdio: "ignore" });
    await until(() => existsSync(locked));
    return async () => { writeFileSync(release, ""); await exited(c); };
  }

  for (const [what, after, why] of [
    ["it takes too long", () => {}, /takes too long/],
    ["the UI dies meanwhile", (r: Root) => process.kill(Number(/pid=(\d+)/.exec(uiStarts(r)[0])![1]), "SIGSEGV"), /dji_glasses/],
  ] as [string, (r: Root) => void, RegExp][]) {
    test(`going back, but ${what}: DJI's UI now, and it is finished for the next power-on`, async () => {
      const { r, good } = twoVersions();
      r.env.TG_TEST_ROLLBACK_MS = what.startsWith("the UI") ? "60000" : "700";
      const c = await inRescue(r), free = await holdVendor(r);
      try {
        put(r, "menu.send", "v");
        await until(() => existsSync(join(r.dir, "menu.sent")));
        await sleep(300);
        after(r);
        assert.equal(await exited(c), 1);
        assert.equal(stockUi(r), true);
        assert.match(lastBoot(r), why);
        assert.equal(triggerPresent(r), true);
        assert.match(read(r, "data/tinkerglass/log/tinkerglass.log"), /rescue: going back to v1\.0\.0/);
      } finally { await free(); }
      await until(() => currentOf(r) === good && leftovers(r.dir).length === 0, 60000);     // it ends with sync(), see tgd()
      await startsNormally(r);
    });
  }

  test("going back when nothing can be saved: nothing is switched", async () => {
    const { r } = twoVersions(), now = currentOf(r);
    const c = await inRescue(r);
    mkdirSync(join(r.dir, STATE, `attempts.tmp.${c.pid}`, "x"), { recursive: true });
    setState(r, "attempts", "2\n\n");      // nor over the old one: that is for a digit and its line end only
    put(r, "menu.send", "v");
    assert.equal(await exited(c), 1);
    assert.equal(currentOf(r), now);
    assert.equal(stockUi(r), true);
    assert.match(lastBoot(r), /cannot save the choice/);
  });

  test("a receipt that names its own version as the one before: not offered as the way back", async () => {
    const r = failedTwice(), now = currentOf(r), receipt = join(r.dir, STATE, "install_id");
    const [mode, id] = readFileSync(receipt, "utf8").trim().split(" ");
    writeFileSync(receipt, `${mode} ${id} ${now} ${now}\n`);
    await inRescue(r);
    assert.doesNotMatch(menuStarts(r)[0], /--previous|--earlier/);
  });

  test("last working version without one: refused, the menu stays", async () => {
    const r = failedTwice();
    const c = await inRescue(r);
    assert.doesNotMatch(menuStarts(r)[0], /--previous|--earlier/);
    put(r, "menu.send", "v");
    await until(() => /no earlier version/.test(read(r, "data/tinkerglass/log/tinkerglass.log")));
    await sleep(300);
    assert.equal(c.exitCode, null);
    tgd(r, "stop");
    await exited(c);
  });

  test("DJI mode: DJI's UI for this boot, and rescue is offered again while the mods are untested", async () => {
    const r = failedTwice();
    await choose(r, "d");
    assert.equal(stockUi(r), true);
    assert.deepEqual([state(r, "attempts"), state(r, "rescue_tries")], ["2", "0"]);
    assert.match(lastBoot(r), /^rescue: DJI mode/);
    assert.equal(triggerPresent(r), true);
    put(r, "menu.log", "");
    await choose(r, "d");
    assert.equal(menuStarts(r).length, 1);
  });

  test("Back held in the menu is an answer: DJI's UI for this power-on, as the menu says", async () => {
    const r = failedTwice();
    await choose(r, "x");
    assert.equal(stockUi(r), true);
    assert.deepEqual([state(r, "attempts"), state(r, "rescue_tries")], ["2", "0"]);
    assert.equal(triggerPresent(r), true);
    put(r, "menu.log", "");
    await choose(r, "d");
    assert.equal(menuStarts(r).length, 1, "the next one is rescue again, not paused");
  });

  test("a joystick press after the health check proves the menu; switching off then keeps rescue", async () => {
    const r = failedTwice();
    put(r, "menu.send", "k");
    const c = await inRescue(r);
    await until(() => existsSync(join(r.dir, "menu.sent")));
    await sleep(300);   // read by tgd, and still before the health check
    assert.equal(state(r, "rescue_tries"), "1", "not before the UI is healthy");
    await until(() => state(r, "rescue_tries") === "0");
    c.kill("SIGTERM");
    await exited(c);
    put(r, "menu.log", "");
    await choose(r, "d");
    assert.equal(menuStarts(r).length, 1);
  });

  test("a choice that cannot be saved: DJI's UI", async () => {
    const r = failedTwice();
    const c = await inRescue(r);
    mkdirSync(join(r.dir, STATE, `attempts.tmp.${c.pid}`, "x"), { recursive: true });
    setState(r, "attempts", "2\n\n");      // nor over the old one: that is for a digit and its line end only
    put(r, "menu.send", "a");
    assert.equal(await exited(c), 1);
    assert.equal(stockUi(r), true);
    assert.deepEqual([state(r, "attempts"), state(r, "rescue_tries")], ["2", "1"]);
  });

  for (const at of ["choice-attempts", "choice-saved"]) {
    test(`power cut at ${at}: never the mods without a count, never a loop`, async () => {
      const r = failedTwice();
      const c = cutAt(r, at);
      await until(() => menuStarts(r).length > 0);
      put(r, "menu.send", "a");
      await c;
      put(r, "ui.mode", "silent");
      const before = uiStarts(r).length;
      for (let i = 0; i < 6; i++) await boot(r);
      assert.ok(uiStarts(r).length - before <= 2, `${uiStarts(r).length - before} starts`);
      assert.equal(triggerPresent(r), false);
      assert.equal(stockUi(r), true);
    });
  }

  test("a host's stop and a power request work in rescue", async () => {
    const r = failedTwice();
    const c = await inRescue(r);
    assert.equal(tgd(r, "stop").ok, true);
    assert.equal(await exited(c), 0);
    assert.equal(state(r, "rescue_tries"), "0", "someone is in control");
    assert.equal(stockUi(r), true);
    put(r, "menu.log", ""); put(r, "ui.log", "");
    const p = await inRescue(r);
    assert.equal(tgd(r, "power", "off").ok, true);
    assert.equal(await exited(p), 0);
    assert.match(read(r, "data/tinkerglass/log/tinkerglass.log"), /powering the goggles off/);
    killLeft(r);   // init's shutdown would
  });

  test("an update from a host during rescue starts the new version", async () => {
    const r = failedTwice({ version: "1.0.0", binaries: { "bin/tgd": readFileSync(TGD) } });
    const c = await inRescue(r);
    assert.equal(tgd(r, "commit", stage(r, { version: "2.0.0", rescue: FAKE_RESCUE, binaries: { "bin/tgd": readFileSync(TGD) } })).ok, true);
    put(r, "data/tinkerglass/run/switch.req", "switch\n");
    await until(() => /healthy=1/.test(read(r, "data/tinkerglass/run/session")));
    assert.match(uiStarts(r).at(-1)!, /v2\.0\.0-[^:]*\/mods\/demo\/demo\.so expect=2/);
    assert.deepEqual([state(r, "attempts"), state(r, "rescue_tries")], ["0", "0"]);
    assert.match(read(r, "menu.log"), /stop pid=/);
    tgd(r, "stop");
    await exited(c);
  });

  test("a rescue session never counts as a healthy one", async () => {
    const r = failedTwice();
    put(r, "menu.send", "k");
    const c = await inRescue(r);
    await until(() => state(r, "rescue_tries") === "0");
    assert.doesNotMatch(read(r, "data/tinkerglass/run/session"), /healthy=1/);
    const [, id, dir] = read(r, `${STATE}/install_id`).split(" ");
    assert.equal(tgd(r, "settle", dir, id, "arm").ok, false);
    tgd(r, "stop");
    await exited(c);
  });
});

describe("rescue: asked for", () => {
  test("tgd rescue: the menu at the next power-on, once, and then a normal start", async () => {
    const r = armed();
    assert.equal(tgd(r, "rescue").ok, true);
    const c = await inRescue(r);
    assert.match(menuStarts(r)[0], /--why asked/);
    assert.match(uiStarts(r)[0], RESCUE_UI);
    assert.equal(existsSync(join(r.dir, STATE, "rescue_next")), false, "taken before anything runs");
    assert.equal(state(r, "attempts"), "0");
    put(r, "menu.send", "a");
    await exited(c);
    put(r, "ui.log", "");
    const n = session(r, "boot");
    await until(() => lastBoot(r) === "ok");
    assert.match(uiStarts(r)[0], /demo\.so expect=2/);
    tgd(r, "stop");
    await exited(n);
  });

  test("refused when the next power-on would not get there", () => {
    const cases: [RegExp, (r: Root) => void][] = [
      [/does not start at power-on/, (r) => tgd(r, "disarm")],
      [/does not start at power-on/, (r) => tgd(r, "safe", "on")],
      [/not answered/, (r) => setState(r, "rescue_tries", "1\n")],
      [/real install/, (r) => assert.equal(tgd(r, "commit", stage(r, { version: "2.0.0", rescue: FAKE_RESCUE }), "--ram").ok, true)],
    ];
    for (const [why, set] of cases) {
      const r = armed();
      set(r);
      const res = tgd(r, "rescue");
      assert.equal(res.ok, false);
      assert.match(String(res.error), why);
      assert.equal(existsSync(join(r.dir, STATE, "rescue_next")), false);
    }
    assert.equal(tgd(armed({ rescue: undefined }), "rescue").ok, false);
  });

  test("asked for but not possible, or a request that cannot be taken away: a normal start", async () => {
    for (const set of [(r: Root) => setState(r, "rescue_tries", "1\n"), (r: Root) => { rmSync(join(r.dir, STATE, "rescue_next")); mkdirSync(join(r.dir, STATE, "rescue_next/x"), { recursive: true }); }]) {
      const r = armed();
      assert.equal(tgd(r, "rescue").ok, true);
      set(r);
      const c = session(r, "boot");
      await until(() => lastBoot(r) === "ok");
      assert.equal(menuStarts(r).length, 0);
      tgd(r, "stop");
      await exited(c);
    }
  });
});

describe("rescue: tried by hand", () => {
  const files = (r: Root) => Object.fromEntries(readdirSync(join(r.dir, STATE)).sort().map((f) => [f, state(r, f)]));
  function rehearse(r: Root) {
    const c = spawn(TGD, ["start", "--rescue"], { env: r.env, stdio: "ignore" });
    sessions.push(c);
    return c;
  }
  const ends: [string, (r: Root) => void, number][] = [
    ["DJI mode", (r) => put(r, "menu.send", "d"), 0],
    ["Try again", (r) => put(r, "menu.send", "a"), 0],
    ["holding Back", (r) => put(r, "menu.send", "x"), 0],
    ["the menu ends", (r) => put(r, "menu.mode", "die"), 1],
    ["the menu hangs", (r) => put(r, "menu.mode", "hang"), 1],
    ["the UI hangs", (r) => put(r, "ui.mode", "silent"), 1],
    ["a stop from a host", (r) => { sleep(300).then(() => tgd(r, "stop")); }, 0],
  ];
  for (const ram of [true, false]) for (const [what, set, code] of ends) {
    test(`${what} (${ram ? "RAM" : "installed"}): DJI's UI, state untouched, no restart`, async () => {
      const r = armed();
      if (ram) assert.equal(tgd(r, "commit", stage(r, { version: "2.0.0", rescue: FAKE_RESCUE }), "--ram").ok, true);
      const before = files(r), trigger = triggerPresent(r);
      set(r);
      assert.equal(await exited(rehearse(r)), code);
      assert.equal(stockUi(r), true);
      assert.match(uiStarts(r)[0], RESCUE_UI);
      assert.equal(uiStarts(r).length, 1);
      assert.deepEqual(files(r), before);
      assert.equal(triggerPresent(r), trigger);
      assert.doesNotMatch(read(r, "data/tinkerglass/log/tinkerglass.log"), /rebooting the goggles/);
      assert.equal(leftovers(r.dir).length, 0);
    });
  }

  test("a version without the menu refuses before DJI's UI is touched", async () => {
    const r = armed({ rescue: undefined });
    assert.equal(await exited(rehearse(r)), 1);
    assert.equal(ctl(r), "");
  });
});

describe("rescue: the last working version", () => {
  const versions = (r: Root) => vendorEntries(r).filter((e) => e.startsWith("v"));
  async function installed(r: Root, version: string, settle = true) {
    const c = tgd(r, "commit", stage(r, { version, rescue: FAKE_RESCUE }));
    assert.equal(c.ok, true, c.error);
    if (settle) await withHealthy(r, () => { const s = tgd(r, "settle", String(c.dir), String(c.install_id), "arm"); assert.equal(s.ok, true, s.error); });
    return c;
  }

  test("a settled update keeps the proven version before it, never more than one, and the menu offers it", async () => {
    const r = makeRoot();
    const [a, b] = [await installed(r, "1.0.0"), await installed(r, "2.0.0")];
    assert.deepEqual(versions(r), [a.dir, b.dir].sort());
    const c = await installed(r, "3.0.0");
    assert.deepEqual(versions(r), [b.dir, c.dir].sort());
    setState(r, "attempts", "2\n");
    await choose(r, "v");
    assert.match(menuStarts(r)[0], new RegExp(`--previous ${String(b.dir).replaceAll(".", "\\.")}`));
    assert.equal(readlinkSync(join(r.dir, "vendor/tinkerglass/current")), b.dir);
    // the failing one was still held by the rescue session; the next install deletes it
    const d = await installed(r, "4.0.0");
    assert.deepEqual(versions(r), [b.dir, d.dir].sort(), "it is still a proven one");
  });

  test("a version nobody saw healthy is not kept", async () => {
    const r = makeRoot();
    await installed(r, "1.0.0", false);
    const b = await installed(r, "2.0.0");
    assert.deepEqual(versions(r), [b.dir]);
  });

  test("the same version installed again keeps it; finalize deletes it; a RAM try leaves it alone", async () => {
    const r = makeRoot();
    const a = await installed(r, "1.0.0"), b = await installed(r, "2.0.0");
    await installed(r, "2.0.0");
    assert.deepEqual(versions(r), [a.dir, b.dir].sort());
    const good = state(r, "last_good");
    assert.equal(tgd(r, "commit", stage(r, { version: "3.0.0", rescue: FAKE_RESCUE }), "--ram").ok, true);
    assert.equal(tgd(r, "finalize").ok, true);
    assert.equal(state(r, "last_good"), good);
    assert.equal(tgd(r, "leave-ram").ok, true);
    assert.deepEqual(versions(r), [a.dir, b.dir].sort());
    assert.equal(tgd(r, "finalize").ok, true);
    assert.deepEqual(versions(r), [b.dir]);
    setState(r, "attempts", "2\n");
    tgd(r, "arm"); setState(r, "attempts", "2\n");
    await choose(r, "d");
    assert.doesNotMatch(menuStarts(r)[0], /--previous|--earlier/, "not offered when it is gone");
  });

  test("it goes when a new version needs the room", async () => {
    const r = makeRoot(), pad = { rescue: FAKE_RESCUE, binaries: { menu: Buffer.alloc(200_000) } };
    const dirs: string[] = [];
    for (const version of ["1.0.0", "2.0.0"]) {
      const c = tgd(r, "commit", stage(r, { version, ...pad }));
      await withHealthy(r, () => assert.equal(tgd(r, "settle", String(c.dir), String(c.install_id), "arm").ok, true));
      dirs.push(String(c.dir));
    }
    assert.deepEqual(versions(r), dirs.sort());
    const small = withEnv(r, { TG_TEST_VENDOR_BYTES: String(4 * 1024 * 1024 + 500_000) });
    const c = tgd(small, "commit", stage(r, { version: "3.0.0", ...pad }));
    assert.equal(c.ok, true, c.error);
    assert.deepEqual(versions(r), [dirs[1], String(c.dir)].sort());
    assert.equal(c.previous, dirs[1]);
  });

  test("a damaged note keeps and offers nothing", async () => {
    for (const text of ["", "x", "v1 v2 v3\n", "../a ../b\n"]) {
      const r = makeRoot();
      await installed(r, "1.0.0");
      setState(r, "last_good", text);
      const b = await installed(r, "2.0.0");
      assert.deepEqual(versions(r), [b.dir], JSON.stringify(text));
    }
  });
});

describe("rescue: ready from the first start of an update", () => {
  test("the version before knew no rescue: the count is there before the new one is current", () => {
    const r = makeRoot();
    tgd(r, "commit", stage(r, { version: "0.5.0" }));
    tgd(r, "arm");
    rmSync(join(r.dir, STATE, "rescue_tries"));             // 0.5.0 has no such file
    tgd(r, "commit", stage(r, { version: "0.6.0", rescue: FAKE_RESCUE }));
    assert.equal(state(r, "rescue_tries"), "0", "the power may go now, before the host settles it");
  });

  test("an unanswered rescue stays counted over an update", () => {
    const r = armed();
    setState(r, "rescue_tries", "1\n");
    tgd(r, "commit", stage(r, { version: "0.6.0", rescue: FAKE_RESCUE }));
    assert.equal(state(r, "rescue_tries"), "1");
  });
});

describe("DJI's recorder was changed when the UI crashed for good", () => {
  const OWED = "data/tinkerglass/data/home/recorder.owed";
  function owed(boot: string, opts: Parameters<typeof stage>[1] = {}): Root {
    const r = withEnv(armed(opts), { TG_TEST_BOOT_ID: "this-boot" });
    mkdirSync(join(r.dir, "data/tinkerglass/data/home"), { recursive: true });
    put(r, OWED, `boot=${boot}\nnum=100\nden=1\nevery=1\n`);
    return r;
  }
  /** The UI crashes until tgd gives up; whether ours runs after that is up to the test. */
  async function crashed(r: Root) {
    put(r, "ui.mode", "crash");
    const c = session(r, "boot");
    await until(() => uiStarts(r).length >= 3);
    rmSync(join(r.dir, "ui.mode"));
    return c;
  }

  const plain = (r: Root) => ctl(r).split("\n").filter((l) => l === "ctl.start dji_glasses").length;
  const counts = (r: Root) => [state(r, "attempts"), state(r, "rescue_tries"), lastBoot(r)];

  test("DJI's UI comes at once, with the word over it, and stays; the counts are those of any failed start", async () => {
    const other = armed(), r = owed("this-boot");
    put(other, "ui.mode", "crash");
    await boot(other);
    const c = await crashed(r);
    await until(() => menuStarts(r).length > 0);
    assert.match(menuStarts(r)[0], /args=--why owed preload=$/);
    assert.equal(uiStarts(r).length, 4);
    assert.match(uiStarts(r)[3], RESCUE_UI);
    put(r, "menu.send", "d");
    await until(() => read(r, "menu.log").includes("stop"));
    await sleep(500);
    assert.deepEqual([uiStarts(r).length, plain(r), c.exitCode], [4, 0, null], "no second change of the UI");
    assert.deepEqual(counts(r), counts(other));
    tgd(r, "stop");
    await exited(c);
    assert.ok(stockUi(r));
    assert.deepEqual(counts(r), counts(other), "nor by its end");
  });

  for (const mode of ["crash", "mute", "hang", "die", "stuck"])
    test(`the word cannot be shown or does not go (${mode}): DJI's UI is not touched`, async () => {
      const r = withEnv(owed("this-boot"), { TG_TEST_WORD_MS: "800", TG_TEST_RESCUE_STALL_MS: "400" });
      put(r, "menu.mode", mode);
      const c = await crashed(r);
      await until(() => /it (was|could not be) said/.test(read(r, "data/tinkerglass/log/tinkerglass.log")));
      assert.deepEqual([uiStarts(r).length, plain(r), c.exitCode], [4, 0, null]);
      tgd(r, "stop");
      await exited(c);
      assert.ok(stockUi(r));
      killLeft(r);
    });

  test("a word nobody closes goes after its time", async () => {
    const r = withEnv(owed("this-boot"), { TG_TEST_WORD_MS: "800" });
    const c = await crashed(r);
    await until(() => read(r, "menu.log").includes("stop"));
    tgd(r, "stop");
    await exited(c);
  });

  for (const mode of ["crash", "silent", "held" /* it reports, but never draws */])
    test(`DJI's UI fails with core.display too (${mode}): the plain one`, async () => {
      const r = owed("this-boot");
      put(r, "ui.mode", "crash");
      const c = session(r, "boot");
      await until(() => uiStarts(r).length >= 3);
      put(r, "ui.mode", mode);
      await exited(c);
      assert.ok(stockUi(r));
      assert.equal(menuStarts(r).length, 0);
      assert.equal(state(r, "rescue_tries"), "0");
    });

  for (const [what, boot, opts] of [["owed by an earlier boot", "another", {}], ["without a rescue menu", "this-boot", { rescue: undefined }]] as const)
    test(`${what}: DJI's UI at once`, async () => {
      const r = owed(boot, opts);
      put(r, "ui.mode", "crash");
      await exited(session(r, "boot"));
      assert.equal(menuStarts(r).length, 0);
      assert.ok(stockUi(r));
      if (boot === "this-boot") assert.match(read(r, "data/tinkerglass/log/tinkerglass.log"), /DJI's recorder is still changed/);
    });
});
