// Host tests for tgd: RAM tries, the directory tree and the hub. Fixtures in tgd.fixture.ts.
// Run: pnpm test (or tsx --test device/runtime/tgd/test/tgd-ram.test.ts)
import assert from "node:assert/strict";
import { chmodSync, chownSync, closeSync, existsSync, mkdirSync, openSync, readFileSync, readlinkSync, rmSync, statSync, symlinkSync, writeFileSync, writeSync } from "node:fs";
import { join } from "node:path";
import { device } from "../../../../host/core/src/contract.ts";
import { FAKE_HUB, FAKE_LINK } from "./hostbuild.ts";
import { makeRoot, withEnv, type Root, type StageFile, stage, tgd, healthyNow, read, ctl, vendorRo, sleep, until, session, exited, remounts, describe, test } from "./tgd.fixture.ts";

/** TG_OOM_SWITCH in device/sdk/tg_oom.h */
const OOM_SWITCH = "data/tinkerglass/config/memory_order";
const tmpfs = (r: Root) => existsSync(join(r.dir, "mounts/vendor/tinkerglass.tmpfs"));

describe("ram", () => {
  test("--ram mounts the tmpfs itself; with the mount point present /vendor is never remounted", () => {
    const r = makeRoot();
    mkdirSync(join(r.dir, "vendor/tinkerglass"));
    const res = tgd(r, "commit", stage(r), "--ram");
    assert.equal(res.ok, true, JSON.stringify(res));
    assert.equal(res.ram, true);
    assert.ok(tmpfs(r), "tmpfs mounted");
    assert.equal(remounts(r), "", "no remount happened");
    assert.ok(!existsSync(join(r.dir, "vendor/tinkerglass/boot.rc")), "a RAM install leaves no boot rc");
    assert.equal(tgd(r, "status").ram, true);
  });

  test("a fresh unit gets the empty mount point once, then /vendor is read-only again", () => {
    const r = makeRoot();
    assert.equal(tgd(r, "commit", stage(r), "--ram").ok, true);
    assert.equal(remounts(r), "/vendor rw\n/vendor ro\n");
    assert.ok(vendorRo(r));
    assert.equal(tgd(r, "commit", stage(r, { version: "0.2.0" }), "--ram").ok, true);
    assert.equal(remounts(r), "/vendor rw\n/vendor ro\n", "second RAM install: no remount");
  });

  test("a real install after a RAM try leaves the RAM install first", () => {
    const r = makeRoot();
    tgd(r, "commit", stage(r, { version: "0.1.0" }), "--ram");
    const res = tgd(r, "commit", stage(r, { version: "0.2.0" }));
    assert.equal(res.ok, true, JSON.stringify(res));
    assert.equal(res.ram, false);
    assert.equal(res.previous, null, "the RAM version is not a previous version on /vendor");
    assert.ok(!tmpfs(r));
    assert.match(readlinkSync(join(r.dir, "vendor/tinkerglass/current")), /^v0\.2\.0-/);
    assert.ok(vendorRo(r));
  });

  test("a real install short of space during a RAM try is refused; the try keeps running", () => {
    const r = withEnv(makeRoot(), { TG_TEST_VENDOR_BYTES: String(4 * 1024 * 1024 + 300_000) }), pad = { binaries: { menu: Buffer.alloc(200_000) } };
    assert.equal(tgd(r, "commit", stage(r, { version: "0.1.0", ...pad })).ok, true);
    const b = tgd(r, "commit", stage(r, { version: "0.2.0" }), "--ram").dir;
    const before = remounts(r);
    const res = tgd(r, "commit", stage(r, { version: "0.3.0", ...pad }));
    assert.match(String(res.error), /end the RAM try first/);
    assert.ok(tmpfs(r));
    assert.equal(readlinkSync(join(r.dir, "vendor/tinkerglass/current")), b);
    assert.equal(remounts(r), before, "/vendor untouched");
  });

  test("leave-ram ends a RAM try at once, without touching /vendor; nothing to leave is fine", () => {
    const r = makeRoot();
    const a = tgd(r, "commit", stage(r, { version: "0.1.0" })).dir;
    tgd(r, "commit", stage(r, { version: "0.2.0" }), "--ram");
    assert.equal(tgd(r, "arm").ok, false, "a RAM try can't arm");
    const before = remounts(r);
    const res = tgd(r, "leave-ram");
    assert.equal(res.ok, true, JSON.stringify(res));
    assert.equal(res.ram, true);
    assert.ok(!tmpfs(r));
    assert.equal(readlinkSync(join(r.dir, "vendor/tinkerglass/current")), a, "the install below is current again");
    assert.equal((tgd(r, "status") as unknown as { ram: boolean }).ram, false);
    assert.equal(tgd(r, "leave-ram").ram, false);
    assert.equal(remounts(r), before, "/vendor never remounted");
    assert.ok(vendorRo(r));
  });

  test("leave-ram exits 3 when init does not bring the stock UI back", () => {
    const r = withEnv(makeRoot(), { TG_TEST_STOCK_WAIT_MS: "100" });
    tgd(r, "commit", stage(r, { version: "0.1.0" }));
    tgd(r, "commit", stage(r, { version: "0.2.0" }), "--ram");
    // a directory where init.svc.dji_glasses belongs: init never reports the service running
    rmSync(join(r.dir, "props/init.svc.dji_glasses"));
    mkdirSync(join(r.dir, "props/init.svc.dji_glasses"));
    try {
      const res = tgd(r, "leave-ram");
      assert.equal(res.ok, false);
      assert.equal(res.code, 3, JSON.stringify(res));
      assert.match(String(res.error), /RAM try ended, but the stock UI does not run/);
      assert.ok(!tmpfs(r), "the RAM try did end");
      assert.ok(vendorRo(r));
      assert.equal(tgd(r, "status").ram, false);
    } finally {
      // the afterEach stops the root with the default wait: restore a prop init can report
      rmSync(join(r.dir, "props/init.svc.dji_glasses"), { recursive: true });
      writeFileSync(join(r.dir, "props/init.svc.dji_glasses"), "running\n");
    }
  });

  test("uninstall of a RAM try unmounts it and uninstalls the real install below", () => {
    const r = makeRoot();
    tgd(r, "commit", stage(r, { version: "0.1.0" }));
    tgd(r, "commit", stage(r, { version: "0.2.0" }), "--ram");
    assert.match(readlinkSync(join(r.dir, "vendor/tinkerglass/current")), /^v0\.2\.0-/);
    const res = tgd(r, "uninstall");
    assert.equal(res.ok, true, JSON.stringify(res));
    assert.equal(res.ram, true);
    assert.ok(!tmpfs(r));
    assert.ok(!existsSync(join(r.dir, "vendor/tinkerglass")));
    assert.ok(vendorRo(r));
  });

  test("uninstall with nothing on /vendor does not remount it", () => {
    const r = makeRoot();
    tgd(r, "commit", stage(r), "--ram");
    const before = remounts(r);
    rmSync(join(r.dir, "vendor/tinkerglass"), { recursive: true });   // like a reboot without the mount point
    rmSync(join(r.dir, "mounts/vendor/tinkerglass.under"), { recursive: true });
    mkdirSync(join(r.dir, "data/tinkerglass/state"), { recursive: true });
    assert.equal(tgd(r, "uninstall").ok, true);
    assert.equal(remounts(r), before);
  });
});

describe("tree", () => {
  const mode = (r: Root, p: string) => (statSync(join(r.dir, p)).mode & 0o7777).toString(8);

  test("commit creates every data dir with the contract mode, also over dirs a umask-000 shell made", () => {
    const r = makeRoot();
    mkdirSync(join(r.dir, "data/tinkerglass/log"), { recursive: true, mode: 0o777 });
    chmodSync(join(r.dir, "data/tinkerglass"), 0o777);
    chmodSync(join(r.dir, "data/tinkerglass/log"), 0o777);
    assert.equal(tgd(r, "commit", stage(r)).ok, true);
    for (const d of ["", "/config", "/data", "/state", "/log", "/run", "/run/demo", "/data/demo", "/run/display"])
      assert.equal(mode(r, `data/tinkerglass${d}`), "771", d || "data_root");
    const cur = readlinkSync(join(r.dir, "vendor/tinkerglass/current"));
    for (const d of ["vendor/tinkerglass", `vendor/tinkerglass/${cur}`, `vendor/tinkerglass/${cur}/mods/demo`])
      assert.equal(mode(r, d), "755", d);
    assert.equal(tgd(r, "status").tree, null);
  });

  test("a session start repairs a deleted dir; status reports problems without fixing them", async () => {
    const r = makeRoot();
    tgd(r, "commit", stage(r));
    rmSync(join(r.dir, "data/tinkerglass/log"), { recursive: true });
    chmodSync(join(r.dir, "data/tinkerglass/config"), 0o777);
    assert.match(String(tgd(r, "status").tree), /log missing/);
    assert.ok(!existsSync(join(r.dir, "data/tinkerglass/log")), "status changes nothing");
    const res = tgd(r, "start", "--detach");
    assert.equal(res.ok, true, JSON.stringify(res));
    await until(() => existsSync(join(r.dir, "data/tinkerglass/log")));
    assert.equal(mode(r, "data/tinkerglass/config"), "771");
    tgd(r, "stop");
  });

  test("a symlink where a dir belongs is refused, not followed", () => {
    const r = makeRoot();
    tgd(r, "commit", stage(r));
    rmSync(join(r.dir, "data/tinkerglass/log"), { recursive: true });
    mkdirSync(join(r.dir, "elsewhere"));
    symlinkSync(join(r.dir, "elsewhere"), join(r.dir, "data/tinkerglass/log"));
    const res = tgd(r, "start");
    assert.equal(res.ok, false);
    assert.match(String(res.error), /not a directory \(symlink\)/);
    assert.equal(read(r, "ui.log"), "", "no session");
  });

  test("the temp folder: only root may write there; its contents are left alone", async () => {
    const r = makeRoot(), tmp = join(r.dir, "data/tinkerglass/tmp");
    mkdirSync(tmp, { recursive: true });
    chmodSync(tmp, 0o777);                       // as a umask-000 shell leaves it
    assert.equal(tgd(r, "commit", stage(r)).ok, true);
    assert.equal(mode(r, "data/tinkerglass/tmp"), "755");
    writeFileSync(join(tmp, "keep"), "x");
    chmodSync(join(tmp, "keep"), 0o600);
    chmodSync(tmp, 0o777);
    assert.match(String(tgd(r, "status").tree), /tmp has mode 777, not 755/);
    assert.equal(mode(r, "data/tinkerglass/tmp"), "777", "status changes nothing");
    const res = tgd(r, "start", "--detach");
    assert.equal(res.ok, true, JSON.stringify(res));
    await until(() => mode(r, "data/tinkerglass/tmp") === "755");
    assert.equal(mode(r, "data/tinkerglass/tmp/keep"), "600");
    assert.equal(tgd(r, "status").tree, null);
    rmSync(tmp, { recursive: true });
    assert.equal(tgd(r, "status").tree, null, "missing: made when it is needed");
    tgd(r, "stop");
  });

  test("the temp folder of another owner is reported; when it cannot be given to root, the session starts all the same", async () => {
    const r = makeRoot(), tmp = join(r.dir, "data/tinkerglass/tmp");
    tgd(r, "commit", stage(r));
    const other = withEnv(r, { TG_TEST_TMP_OWNER: "12345" });
    const cannot = process.getuid!() !== 0;       // root can give it away
    assert.match(String(tgd(other, "status").tree), new RegExp(`tmp belongs to user ${statSync(tmp).uid}, not 12345`));
    const res = tgd(other, "start", "--detach");
    assert.equal(res.ok, true, JSON.stringify(res));
    await until(() => read(r, "ui.log").includes("start"));
    if (cannot) assert.match(read(r, "data/tinkerglass/log/tinkerglass.log"), /chown .*tmp: Operation not permitted/);
    tgd(r, "stop");
  });

  test("the temp folder is taken back from system while a file in it is being written; the file stays as it is", { skip: process.getuid!() !== 0 && "only root can give a folder away" }, () => {
    const r = makeRoot(), tmp = join(r.dir, "data/tinkerglass/tmp");
    tgd(r, "commit", stage(r));
    mkdirSync(join(tmp, "host-1"));
    const file = join(tmp, "host-1/part"), fd = openSync(file, "w", 0o600);
    writeSync(fd, "one ");
    for (const p of [tmp, join(tmp, "host-1"), file]) chownSync(p, 1000, 1000);
    chmodSync(tmp, 0o771);
    assert.match(String(tgd(r, "status").tree), /tmp (belongs to user 1000, not 0|has mode 771)/);
    assert.equal(statSync(tmp).uid, 1000, "status changes nothing");
    assert.equal(tgd(r, "commit", stage(r, { version: "0.2.0" })).ok, true);
    writeSync(fd, "two");
    closeSync(fd);
    const s = statSync(tmp), f = statSync(file);
    assert.deepEqual([s.uid, s.gid, s.mode & 0o7777, f.uid, f.mode & 0o7777], [0, 0, 0o755, 1000, 0o600]);
    assert.equal(readFileSync(file, "utf8"), "one two");
    assert.equal(tgd(r, "status").tree, null);
  });

  test("something else where the temp folder belongs is reported, not followed, and the session starts", async () => {
    const r = makeRoot(), tmp = join(r.dir, "data/tinkerglass/tmp");
    tgd(r, "commit", stage(r));
    rmSync(tmp, { recursive: true, force: true });
    mkdirSync(join(r.dir, "elsewhere"));
    chmodSync(join(r.dir, "elsewhere"), 0o777);
    symlinkSync(join(r.dir, "elsewhere"), tmp);
    const res = tgd(r, "start", "--detach");
    assert.equal(res.ok, true, JSON.stringify(res));
    await until(() => read(r, "ui.log").includes("start"));
    assert.match(String(tgd(r, "status").tree), /tmp is not a directory \(symlink\)/);
    assert.equal(mode(r, "elsewhere"), "777");
    tgd(r, "stop");
  });

  test("boot does not touch the tree when not armed", async () => {
    const r = makeRoot();
    tgd(r, "commit", stage(r));
    rmSync(join(r.dir, "data/tinkerglass/log"), { recursive: true });
    assert.equal(await exited(session(r, "boot")), 0);
    assert.ok(!existsSync(join(r.dir, "data/tinkerglass/log")));
  });
});

describe("hub", () => {
  const hubLog = (r: Root) => read(r, "hub.log").split("\n").filter(Boolean);
  const hubStarts = (r: Root) => hubLog(r).filter((l) => l.startsWith("start"));
  const pidOf = (line: string) => Number(line.match(/pid=(\d+)/)![1]);
  const alive = (pid: number) => { try { process.kill(pid, 0); return true; } catch { return false; } };
  const tgLog = (r: Root) => read(r, "data/tinkerglass/log/tinkerglass.log");

  test("starts with the session, after the UI, and stops with it", async () => {
    const r = makeRoot();
    assert.equal(tgd(r, "commit", stage(r, { hub: FAKE_HUB })).ok, true);
    assert.ok(existsSync(join(r.dir, "data/tinkerglass/run/hub")), "its run dir comes from the index");
    const c = session(r, "start");
    await until(() => hubStarts(r).length === 1);
    assert.match(read(r, "ui.log"), /^start /);
    const log = tgLog(r);
    assert.ok(log.indexOf("starting dji_glasses") < log.indexOf("hub started"), "the UI first");
    const pid = pidOf(hubStarts(r)[0]);
    assert.equal(tgd(r, "stop").ok, true);
    assert.equal(await exited(c), 0);
    assert.ok(hubLog(r).includes(`stop pid=${pid}`), "SIGTERM, an orderly stop");
    assert.ok(!alive(pid));
    assert.match(tgLog(r), /hub stopped/);
    assert.ok(!hubLog(r).some((l) => l.startsWith("stopper")), "no stopper without the IMU marker");
  });

  test("a hub that dies is restarted; the UI and the crash record are untouched", async () => {
    const r = makeRoot();
    tgd(r, "commit", stage(r, { hub: FAKE_HUB }));
    const c = session(r, "start");
    try {
      await until(() => hubStarts(r).length === 1);
      process.kill(pidOf(hubStarts(r)[0]), "SIGKILL");
      await until(() => hubStarts(r).length === 2);
      assert.match(tgLog(r), /hub killed by signal 9 after \d+ ms; restarting in 100 ms/);
      assert.equal(read(r, "ui.log").split("\n").filter((l) => l.startsWith("start")).length, 1, "one UI start");
      assert.equal(read(r, "data/tinkerglass/state/last_crash"), "");
    } finally {
      tgd(r, "stop");
      await exited(c);
    }
  });

  test("a hub that keeps crashing backs off and changes nothing for health or boot start", async () => {
    const r = makeRoot();
    assert.equal(tgd(r, "commit", stage(r, { hub: FAKE_HUB })).ok, true);
    assert.equal(tgd(r, "arm").ok, true);
    writeFileSync(join(r.dir, "hub.mode"), "crash");
    const c = session(r, "boot");
    try {
      await until(() => read(r, "data/tinkerglass/state/last_boot").includes("ok"));
      assert.equal(read(r, "data/tinkerglass/state/attempts").trim(), "0", "the boot counts as good");
      await sleep(600);
      const n = hubStarts(r).length;
      assert.ok(n >= 3 && n <= 7, `${n} starts in ~2.5 s with 100, 200, 400, 800 ms between them`);
      assert.match(tgLog(r), /restarting in 800 ms/);
      assert.equal(read(r, "data/tinkerglass/state/last_crash"), "");
    } finally {
      tgd(r, "stop");
      await exited(c);
    }
  });

  test("a hub that ignores SIGTERM is killed, and a left IMU marker makes tgd run its stopper", async () => {
    const r = makeRoot();
    tgd(r, "commit", stage(r, { hub: FAKE_HUB }));
    writeFileSync(join(r.dir, "hub.mode"), "stubborn");
    r.env.TG_TEST_HUB_STOP_MS = "300";
    const c = session(r, "start");
    await until(() => hubStarts(r).length === 1);
    await until(() => existsSync(join(r.dir, "data/tinkerglass/run/hub/imu_on")));
    const pid = pidOf(hubStarts(r)[0]);
    assert.equal(tgd(r, "stop").ok, true);
    assert.equal(await exited(c), 0);
    assert.ok(!alive(pid), "killed");
    assert.match(tgLog(r), /hub did not stop in 300 ms, killed/);
    assert.ok(hubLog(r).includes("stopper -Z"), "the stopper ran");
    assert.ok(!existsSync(join(r.dir, "data/tinkerglass/run/hub/imu_on")));
    assert.match(ctl(r), /ctl\.start dji_glasses\n$/, "the stock UI is back");
  });

  test("the link starts with the session (with the version dir), is no menu app, and stops with it", async () => {
    const r = makeRoot();
    assert.equal(tgd(r, "commit", stage(r, { hub: FAKE_HUB, link: FAKE_LINK })).ok, true);
    const linkLog = () => read(r, "link.log").split("\n").filter(Boolean);
    const c = session(r, "start");
    await until(() => linkLog().length === 1 && hubStarts(r).length === 1);
    const [start] = linkLog();
    assert.match(start, /^start pid=\d+ dir=\/.*\/vendor\/tinkerglass\/v[^/]+$/, "the resolved version dir");
    const pid = pidOf(start);
    process.kill(pid, "SIGKILL");
    await until(() => linkLog().filter((l) => l.startsWith("start")).length === 2);
    assert.match(tgLog(r), /link killed by signal 9 after \d+ ms; restarting in 100 ms/);
    const pid2 = pidOf(linkLog().filter((l) => l.startsWith("start"))[1]);
    assert.equal(tgd(r, "stop").ok, true);
    assert.equal(await exited(c), 0);
    assert.ok(linkLog().includes(`stop pid=${pid2}`), "SIGTERM, an orderly stop");
    assert.doesNotMatch(tgLog(r), /stopping tinkerglass_link/, "not stopped as a menu app");
    assert.match(tgLog(r), /link stopped/);
  });

  test("the core starts after the UI, stops its services itself and before the apps, and comes back after a crash", async () => {
    const r = makeRoot();
    const services = join(r.dir, "services.pid");
    const core = `#!/bin/sh
echo "start pid=$$ args=$#" >> ${r.dir}/core.log
"$(dirname "$0")/tinkerglass_plugins" 3600 &
echo $! > ${services}
trap 'kill -0 $! && echo "stop, its service still runs" >> ${r.dir}/core.log; kill $!; exit 0' TERM
wait
`;
    const extra: StageFile[] = [
      { path: device.files.core, data: core, mode: "0755", label: "exec" },
      { path: device.files.core_plugins, data: "", mode: "0755", label: "exec" },
    ];
    const files: StageFile[] = [
      { path: "bin/tgd", data: "tgd-binary", mode: "0755", label: "exec" },
      { path: "lib/loader.so", data: "loader", label: "lib" },
      { path: "core/display.so", data: "display", label: "lib" },
      { path: "mods/demo/demo.so", data: "demo", label: "lib" },
      { path: "boot.rc", data: "service tinkerglass_boot /x\n", label: "file" },
      { path: "menu", data: "", label: "file" }, ...extra,
    ];
    const c = tgd(r, "commit", stage(r, { files, binaries: { [device.files.core_plugins]: readFileSync("/bin/sleep") } }));
    assert.equal(c.ok, true, c.error);
    const log = () => read(r, "core.log").split("\n").filter(Boolean);
    const s = session(r, "start");
    await until(() => log().length === 1 && existsSync(services));
    assert.match(log()[0], /args=0$/);
    assert.match(read(r, "ui.log"), /^start /, "the UI first");
    assert.match(tgLog(r), /the stock UI is stopped after \d+ ms/);
    process.kill(pidOf(log()[0]), "SIGKILL");
    process.kill(Number(readFileSync(services, "utf8")), "SIGKILL");
    await until(() => log().length === 2);
    assert.match(tgLog(r), /core killed by signal 9 after \d+ ms; restarting in 100 ms/);
    await sleep(200);
    assert.equal(tgd(r, "stop").ok, true);
    assert.equal(await exited(s), 0);
    assert.equal(log().at(-1), "stop, its service still runs");
    assert.doesNotMatch(tgLog(r), /stopping tinkerglass_(core|plugins)/, "not stopped as menu apps");
    assert.match(tgLog(r), /core stopped/);
  });

  for (const on of [false, true]) test(`when memory runs out the hub ends before DJI's UI (${on ? "on" : "off"})`, async () => {
    const r = makeRoot();
    assert.equal(tgd(r, "commit", stage(r, { hub: FAKE_HUB, link: FAKE_LINK })).ok, true);
    if (on) writeFileSync(join(r.dir, OOM_SWITCH), "");
    const c = session(r, "start");
    const first = (log: string) => read(r, log).split("\n")[0];
    await until(() => [first("hub.log"), first("link.log"), first("ui.log")].every((l) => l.startsWith("start")));
    const score = (pid: number) => Number(readFileSync(`/proc/${pid}/oom_score_adj`, "utf8"));
    const ours = score(process.pid);
    assert.equal(score(pidOf(first("hub.log"))), on ? 600 : ours);
    // the link starts tgd, and tgd DJI's UI: they would begin with its score
    assert.equal(score(pidOf(first("link.log"))), ours);
    assert.equal(score(c.pid!), ours, "tgd");
    assert.equal(score(pidOf(first("ui.log"))), ours, "DJI's UI");
    assert.equal(tgd(r, "stop").ok, true);
    assert.equal(await exited(c), 0);
  });

  test("a version without the hub runs without one", async () => {
    const r = makeRoot();
    tgd(r, "commit", stage(r));
    const c = session(r, "start");
    await until(() => healthyNow(r));
    tgd(r, "stop");
    await exited(c);
    assert.doesNotMatch(tgLog(r), /hub/);
  });
});
