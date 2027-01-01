// The support report: every log, whatever the page shows, without what is private.
import assert from "node:assert/strict";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { test as anywhere } from "node:test";
import { dirname, join, resolve } from "node:path";
import { linuxC } from "../../testing.ts";
import { fileURLToPath } from "node:url";
import { buildHostLink, makeFakeRoot } from "../../../device/runtime/tgd/test/hostbuild.ts";
import { collectReport, shareable } from "../src/report.ts";
import { Known } from "../src/private-lines.ts";
import { connectAdb } from "../src/adblink.ts";
import { LinkGoggles } from "../src/goggles.ts";
import { Role } from "../src/link.ts";
import { sha256Hex } from "../src/bundle.ts";
import { connected } from "../src/selinux.ts";
import { FakeGoggles } from "./fake.ts";
import { killAll, tmpDir } from "../../leftovers.ts";

const { after, before, test } = linuxC;

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");
const TMP = tmpDir("report-");
const LINK = join(TMP, "tinkerglass_link");
let fake: FakeGoggles | undefined;
before(() => {
  const root = join(TMP, "root");
  makeFakeRoot(root);
  buildHostLink(REPO, LINK);
  fake = new FakeGoggles(root);
  writeFileSync(join(root, "bin/getprop"), "#!/bin/sh\necho '[ro.serialno]: [abc-9999]'\n", { mode: 0o755 });
});
// also when before was skipped (no Linux, no cc) or failed
after(async () => { try { await killAll(fake?.servers ?? []); } finally { rmSync(TMP, { recursive: true, force: true }); } });

test("every log line of every level, both rotations, and the bridge's logs", async () => {
  const root = join(TMP, "root");
  const log = join(root, "data/tinkerglass/log");
  mkdirSync(log, { recursive: true });
  writeFileSync(join(log, "tinkerglass.log.1"), "2026-11-23T00:00:00.000Z D old[1] oldest line\n");
  const lines = Array.from({ length: 900 }, (_, i) => `2026-11-23T00:00:01.000Z ${"DIWE"[i % 4]} m[2] line ${i}\n`);
  writeFileSync(join(log, "tinkerglass.log"), lines.join(""));
  mkdirSync(join(root, "data/tinkerglass/run/pcdisplay"), { recursive: true });
  writeFileSync(join(root, "data/tinkerglass/run/pcdisplay/bridge.log"), "1 bridge now\n");
  writeFileSync(join(root, "data/tinkerglass/run/pcdisplay/bridge.log.1"), "1 bridge before\n");
  mkdirSync(join(root, "data/tinkerglass/run/screencast"), { recursive: true });
  writeFileSync(join(root, "data/tinkerglass/run/screencast/bridge.log"), "1 casting\n");
  mkdirSync(join(root, "data/tinkerglass/data/home"), { recursive: true });
  writeFileSync(join(root, "data/tinkerglass/data/home/aircraft"), "craft=analog|R5|Made Up Whoop\n");
  writeFileSync(join(log, "tinkerglass.log"), "2026-11-23T00:00:02.000Z I m[2] on Made Up Whoop from 192.168.77.1\n2026-11-23T00:00:02.000Z I m[2] latitude: 12.3\n", { flag: "a" });
  const host = ["connected (goggles)", "control link: no answer; retrying while the page is open"];
  await connected(fake!);
  const data = new Uint8Array(readFileSync(LINK));
  const g = new LinkGoggles(await connectAdb(fake!, { data, sha256: await sha256Hex(data) }, Role.CLI, "test"), "adb");
  const r = await collectReport(g, { client: "test", platform: "test OS", firmware: "01.00.1600", status: null, host });
  await g.link.close();
  assert.equal(r.platform, "test OS");
  const e = r.logs["tinkerglass.log"];
  assert.ok(e.some((l) => /oldest line/.test(l)));
  assert.ok(e.some((l) => /line 899$/.test(l)));
  assert.ok(e.every((l) => l && !l.includes("\n")), "a string per line");
  assert.equal(e.filter((l) => / (old\[1\]|m\[2\]) /.test(l)).length, 902, "nothing cut, no level filtered");
  assert.equal(e.filter((l) => / m\[2\] /.test(l)).at(-1), "2026-11-23T00:00:02.000Z I m[2] on (left out) from x.x.x.x");
  assert.equal(r.left_out, 1);
  assert.deepEqual(r.logs["pcdisplay/bridge.log"], ["1 bridge now"]);
  assert.deepEqual(r.logs["pcdisplay/bridge.log.1"], ["1 bridge before"]);
  assert.deepEqual(r.logs["screencast/bridge.log"], ["1 casting"]);
  assert.deepEqual(r.host, host, "the browser's own log travels with the report, whole");
});

anywhere("no part of the report has what is private", () => {
  const lines = ["2026-11-23T00:00:01.000Z I home[2] on Made Up Whoop", "GNSS: altitude 1", "from 192.168.77.1", "ok"];
  const r = shareable({
    report: 2, created: "2026-11-23T00:00:01.000Z", client: "test", firmware: "01.00.1600", selinux: "Enforcing", status: null,
    logs: { "tinkerglass.log": lines, "state/last_boot": ["fine"] }, host: ["connected (goggles)", "serial=0123456789", "at 12.3456, 76.5432"],
  }, new Known(["Made Up Whoop"]));
  assert.deepEqual(r.logs, { "tinkerglass.log": ["2026-11-23T00:00:01.000Z I home[2] on (left out)", "from x.x.x.x", "ok"], "state/last_boot": ["fine"] });
  assert.deepEqual(r.host, ["connected (goggles)", "serial=(left out)", "(left out)"]);
  assert.deepEqual([r.created, r.firmware, r.left_out], ["2026-11-23T00:00:01.000Z", "01.00.1600", 1]);
});

anywhere("the names and serial numbers come from the goggles, before the logs, and an error there ends the report", async () => {
  const files: Record<string, string> = {
    "/data/tinkerglass/data/home/aircraft": "craft=analog|R5|Made Up Whoop\n",
    "/data/tinkerglass/data/home/aircraft.broken": "craft=analog|R5|Made Up Heron\n",
    "/data/tinkerglass/data/home/aircraft.broken2": "craft=analog|R5|Made Up Osprey",
    "/data/tinkerglass/data/core/choices.json": '{"network":{"ssid":"Made Up Attic","psk":"made-up-1"}}',
    "/data/tinkerglass/run/pcdisplay/bridge.log": "1 bridge for Made Up Attic\n2 Made Up Heron\n3 Made Up Osprey\n",
  };
  const asked: string[] = [];
  let breaksAt = Infinity;
  const ask = (what: string) => {
    if (asked.length === breaksAt) throw new Error("link lost");
    asked.push(what);
  };
  const g = {
    log: async () => ask("log") ?? "on Made Up Whoop\nunit abc-9999 is up\ngnss: 1\n",
    readFile: async (path: string) => {
      ask(path);
      return path in files ? new TextEncoder().encode(files[path]) : null;
    },
    link: {
      shellExec: async (cmd: string) => ask(cmd) ?? ({
        code: 0, out: cmd.startsWith("getprop") ? "[ro.serialno]: [abc-9999]\n" : "aircraft\naircraft.broken\naircraft.broken2\naircraft.brokenx\naircraft.own.broken\npictures\n",
      }),
    },
  } as unknown as LinkGoggles;
  const make = () => collectReport(g, { client: "test", firmware: null, status: null });
  const r = await make();
  assert.deepEqual(r.logs, { "tinkerglass.log": ["on (left out)", "unit (left out) is up"], "pcdisplay/bridge.log": ["1 bridge for (left out)", "2 (left out)", "3 (left out)"] });
  assert.equal(r.left_out, 1);
  assert.ok(asked.length < 30, `${asked.length} files are read`);
  const logsAt = asked.indexOf("log");
  assert.ok(logsAt > 5);
  for (breaksAt = 0; breaksAt < logsAt; breaksAt++) {
    asked.length = 0;
    await assert.rejects(make(), /^Error: no report made, .* not readable: link lost$/);
  }
  // a link that breaks later costs logs, no names
  asked.length = 0;
  breaksAt = logsAt + 1;
  assert.deepEqual((await make()).logs, { "tinkerglass.log": ["on (left out)", "unit (left out) is up"] });
});
