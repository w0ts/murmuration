// Host tests for the shorter wait before DJI's UI is stopped at power-on (start_settle, faststart.h).
// Run: pnpm test (or tsx --test device/runtime/tgd/test/tgd-faststart.test.ts)
import assert from "node:assert/strict";
import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { makeRoot, type Root, tgd, read, ctl, until, session, exited, installArmed, sleep, describe, test } from "./tgd.fixture.ts";

const NOTE = "data/tinkerglass/state/start_settle";
const log = (r: Root) => read(r, "data/tinkerglass/log/tinkerglass.log");
const settings = (r: Root, text: string) => {
  mkdirSync(join(r.dir, "data/tinkerglass/config"), { recursive: true });
  writeFileSync(join(r.dir, "data/tinkerglass/config/home.conf"), text);
};
const note = (r: Root, text: string) => writeFileSync(join(r.dir, NOTE), text);

/** DJI's UI is `age` ms old; 15 s is the usual wait. */
function root(text: string, age = 14900): Root {
  const r = makeRoot();
  installArmed(r);
  r.env.TG_TEST_SETTLE_MS = "15000";
  r.env.TG_TEST_STOCK_AGE_MS = String(age);
  settings(r, text);
  return r;
}
/** Up to the start of our UI, then a stop in order. The tests' UI would have to be 15 s old for it, so SIGTERM ends it. */
async function boot(r: Root, seen: () => boolean = () => ctl(r).includes("ctl.stop dji_glasses")) {
  const c = session(r, "boot");
  await until(seen);
  return c;
}
async function end(c: Awaited<ReturnType<typeof boot>>) { c.kill("SIGTERM"); await exited(c); }

describe("a shorter wait for DJI's UI at power-on", () => {
  test("without the setting it is 15 s, and nothing is noted", async () => {
    const r = root("");
    await end(await boot(r));
    assert.match(log(r), /waiting 100 ms before stopping it/);
    assert.equal(existsSync(join(r.dir, NOTE)), false);
  });

  test("13 s, never less, never more than usual", async () => {
    for (const [value, waits] of [["13", 100], ["14", 1100], ["3", 100]] as const) {
      const r = root(`start_settle=${value}\n`, 12900);
      await end(await boot(r));
      assert.match(log(r), new RegExp(`waiting ${waits} ms before stopping it`), value);
      assert.equal(read(r, NOTE).trim(), "1", "noted before the stop, and it has not lasted yet");
    }
    for (const value of ["15", "40", "x", "-1", "13x", "0"]) {
      const r = root(`start_settle=${value}\n`);
      await end(await boot(r));
      assert.match(log(r), /waiting 100 ms before stopping it/, value);
      assert.equal(existsSync(join(r.dir, NOTE)), false, value);
    }
  });

  test("under 15 s only when DJI's UI is ready", async () => {
    for (const ready of [true, false]) {
      const r = root("start_settle=13\n", 13500);
      if (!ready) writeFileSync(join(r.dir, "ui_not_ready"), "");
      const c = await boot(r, () => (ready ? ctl(r).includes("ctl.stop dji_glasses") : /starting dji_glasses/.test(log(r))));
      if (ready) assert.match(log(r), /the stock UI is ready, 13500 ms old/);
      else {
        await sleep(2000);
        assert.equal(ctl(r).includes("ctl.stop dji_glasses"), false);
        writeFileSync(join(r.dir, "stock_age"), "15000\n");
        await until(() => ctl(r).includes("ctl.stop dji_glasses"));
      }
      await end(c);
    }
  });

  test("the shorter look for Back: only with start_settle in use; without a rescue menu Back until the stop keeps DJI's UI", async () => {
    for (const [text, attempts, short] of [["start_keys=1\nstart_settle=13\n", "0", true], ["start_keys=1\n", "0", false], ["start_keys=1\nstart_settle=13\n", "1", false]] as const) {
      const r = root(text, 14000);
      r.env.TG_TEST_BYPASS_MS = "3000";
      writeFileSync(join(r.dir, "data/tinkerglass/state/attempts"), `${attempts}\n`);
      await end(await boot(r, () => /starting dji_glasses/.test(log(r))));
      assert.equal(/looking for Back for 1000 ms/.test(log(r)), short, `${text}, ${attempts}`);
    }
    // it lasts at least 3 s, as the usual one, also when DJI's UI is old enough
    const o = root("start_keys=1\nstart_settle=13\n", 20000);
    o.env.TG_TEST_BYPASS_MS = "3000";
    const from = Date.now();
    const d = await boot(o);
    assert.ok(Date.now() - from >= 3000);
    await end(d);
    // no device to look at beside the start: the usual look
    const none = root("start_keys=1\nstart_settle=13\n", 14000);
    none.env.TG_TEST_BYPASS_MS = "3000";
    writeFileSync(join(none.dir, "no_keys"), "");
    await end(await boot(none));
    assert.match(log(none), /the usual look for Back/);
    assert.doesNotMatch(log(none), /beside the rest/);
    const r = root("start_keys=1\nstart_settle=13\n", 12000);
    r.env.TG_TEST_BYPASS_MS = "3000";
    const c = await boot(r, () => /waiting 1000 ms before stopping it/.test(log(r)));
    writeFileSync(join(r.dir, "key_late"), "");
    await exited(c);
    assert.equal(ctl(r).includes("ctl.stop dji_glasses"), false);
    assert.equal(read(r, "data/tinkerglass/state/attempts").trim(), "0");
    assert.match(read(r, "data/tinkerglass/state/last_boot"), /bypassed: BACK/);
  });

  test("Back held from power-on: nothing waits for it, and it is seen all the same", async () => {
    const fast = "start_keys=1\nstart_settle=13\nstart_held=1\n";
    const took = async (text: string, change: (r: Root) => void = () => {}) => {
      const r = root(text, 20000);
      r.env.TG_TEST_BYPASS_MS = "3000";
      change(r);
      const from = Date.now();
      const c = await boot(r);
      const ms = Date.now() - from;
      await end(c);
      return ms;
    };
    const free = await took(fast);
    assert.ok(free < 2000, `${free} ms`);
    // the keys cannot be read, start_held stands alone, or the last start failed: the whole look
    assert.ok(await took(fast, (r) => writeFileSync(join(r.dir, "keys_unreadable"), "")) >= 3000);
    const alone = root("start_held=1\n", 20000);
    await end(await boot(alone));
    assert.doesNotMatch(log(alone), /beside the rest/);
    const failed = root(fast, 20000);
    writeFileSync(join(failed.dir, "data/tinkerglass/state/attempts"), "1\n");
    await end(await boot(failed));
    assert.doesNotMatch(log(failed), /beside the rest/);
    // held: DJI's UI is never stopped (no rescue menu in this version)
    const r = root(fast, 20000);
    r.env.TG_TEST_BYPASS_MS = "3000";
    writeFileSync(join(r.dir, "key_late"), "");
    await exited(session(r, "boot"));
    assert.equal(ctl(r).includes("ctl.stop dji_glasses"), false);
    assert.match(read(r, "data/tinkerglass/state/last_boot"), /bypassed: BACK/);
  });

  test("start_settle=ready: as soon as DJI's UI is ready, never under 10 s, noted like the others", async () => {
    const r = root("start_settle=ready\n", 9900);
    await end(await boot(r));
    assert.match(log(r), /waiting 100 ms before stopping it/);
    assert.match(log(r), /the stock UI is ready/);
    assert.equal(read(r, NOTE).trim(), "1");
    const not = root("start_settle=ready\n", 11000);
    writeFileSync(join(not.dir, "ui_not_ready"), "");
    const c = await boot(not, () => /starting dji_glasses/.test(log(not)));
    await sleep(2000);
    assert.equal(ctl(not).includes("ctl.stop dji_glasses"), false);
    await end(c);
  });

  test("the note goes when the start has lasted", async () => {
    const r = root("start_settle=13\n", 13500);
    r.env.TG_TEST_LASTED_MS = "1500";
    note(r, "2\n");
    const c = await boot(r, () => ctl(r).includes("ctl.stop dji_glasses") && !existsSync(join(r.dir, NOTE)));
    assert.match(log(r), /boot: healthy/);
    await end(c);
  });

  test("after three starts that did not last: 15 s again, until the setting was out once", async () => {
    const r = root("start_settle=13\n");
    note(r, "3\n");
    await end(await boot(r));
    assert.match(log(r), /start_settle is not used: 3 starts with it did not last/);
    assert.match(log(r), /waiting 100 ms before stopping it/);
    assert.equal(read(r, NOTE).trim(), "3");
    writeFileSync(join(r.dir, "data/tinkerglass/state/attempts"), "0\n");
    settings(r, "");
    await end(await boot(r, () => !existsSync(join(r.dir, NOTE)) && ctl(r).split("ctl.stop dji_glasses").length > 2));
  });

  test("after a failed start it is 15 s, and the count of failed starts is as without the setting", async () => {
    const r = root("start_settle=13\n");
    writeFileSync(join(r.dir, "data/tinkerglass/state/attempts"), "1\n");
    await end(await boot(r));
    assert.match(log(r), /waiting 100 ms before stopping it/);
    assert.equal(existsSync(join(r.dir, NOTE)), false);
    assert.equal(read(r, "data/tinkerglass/state/attempts").trim(), "2");
  });

  test("a start from a computer never uses it; one that is stopped while it waits is not noted", async () => {
    const r = root("start_settle=13\n");
    const c = session(r, "start");
    await until(() => ctl(r).includes("ctl.stop dji_glasses"));
    await end(c);
    assert.equal(existsSync(join(r.dir, NOTE)), false);
    const q = root("start_settle=13\n", 3000);
    const b = await boot(q, () => /waiting 10000 ms/.test(log(q)));
    assert.equal(tgd(q, "stop").ok, true);
    assert.equal(await exited(b), 0);
    assert.doesNotMatch(ctl(q), /ctl\.stop dji_glasses/);
    assert.equal(existsSync(join(q.dir, NOTE)), false);
    rmSync(join(q.dir, "stock_age"), { force: true });
  });
});
