// core.display tells the UI that the OTG setting is available (otgset.h).
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { hostC } from "../../../../host/testing.ts";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../../host/leftovers.ts";

const { after, before, test } = hostC;

const HERE = dirname(fileURLToPath(import.meta.url));
const TMP = tmpDir("otgset-");
const BIN = join(TMP, "otgset");
before(() => {
  execFileSync("cc", ["-O1", "-Wall", "-Wextra", "-Werror", "-std=gnu11", "-o", BIN, resolve(HERE, "otgset_driver.c")]);
});
after(() => rmSync(TMP, { recursive: true, force: true }));

test("retries until the UI takes the status, once, and gives up without the symbols", () => {
  assert.equal(execFileSync(BIN).toString().trim(), "OK");
});

test("the worker's own call: whom it asks, and what it logs", () => {
  const source = readFileSync(resolve(HERE, "../display.c"), "utf8");
  const begin = source.indexOf("static int otg_free(otgset *s"), end = source.indexOf("\n}\n", source.indexOf("static void otg_setting(void) {"));
  assert.ok(begin > 0 && end > begin, "otg_setting is where it was");
  assert.equal(source.split("otg_setting();").length, 2, "the worker calls it, once a round");
  writeFileSync(join(TMP, "otg_setting.h"), source.slice(begin, end + 3));
  const bin = join(TMP, "call");
  execFileSync("cc", ["-O1", "-Wall", "-Wextra", "-Werror", "-std=gnu11", `-DOTG_SETTING="${join(TMP, "otg_setting.h")}"`, "-o", bin, resolve(HERE, "otgset_call_driver.c")]);
  const none = join(TMP, "none"), host = join(TMP, "host"), others = join(TMP, "others");
  for (const d of [none, host, others]) mkdirSync(d);
  symlinkSync("../../../devices/platform/f9100000.usb/xhci-hcd.2.auto/usb3", join(host, "usb3"));
  symlinkSync("../../../devices/platform/f9000000.usb/xhci-hcd.1.auto/usb1", join(others, "usb1"));
  const run = (platform: string, what: string, at = none) => execFileSync(bin, [what, platform, at]).toString().trim();
  assert.match(run("zv902", "taken"), /^OTG setting: available \(try 1\)\ncalled 1\nkept b 5\nafter 1[67] s$/);
  // DJI switches the port off and on for it: never under a cable that is in use
  assert.equal(run("zv902", "computer"), "called 0", "a computer is there");
  assert.equal(run("zv902", "stuck"), "called 0", "one that is not done");
  assert.equal(run("zv902", "flaps"), "called 0", "just plugged, or a bad cable");
  assert.equal(run("zv902", "bound anew"), "called 0", "tgd tries for 10 s, with a computer there");
  assert.equal(run("zv902", "unreadable"), "called 0", "nobody can tell");
  assert.equal(run("zv902", "receiver"), "called 0", "a receiver");
  assert.equal(run("zv902", "aircraft"), "called 0");
  assert.equal(run("zv902", "reloaded"), "called 0", "told in this session already");
  assert.match(run("zv902", "session before"), /called 1\nkept b 5\n/, "another session has another screen");
  assert.equal(run("zv902", "taken", host), "called 0", "the port is a host's: a receiver's stick");
  assert.match(run("zv902", "taken", others), /called 1/, "DJI's own parts are at the other one");
  assert.match(run("zv902", "unplugged"), /called 1\nkept b 5\nafter 6[5-7] s$/, "once the cable is out");
  assert.match(run("zv902", "refused"), /^OTG setting: the UI did not take its status\ncalled 3\n/);
  assert.equal(run("zv902", "rescue"), "called 0");
  assert.equal(run("zv902", "no frame"), "called 0");
  assert.equal(run("zv902", "no symbols"), "OTG setting: the UI did not take its status\ncalled 0");
  assert.equal(run("zv300", "taken"), "called 0", "not on the Goggles N3");
});
