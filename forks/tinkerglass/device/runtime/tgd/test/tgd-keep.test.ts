// Host tests for the version kept for rescue: only whole ones are offered and used, a deletion that is cut
// off leaves none in part, and it survives a RAM try, an update that does not fit and the tgd before this one.
// Fixtures in tgd.fixture.ts. Run: pnpm test (or tsx --test device/runtime/tgd/test/tgd-keep.test.ts)
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, readFileSync, readlinkSync, renameSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { FAKE_RESCUE } from "./hostbuild.ts";
import { TGD, makeRoot, type Root, stage, tgd, read, until, session, exited, vendorEntries, withEnv, withHealthy, describe, test } from "./tgd.fixture.ts";

const STATE = "data/tinkerglass/state";
const put = (r: Root, f: string, text: string) => writeFileSync(join(r.dir, STATE, f), text);
const current = (r: Root) => readlinkSync(join(r.dir, "vendor/tinkerglass/current"));
const versions = (r: Root) => vendorEntries(r).filter((e) => e.startsWith("v"));
const at = (r: Root, dir: string, f = "") => join(r.dir, "vendor/tinkerglass", dir, f);
const log = (r: Root) => read(r, "data/tinkerglass/log/tinkerglass.log");
const PAD = { rescue: FAKE_RESCUE, binaries: { menu: Buffer.alloc(200_000) } };
/** Room for two padded versions, not for three. */
const small = (r: Root, bytes = 500_000) => withEnv(r, { TG_TEST_VENDOR_BYTES: String(4 * 1024 * 1024 + bytes) });

function commit(r: Root, version: string, opts: Parameters<typeof stage>[1] = {}, ...args: string[]) {
  const c = tgd(r, "commit", stage(r, { version, rescue: FAKE_RESCUE, ...opts }), ...args);
  assert.equal(c.ok, true, c.error);
  return { dir: String(c.dir), id: String(c.install_id) };
}
const settle = (r: Root, c: { dir: string; id: string }) =>
  withHealthy(r, () => assert.equal(tgd(r, "settle", c.dir, c.id, "arm").ok, true));
async function installed(r: Root, version: string, opts: Parameters<typeof stage>[1] = {}) {
  const c = commit(r, version, opts);
  await settle(r, c);
  return c.dir;
}
/** The menu's arguments in a rescue. */
async function offered(r: Root) {
  tgd(r, "arm");
  put(r, "attempts", "2\n");
  const c = session(r, "boot");
  await until(() => read(r, "menu.log").includes("start"));
  tgd(r, "stop");
  await exited(c);
  return read(r, "menu.log").split("\n")[0];
}
/** A tgd command that is killed when it gets to `cut`. */
function cutOff(r: Root, cut: string, ...args: string[]) {
  const p = spawnSync(TGD, args, { env: { ...r.env, TG_TEST_CUT: cut }, timeout: 20000 });
  assert.equal(p.signal, "SIGKILL", `tgd ${args[0]} reached "${cut}"`);
}

describe("a version that is not whole", () => {
  const damage: [string, (dir: string) => void][] = [
    ["a file missing", (d) => rmSync(join(d, "mods/demo/demo.so"))],
    ["a file cut short", (d) => writeFileSync(join(d, "lib/loader.so"), "load")],
    ["other bytes, same size", (d) => writeFileSync(join(d, "lib/loader.so"), "LOADER")],
    ["a link instead of a file", (d) => { renameSync(join(d, "core/display.so"), join(d, "x")); symlinkSync("../x", join(d, "core/display.so")); }],
    ["a program that cannot run", (d) => chmodSync(join(d, "bin/tgd"), 0o644)],
  ];
  for (const [what, spoil] of damage) {
    test(`${what}: not offered, not switched to, and an install of it writes it anew`, async () => {
      const r = makeRoot();
      const a = await installed(r, "1.0.0"), b = await installed(r, "2.0.0");
      spoil(at(r, a));
      assert.doesNotMatch(await offered(r), /--previous|--earlier/);
      assert.match(log(r), new RegExp(`${a.replaceAll(".", "\\.")} is not whole`));
      const back = tgd(r, "rollback-from", b, a);
      assert.equal(back.ok, false);
      assert.equal(current(r), b);
      assert.equal(commit(r, "1.0.0").dir, a);
      assert.equal(current(r), a);
      assert.equal(readFileSync(at(r, a, "lib/loader.so"), "utf8"), "loader");
      assert.ok(existsSync(at(r, a, "mods/demo/demo.so")));
      assert.equal(tgd(r, "rollback-from", a, b).ok, true, "and the other one is still whole");
    });
  }

  test("the running version itself: installed again, it is whole again", async () => {
    const r = makeRoot();
    const a = await installed(r, "1.0.0");
    rmSync(at(r, a, "mods/demo/demo.so"));
    assert.equal(commit(r, "1.0.0").dir, a);
    assert.ok(existsSync(at(r, a, "mods/demo/demo.so")));
    assert.deepEqual(vendorEntries(r).filter((e) => e.startsWith(".")), []);
  });

  test("a power cut while the running version is replaced: current is a whole version all the time", async () => {
    const r = makeRoot();
    const a = await installed(r, "1.0.0");
    rmSync(at(r, a, "mods/demo/demo.so"));
    cutOff(r, "retired", "commit", stage(r, { version: "1.0.0", rescue: FAKE_RESCUE }));
    assert.equal(current(r), a);
    assert.ok(existsSync(at(r, a, "mods/demo/demo.so")));
    assert.equal(commit(r, "1.0.0").dir, a);
    assert.deepEqual(vendorEntries(r).filter((e) => e.startsWith(".")), []);
  });

  test("without an exchange of names it is written anew too", async () => {
    const r = makeRoot();
    const a = await installed(r, "1.0.0");
    rmSync(at(r, a, "mods/demo/demo.so"));
    assert.equal(commit(withEnv(r, { TG_TEST_FAIL: "exchange" }), "1.0.0").dir, a);
    assert.ok(existsSync(at(r, a, "mods/demo/demo.so")));
    assert.match(log(r), /no exchange of names/);
  });

  for (const fails of ["sync-names", "exchange,publish", "exchange,sync-names"]) {
    test(`replacing the running version fails (${fails}): the old one is back at its name`, async () => {
      const r = makeRoot();
      const a = await installed(r, "1.0.0");
      rmSync(at(r, a, "mods/demo/demo.so"));
      const res = tgd(withEnv(r, { TG_TEST_FAIL: fails }), "commit", stage(r, { version: "1.0.0", rescue: FAKE_RESCUE }));
      assert.equal(res.ok, false);
      assert.match(String(res.error), /write version/);
      assert.equal(current(r), a);
      assert.ok(existsSync(at(r, a, "bin/tgd")));
      assert.equal(existsSync(at(r, a, "mods/demo/demo.so")), false, "the old one, as it was");
      assert.deepEqual(vendorEntries(r).filter((e) => e.startsWith(".")), []);
      assert.equal(commit(r, "1.0.0").dir, a);
      assert.ok(existsSync(at(r, a, "mods/demo/demo.so")));
    });
  }

  for (const fails of ["sync-version", "sync-current"]) {
    test(`an update that is not surely on the disk is not switched to (${fails})`, async () => {
      const r = makeRoot();
      const a = await installed(r, "1.0.0");
      const res = tgd(withEnv(r, { TG_TEST_FAIL: fails }), "commit", stage(r, { version: "2.0.0", rescue: FAKE_RESCUE }));
      assert.equal(res.ok, false);
      assert.match(String(res.error), fails === "sync-version" ? /write version/ : /swap current/);
      assert.equal(current(r), a);
      commit(r, "2.0.0");
      assert.notEqual(current(r), a);
    });
  }

  test("going back needs the disk too: else the version stays", async () => {
    const r = makeRoot();
    await installed(r, "1.0.0");
    const b = commit(r, "2.0.0").dir;
    assert.equal(tgd(withEnv(r, { TG_TEST_FAIL: "sync-current" }), "rollback").ok, false);
    assert.equal(current(r), b);
  });

  test("a version that cannot lose its name for good keeps it, whole", async () => {
    const r = makeRoot();
    const a = await installed(r, "1.0.0"), b = await installed(r, "2.0.0");
    tgd(withEnv(r, { TG_TEST_FAIL: "sync-names" }), "finalize");
    assert.deepEqual(versions(r), [a, b].sort());
    assert.ok(existsSync(at(r, a, "lib/loader.so")));
  });

  test("a deletion cut off by a power loss leaves no version in part", async () => {
    const r = makeRoot();
    const a = await installed(r, "1.0.0"), b = await installed(r, "2.0.0");
    cutOff(r, "retired", "finalize");
    assert.deepEqual(versions(r), [b], "it lost its name before the first file went");
    assert.ok(vendorEntries(r).some((e) => e.startsWith(".retired-") && e.endsWith(a)));
    assert.equal(tgd(r, "finalize").ok, true);
    assert.deepEqual(vendorEntries(r).filter((e) => e.startsWith(".")), []);
  });
});

describe("what is known of the version before", () => {
  test("after a RAM try it still counts: kept as before, and its room is found", async () => {
    const r = makeRoot();
    await installed(r, "1.0.0", PAD);
    const b = await installed(r, "2.0.0", PAD);
    commit(r, "9.0.0", {}, "--ram");
    assert.equal(tgd(r, "leave-ram").ok, true);
    const c = commit(small(r), "3.0.0", PAD);
    assert.deepEqual(versions(r), [b, c.dir].sort());
    await settle(r, c);
    assert.deepEqual(versions(r), [b, c.dir].sort(), "the proven one before it");
    assert.match(await offered(r), new RegExp(`--previous ${b.replaceAll(".", "\\.")}`));
  });

  test("an update that cannot fit deletes nothing", async () => {
    const r = makeRoot();
    const a = await installed(r, "1.0.0", PAD), b = await installed(r, "2.0.0", PAD);
    const c = tgd(small(r), "commit", stage(r, { version: "3.0.0", rescue: FAKE_RESCUE, binaries: { menu: Buffer.alloc(400_000) } }));
    assert.match(String(c.error), /not enough space/);
    assert.deepEqual(versions(r), [a, b].sort());
    assert.match(await offered(r), /--previous/);
  });

  for (const ram of [false, true]) {
    test(`the first update over a tgd without the note keeps what that one settled${ram ? ", also after its RAM try" : ""}`, async () => {
      const r = makeRoot();
      const a = await installed(r, "1.0.0");
      if (ram) { commit(r, "9.0.0", {}, "--ram"); tgd(r, "leave-ram"); }
      rmSync(join(r.dir, STATE, "last_good"));
      const b = await installed(r, "2.0.0");
      assert.deepEqual(versions(r), [a, b].sort());
      assert.match(await offered(r), /--previous/);
    });
  }

  test("a first install that never settled is not kept, also not after a RAM try", async () => {
    const r = makeRoot();
    commit(r, "1.0.0");
    commit(r, "9.0.0", {}, "--ram");
    tgd(r, "leave-ram");
    const b = await installed(r, "2.0.0");
    assert.deepEqual(versions(r), [b]);
  });

  test("after a downgrade to a tgd that does not write the note, and back", async () => {
    const r = makeRoot();
    await installed(r, "1.0.0");
    await installed(r, "2.0.0");
    const note = read(r, `${STATE}/last_good`);
    const c = await installed(r, "3.0.0");
    put(r, "last_good", note);
    const d = await installed(r, "4.0.0");
    assert.deepEqual(versions(r), [c, d].sort(), "its receipt says that 3.0.0 was settled");
  });

  for (const cut of ["settle-noted", "settle-receipt"]) {
    test(`power loss at ${cut}: the next finish keeps the same version`, async () => {
      const r = makeRoot();
      const a = await installed(r, "1.0.0"), c = commit(r, "2.0.0");
      await withHealthy(r, () => cutOff(r, cut, "settle", c.dir, c.id, "arm"));
      assert.deepEqual(versions(r), [a, c.dir].sort());
      await settle(r, c);
      assert.deepEqual(versions(r), [a, c.dir].sort());
      assert.match(await offered(r), /--previous/);
    });
  }

  test("until an update has proven itself, the version before is not called the last working one", async () => {
    const r = makeRoot();
    const a = await installed(r, "1.0.0");
    commit(r, "2.0.0");
    assert.match(await offered(r), new RegExp(`--earlier ${a.replaceAll(".", "\\.")}`));
  });
});
